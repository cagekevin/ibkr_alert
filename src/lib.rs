//! ibkr-alert 主程序：调度闭环。
//!
//! 只做调度：读配置 → 连网关（或 replay 读向量）→ 拉数 → 过滤 → 公式 →
//! 跨周期对齐 → 信号 → 去重 → 推送。公式在 cd/pivot/bars（已 16 份向量验证）。
//! 怎么做事读 `AGENTS.md`；运行 SOP 读 `agents/信号工程师.md`。

pub mod api;
pub mod bars;
pub mod cd;
pub mod ibkr;
pub mod indicators;
pub mod notify;
pub mod pivot;
pub mod scheduler;
pub mod signal;
pub mod state;

use anyhow::{anyhow, Result};
use chrono::{NaiveDate, Utc};
use chrono_tz::America::New_York;
use notify::Notifier;
use std::path::PathBuf;
use std::sync::Arc;
use time::OffsetDateTime;
use tracing::{info, warn};

use bars::Bar;

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

struct AppConfig {
    ibkr: ibkr::Config,
    discord_token: String,
    discord_channel: String,
    retention_days: i64,
    state_path: PathBuf,
    session_mode: ibkr::SessionMode,
    /// 人工标记「不支持夜盘」的标的（档3 下跳过隔夜拉取）。
    overnight_disabled: std::collections::HashSet<String>,
    /// 连续推送失败告警阈值（PRD FR-5）。
    fail_alert_n: u32,
    /// 每票提醒配置（唯一真相源 config/alerts.json）。
    alerts: api::Alerts,
    /// 信号规则（唯一真相源 config/signals.json）。
    rules: signal::RuleConfig,
}

/// 从 config/.env 读 SESSION_MODE（不经进程 env 快照，支持运行时切换）。
pub fn read_session_mode() -> Result<ibkr::SessionMode> {
    let text = std::fs::read_to_string("config/.env")
        .map_err(|e| anyhow!("read config/.env: {e}"))?;
    let raw = text
        .lines()
        .find_map(|l| {
            let l = l.trim();
            l.strip_prefix("SESSION_MODE=").map(|v| v.trim().to_string())
        })
        .unwrap_or_else(|| "regular".into());
    ibkr::SessionMode::parse(&raw)
        .ok_or_else(|| anyhow!("bad SESSION_MODE '{raw}' (use regular/extended/full)"))
}

/// 写 SESSION_MODE 到 config/.env：只替换那一行，其它配置不动。原子写。
pub fn write_session_mode(mode: ibkr::SessionMode) -> Result<()> {
    write_session_mode_to(std::path::Path::new("config/.env"), mode)
}

/// 实际写实现（可测：传临时路径）。
fn write_session_mode_to(path: &std::path::Path, mode: ibkr::SessionMode) -> Result<()> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut out = Vec::new();
    let mut replaced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("SESSION_MODE=") {
            out.push(format!("SESSION_MODE={}", mode.as_str()));
            replaced = true;
        } else {
            out.push(line.to_string());
        }
    }
    if !replaced {
        out.push(format!("SESSION_MODE={}", mode.as_str()));
    }
    out.push(String::new());
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, out.join("\n"))?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn load_config() -> Result<AppConfig> {
    let _ = dotenvy::from_path("config/.env");
    let _ = dotenvy::dotenv();
    let port: u16 = env_or("IBKR_PORT", "4002")
        .parse()
        .map_err(|e| anyhow!("bad IBKR_PORT: {e}"))?;
    let discord_token = env_or("DISCORD_TOKEN", "");
    let discord_channel = env_or("DISCORD_CHANNEL_ID", "");
    let session_mode = read_session_mode()?;
    Ok(AppConfig {
        ibkr: ibkr::Config {
            host: env_or("IBKR_HOST", "127.0.0.1"),
            port,
            client_id: env_or("IBKR_CLIENT_ID", "7").parse().unwrap_or(7),
        },
        discord_token,
        discord_channel,
        retention_days: env_or("STATE_RETENTION_DAYS", "7").parse().unwrap_or(7),
        state_path: PathBuf::from("data/state.json"),
        session_mode,
        overnight_disabled: read_overnight_disabled("config/overnight_disabled.txt"),
        fail_alert_n: env_or("DISCORD_FAIL_ALERT_N", "3").parse().unwrap_or(3),
        alerts: api::read_alerts(std::path::Path::new("config/alerts.json")),
        rules: signal::RuleConfig::load(std::path::Path::new("config/signals.json"))?,
    })
}

/// 读人工标记的「不支持夜盘」清单。文件不存在 = 空集合（都当支持，拉不到再报缺）。
/// 纯配置：一行一个 ticker，# 注释与空行忽略。
fn read_overnight_disabled(path: &str) -> std::collections::HashSet<String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return std::collections::HashSet::new(),
    };
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.to_ascii_uppercase())
        .collect()
}

pub fn read_watchlist(path: &str) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(path).map_err(|e| anyhow!("read watchlist {path}: {e}"))?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect())
}

