//! 一轮扫描的编排与展示组装。Owner：`src/scan.rs`。
//!
//! 对外（`crate` 内）只露 `run_scan` / `ScanOutcome` / `rebuild_messages_from_state`，
//! 拉数、Bars 表、分组判定、去重回写、展示字段组装全藏在本文件内部。
//! 主循环 `lib.rs::run_resident` 只管热更与调度，不碰扫描细节。

use anyhow::{anyhow, Result};
use chrono::{NaiveDate, Utc};
use chrono_tz::America::New_York;
use crate::notify::Notifier;
use std::sync::Arc;
use time::OffsetDateTime;
use tracing::{info, warn};

use crate::{api, bars, cd, config, ibkr, pivot, scheduler, signal, state};
use bars::Bar;

/// 从 state.json 的已推历史重建前端 messages：让命中/推送记录展示全量真实历史，
/// 而非仅本次进程内存累计。历史记录只有去重键与推送时刻，没有 DIF/趋势等富字段，
/// 故这些字段标「—」，不编造。展示时间统一走 api::bj_time（北京时间）。
/// indicator_label 把 state 里的指标 id 映射回内置指标库的 label，与实时命中口径一致；
/// 映射不到（旧 id 已删）才退回 id，不编造。
pub(crate) fn rebuild_messages_from_state(
    shared: &Arc<std::sync::RwLock<api::Snapshot>>,
    st: &state::State,
    indicators: &signal::IndicatorConfig,
) {
    // seen_at 是审计日志，同 key 可多条；展示只留每条信号最新一条（按 dedup_key 收口）。
    let mut by_key: std::collections::BTreeMap<String, (i64, api::DiscordMessage)> =
        std::collections::BTreeMap::new();
    for (k, at) in &st.seen_at {
        let bar_ts = k.bar_ts.parse::<i64>().unwrap_or(0);
        let signal_time = api::bj_time(bar_ts);
        let sent_at = api::bj_time(at.timestamp());
        let dedup_key = format!("{}|{}|{}|{}", k.ticker, k.period, k.indicator, k.bar_ts);
        let indicator_label = indicators.indicators.iter()
            .find(|i| i.id == k.indicator)
            .map(|i| i.label.clone())
            .unwrap_or_else(|| if k.indicator.is_empty() { "历史信号".into() } else { k.indicator.clone() });
        let row = (
            at.timestamp(),
            api::DiscordMessage {
                id: String::new(),
                ticker: k.ticker.clone(),
                timeframe: k.period.clone(),
                signal_time: signal_time.clone(),
                trend_ref: "高一级 5ATR 高低点抬高".into(),
                count: 0,
                dedup_key: dedup_key.clone(),
                status: "delivered".into(),
                indicator_label,
                dif_change: "—".into(),
                sent_at,
            },
        );
        // 同 key 保留推送时间最新的一条（不假设 seen_at 有序）。
        match by_key.get(&dedup_key) {
            Some((prev_ts, _)) if *prev_ts >= row.0 => {}
            _ => { by_key.insert(dedup_key, row); }
        }
    }
    let mut rows: Vec<(i64, api::DiscordMessage)> = by_key.into_values().collect();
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
    alarm_on: bool,
) {
    let mut s = shared.write().unwrap();
    // 闹钟关 = 不推送记录（不是失败）；格子照常拉数、判定，signals 仍标 hit。
    if alarm_on {
        let dedup_key = format!("{ticker}|{period}|{}|{bar_ts}", sig.indicator_id);
        let msg = api::DiscordMessage {
            id: String::new(),
            ticker: ticker.into(),
            timeframe: period.into(),
            signal_time: sig.signal_time.clone(),
            trend_ref: "高一级 5ATR 高低点抬高".into(),
            count: sig.nth,
            dedup_key: dedup_key.clone(),
            status: if sent { "delivered" } else { "failed" }.into(),
            indicator_label: sig.indicator_label.clone(),
            dif_change: match (sig.dif_prev, sig.dif_cur) {
                (Some(p), Some(c)) => format!("|DIF|: {:.2} → {:.2}", p.abs(), c.abs()),
                _ => "--".into(),
            },
            sent_at: api::bj_now_string(),
        };
        // 展示层按 dedup_key 唯一：同 key 更新（如失败→补推成功），不追加重复行。
        if let Some(existing) = s.messages.iter_mut().find(|m| m.dedup_key == dedup_key) {
            *existing = msg;
        } else {
            s.messages.push(msg);
        }
        for (i, m) in s.messages.iter_mut().enumerate() {
            m.id = format!("msg-{}", i + 1);
        }
    }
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

/// 持久化 state：dry-run 不写（避免污染去重），baseline/正常写。原子写在 state.rs。
fn persist_state(cfg: &config::AppConfig, st: &state::State, mark: bool) -> Result<()> {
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
    hot: &config::HotConfig,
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
    let mut data = match ibkr::fetch_history(client, &contract, period, days, hot.session_mode, None).await {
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
    let overnight_disabled = hot.overnight_disabled.contains(&ticker.to_ascii_uppercase());
    if hot.session_mode == ibkr::SessionMode::FullSession
        && !matches!(period, "daily" | "weekly")
        && !overnight_disabled
    {
        let window = bars::overnight_window_utc(Utc::now());
        match ibkr::fetch_history(client, &contract, period, days, hot.session_mode, Some(window)).await {
            Ok(night) => {
                api::add_pacing(shared, 1);
                bars::merge_bars(&mut data, night);
            }
            Err(e) => warn!(ticker, period, "overnight fetch failed: {e} (report gap, not fake)"),
        }
    }
    data.sort_by_key(|b| b.ts_utc.unix_timestamp());
    let filtered = bars::filter_by_session(&data, hot.session_mode, New_York);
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
        hot: &config::HotConfig,
        shared: &api::SharedSnapshot,
    ) -> Self {
        let mut rows = Vec::with_capacity(pairs.len());
        for (ticker, period) in pairs {
            let started = std::time::Instant::now();
            let value = match fetch_live_bars(ticker, period, client, hot, shared).await {
                Ok(v) => {
                    let last_ts = v.last().map(|b| b.ts_utc.unix_timestamp());
                    info!(
                        ticker, period,
                        bars = v.len(),
                        latest_bar_ts = ?last_ts,
                        elapsed_ms = started.elapsed().as_millis(),
                        "bars fetched"
                    );
                    BarsValue::Ready(v)
                }
                Err(e) => {
                    warn!(
                        ticker, period,
                        elapsed_ms = started.elapsed().as_millis(),
                        "bars fetch failed: {e}"
                    );
                    BarsValue::Failed
                }
            };
            rows.push((ticker.clone(), period.clone(), value));
        }
        Self::from_rows(hot.session_mode, rows)
    }
}

/// 一次扫描的共享上下文：一轮内冻结的配置、连接、状态与开关。
/// 收口 run_scan / scan_group_live 的长参数列表，避免顺序传错。
pub(crate) struct ScanCtx<'a> {
    pub(crate) pcfg: &'a signal::PeriodConfig,
    pub(crate) tickers: &'a [String],
    pub(crate) hot: &'a config::HotConfig,
    pub(crate) client: &'a ibapi::Client,
    pub(crate) cfg: &'a config::AppConfig,
    pub(crate) st: &'a mut state::State,
    pub(crate) notifier: &'a Notifier,
    pub(crate) push: bool,
    pub(crate) mark: bool,
    pub(crate) shared: &'a api::SharedSnapshot,
}

