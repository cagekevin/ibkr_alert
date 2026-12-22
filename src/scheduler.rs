//! 常驻调度。Owner：`src/scheduler.rs`（AGENTS.md §五，输出层「何时跑」）。
//!
//! 进程手动启动后不退出，每 20 秒 tick 一次，但只在「有更新的已收盘 bar」时才扫该组：
//! 判据 now >= last + 2×周期（last 这根收盘后，再过一根才有更新的 bar）。
//! 拿到新 bar → 到下一根收盘前不扫（省请求）；没拿到（数据滞后/失败）→ 退避 BACKOFF_SECS
//! 再重试，不每 20 秒猛扫（否则 10 分钟数百请求撞 pacing，反而把信号卡晚）。
//! 不按「周期桶到点」硬等（那会让刚收盘的 bar 因 IBKR 数据滞后连错几轮，晚十几分钟）。
//! notice 流的 `Gap::Reconnected` / 1101 注入一次全量重扫（回补），靠 state 去重，
//! 只推没推过的。Gateway 是被动 socket 网关，不提供调度——循环只能在这里。
//!
//! 边界：没有交易日历事实（docs/ibkr-kb 无此页），故用统一口径——
//! ET 工作日 04:00–20:00 才触发（档2 的覆盖窗口，三档共用）。档3 夜盘
//! 20:00–03:50 不在此窗口，与「档3 夜盘未实测、报缺」现状一致，不给单档开小灶。
//! 重复扫描幂等：同一根 bar 由 state 去重，不重复推。

use chrono::{DateTime, Datelike, Timelike, Utc, Weekday};
use chrono_tz::America::New_York;
use ibapi::notices::{Notice, NoticeEvent};
use ibapi::subscriptions::Gap;
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::signal::PeriodConfig;

/// 扫描触发间隔。每 20 秒扫一次所有活跃组；同一合约同一周期每轮最多请求一次，
/// 20 秒间隔不会撞 2s≤5 / 15s 不重复的请求规则。
const TICK_SECS: u64 = 20;

/// 无进展退避：一次扫描没拿到更新的 bar（数据滞后/拉数失败）后，至少等这么久才重试。
/// 10 分钟最多 600/180≈3 轮 × 10 个请求 ≈30 个，低于官方 60/10min 上限，不撞 pacing。
const BACKOFF_SECS: i64 = 180;

/// 交易窗口（ET）。档1/2：04:00–20:00；档3 full 再加隔夜 20:00–03:50。
/// 周末不触发（周日 20:00 起的隔夜 bar 在周一 00:00–03:50 段由周一窗口覆盖）。
fn in_scan_window(et: &DateTime<chrono_tz::Tz>, full: bool) -> bool {
    if matches!(et.weekday(), Weekday::Sat | Weekday::Sun) {
        return false;
    }
    let hm = et.hour() * 100 + et.minute();
    let day = (400..2000).contains(&hm);
    let night = full && ((2000..2400).contains(&hm) || hm < 350);
    day || night
}

/// 各 (票,周期) 上次实际拿到的最新已收盘 bar 的 UTC 秒（由 run_scan 回写）。
pub type LastBars = std::collections::HashMap<String, i64>;

/// 触发判据（纯函数）：组开 + 成员开 + 票勾了周期 + 该周期「有更新的已收盘 bar」+ 不在退避期。
/// 有更新 bar = now >= last + 2×周期：last 这根在 last+周期 收盘，再过一根到 last+2×周期
/// 才有比 last 更新的已收盘 bar；没到就跳过。
/// 数据滞后没拿到新 bar → last 不变 → 仍满足时间条件，但 note_scan 会写 retry_after 退避，
/// 期间不再触发，避免每 20 秒猛扫撞 pacing；退避过后重试，不漏信号。从没扫过立即扫一次。
fn active_groups_due(
    now_sec: i64,
    pcfg: &PeriodConfig,
    alerts: &crate::api::Alerts,
    tickers: &[String],
    last_bars: &LastBars,
    retry_after: &LastBars,
) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    for g in &pcfg.groups {
        if !pcfg.group_active(g) { continue; }
        let any_due = g.members.iter().any(|m| {
            if !m.enabled { return false; }
            let mins = crate::ibkr::period_minutes(&m.period).unwrap_or(60) as i64;
            tickers.iter().any(|t| {
                if !crate::signal::active_periods_for(pcfg, alerts, t, g).contains(&m.period) {
                    return false;
                }
                let key = format!("{}|{}", t, m.period);
                if retry_after.get(&key).is_some_and(|&until| now_sec < until) {
                    return false; // 退避期，本 tick 不扫
                }
                match last_bars.get(&key) {
                    None => true,
                    Some(&last) => now_sec >= last + 2 * mins * 60,
                }
            })
        });
        if any_due && !groups.contains(&g.id) {
            groups.push(g.id.clone());
        }
    }
    groups
}