/// replay 单周期扫描：从 test_vectors 读向量 → 公式 → 对齐 → 信号 → 去重。
/// 只验证闭环逻辑，不连券商、不真推 Discord、不写 state。
async fn scan_period_replay(
    ticker: &str,
    period: &str,
    dir: &PathBuf,
    st: &mut state::State,
    notifier: &Notifier,
) -> Result<usize> {
    // replay 是闭环验证工具，只读向量（30m/60m/daily），用简化映射；
    // 生产周期分组走 config/periods.json（signal::PeriodConfig），两者职责不同。
    let trend_period = match period {
        "30m" | "60m" => "daily",
        "daily" => "weekly",
        _ => return Ok(0),
    };

    // 1) 从向量读本周期 + 高一级趋势周期的 bars。
    let bars = load_replay_bars(ticker, period, dir)?;
    let trend_bars = load_replay_bars(ticker, trend_period, dir)?;
    if bars.len() < 30 {
        warn!(ticker, period, n = bars.len(), "warmup insufficient (<30 bars), skip");
        return Ok(0);
    }
    info!(ticker, period, n = bars.len(), trend_n = trend_bars.len(), "bars loaded");

    // 2) 公式：CD（本周期）+ pivot（趋势周期）。
    let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
    let highs: Vec<f64> = bars.iter().map(|b| b.high).collect();
    let lows: Vec<f64> = bars.iter().map(|b| b.low).collect();
    let cd = cd::cd_signals(&closes, &highs, &lows)
        .ok_or_else(|| anyhow!("cd_signals length mismatch"))?;
    let t_closes: Vec<f64> = trend_bars.iter().map(|b| b.close).collect();
    let t_highs: Vec<f64> = trend_bars.iter().map(|b| b.high).collect();
    let t_lows: Vec<f64> = trend_bars.iter().map(|b| b.low).collect();
    let pivots = pivot::swing_pivots(&t_highs, &t_lows, &t_closes, 14, 5)
        .unwrap_or_default(); // 趋势预热不足 → 空 pivot → 各 bar Unknown，不推送
    let trend_dates: Vec<NaiveDate> = trend_bars
        .iter()
        .map(|b| bars::et_date(b.ts_utc, New_York))
        .collect();

    // 3) 逐根判定：每根已收盘 bar 对齐到趋势，命中则去重→推送。
    let mut pushed = 0usize;
    for (i, bar) in bars.iter().enumerate() {
        if !cd[i].buy {
            continue;
        }
        let date = bars::et_date(bar.ts_utc, New_York);
        let trend = signal::trend_for_signal_date(&pivots, &trend_dates, date);
        if trend != pivot::Trend::Up { continue; } // replay 验证的是原「趋势在 + CD buy」口径
        let mut sig = signal::Signal {
            ticker: ticker.into(), period: period.into(), signal_time: String::new(), nth: 0,
            dif_prev: if i > 0 { Some(cd[i - 1].d) } else { None }, dif_cur: Some(cd[i].d),
            rule_id: "cd_daily_trend".into(), rule_label: "日线趋势 + CD 买入".into(),
        };
        let bar_ts = bar.ts_utc.unix_timestamp().to_string();
        let key = state::SeenKey {
            ticker: ticker.to_string(),
            period: period.to_string(),
            bar_ts: bar_ts.clone(),
        };
        if st.seen(&key) {
            continue;
        }
        // enrichment：ET 时间串 + 第 N 次（同票同周期在去重窗口内的命中数 +1）。
        sig.signal_time = api::bj_time(bar.ts_utc.unix_timestamp());
        sig.nth = st.seen_at.iter().filter(|(k, _)| k.ticker == ticker && k.period == period).count() as u32 + 1;

        // replay 永远 dry：不真推 Discord、不写 state（PRD「复盘不推」）。
        let _ = notifier;
        info!(ticker, period, bar_ts, nth = sig.nth, "REPLAY HIT: would push (not sent)");
        pushed += 1;
    }
    Ok(pushed)
}

/// replay：从 test_vectors/<period>_<ticker>.json 读 bars（向量是本地合并 kline，RTH 口径，
/// 不再按时段过滤——过滤是 live 职责）。time_key 是毫秒时间戳。
fn load_replay_bars(ticker: &str, period: &str, dir: &PathBuf) -> Result<Vec<Bar>> {
    let path = dir.join(format!("{period}_{ticker}.json"));
    let text = std::fs::read_to_string(&path)
        .map_err(|e| anyhow!("replay read {}: {e}", path.display()))?;
    let json: serde_json::Value = serde_json::from_str(&text)?;
    let frames = json["frames"]
        .as_array()
        .ok_or_else(|| anyhow!("replay frames missing"))?;
    frames
        .iter()
        .enumerate()
        .map(|(index, f)| {
            let ts = f["time_key"].as_i64().ok_or_else(|| anyhow!("time_key missing"))?;
            let ts_utc = OffsetDateTime::from_unix_timestamp(ts / 1000)
                .map_err(|e| anyhow!("bad time_key: {e}"))?;
            Ok(Bar {
                index,
                ts_utc,
                open: f["close"].as_f64().unwrap_or(0.0),
                high: f["high"].as_f64().unwrap_or(0.0),
                low: f["low"].as_f64().unwrap_or(0.0),
                close: f["close"].as_f64().unwrap_or(0.0),
                volume: None,
            })
        })
        .collect()
}

