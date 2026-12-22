//! Tauri 桌面入口。信号引擎复用 ibkr_alert_lib（与 CLI 同一份逻辑，不分叉）。
//! 前端通过 invoke 拿 snapshot / 读写周期配置，不再有 HTTP 服务与浏览器。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use ibkr_alert_lib::{api, logging, new_live_snapshot, read_session_mode, read_watchlist, run_resident, signal, write_session_mode};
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

/// 设置每票配置（闹钟开关 + 周期清单）：写 config/alerts.json，引擎每轮重载，下一轮生效（不重启）。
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

/// 启动/重试引擎的唯一入口：置 connecting → spawn → 失败写 failed。
/// 运行中 Gateway 断开由 ibapi transport + Tick::Reconnect 自动处理，不经过这里。
fn spawn_engine(shared: api::SharedSnapshot, config_path: PathBuf) {
    {
        let mut s = shared.write().unwrap();
        s.conn_state = "connecting".into();
        for row in &mut s.tickers {
            row.error_msg = None;
        }
    }
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run_resident(shared.clone(), true, true, config_path.to_str().unwrap_or("config/periods.json")).await {
            eprintln!("engine failed: {e}");
            // 把失败写进快照，前端显示真实原因（按钮只在 failed 时出现，供手动重试）。
            if let Ok(mut s) = shared.write() {
                s.conn_state = "failed".into();
                if let Some(row) = s.tickers.first_mut() {
                    row.error_msg = Some(format!("引擎启动失败: {e}"));
                }
            }
        }
    });
}

/// 手动重试：仅在「引擎启动失败」时由前端调用；运行中断线不经过这里。
#[tauri::command]
fn restart_engine(state: tauri::State<'_, AppState>) -> Result<(), String> {
    spawn_engine(state.shared.clone(), state.config_path.clone());
    Ok(())
}

/// 打包产物固定落在 <项目根>/exe/ 下（Windows 裸 exe / Mac .app），
/// 其所在 `exe` 目录的上一级即项目根。
/// 唯一判据：程序路径中名为 `exe` 的目录；不读环境变量、不依赖 cwd。
fn project_root() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("cannot locate current exe path: {e}"))?;
    let mut dir = exe.parent();
    while let Some(d) = dir {
        if d.file_name().and_then(|n| n.to_str()) == Some("exe") {
            return d.parent()
                .map(|p| p.to_path_buf())
                .ok_or_else(|| "exe directory has no parent".to_string());
        }
        dir = d.parent();
    }
    Err(format!("cannot locate 'exe' directory from exe path: {}", exe.display()))
}

fn main() {
    // 先定位项目根并切 cwd：双击 .app 时 cwd 是只读的 `/`，日志必须写在项目根。
    // 日志初始化必须在 cwd 切好之后，否则 tracing-appender 建 data/ 会 panic（闪退）。
    let root = match project_root() {
        Ok(r) => r,
        Err(e) => { eprintln!("cannot locate project root: {e}"); return; }
    };
    if let Err(e) = std::env::set_current_dir(&root) {
        eprintln!("set cwd to {}: {e}", root.display());
        return;
    }
    logging::init_logging(&root);

    let result = tauri::Builder::default()
        .setup(|app| {
            let config_path = PathBuf::from("config/periods.json");
            let session = std::env::var("SESSION_MODE").unwrap_or_else(|_| "regular".into());
            let tickers = read_watchlist("config/watchlist.txt").unwrap_or_default();
            let shared = new_live_snapshot(&session, tickers);

            // 常驻引擎在后台 task 跑；Tauri 窗口只是展示层。启动/重试共用 spawn_engine。
            spawn_engine(shared.clone(), config_path.clone());

            app.manage(AppState { shared, config_path });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot, get_periods, set_periods,
            get_session_mode, set_session_mode, set_alerts, set_watchlist, restart_engine,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("tauri run failed: {e}");
    }
}
