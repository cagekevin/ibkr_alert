//! 常驻调度。Owner：`src/scheduler.rs`（AGENTS.md §五，输出层「何时跑」）。
//!
//! 进程手动启动后不退出，每 20 秒 tick 一次，但只在「上次扫到的 bar 已收盘」时才扫该组：
//! 数据滞后没拿到新 bar → 每 tick 重试（不漏信号）；拿到后到下一根收盘前不扫（省请求）。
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

/// 触发判据（纯函数）：组开 + 成员开 + 票勾了周期 + 该周期「上次拿到的 bar 已收盘」。
/// 已收盘 = now >= last_bar_ts + 周期秒数；没到就跳过，到了但数据滞后没拿到新 bar
/// → last_bar 不变 → 下 tick 继续触发，直到拿到为止。从没扫过立即扫一次。
fn active_groups_due(
    now_sec: i64,
    pcfg: &PeriodConfig,
    alerts: &crate::api::Alerts,
    tickers: &[String],
    last_bars: &LastBars,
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
                match last_bars.get(&format!("{}|{}", t, m.period)) {
                    None => true,
                    Some(&last) => now_sec >= last + mins * 60,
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

/// 常驻调度器。纯触发判定，不碰配置文件；持有每个 (票,周期) 上次拿到的 bar ts。
/// 每轮配置快照由主循环顶部加载并传入，触发与物化/判定共用同一份（一轮一读）。
pub struct Scheduler {
    rx: mpsc::Receiver<NoticeEvent>,
    shared: crate::api::SharedSnapshot,
    full_session: bool,
    /// key = "{ticker}|{period}"，value = 上次扫到的最新已收盘 bar 的 UTC 秒。
    last_bars: LastBars,
}

impl Scheduler {
    pub fn new(
        rx: mpsc::Receiver<NoticeEvent>,
        shared: crate::api::SharedSnapshot,
        full_session: bool,
    ) -> Self {
        Self { rx, shared, full_session, last_bars: std::collections::HashMap::new() }
    }

    /// 档位热切换：更新夜盘时段是否纳入触发窗口。
    pub fn set_full_session(&mut self, full: bool) {
        self.full_session = full;
    }

    /// 扫描后回写实际拿到的 bar ts：未拿到（拉数失败/预热不足）的不写 → 下 tick 继续重试。
    pub fn note_bars(&mut self, seen: &LastBars) {
        for (k, v) in seen {
            self.last_bars.insert(k.clone(), *v);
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
        let groups = active_groups_due(now_utc.timestamp(), pcfg, &alerts, &tickers, &self.last_bars);
        if groups.is_empty() {
            Tick::Idle
        } else {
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
    fn due_first_scan_then_wait_until_bar_closes() {
        let pcfg = pcfg_one("5m");
        let alerts = alerts_with("QQQ", "daily", "5m");
        let tickers = vec!["QQQ".into()];
        let now = 1_797_918_900; // 任意基准秒

        // 从没扫过 → 立即扫
        let empty = LastBars::new();
        assert_eq!(active_groups_due(now, &pcfg, &alerts, &tickers, &empty), vec!["daily"]);

        // 扫到 bar ts=now，5m 未收盘（now < now+300）→ 不扫
        let last = LastBars::from([("QQQ|5m".into(), now)]);
        assert!(active_groups_due(now, &pcfg, &alerts, &tickers, &last).is_empty());
        assert!(active_groups_due(now + 299, &pcfg, &alerts, &tickers, &last).is_empty());

        // 到收盘时刻 → 扫
        assert_eq!(active_groups_due(now + 300, &pcfg, &alerts, &tickers, &last), vec!["daily"]);
    }

    #[test]
    fn due_retries_when_data_lags_until_new_bar_arrives() {
        let pcfg = pcfg_one("5m");
        let alerts = alerts_with("QQQ", "daily", "5m");
        let tickers = vec!["QQQ".into()];
        let now = 1_797_918_900;

        // 上次拿到的是上一根（now-300），到 now 已收盘 → 触发
        let stale = LastBars::from([("QQQ|5m".into(), now - 300)]);
        assert_eq!(active_groups_due(now, &pcfg, &alerts, &tickers, &stale), vec!["daily"]);

        // 数据滞后：重试多次仍未拿到新 bar（last 不变）→ 一直触发，不漏信号
        for _ in 0..5 {
            assert_eq!(active_groups_due(now + 20, &pcfg, &alerts, &tickers, &stale), vec!["daily"]);
        }

        // 拿到新 bar（now）→ 到 now+300 前不再扫
        let fresh = LastBars::from([("QQQ|5m".into(), now)]);
        assert!(active_groups_due(now + 20, &pcfg, &alerts, &tickers, &fresh).is_empty());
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