/// 常驻引擎：连 IBKR → 按周期桶扫描 → 算信号 → 去重推送 → 更新共享快照。
/// `shared` 由调用方（CLI 或 Tauri）创建并持有读端；引擎只写状态，不碰 HTTP。
/// 返回 Err 仅用于启动失败（连接/配置）；进入循环后单轮错误只记日志，不退出。
pub async fn run_resident(
    shared: api::SharedSnapshot,
    push: bool,
    mark: bool,
    config_path: &str,
) -> Result<()> {
    let mut cfg = load_config()?;
    let mut st = state::State::load(&cfg.state_path)?;
    st.prune(Utc::now(), cfg.retention_days);
    // 启动时把 state.json 全部已推历史重建进快照，前端命中/推送记录展示真实全量而非仅本次运行。
    rebuild_messages_from_state(&shared, &st);

    if cfg.discord_token.is_empty() || cfg.discord_channel.is_empty() {
        return Err(anyhow!("DISCORD_TOKEN / DISCORD_CHANNEL_ID not set (see config/.env.example)"));
    }
    let _guard = single_instance_guard()?;
    let pcfg = signal::PeriodConfig::load(std::path::Path::new(config_path))?;
    let mut tickers = read_watchlist("config/watchlist.txt")?;
    {
        let mut s = shared.write().unwrap();
        s.watchlist = tickers.clone();
    }
    info!(groups = pcfg.groups.len(), tickers = tickers.len(), "period config loaded");

    let (client, notices) = ibkr::connect(&cfg.ibkr).await?;
    ibkr::wait_ready(&client).await?;
    {
        let mut s = shared.write().unwrap();
        s.conn_state = "connected".into();
        s.local_time = api::bj_now_string();
        s.alerts = cfg.alerts.clone();
        s.rules = cfg.rules.clone();
    }
    info!(address = cfg.ibkr.address(), mode = cfg.session_mode.as_str(), "connected to IBKR");

    let notifier = Notifier::with_threshold(&cfg.discord_token, &cfg.discord_channel, cfg.fail_alert_n);
    let notice_rx = scheduler::spawn_notice_pump(notices);
    let mut sched = scheduler::Scheduler::new(
        notice_rx,
        shared.clone(),
        cfg.session_mode == ibkr::SessionMode::FullSession,
    );

    loop {
        // 档位热切换：每轮从 .env 重载 SESSION_MODE，切完下一轮拉数/过滤/夜盘窗口全用新档。
        match read_session_mode() {
            Ok(mode) if mode != cfg.session_mode => {
                info!(from = cfg.session_mode.as_str(), to = mode.as_str(), "session mode switched");
                cfg.session_mode = mode;
                sched.set_full_session(mode == ibkr::SessionMode::FullSession);
                let mut s = shared.write().unwrap();
                s.session_mode = mode.as_str().into();
            }
            Err(e) => warn!("reload SESSION_MODE failed: {e} (keeping current)"),
            _ => {}
        }
        // 提醒配置 + 标的清单每轮重载：前端增删/勾选后下一轮生效，文件是唯一真相源。
        {
            let a = api::read_alerts(std::path::Path::new("config/alerts.json"));
            if a != cfg.alerts {
                cfg.alerts = a;
                let mut s = shared.write().unwrap();
                s.alerts = cfg.alerts.clone();
            }
            let w = api::read_watchlist(std::path::Path::new("config/watchlist.txt"));
            if w != tickers {
                info!(n = w.len(), "watchlist reloaded");
                tickers = w.clone();
                let mut s = shared.write().unwrap();
                s.watchlist = w;
            }
            match signal::RuleConfig::load(std::path::Path::new("config/signals.json")) {
                Ok(r) if r != cfg.rules => {
                    info!(n = r.rules.len(), "signal rules reloaded");
                    cfg.rules = r.clone();
                    let mut s = shared.write().unwrap();
                    s.rules = r;
                }
                Err(e) => warn!("reload signals.json failed: {e} (keeping current)"),
                _ => {}
            }
        }
        // periods.json 一轮只读一次，与 alerts/rules/tickers/session_mode 一起在 tick 前冻结；
        // 触发（sched.tick）与物化/判定（run_scan）共用这一份快照。
        let pcfg = signal::PeriodConfig::load(std::path::Path::new(config_path))
            .unwrap_or_else(|e| {
                warn!("reload periods.json failed: {e} (keeping previous snapshot)");
                pcfg.clone()
            });
        match sched.tick(&pcfg).await {
            scheduler::Tick::Shutdown => {
                info!("shutdown signal received, stopping resident loop");
                break;
            }
            scheduler::Tick::Idle => continue,
            scheduler::Tick::Scan { groups } => {
                let mut ctx = ScanCtx {
                    pcfg: &pcfg, tickers: &tickers, client: &client, cfg: &cfg,
                    st: &mut st, notifier: &notifier, push, mark, shared: &shared,
                };
                run_scan(&groups, &mut ctx).await?;
            }
            scheduler::Tick::Reconnect => {
                let groups: Vec<String> = pcfg.groups.iter()
                    .filter(|g| pcfg.group_active(g))
                    .map(|g| g.id.clone())
                    .collect();
                info!("backfill: rescanning all active groups (dedup via state)");
                let mut ctx = ScanCtx {
                    pcfg: &pcfg, tickers: &tickers, client: &client, cfg: &cfg,
                    st: &mut st, notifier: &notifier, push, mark, shared: &shared,
                };
                run_scan(&groups, &mut ctx).await?;
            }
        }
        {
            let mut s = shared.write().unwrap();
            s.local_time = api::bj_now_string();
            s.last_scan_at = api::bj_now_string();
        }
    }
    Ok(())
}

/// 创建 live 共享快照（Tauri 和 CLI 都用它，避免两处构造）。
pub fn new_live_snapshot(session_mode: &str, tickers: Vec<String>) -> api::SharedSnapshot {
    Arc::new(std::sync::RwLock::new(api::live_snapshot(session_mode, tickers)))
}

/// 昨夜隔夜窗口（UTC）：ET 昨天 20:00 → 今天 03:50。档3 显式 between 用（N48b）。
/// 用当前 UTC 时刻取 ET 日期；ET 20:00 归次日交易日，但窗口边界按自然时刻算。
fn overnight_window_utc(now_utc: chrono::DateTime<Utc>) -> (OffsetDateTime, OffsetDateTime) {
    use chrono::{Datelike, TimeZone};
    let et_today = now_utc.with_timezone(&New_York).date_naive();
    let to_utc = |date: chrono::NaiveDate, h: u32, m: u32| -> OffsetDateTime {
        let dt = New_York.with_ymd_and_hms(date.year(), date.month(), date.day(), h, m, 0).earliest()
            .expect("valid ET overnight boundary");
        OffsetDateTime::from_unix_timestamp(dt.timestamp()).expect("valid unix ts")
    };
    (to_utc(et_today - chrono::Duration::days(1), 20, 0), to_utc(et_today, 3, 50))
}