/// 调度器输出：主循环据此决定扫哪些组 / 是否退出。
#[derive(Debug, PartialEq)]
pub enum Tick {
    /// 本 tick 有新 bar 到点的组 id（去重，一个组一次只扫一遍）。
    Scan { groups: Vec<String> },
    /// 断线重连后的回补：全量重扫所有活跃组，靠 state 去重只推没推过的。
    Reconnect,
    /// 什么都没到点，继续等。
    Idle,
    /// Ctrl-C 收到，关停。
    Shutdown,
}

/// 常驻调度器。纯触发判定，不碰配置文件；持有每个 (票,周期) 上次拿到的 bar ts 与退避截止。
/// 每轮配置快照由主循环顶部加载并传入，触发与物化/判定共用同一份（一轮一读）。
pub struct Scheduler {
    rx: mpsc::Receiver<NoticeEvent>,
    shared: crate::api::SharedSnapshot,
    full_session: bool,
    /// key = "{ticker}|{period}"，value = 上次扫到的最新已收盘 bar 的 UTC 秒。
    last_bars: LastBars,
    /// key 同上，value = 无进展后的退避截止 UTC 秒；now < until 时该 key 不触发。
    retry_after: LastBars,
}

impl Scheduler {
    pub fn new(
        rx: mpsc::Receiver<NoticeEvent>,
        shared: crate::api::SharedSnapshot,
        full_session: bool,
    ) -> Self {
        Self {
            rx, shared, full_session,
            last_bars: std::collections::HashMap::new(),
            retry_after: std::collections::HashMap::new(),
        }
    }

    /// 档位热切换：更新夜盘时段是否纳入触发窗口。
    pub fn set_full_session(&mut self, full: bool) {
        self.full_session = full;
    }

    /// 扫描后回写：attempted 中每个 key，若拿到比上次更新的 bar → 清退避；
    /// 否则（拉数失败/数据滞后/bar 没前进）→ 写退避截止，避免每 tick 猛扫。
    pub fn note_scan(&mut self, seen: &LastBars, attempted: &[String]) {
        for k in attempted {
            let prev = self.last_bars.get(k).copied();
            let new = seen.get(k).copied();
            let progress = match (prev, new) {
                (_, Some(n)) => prev.is_none_or(|p| n > p),
                _ => false,
            };
            if progress {
                self.last_bars.insert(k.clone(), new.unwrap());
                self.retry_after.remove(k);
            } else {
                self.retry_after.insert(k.clone(), Utc::now().timestamp() + BACKOFF_SECS);
            }
        }
    }