/// 一次扫描的调度回写：seen = 本轮实际拿到的最新已收盘 bar ts（key=ticker|period），
/// attempted = 本轮尝试拉数的全部 key（含失败的）。调度器据此判「有进展 / 退避」。
pub(crate) struct ScanOutcome {
    pub(crate) seen: scheduler::LastBars,
    pub(crate) attempted: Vec<String>,
}

/// 一次扫描：物化唯一 Bars 表 → 逐组逐票判定 → 持久化 state。
/// 返回本轮拉数结果供调度器判「有更新 bar / 无进展退避」。
/// Scan 与 Reconnect 统一入口，只差 fired_groups（到点组 vs 全部 active 组）。
pub(crate) async fn run_scan(fired_groups: &[String], ctx: &mut ScanCtx<'_>) -> Result<ScanOutcome> {
    let pairs = signal::needed_pairs(
        ctx.pcfg, &ctx.cfg.indicators, &ctx.hot.alerts, ctx.tickers, fired_groups,
    );
    let bars = BarsTable::materialize(&pairs, ctx.client, ctx.hot, ctx.shared).await;
    let mut seen = scheduler::LastBars::new();
    let mut attempted = Vec::with_capacity(pairs.len());
    for (ticker, period) in &pairs {
        let key = format!("{ticker}|{period}");
        attempted.push(key.clone());
        if let Some(BarsValue::Ready(v)) = bars.get(ticker, period, ctx.hot.session_mode) {
            if let Some(last) = v.last() {
                seen.insert(key, last.ts_utc.unix_timestamp());
            }
        }
    }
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
    persist_state(ctx.cfg, ctx.st, ctx.mark)?;
    Ok(ScanOutcome { seen, attempted })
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
    let hot = ctx.hot;
    let shared = ctx.shared;
    let notifier = ctx.notifier;
    let (push, mark) = (ctx.push, ctx.mark);
    let st = &mut *ctx.st;
    // 只对本票在这组勾选了提醒的成员判定：与需求层共用 active_periods_for 唯一判据。
    let active = signal::active_periods_for(pcfg, &hot.alerts, ticker, group);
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
    for tp in &signal::trend_periods(&cfg.indicators) {
        let Some(BarsValue::Ready(tbars)) = bars.get(ticker, tp, hot.session_mode) else { continue };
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
        let Some(BarsValue::Ready(mbars)) = bars.get(ticker, period, hot.session_mode) else { continue };
        if mbars.len() < 30 {
            warn!(ticker, period, n = mbars.len(), "warmup insufficient, skip");
            continue;
        }
        info!(ticker, period, n = mbars.len(), "bars loaded");

        let closes: Vec<f64> = mbars.iter().map(|b| b.close).collect();
        let highs: Vec<f64> = mbars.iter().map(|b| b.high).collect();
        let lows: Vec<f64> = mbars.iter().map(|b| b.low).collect();
        let cd = cd::cd_signals(&closes, &highs, &lows).ok_or_else(|| anyhow!("cd length mismatch"))?;
        // 本周期挂的指标（组→周期→[指标id]），从指标库按 id 取；分别出信号。
        let selected: Vec<&signal::Indicator> = {
            let ids = signal::enabled_indicator_ids(&hot.alerts, ticker, &group.id, period);
            cfg.indicators.indicators.iter().filter(|ind| ids.contains(&ind.id)).collect()
        };

        for (i, bar) in mbars.iter().enumerate() {
            let date = bars::et_date(bar.ts_utc, New_York);
            // 过期信号（早于前一天）不推。
            if date < cutoff_et { continue; }
            // 该周期挂的每个指标各自判定：分别出信号，同一 bar 上多个指标命中各推一条。
            for ind in &selected {
                let trend = ind.trend_period.as_deref()
                    .and_then(|tp| trend_cache.get(tp))
                    .map(|(pivots, dates)| signal::trend_for_signal_date(pivots, dates, date))
                    .unwrap_or(pivot::Trend::Unknown);
                if !(ind.hit)(&cd, i, trend) { continue; }

                let mut sig = signal::Signal {
                    ticker: ticker.into(),
                    period: period.into(),
                    signal_time: String::new(),
                    nth: 0,
                    dif_prev: if i > 0 { Some(cd[i - 1].d) } else { None },
                    dif_cur: Some(cd[i].d),
                    indicator_id: ind.id.clone(),
                    indicator_label: ind.label.clone(),
                };
                let bar_ts = bar.ts_utc.unix_timestamp().to_string();
                let key = state::SeenKey {
                    ticker: ticker.into(), period: period.into(),
                    indicator: ind.id.clone(), bar_ts: bar_ts.clone(),
                };
                // 命中即留痕（去重前）——事后据此判断信号「何时第一次出现」与「卡在哪一步」。
                info!(
                    ticker, period, bar_ts, indicator = ind.id.as_str(),
                    already_seen = st.seen(&key),
                    et_date = %date,
                    "signal hit evaluated"
                );
                if st.seen(&key) { continue; }
                sig.signal_time = api::bj_time(bar.ts_utc.unix_timestamp());
                sig.nth = st.seen_at.iter().filter(|(k, _)| k.ticker == ticker && k.period == period && k.indicator == ind.id).count() as u32 + 1;
                // 闹钟总开关：关 = 命中也不推、不写 state（开闹钟后按去重补推）。
                let alarm_on = hot.alerts.get(ticker).map(|a| a.alarm).unwrap_or(false);
                let sent = if push && alarm_on {
                    match notifier.send(&sig).await {
                        Ok(()) => {
                            info!(ticker, period, bar_ts, nth = sig.nth, indicator = ind.id.as_str(), "pushed to Discord");
                            api::push_log(shared, "Info", "-", format!("Discord 推送成功: {ticker}|{period}|{bar_ts}|{}", ind.id));
                            true
                        }
                        Err(e) => {
                            let n = notifier.consecutive_failures();
                            warn!(ticker, period, bar_ts, n, indicator = ind.id.as_str(), "{e} (not marked, will retry next scan)");
                            api::push_log(shared, "Recoverable", "-", format!("推送失败（连续 {n} 次），下次补推: {ticker}|{period}|{bar_ts}|{} — {e}", ind.id));
                            if notifier.should_alert() {
                                warn!(n, "consecutive Discord push failures reached alert threshold");
                                api::push_log(shared, "Fatal", "DISCORD", format!("连续 {n} 次推送失败，Discord 通道可能故障；state 未标已推，恢复后补推"));
                            }
                            false
                        }
                    }
                } else {
                    info!(ticker, period, bar_ts, nth = sig.nth, indicator = ind.id.as_str(), alarm_on, "not pushed");
                    false
                };
                // 写 state：dry-run 不写；baseline 写；正常模式只有闹钟开且推送成功才写。
                if mark && (!push || sent) {
                    st.mark(key.clone(), Utc::now());
                }
                accumulate_hit(shared, ticker, period, &sig, &bar_ts, sent, mark, alarm_on);
                total += 1;
            }
        }
    }
    Ok(total)
}

#[cfg(test)]
mod config_tests {
    use super::*;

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