/// 合并隔夜 bar 到已拉序列：按 ts_utc 去重（默认窗口段优先），不做填充/压缩。
fn merge_bars(dst: &mut Vec<Bar>, src: Vec<Bar>) {
    let seen: std::collections::HashSet<i64> = dst.iter().map(|b| b.ts_utc.unix_timestamp()).collect();
    for b in src {
        if seen.contains(&b.ts_utc.unix_timestamp()) {
            continue;
        }
        dst.push(b);
    }
}

/// 从 state.json 的已推历史重建前端 messages：让命中/推送记录展示全量真实历史，
/// 而非仅本次进程内存累计。历史记录只有去重键与推送时刻，没有 DIF/趋势等富字段，
/// 故这些字段标「—」，不编造。展示时间统一走 api::bj_time（北京时间）。
fn rebuild_messages_from_state(
    shared: &Arc<std::sync::RwLock<api::Snapshot>>,
    st: &state::State,
) {
    let mut rows: Vec<(i64, api::DiscordMessage)> = Vec::new();
    for (k, at) in &st.seen_at {
        let bar_ts = k.bar_ts.parse::<i64>().unwrap_or(0);
        let signal_time = api::bj_time(bar_ts);
        let sent_at = api::bj_time(at.timestamp());
        rows.push((
            at.timestamp(),
            api::DiscordMessage {
                id: String::new(),
                ticker: k.ticker.clone(),
                timeframe: k.period.clone(),
                signal_time: signal_time.clone(),
                trend_ref: "高一级 5ATR 高低点抬高".into(),
                count: 0,
                dedup_key: format!("{}|{}|{}", k.ticker, k.period, k.bar_ts),
                status: "delivered".into(),
                rule_label: "历史信号".into(),
                dif_change: "—".into(),
                sent_at,
            },
        ));
    }
    rows.sort_by_key(|(ts, _)| *ts);
    let mut s = shared.write().unwrap();
    s.messages = rows
        .into_iter()
        .enumerate()
        .map(|(i, (_, mut m))| {
            m.id = format!("msg-{}", i + 1);
            m
        })
        .collect();
    // state_records 从全量 messages 重建，口径一致。
    s.state_records = s
        .messages
        .iter()
        .map(|m| api::StateRecord {
            key: m.dedup_key.clone(),
            ticker: m.ticker.clone(),
            tf: m.timeframe.clone(),
            pushed_at: m.sent_at.clone(),
            ttl: "7d".into(),
        })
        .collect();
}

/// 把一次命中汇聚到前端快照：messages 记真实推送结果，tickers.signals 标 hit，
/// state_records 从 state 重建。只组装展示字段，不判断、不算公式（展示层职责边界）。
fn accumulate_hit(
    shared: &Arc<std::sync::RwLock<api::Snapshot>>,
    ticker: &str,
    period: &str,
    sig: &signal::Signal,
    bar_ts: &str,
    sent: bool,
    mark: bool,
) {
    let mut s = shared.write().unwrap();
    let msg_id = format!("msg-{}", s.messages.len() + 1);
    s.messages.push(api::DiscordMessage {
        id: msg_id,
        ticker: ticker.into(),
        timeframe: period.into(),
        signal_time: sig.signal_time.clone(),
        trend_ref: "高一级 5ATR 高低点抬高".into(),
        count: sig.nth,
        dedup_key: format!("{ticker}|{period}|{bar_ts}"),
        status: if sent { "delivered" } else { "failed" }.into(),
        rule_label: sig.rule_label.clone(),
        dif_change: match (sig.dif_prev, sig.dif_cur) {
            (Some(p), Some(c)) => format!("|DIF|: {:.2} → {:.2}", p.abs(), c.abs()),
            _ => "--".into(),
        },
        sent_at: api::bj_now_string(),
    });
    if let Some(row) = s.tickers.iter_mut().find(|r| r.symbol == ticker) {
        row.signals.insert(
            period.into(),
            api::SignalCell {
                status: "hit".into(),
                count: sig.nth,
                time: Some(sig.signal_time.clone()),
                dif_prev: sig.dif_prev,
                dif_cur: sig.dif_cur,
                note: if sent { None } else { Some("推送失败，下次补推".into()) },
            },
        );
        row.last_bar_ts = Some(bar_ts.into());
        row.alert_status = if sent { "normal".into() } else { "push_failed".into() };
    }
    s.state_records = s
        .messages
        .iter()
        .filter(|m| m.status == "delivered" || mark)
        .map(|m| api::StateRecord {
            key: m.dedup_key.clone(),
            ticker: m.ticker.clone(),
            tf: m.timeframe.clone(),
            pushed_at: m.sent_at.clone(),
            ttl: "7d".into(),
        })
        .collect();
}

#[cfg(test)]
mod config_tests {
    use super::*;