    /// 等待下一个事件：定时 tick / notice 回补 / Ctrl-C，三选一。
    pub async fn tick(&mut self, pcfg: &PeriodConfig) -> Tick {
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(TICK_SECS)) => {
                self.on_timer(pcfg)
            }
            Some(ev) = self.rx.recv() => self.on_notice(ev),
            _ = tokio::signal::ctrl_c() => Tick::Shutdown,
        }
    }

    fn on_timer(&mut self, pcfg: &PeriodConfig) -> Tick {
        let now_utc = Utc::now();
        let now_et = now_utc.with_timezone(&New_York);
        if !in_scan_window(&now_et, self.full_session) {
            return Tick::Idle;
        }
        let alerts = self.shared.read().unwrap().alerts.clone();
        let tickers: Vec<String> = alerts.keys().cloned().collect();
        let now_sec = now_utc.timestamp();
        let groups = active_groups_due(
            now_sec, pcfg, &alerts, &tickers, &self.last_bars, &self.retry_after,
        );
        if groups.is_empty() {
            Tick::Idle
        } else {
            info!(
                et = %now_et.format("%Y-%m-%d %H:%M:%S"),
                groups = ?groups,
                last_bars = ?self.last_bars,
                "scheduler: scan triggered (bar-close due)"
            );
            Tick::Scan { groups }
        }
    }

    fn on_notice(&self, ev: NoticeEvent) -> Tick {
        match ev {
            NoticeEvent::Gap(Gap::Reconnected) => {
                warn!("Gap::Reconnected: session reset, full rescan (backfill) triggered");
                crate::api::push_log(&self.shared, "Recoverable", "Gap", "连接重建，触发全量回补");
                Tick::Reconnect
            }
            NoticeEvent::Gap(Gap::Lagged { skipped }) => {
                warn!(skipped, "notice stream lagged, re-derive state via full rescan");
                crate::api::push_log(&self.shared, "Recoverable", "Gap", format!("通知流落后 {skipped} 条，触发全量回补"));
                Tick::Reconnect
            }
            NoticeEvent::Gap(_) => Tick::Idle,
            NoticeEvent::Notice(n) => {
                self.log_notice(&n);
                if n.code == 1101 {
                    // 1101 = 恢复但数据丢失 → 回补（PRD §3.3；1102 数据保持，不回补）
                    Tick::Reconnect
                } else {
                    Tick::Idle
                }
            }
            NoticeEvent::DroppedFrame(f) => {
                warn!(%f, "dropped frame from TWS");
                crate::api::push_log(&self.shared, "Warn", "Frame", format!("丢弃无法解析的帧: {f}"));
                Tick::Idle
            }
        }
    }

    /// 错误按语义桶记日志，不按 code 数值写业务分支（kb/07 §1）。
    /// 这里只记日志；1101/1102 的回补判定是连接语义，不算「按码改业务状态」。
    fn log_notice(&self, n: &Notice) {
        // code 保留真实数值（不写 "farm"/"other" 之类的桶名），否则前端按 code 查 farm 状态永远查不到。
        let bucket = match n.code {
            1100 | 1101 | 100 => "Recoverable",
            1102 | 2104 | 2106 | 2158 | 2157 | 2107 | 2108 | 2103 | 2105 => "Info",
            _ => "Unknown",
        };
        let code = n.code.to_string();
        crate::api::push_log(&self.shared, bucket, &code, &n.message);
        // farm 状态单独存进快照：日志只留 200 条，farm 消息只在连接时来一次，会被挤掉。
        if n.code == 2104 || n.code == 2106 {
            if let Ok(mut s) = self.shared.write() {
                let at = crate::api::bj_now_string();
                if n.code == 2104 { s.farm_market_at = at; }
                else { s.farm_historical_at = at; }
            }
        }
        match n.code {
            1100 => warn!(code = n.code, "connectivity lost (transport auto-reconnecting)"),
            1101 => warn!(code = n.code, "connectivity restored, DATA LOST -> backfill"),
            1102 => info!(code = n.code, "connectivity restored, data maintained"),
            100 => warn!(code = n.code, "pacing violation (backoff handled by ibapi)"),
            2104 | 2106 | 2158 | 2157 | 2107 | 2108 | 2103 | 2105 => {
                info!(code = n.code, "farm status: {}", n.message);
            }
            code => info!(code, "notice: {}", n.message),
        }
    }
}

