//! CLI 入口（调试用）。正式入口是 Tauri app（src-tauri/），本二进制只保留：
//! - `--demo`：喂假快照起 HTTP API，供无 Tauri 时前端联调；
//! - 默认：跑常驻引擎（与 Tauri 同一份 lib 逻辑），不 spawn API。
//! 怎么做事读 `AGENTS.md`；运行 SOP 读 `agents/信号工程师.md`。

use anyhow::{anyhow, Result};
use ibkr_alert_lib::{api, run_resident};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let demo = args.iter().any(|a| a == "--demo");
    let dry_run = args.iter().any(|a| a == "--dry-run");
    let baseline = args.iter().any(|a| a == "--baseline");
    if [dry_run, baseline].iter().filter(|&&x| x).count() > 1 {
        return Err(anyhow!("--dry-run 与 --baseline 互斥，只能选一个"));
    }
    let (push, mark) = if dry_run {
        (false, false)
    } else if baseline {
        (false, true)
    } else {
        (true, true)
    };

    if demo {
        let addr = std::env::var("API_ADDR").unwrap_or_else(|_| "127.0.0.1:8766".into());
        let shared = std::sync::Arc::new(std::sync::RwLock::new(api::demo_snapshot()));
        let state = api::AppState { snapshot: shared, config_path: None };
        tracing::info!(%addr, "demo mode: serving mock snapshot (NOT real signals)");
        return api::spawn_api(state, &addr).await.map_err(|e| anyhow!("api server: {e}"));
    }

    // live：建共享快照 → 跑常驻引擎（Tauri 走的也是这条 lib 逻辑）。
    let shared = ibkr_alert_lib::new_live_snapshot(
        &std::env::var("SESSION_MODE").unwrap_or_else(|_| "regular".into()),
        ibkr_alert_lib::read_watchlist("config/watchlist.txt")?,
    );
    run_resident(shared, push, mark, "config/periods.json").await
}