    #[test]
    fn overnight_disabled_parses_tickers_and_ignores_comments() {
        let path = std::env::temp_dir().join("ibkr_overnight_disabled_test.txt");
        std::fs::write(&path, "# comment\nTSLA\nbaba\n\n  aapl  \n").unwrap();
        let set = read_overnight_disabled(path.to_str().unwrap());
        assert!(set.contains("TSLA"));
        assert!(set.contains("BABA")); // 转大写
        assert!(set.contains("AAPL")); // trim
        assert_eq!(set.len(), 3);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn overnight_disabled_missing_file_is_empty() {
        let set = read_overnight_disabled("/nonexistent/overnight_disabled.txt");
        assert!(set.is_empty());
    }

    #[test]
    fn write_session_mode_replaces_only_that_line() {
        use ibkr::SessionMode;
        let path = std::env::temp_dir().join("ibkr_session_mode_test.env");
        std::fs::write(&path, "IBKR_PORT=4002\nSESSION_MODE=regular\nRUST_LOG=info\n").unwrap();
        write_session_mode_to(&path, SessionMode::FullSession).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("SESSION_MODE=full"));
        assert!(text.contains("IBKR_PORT=4002"));
        assert!(text.contains("RUST_LOG=info"));
        assert_eq!(text.lines().filter(|l| l.starts_with("SESSION_MODE=")).count(), 1);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn stale_lock_is_removed_and_live_pid_is_rejected() {
        let path = std::env::temp_dir().join(format!("ibkr_lock_test_{}.lock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        // 陈旧锁：写一个不存在的 PID（999999）→ 应被清理并重建
        std::fs::write(&path, "999999").unwrap();
        let g = fslock_guard::Guard::acquire(&path).unwrap();
        let pid = std::fs::read_to_string(&path).unwrap();
        assert_eq!(pid, std::process::id().to_string());
        drop(g);
        assert!(!path.exists()); // Drop 清理
        // live 锁：写当前进程 PID → 应拒绝（真撞锁）
        std::fs::write(&path, std::process::id().to_string()).unwrap();
        assert!(fslock_guard::Guard::acquire(&path).is_err());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn bars_table_from_rows_dedups_and_stores_two_states() {
        use ibkr::SessionMode;
        let row = |t: &str, p: &str, v: BarsValue| (t.into(), p.into(), v);
        // 走真实装配路径：重复 key 覆盖不新增；Ready / Failed 二态都进表
        let t = BarsTable::from_rows(SessionMode::RegularOnly, vec![
            row("QQQ", "30m", BarsValue::Ready(vec![])),
            row("QQQ", "30m", BarsValue::Failed),
            row("QQQ", "1h", BarsValue::Ready(vec![])),
        ]);
        assert_eq!(t.entries.len(), 2);
        assert_eq!(t.get("QQQ", "30m", SessionMode::RegularOnly), Some(&BarsValue::Failed));
        assert_eq!(t.get("QQQ", "1h", SessionMode::RegularOnly), Some(&BarsValue::Ready(vec![])));
        // 换票 / 换周期 → miss
        assert_eq!(t.get("AAPL", "30m", SessionMode::RegularOnly), None);
        assert_eq!(t.get("QQQ", "5m", SessionMode::RegularOnly), None);
    }

    #[test]
    #[should_panic(expected = "BarsTable 跨档读取")]
    fn bars_table_rejects_cross_session_read() {
        use ibkr::SessionMode;
        let t = BarsTable::from_rows(SessionMode::RegularOnly, vec![]);
        let _ = t.get("QQQ", "30m", SessionMode::FullSession);
    }
}

/// 持久化 state：dry-run 不写（避免污染去重），baseline/正常写。原子写在 state.rs。
fn persist_state(cfg: &AppConfig, st: &state::State, mark: bool) -> Result<()> {
    if !mark {
        return Ok(());
    }
    if let Some(parent) = cfg.state_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    st.save(&cfg.state_path)
}
/// 写某票某周期的读取进度（真实根数或状态串）+ 该票更新时间。
fn set_bar_status(
    shared: &Arc<std::sync::RwLock<api::Snapshot>>,
    ticker: &str,
    period: &str,
    status: &str,
) {
    let mut s = shared.write().unwrap();
    if let Some(row) = s.tickers.iter_mut().find(|r| r.symbol == ticker) {
        row.bar_counts.insert(period.to_string(), status.to_string());
        row.updated_at = api::bj_now_string();
    }
}

/// 清掉某票某周期的读取进度（该周期没勾选提醒时调用，不显示过期根数）。
fn clear_bar_status(shared: &Arc<std::sync::RwLock<api::Snapshot>>, ticker: &str, period: &str) {
    let mut s = shared.write().unwrap();
    if let Some(row) = s.tickers.iter_mut().find(|r| r.symbol == ticker) {
        row.bar_counts.remove(period);
    }
}

/// live 单周期拉数：adapter 拉数 → 时段过滤（含夜盘报缺）→ 末根丢弃。
async fn fetch_live_bars(
    ticker: &str,
    period: &str,
    client: &ibapi::Client,
    cfg: &AppConfig,
    shared: &Arc<std::sync::RwLock<api::Snapshot>>,
) -> Result<Vec<Bar>> {
    let resolved = match ibkr::resolve_contract(client, ticker).await {
        Ok(r) => r,
        Err(e) => {
            // 合约歧义/NotFound 不猜第一个：标「已跳过」+ 原因，不改 conId、不填 0。
            let msg = e.to_string();
            api::push_log(shared, "Warn", "contract", &msg);
            {
                let mut s = shared.write().unwrap();
                if let Some(row) = s.tickers.iter_mut().find(|r| r.symbol == ticker) {
                    row.alert_status = "skipped".into();
                    row.error_msg = Some(msg.clone());
                }
            }
            set_bar_status(shared, ticker, period, "合约失败");
            return Err(anyhow!("{msg}"));
        }
    };
    // 解析成功 → 把 conId 写进展示行（真实值，不再是 None）；
    // 同时把「还没扫到」的 pending 转为「正常（监控中，无信号）」——
    // 出没出信号由 accumulate_hit 决定，pending 只保留给启动瞬间。
    {
        let mut s = shared.write().unwrap();
        if let Some(row) = s.tickers.iter_mut().find(|r| r.symbol == ticker) {
            row.con_id = Some(resolved.con_id as i64);
            row.sec_type = format!("STK/{}/{}", resolved.exchange, resolved.currency);
            if row.alert_status == "pending" {
                row.alert_status = "normal".into();
            }
        }
    }
    let contract = ibkr::query_contract_for_resolved(&resolved);
    let days = ibkr::warmup_days(period).ok_or_else(|| anyhow!("no warmup_days for {period}"))?;
    let mut data = match ibkr::fetch_history(client, &contract, period, days, cfg.session_mode, None).await {
        Ok(d) => d,
        Err(e) => {
            let label = match &e {
                ibkr::HistError::NoEntitlement(_) => "无权限",
                ibkr::HistError::NoData => "无数据",
                _ => "拉取失败",
            };
            set_bar_status(shared, ticker, period, label);
            return Err(anyhow!("{e:?}"));
        }
    };
    api::add_pacing(shared, 1);
    // 档3：默认窗口不含隔夜段（N48），显式 between 拉昨夜窗口合并（N48b）。
    // 只对 bar size ≤4h 的周期拉（日/周 bar 本身不含隔夜细节）。
    let overnight_disabled = cfg.overnight_disabled.contains(&ticker.to_ascii_uppercase());
    if cfg.session_mode == ibkr::SessionMode::FullSession
        && !matches!(period, "daily" | "weekly")
        && !overnight_disabled
    {
        let window = overnight_window_utc(Utc::now());
        match ibkr::fetch_history(client, &contract, period, days, cfg.session_mode, Some(window)).await {
            Ok(night) => {
                api::add_pacing(shared, 1);
                merge_bars(&mut data, night);
            }
            Err(e) => warn!(ticker, period, "overnight fetch failed: {e} (report gap, not fake)"),
        }
    }
    data.sort_by_key(|b| b.ts_utc.unix_timestamp());
    let filtered = bars::filter_by_session(&data, cfg.session_mode, New_York);
    // 日线/周线没有夜盘概念；人工标记不支持夜盘的票也不报缺（已知事实，不是数据缺失）。
    // 过滤层按 bar 时段看，不知道周期和人工标记，故这两个判断在调用方做。
    if filtered.night_data_missing && !matches!(period, "daily" | "weekly") && !overnight_disabled {
        warn!(ticker, period, "session=full but no overnight bars returned (night data missing)");
    }
    // 把夜盘状态写进快照：禁用票=已知不支持，非禁用但没拿到=报缺，拿到=false。
    {
        let mut s = shared.write().unwrap();
        if let Some(row) = s.tickers.iter_mut().find(|r| r.symbol == ticker) {
            row.night_data_missing = filtered.night_data_missing && !overnight_disabled;
            if overnight_disabled {
                row.error_msg = Some("不支持夜盘（人工标记）· 已跳过隔夜拉取".into());
            }
        }
    }
    let mins = ibkr::period_minutes(period).unwrap_or(60);
    let gaps = bars::find_gaps(&filtered.bars, New_York, mins);
    if !gaps.is_empty() {
        // 缺口不压缩、不填充；指标遇缺口 → Unknown，本周期不推送（报缺，不猜）。
        warn!(ticker, period, count = gaps.len(), "gaps detected, skip this period (unknown, not pushing)");
        set_bar_status(shared, ticker, period, "缺口");
        return Ok(Vec::new());
    }
    let ready = bars::drop_incomplete_last(&filtered.bars, mins, OffsetDateTime::now_utc(), New_York);
    set_bar_status(shared, ticker, period, &format!("{} 根", ready.len()));
    Ok(ready)
}

/// 一次扫描内 (ticker, period) → Bars 的唯一产出点；绑定本轮 session_mode，不跨 tick。
/// session 存表级一份（一轮内全局冻结，所有 key 共用），get 显式校验档位，
/// 跨档读取直接 panic（诚实可见，不静默 miss、不跨档串味）。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct BarsKey {
    ticker: String,
    period: String,
}

#[derive(Debug, Clone, PartialEq)]
enum BarsValue {
    Ready(Vec<Bar>),
    Failed,
}

#[derive(Debug)]
struct BarsTable {
    session: ibkr::SessionMode,
    entries: std::collections::HashMap<BarsKey, BarsValue>,
}

impl BarsTable {
    fn get(&self, ticker: &str, period: &str, session: ibkr::SessionMode) -> Option<&BarsValue> {
        assert_eq!(self.session, session, "BarsTable 跨档读取（表绑定 {:?}，请求 {:?}）", self.session, session);
        self.entries.get(&BarsKey { ticker: ticker.into(), period: period.into() })
    }

    /// 纯组装：把 (ticker, period, BarsValue) 列表物化成唯一表，重复 key 覆盖不新增。
    /// 与 materialize 共用这一条装配路径，可被单测直接覆盖。
    fn from_rows(session: ibkr::SessionMode, rows: Vec<(String, String, BarsValue)>) -> Self {
        let mut entries = std::collections::HashMap::new();
        for (ticker, period, value) in rows {
            entries.insert(BarsKey { ticker, period }, value);
        }
        Self { session, entries }
    }

    /// 按 needed_pairs 逐 (ticker, period) 拉一次，物化本轮唯一 Bars 表。
    async fn materialize(
        pairs: &[(String, String)],
        client: &ibapi::Client,
        cfg: &AppConfig,
        shared: &api::SharedSnapshot,
    ) -> Self {
        let mut rows = Vec::with_capacity(pairs.len());
        for (ticker, period) in pairs {
            let value = match fetch_live_bars(ticker, period, client, cfg, shared).await {
                Ok(v) => BarsValue::Ready(v),
                Err(e) => {
                    warn!(ticker, period, "bars fetch failed: {e}");
                    BarsValue::Failed
                }
            };
            rows.push((ticker.clone(), period.clone(), value));
        }
        Self::from_rows(cfg.session_mode, rows)
    }
}

/// 一次扫描的共享上下文：一轮内冻结的配置、连接、状态与开关。
/// 收口 run_scan / scan_group_live 的长参数列表，避免顺序传错。
struct ScanCtx<'a> {
    pcfg: &'a signal::PeriodConfig,
    tickers: &'a [String],
    client: &'a ibapi::Client,
    cfg: &'a AppConfig,
    st: &'a mut state::State,
    notifier: &'a Notifier,
    push: bool,
    mark: bool,
    shared: &'a api::SharedSnapshot,
}

/// 一次扫描：物化唯一 Bars 表 → 逐组逐票判定 → 持久化 state。
/// Scan 与 Reconnect 统一入口，只差 fired_groups（到点组 vs 全部 active 组）。
async fn run_scan(fired_groups: &[String], ctx: &mut ScanCtx<'_>) -> Result<()> {
    let pairs = signal::needed_pairs(
        ctx.pcfg, &ctx.cfg.rules, &ctx.cfg.alerts, ctx.tickers, fired_groups,
    );
    let bars = BarsTable::materialize(&pairs, ctx.client, ctx.cfg, ctx.shared).await;
    for gid in fired_groups {
        let group = match ctx.pcfg.groups.iter().find(|g| &g.id == gid) {
            Some(g) => g,
            None => continue,
        };
        for ticker in ctx.tickers {
            if let Err(e) = scan_group_live(ticker, group, &bars, ctx).await {
                warn!(ticker, group = gid.as_str(), "{}", e);
            }
        }
    }
    persist_state(ctx.cfg, ctx.st, ctx.mark)
}

/// live 组扫描：纯消费本轮 Bars 表，按规则算公式 → 判定 → 去重推送。
/// 拉数只在 BarsTable::materialize 发生，这里不再调 fetch_live_bars。
async fn scan_group_live(
    ticker: &str,
    group: &signal::Group,
    bars: &BarsTable,
    ctx: &mut ScanCtx<'_>,
) -> Result<usize> {
    let pcfg = ctx.pcfg;
    let cfg = ctx.cfg;
    let shared = ctx.shared;
    let notifier = ctx.notifier;
    let (push, mark) = (ctx.push, ctx.mark);
    let st = &mut *ctx.st;
    // 只对本票在这组勾选了提醒的成员判定：与需求层共用 active_periods_for 唯一判据。
    let active = signal::active_periods_for(pcfg, &cfg.alerts, ticker, group);
    if active.is_empty() {
        for m in &group.members {
            clear_bar_status(shared, ticker, &m.period);
        }
        return Ok(0);
    }

    // 1) 趋势周期从规则里收集（TrendUp{period} 唯一来源），从 Bars 表取数算 pivot。
    // 结构：period → (pivots, trend_dates)；拉取失败/预热不足用空 → 趋势 Unknown，不猜。
    let mut trend_cache: std::collections::BTreeMap<String, (Vec<pivot::Pivot>, Vec<NaiveDate>)> =
        std::collections::BTreeMap::new();
    for tp in &signal::trend_periods(&cfg.rules) {
        let Some(BarsValue::Ready(tbars)) = bars.get(ticker, tp, cfg.session_mode) else { continue };
        let tc: Vec<f64> = tbars.iter().map(|b| b.close).collect();
        let th: Vec<f64> = tbars.iter().map(|b| b.high).collect();
        let tl: Vec<f64> = tbars.iter().map(|b| b.low).collect();
        let pivots = pivot::swing_pivots(&th, &tl, &tc, 14, 5).unwrap_or_default();
        let dates: Vec<NaiveDate> = tbars.iter().map(|b| bars::et_date(b.ts_utc, New_York)).collect();
        info!(ticker, group = group.id.as_str(), trend_period = tp.as_str(), trend_n = tbars.len(), "trend loaded");
        trend_cache.insert(tp.clone(), (pivots, dates));
    }

    // 两天窗口：只推当交易日和前一天的信号（PRD §3.3「只补当天」+ 用户定宽限 1 天防漏）。
    let today_et = Utc::now().with_timezone(&New_York).date_naive();
    let cutoff_et = today_et - chrono::Duration::days(1);

    // 清掉本组没勾选的周期的旧进度（避免界面显示过期根数）。
    for m in &group.members {
        if !active.contains(&m.period) { clear_bar_status(shared, ticker, &m.period); }
    }

    let mut total = 0;
    for period in &active {
        let period = period.as_str();
        let Some(BarsValue::Ready(mbars)) = bars.get(ticker, period, cfg.session_mode) else { continue };
        if mbars.len() < 30 {
            warn!(ticker, period, n = mbars.len(), "warmup insufficient, skip");
            continue;
        }
        info!(ticker, period, n = mbars.len(), "bars loaded");

        let closes: Vec<f64> = mbars.iter().map(|b| b.close).collect();
        let highs: Vec<f64> = mbars.iter().map(|b| b.high).collect();
        let lows: Vec<f64> = mbars.iter().map(|b| b.low).collect();
        let cd = cd::cd_signals(&closes, &highs, &lows).ok_or_else(|| anyhow!("cd length mismatch"))?;
        // 预计算规则用到的 EMA 靠近指标（按完整参数去重，同一组参数只算一次）。
        let mut ema_cache: std::collections::BTreeMap<String, Vec<bool>> = std::collections::BTreeMap::new();
        for rule in &cfg.rules.rules {
            for c in &rule.all {
                if let signal::Condition::Ema50Near { ema_n, atr_n, atr_mult } = c {
                    let key = format!("{ema_n}|{atr_n}|{atr_mult}");
                    ema_cache.entry(key).or_insert_with(|| {
                        indicators::ema_near(&closes, &highs, &lows, *ema_n, *atr_n, *atr_mult)
                    });
                }
            }
        }

        for (i, bar) in mbars.iter().enumerate() {
            let date = bars::et_date(bar.ts_utc, New_York);
            // 过期信号（早于前一天）不推；该票没开这个周期也不推。
            if date < cutoff_et { continue; }
            // 遍历所有规则，命中第一条就出信号（同一 bar 只推一次，去重键按 bar_ts）。
            // 每条规则按自己 TrendUp{period} 取对应趋势序列，跨周期对齐用信号的 ET 日期。
            let hit_rule = cfg.rules.rules.iter().find(|r| {
                let ema = r.all.iter().find_map(|c| match c {
                    signal::Condition::Ema50Near { ema_n, atr_n, atr_mult } =>
                        ema_cache.get(&format!("{ema_n}|{atr_n}|{atr_mult}")),
                    _ => None,
                }).map(|v| v.as_slice()).unwrap_or(&[]);
                let trend_period = r.all.iter().find_map(|c| match c {
                    signal::Condition::TrendUp { period } => Some(period.as_str()),
                    _ => None,
                }).unwrap_or("");
                let trend = trend_cache.get(trend_period)
                    .map(|(pivots, dates)| signal::trend_for_signal_date(pivots, dates, date))
                    .unwrap_or(pivot::Trend::Unknown);
                signal::rule_hit(r, i, &cd, trend, ema)
            });
            let Some(rule) = hit_rule else { continue };
            let mut sig = signal::Signal {
                ticker: ticker.into(),
                period: period.into(),
                signal_time: String::new(),
                nth: 0,
                dif_prev: if i > 0 { Some(cd[i - 1].d) } else { None },
                dif_cur: Some(cd[i].d),
                rule_id: rule.id.clone(),
                rule_label: rule.label.clone(),
            };
            let bar_ts = bar.ts_utc.unix_timestamp().to_string();
            let key = state::SeenKey { ticker: ticker.into(), period: period.into(), bar_ts: bar_ts.clone() };
            if st.seen(&key) { continue; }
            sig.signal_time = api::bj_time(bar.ts_utc.unix_timestamp());
            sig.nth = st.seen_at.iter().filter(|(k, _)| k.ticker == ticker && k.period == period).count() as u32 + 1;
            let sent = if push {
                match notifier.send(&sig).await {
                    Ok(()) => {
                        info!(ticker, period, bar_ts, nth = sig.nth, "pushed to Discord");
                        api::push_log(shared, "Info", "-", format!("Discord 推送成功: {ticker}|{period}|{bar_ts}"));
                        true
                    }
                    Err(e) => {
                        // 推送失败不写 state（下次补推），记日志继续扫其余命中，不中断整组。
                        let n = notifier.consecutive_failures();
                        warn!(ticker, period, bar_ts, n, "{e} (not marked, will retry next scan)");
                        api::push_log(shared, "Recoverable", "-", format!("推送失败（连续 {n} 次），下次补推: {ticker}|{period}|{bar_ts} — {e}"));
                        // 连续失败达阈值 → 告警一次（日志 + 前端 Fatal，不推 Discord——故障源可能就是 Discord）。
                        if notifier.should_alert() {
                            warn!(n, "consecutive Discord push failures reached alert threshold");
                            api::push_log(shared, "Fatal", "DISCORD", format!("连续 {n} 次推送失败，Discord 通道可能故障；state 未标已推，恢复后补推"));
                        }
                        false
                    }
                }
            } else {
                info!(ticker, period, bar_ts, nth = sig.nth, "DRY RUN/BASELINE: not pushed");
                false
            };
            // 写 state 的条件：dry-run 不写；baseline 不推但写（建基线）；
            // 正常模式只有推送成功才写（失败不标已推，下次补推，真丢不了）。
            if mark && (!push || sent) {
                st.mark(key.clone(), Utc::now());
            }
            // 状态汇聚：命中写进前端快照。messages 记录真实推送结果，signals 标 hit。
            accumulate_hit(shared, ticker, period, &sig, &bar_ts, sent, mark);
            total += 1;
        }
    }
    Ok(total)
}

/// 进程级单实例锁（文件锁）。撞上就报错退出，不排队。
fn single_instance_guard() -> Result<fslock_guard::Guard> {
    std::fs::create_dir_all("data")?;
    fslock_guard::Guard::acquire("data/.ibkr-alert.lock")
        .map_err(|e| anyhow!("another instance is running (or lock error): {e}"))
}

mod fslock_guard {
    use anyhow::{anyhow, Result};
    use std::path::Path;

    pub struct Guard {
        path: std::path::PathBuf,
    }

    /// 进程是否还活着：kill -0 只探测、不发信号（macOS/Linux 都有 kill）。
    fn pid_alive(pid: &str) -> bool {
        std::process::Command::new("kill")
            .arg("-0")
            .arg(pid)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    impl Guard {
        pub fn acquire(path: impl AsRef<Path>) -> Result<Self> {
            let path = path.as_ref().to_path_buf();
            if path.exists() {
                // 锁文件存在：读 PID，进程还活着才是真撞锁；死了就是 SIGTERM/SIGKILL 残留，
                // 删掉重建。PID 复用概率极低，比每次手动删锁划算。
                let stale = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .map(|pid| !pid_alive(&pid.to_string()))
                    .unwrap_or(true); // 读不出 PID（旧格式空文件）→ 当陈旧
                if stale {
                    let _ = std::fs::remove_file(&path);
                } else {
                    return Err(anyhow!("another instance is running (lock holds a live PID)"));
                }
            }
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut f) => {
                    use std::io::Write;
                    let _ = write!(f, "{}", std::process::id()); // 写 PID 供下次判活
                    Ok(Self { path })
                }
                Err(e) => Err(anyhow!("{e}")),
            }
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
