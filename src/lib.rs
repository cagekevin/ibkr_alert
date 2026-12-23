//! ibkr-alert 主程序：调度闭环入口。
//!
//! 只做调度：读配置 → 连网关 → 热更 → 按周期桶触发一轮扫描（`scan::run_scan`）→ 更新时间。
//! 一轮扫描的拉数、公式、判定、去重、展示组装全归 `src/scan.rs`；
//! 公式在 cd/pivot/bars（已 16 份向量验证）。
//! 怎么做事读 `AGENTS.md`；运行 SOP 读 `agents/信号工程师.md`。

pub mod api;
pub mod bars;
pub mod cd;
pub mod config;
pub mod ibkr;
pub mod logging;
pub mod notify;
pub mod pivot;
pub mod scheduler;
pub mod scan;
pub mod signal;
pub mod state;

use anyhow::{anyhow, Result};
use chrono::Utc;
use crate::notify::Notifier;
use std::sync::Arc;
use tracing::{info, warn};

// 对外 re-export：Tauri/CLI 入口沿用这些名字；诊断工具复用 bars 的纯 helper。
pub use bars::{merge_bars, overnight_window_utc};
pub use config::{read_session_mode, read_watchlist, write_session_mode};
use scan::{rebuild_messages_from_state, run_scan, ScanCtx};

/// 常驻引擎：连 IBKR → 按周期桶扫描 → 算信号 → 去重推送 → 更新共享快照。
/// `shared` 由调用方（CLI 或 Tauri）创建并持有读端；引擎只写状态，不碰 HTTP。
/// 返回 Err 仅用于启动失败（连接/配置）；进入循环后单轮错误只记日志，不退出。
pub async fn run_resident(
    shared: api::SharedSnapshot,
    push: bool,
    mark: bool,
    config_path: &str,
) -> Result<()> {
    let cfg = config::load_config()?;
    let mut st = state::State::load(&cfg.state_path)?;
    st.prune(Utc::now(), cfg.retention_days);
    // 启动时把 state.json 全部已推历史重建进快照，前端命中/推送记录展示真实全量而非仅本次运行。
    rebuild_messages_from_state(&shared, &st, &cfg.indicators);

    if cfg.discord_token.is_empty() || cfg.discord_channel.is_empty() {
        return Err(anyhow!("DISCORD_TOKEN / DISCORD_CHANNEL_ID not set (see config/.env.example)"));
    }
    let _guard = single_instance_guard()?;
    let paths = config::ConfigPaths::new(config_path);
    let mut hot = config::HotConfig::load(&paths)?;

    let (client, notices) = ibkr::connect(&cfg.ibkr).await?;
    ibkr::wait_ready(&client).await?;
    {
        let mut s = shared.write().unwrap();
        s.conn_state = "connected".into();
        s.local_time = api::bj_now_string();
        s.indicators = cfg.indicators.clone();
    }
    info!(address = cfg.ibkr.address(), mode = hot.session_mode.as_str(), "connected to IBKR");

    let notifier = Notifier::with_threshold(&cfg.discord_token, &cfg.discord_channel, cfg.fail_alert_n);
    let notice_rx = scheduler::spawn_notice_pump(notices);
    let mut sched = scheduler::Scheduler::new(
        notice_rx,
        shared.clone(),
        hot.session_mode == ibkr::SessionMode::FullSession,
    );
    // 启动首次统一应用 5 项配置到展示层/调度器。
    config::apply_hot(&hot, None, &shared, &mut sched);

    loop {
        // 热更新唯一入口：一轮读一次 5 份配置，产出一份冻结快照；
        // 读失败保留上一份（不半更新），成功则统一 diff + 应用到展示层/调度器。
        // 触发（sched.tick）与物化/判定（run_scan）共用 hot 这一份快照。
        match config::HotConfig::load(&paths) {
            Ok(fresh) => {
                if fresh != hot {
                    config::apply_hot(&fresh, Some(&hot), &shared, &mut sched);
                    hot = fresh;
                }
            }
            Err(e) => warn!("reload runtime config failed: {e} (keeping previous snapshot)"),
        }
        match sched.tick(&hot.periods).await {
            scheduler::Tick::Shutdown => {
                info!("shutdown signal received, stopping resident loop");
                break;
            }
            scheduler::Tick::Idle => continue,
            scheduler::Tick::Scan { groups } => {
                let mut ctx = ScanCtx {
                    pcfg: &hot.periods, tickers: &hot.watchlist, hot: &hot,
                    client: &client, cfg: &cfg,
                    st: &mut st, notifier: &notifier, push, mark, shared: &shared,
                };
                let outcome = run_scan(&groups, &mut ctx).await?;
                sched.note_scan(&outcome.seen, &outcome.attempted);
            }
            scheduler::Tick::Reconnect => {
                let groups: Vec<String> = hot.periods.groups.iter()
                    .filter(|g| hot.periods.group_active(g))
                    .map(|g| g.id.clone())
                    .collect();
                info!("backfill: rescanning all active groups (dedup via state)");
                let mut ctx = ScanCtx {
                    pcfg: &hot.periods, tickers: &hot.watchlist, hot: &hot,
                    client: &client, cfg: &cfg,
                    st: &mut st, notifier: &notifier, push, mark, shared: &shared,
                };
                let outcome = run_scan(&groups, &mut ctx).await?;
                sched.note_scan(&outcome.seen, &outcome.attempted);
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

/// 进程级单实例锁。用 single-instance crate：Windows 命名 Mutex / Linux abstract socket /
/// macOS flock，全平台原生、无 PID 判活、无陈旧锁文件。撞上就报错退出，不排队。
/// Guard 必须持有到 run_resident 结束（进程退出），故返回实例本身。
fn single_instance_guard() -> Result<single_instance::SingleInstance> {
    let instance = single_instance::SingleInstance::new("com.ibkralert.desktop.single-instance")
        .map_err(|e| anyhow!("single-instance lock error: {e}"))?;
    if !instance.is_single() {
        return Err(anyhow!("another instance is running"));
    }
    Ok(instance)
}
