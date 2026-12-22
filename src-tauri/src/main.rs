//! Tauri 桌面入口。信号引擎复用 ibkr_alert_lib（与 CLI 同一份逻辑，不分叉）。
//! 前端通过 invoke 拿 snapshot / 读写周期配置，不再有 HTTP 服务与浏览器。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use ibkr_alert_lib::{api, new_live_snapshot, read_session_mode, read_watchlist, run_resident, signal, write_session_mode};
use tauri::Manager;
use std::path::PathBuf;

/// Tauri 注入的应用状态：共享快照 + 周期配置路径。
struct AppState {
    shared: api::SharedSnapshot,
    config_path: PathBuf,
}

#[tauri::command]
fn get_snapshot(state: tauri::State<'_, AppState>) -> Result<api::Snapshot, String> {
    let guard = state.shared.read().map_err(|e| e.to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
fn get_periods(state: tauri::State<'_, AppState>) -> Result<signal::PeriodConfig, String> {
    signal::PeriodConfig::load(&state.config_path).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_periods(
    state: tauri::State<'_, AppState>,
    cfg: signal::PeriodConfig,
) -> Result<signal::PeriodConfig, String> {
    cfg.save(&state.config_path).map_err(|e| e.to_string())?;
    Ok(cfg)
}

/// 读当前数据口径档位（regular/extended/full）。
#[tauri::command]
fn get_session_mode() -> Result<String, String> {
    read_session_mode().map(|m| m.as_str().to_string()).map_err(|e| e.to_string())
}

/// 设置信号规则：写 config/signals.json，引擎每轮重载，下一轮生效（不重启）。
#[tauri::command]
fn set_rules(rules: signal::RuleConfig) -> Result<signal::RuleConfig, String> {
    rules.save(std::path::Path::new("config/signals.json")).map_err(|e| e.to_string())?;
    Ok(rules)
}

/// 设置标的清单：写 config/watchlist.txt，引擎每轮重载，下一轮生效（不重启）。
/// 删除票时顺带清掉它在 alerts.json 里的提醒配置，避免残留。
#[tauri::command]
fn set_watchlist(watchlist: Vec<String>) -> Result<Vec<String>, String> {
    let wp = std::path::Path::new("config/watchlist.txt");
    api::write_watchlist(wp, &watchlist).map_err(|e| e.to_string())?;
    let ap = std::path::Path::new("config/alerts.json");
    let mut alerts = api::read_alerts(ap);
    alerts.retain(|k, _| watchlist.iter().any(|w| w.eq_ignore_ascii_case(k)));
    api::write_alerts(ap, &alerts).map_err(|e| e.to_string())?;
    Ok(watchlist)
}

/// 设置每票提醒配置：写 config/alerts.json，引擎每轮重载，下一轮生效（不重启）。
#[tauri::command]
fn set_alerts(alerts: api::Alerts) -> Result<api::Alerts, String> {
    api::write_alerts(std::path::Path::new("config/alerts.json"), &alerts)
        .map_err(|e| e.to_string())?;
    Ok(alerts)
}

/// 切档位：写 config/.env，引擎每轮重载，下一轮拉数/信号口径即变（不重启）。
#[tauri::command]
fn set_session_mode(mode: String) -> Result<String, String> {
    let parsed = ibkr_alert_lib::ibkr::SessionMode::parse(&mode)
        .ok_or_else(|| format!("invalid mode '{mode}' (use regular/extended/full)"))?;
    write_session_mode(parsed).map_err(|e| e.to_string())?;
    Ok(parsed.as_str().to_string())
}

/// 从 exe 位置向上找含 config/periods.json 的目录（项目根）。
/// 双击 .app 时 cwd 不是项目根，所有相对路径（config/.env、watchlist、state）都会失败。
fn find_project_root() -> Option<PathBuf> {
    let mut dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    loop {
        if dir.join("config/periods.json").exists() {
            return Some(dir);
        }
        if !dir.pop() {
            return None;
        }
    }
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            // 切到项目根：让引擎里所有相对路径（config/.env、watchlist、state、lock）生效。
            if let Some(root) = find_project_root() {
                std::env::set_current_dir(&root).map_err(|e| format!("set cwd to {}: {e}", root.display()))?;
            } else {
                eprintln!("WARNING: project root not found; relative config paths may fail");
            }
            let config_path = PathBuf::from("config/periods.json");
            let session = std::env::var("SESSION_MODE").unwrap_or_else(|_| "regular".into());
            let tickers = read_watchlist("config/watchlist.txt").unwrap_or_default();
            let shared = new_live_snapshot(&session, tickers);

            // 常驻引擎在后台 task 跑；Tauri 窗口只是展示层。
            let engine_shared = shared.clone();
            let ui_shared = shared.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = run_resident(engine_shared, true, true, "config/periods.json").await {
                    eprintln!("engine failed: {e}");
                    // 把启动失败写进快照，前端显示真实原因，不再笼统「连接失败」。
                    if let Ok(mut s) = ui_shared.write() {
                        s.conn_state = "failed".into();
                        if let Some(row) = s.tickers.first_mut() {
                            row.error_msg = Some(format!("引擎启动失败: {e}"));
                        }
                    }
                }
            });

            app.manage(AppState { shared, config_path });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot, get_periods, set_periods,
            get_session_mode, set_session_mode, set_alerts, set_watchlist, set_rules,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