/// 把 notice 流泵进 channel。独立 task，避免主循环被 notice 阻塞。
pub fn spawn_notice_pump(mut notices: ibapi::notices::NoticeStream) -> mpsc::Receiver<NoticeEvent> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        while let Some(ev) = notices.next().await {
            if tx.send(ev).await.is_err() {
                break;
            }
        }
        warn!("notice stream ended (transport gave up reconnect?)");
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn et(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<chrono_tz::Tz> {
        New_York
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .single()
            .unwrap()
    }

    fn alerts_with(ticker: &str, group: &str, period: &str) -> crate::api::Alerts {
        let mut a = crate::api::Alerts::new();
        a.insert(ticker.into(), crate::api::TickerAlert {
            alarm: true,
            periods: std::collections::BTreeMap::from([(
                group.into(),
                std::collections::BTreeMap::from([(period.into(), vec!["cd_buy".into()])]),
            )]),
        });
        a
    }

    fn pcfg_one(member: &str) -> PeriodConfig {
        PeriodConfig { groups: vec![crate::signal::Group {
            id: "daily".into(), enabled: true,
            members: vec![crate::signal::Member { period: member.into(), enabled: true }],
        }] }
    }

    #[test]
    fn due_first_scan_then_wait_until_next_bar_closes() {
        let pcfg = pcfg_one("5m");
        let alerts = alerts_with("QQQ", "daily", "5m");
        let tickers = vec!["QQQ".into()];
        let now = 1_797_918_900; // 任意基准秒
        let no_backoff = LastBars::new();

        // 从没扫过 → 立即扫
        let empty = LastBars::new();
        assert_eq!(active_groups_due(now, &pcfg, &alerts, &tickers, &empty, &no_backoff), vec!["daily"]);

        // 扫到 bar ts=now（它覆盖 now..now+300，now+300 才收盘；
        // 再过一根到 now+600 才有更新的已收盘 bar）→ 期间不扫
        let last = LastBars::from([("QQQ|5m".into(), now)]);
        assert!(active_groups_due(now, &pcfg, &alerts, &tickers, &last, &no_backoff).is_empty());
        assert!(active_groups_due(now + 300, &pcfg, &alerts, &tickers, &last, &no_backoff).is_empty());
        assert!(active_groups_due(now + 599, &pcfg, &alerts, &tickers, &last, &no_backoff).is_empty());

        // 到 now+600（下一根收盘）→ 扫
        assert_eq!(active_groups_due(now + 600, &pcfg, &alerts, &tickers, &last, &no_backoff), vec!["daily"]);
    }

    #[test]
    fn due_backoffs_on_no_progress_then_retries_after_wait() {
        let pcfg = pcfg_one("5m");
        let alerts = alerts_with("QQQ", "daily", "5m");
        let tickers = vec!["QQQ".into()];
        let now = 1_797_918_900;
        let no_backoff = LastBars::new();

        // 上次拿到的是上一根（now-300），到 now+600 已有更新的已收盘 bar → 触发
        let stale = LastBars::from([("QQQ|5m".into(), now - 300)]);
        assert_eq!(active_groups_due(now + 600, &pcfg, &alerts, &tickers, &stale, &no_backoff), vec!["daily"]);

        // 扫描无进展（数据滞后/拉数失败）→ note_scan 写退避 → 退避期内每 tick 都不扫（不撞 pacing）
        let retry = LastBars::from([("QQQ|5m".into(), now + 600 + BACKOFF_SECS)]);
        for dt in [20, 40, 120, 179] {
            assert!(active_groups_due(now + 600 + dt, &pcfg, &alerts, &tickers, &stale, &retry).is_empty());
        }
        // 退避结束 → 重试
        assert_eq!(active_groups_due(now + 600 + 180, &pcfg, &alerts, &tickers, &stale, &retry), vec!["daily"]);

        // 拿到新 bar（now+300）→ note_scan 清退避；到下一根收盘前不再扫
        let fresh = LastBars::from([("QQQ|5m".into(), now + 300)]);
        assert!(active_groups_due(now + 600 + 180, &pcfg, &alerts, &tickers, &fresh, &no_backoff).is_empty());
    }

    #[test]
    fn note_scan_sets_and_clears_backoff() {
        let (_tx, rx) = mpsc::channel(1);
        let mut sched = Scheduler::new(rx, crate::new_live_snapshot("regular", vec![]), false);
        let attempted = vec!["QQQ|5m".into(), "SPY|5m".into()];

        // 首次：QQQ 拿到新 bar，SPY 拉数失败 → QQQ 清退避，SPY 写退避
        sched.note_scan(&LastBars::from([("QQQ|5m".into(), 1000)]), &attempted);
        assert_eq!(sched.last_bars.get("QQQ|5m"), Some(&1000));
        assert!(sched.retry_after.contains_key("SPY|5m"));
        assert!(!sched.retry_after.contains_key("QQQ|5m"));

        // 第二轮：QQQ 拿到更新的 bar，SPY 仍失败
        sched.note_scan(&LastBars::from([("QQQ|5m".into(), 1300)]), &attempted);
        assert_eq!(sched.last_bars.get("QQQ|5m"), Some(&1300));
        assert!(sched.retry_after.contains_key("SPY|5m"));
    }

    #[test]
    fn sec_def_broken_2157_is_info_not_unknown() {
        // 官方（ibapi 6.2.0 notice.rs:338）：2157 = Sec-def farm broken，与 2158 OK 同类。
        // 本项目不用 sec-def（合约走 contracts.json 缓存），只记日志、不触发回补。
        let n = ibapi::notices::Notice {
            request_id: None,
            code: 2157,
            message: "Sec-def data farm connection is broken:secdefhk".into(),
            error_time: None,
            advanced_order_reject_json: None,
        };
        // 用与 log_notice 同一张码→桶表断言：经 push_log 落到快照 logs 的桶是 Info。
        let shared = crate::new_live_snapshot("full", vec![]);
        let (_tx, rx) = mpsc::channel(1);
        let sched = Scheduler::new(rx, shared.clone(), true);
        sched.log_notice(&n);
        let s = shared.read().unwrap();
        let last = s.logs.last().expect("2157 should push a log");
        assert_eq!(last.bucket, "Info");
        assert_eq!(last.code, "2157");
    }

    #[test]
    fn scan_window_excludes_weekend_and_night() {
        assert!(!in_scan_window(&et(2026, 12, 19, 10, 0), false)); // 周六
        assert!(!in_scan_window(&et(2026, 12, 21, 2, 0), false));  // 凌晨（非档3不触发）
        assert!(!in_scan_window(&et(2026, 12, 21, 21, 0), false)); // 20:00 后（非档3）
        assert!(in_scan_window(&et(2026, 12, 21, 10, 0), false));  // 周内日内
    }

    #[test]
    fn scan_window_full_includes_overnight() {
        assert!(in_scan_window(&et(2026, 12, 21, 2, 0), true));   // 档3 凌晨
        assert!(in_scan_window(&et(2026, 12, 21, 21, 0), true));  // 档3 20:00 后
        assert!(!in_scan_window(&et(2026, 12, 21, 3, 55), true)); // 03:50–04:00 空窗
        assert!(!in_scan_window(&et(2026, 12, 20, 21, 0), true)); // 周六夜盘不触发
    }
}
