//! 常驻调度。Owner：`src/scheduler.rs`（AGENTS.md §五，输出层「何时跑」）。
//!
//! 进程手动启动后不退出，按 ET 时钟在「周期桶到点」时触发对应组扫描；
//! notice 流的 `Gap::Reconnected` / 1101 注入一次全量重扫（回补），靠 state 去重，
//! 只推没推过的。Gateway 是被动 socket 网关，不提供调度——循环只能在这里。
//!
//! 边界：没有交易日历事实（docs/ibkr-kb 无此页），故用统一口径——
//! ET 工作日 04:00–20:00 才触发（档2 的覆盖窗口，三档共用）。档3 夜盘
//! 20:00–03:50 不在此窗口，与「档3 夜盘未实测、报缺」现状一致，不给单档开小灶。
//! 触发粒度粗一点无害：同一根 bar 由 state 去重，重复扫描幂等、不重复推。

use chrono::{DateTime, Datelike, NaiveDateTime, Timelike, Utc, Weekday};
use chrono_tz::America::New_York;
use ibapi::notices::{Notice, NoticeEvent};
use ibapi::subscriptions::Gap;
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::signal::PeriodConfig;

/// 扫描触发间隔（多久检查一次「哪些周期到点」）。20 秒足够覆盖分钟级延迟要求，
/// 且同一合约同一周期每轮最多请求一次，不会撞 2s≤5 / 15s 不重复的请求规则。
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

/// 把 ET 时间向下取整到 `period_minutes` 的桶起点（ET 当日分钟数对齐）。
/// 所有周期用同一公式，不给某个周期单独分支。
fn period_bucket(et: &DateTime<chrono_tz::Tz>, minutes: u32) -> NaiveDateTime {
    let mod_day = et.hour() * 60 + et.minute();
    let bucket_min = (mod_day / minutes) * minutes;
    et.date_naive()
        .and_hms_opt(bucket_min / 60, bucket_min % 60, 0)
        .expect("valid ET bucket")
}

/// 调度器输出：主循环据此决定扫哪些组 / 是否退出。
#[derive(Debug, PartialEq)]
pub enum Tick {
    /// 本 tick 到点的组 id（去重，一个组一次只扫一遍）。
    Scan { groups: Vec<String> },
    /// 断线重连后的回补：全量重扫所有活跃组，靠 state 去重只推没推过的。
    Reconnect,
    /// 什么都没到点，继续等。
    Idle,
    /// Ctrl-C 收到，关停。
    Shutdown,
}

/// 常驻调度器。持有周期配置与「每周期上次触发桶」，避免同一桶重复触发。
pub struct Scheduler {
    /// 启动时的配置快照（文件读失败时兜底，不静默用空）。
    pcfg: PeriodConfig,
    /// 配置文件路径：每轮 tick 重载，前端改配置即时生效（文件是唯一真相源）。
    config_path: std::path::PathBuf,
    /// key = "{group_id}|{period}"，value = 上次触发的 ET 桶起点。
    last_fired: std::collections::HashMap<String, NaiveDateTime>,
    rx: mpsc::Receiver<NoticeEvent>,
    shared: crate::api::SharedSnapshot,
    full_session: bool,
}

impl Scheduler {
    pub fn new(
        pcfg: PeriodConfig,
        config_path: std::path::PathBuf,
        rx: mpsc::Receiver<NoticeEvent>,
        shared: crate::api::SharedSnapshot,
        full_session: bool,
    ) -> Self {
        Self { pcfg, config_path, last_fired: std::collections::HashMap::new(), rx, shared, full_session }
    }

    /// 档位热切换：更新夜盘时段是否纳入触发窗口。
    pub fn set_full_session(&mut self, full: bool) {
        self.full_session = full;
    }

    /// 等待下一个事件：定时 tick / notice 回补 / Ctrl-C，三选一。
    pub async fn tick(&mut self) -> Tick {
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(TICK_SECS)) => {
                self.on_timer()
            }
            Some(ev) = self.rx.recv() => self.on_notice(ev),
            _ = tokio::signal::ctrl_c() => Tick::Shutdown,
        }
    }

    fn on_timer(&mut self) -> Tick {
        let now_et = Utc::now().with_timezone(&New_York);
        if !in_scan_window(&now_et, self.full_session) {
            return Tick::Idle;
        }
        // 每轮重载配置：前端改两级开关即时生效，不用重启（文件唯一真相源）。
        let pcfg = crate::signal::PeriodConfig::load(&self.config_path).unwrap_or_else(|e| {
            warn!("reload periods config failed: {e} (using startup snapshot)");
            self.pcfg.clone()
        });
        // 触发条件 = 组开 + 成员开 + 至少一个票在这个组勾了这个周期（与 scan_group_live 一致）。
        let alerts = self.shared.read().unwrap().alerts.clone();
        let mut groups: Vec<String> = Vec::new();
        for g in &pcfg.groups {
            if !self.pcfg.group_active(g) {
                continue;
            }
            for m in &g.members {
                if !m.enabled { continue; }
                let any_ticker = alerts.values().any(|gs| {
                    gs.get(g.id.as_str()).map(|ps| ps.contains(&m.period)).unwrap_or(false)
                });
                if !any_ticker { continue; } // 没有任何票勾这个组+周期 → 不触发
                let mins = crate::ibkr::period_minutes(&m.period).unwrap_or(60);
                let bucket = period_bucket(&now_et, mins);
                let key = format!("{}|{}", g.id, m.period);
                let prev = self.last_fired.get(&key).copied().unwrap_or_default();
                if bucket > prev {
                    self.last_fired.insert(key, bucket);
                    if !groups.contains(&g.id) {
                        groups.push(g.id.clone());
                    }
                }
            }
        }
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
            1102 | 2104 | 2106 | 2158 | 2107 | 2108 | 2103 | 2105 => "Info",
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
            2104 | 2106 | 2158 | 2107 | 2108 | 2103 | 2105 => {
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

    #[test]
    fn period_bucket_aligns_all_periods_same_formula() {
        // 10:41 ET → 30m 桶 10:30，5m 桶 10:40，1h 桶 10:00
        let t = et(2026, 12, 21, 10, 41);
        let b30 = period_bucket(&t, 30);
        assert_eq!((b30.hour(), b30.minute()), (10, 30));
        let b5 = period_bucket(&t, 5);
        assert_eq!((b5.hour(), b5.minute()), (10, 40));
        let b1h = period_bucket(&t, 60);
        assert_eq!((b1h.hour(), b1h.minute()), (10, 0));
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
