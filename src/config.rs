//! 运行时配置的唯一 owner（AGENTS.md §五「配置」的代码侧落点）。
//!
//! 所有「改文件下一轮生效、不重启」的配置集中在这里：一份 `HotConfig` 快照、
//! 一次读取、一处应用（`apply_hot`）。当前 5 项：
//! - `SESSION_MODE`（config/.env）
//! - 提醒配置（config/alerts.json）
//! - 标的清单（config/watchlist.txt）
//! - 周期分组（config/periods.json）
//! - 人工标记不支持夜盘（config/overnight_disabled.txt）
//!
//! 一轮一读、一份快照，触发（sched.tick）与物化/判定（run_scan）共用同一份，不跨 tick 混用。
//! 启动固定项（网关地址 / Discord 凭据 / state 路径 / 指标库）也归本文件 `AppConfig`，
//! 配置只有一个 owner。

use anyhow::{anyhow, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tracing::info;

use crate::{api, ibkr, signal};

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

/// 启动固定配置（不热更）：网关、Discord 凭据、state 路径、告警阈值、指标库。
/// 所有「改文件下一轮生效」的配置统一归 `HotConfig`。
pub struct AppConfig {
    pub ibkr: ibkr::Config,
    pub discord_token: String,
    pub discord_channel: String,
    pub retention_days: i64,
    pub state_path: PathBuf,
    /// 连续推送失败告警阈值（PRD FR-5）。
    pub fail_alert_n: u32,
    /// 指标库（唯一真相源 signal.rs::builtin_indicators）。
    pub indicators: signal::IndicatorConfig,
}

pub fn load_config() -> Result<AppConfig> {
    let _ = dotenvy::from_path("config/.env");
    let _ = dotenvy::dotenv();
    let port: u16 = env_or("IBKR_PORT", "4002")
        .parse()
        .map_err(|e| anyhow!("bad IBKR_PORT: {e}"))?;
    Ok(AppConfig {
        ibkr: ibkr::Config {
            host: env_or("IBKR_HOST", "127.0.0.1"),
            port,
            client_id: env_or("IBKR_CLIENT_ID", "7").parse().unwrap_or(7),
        },
        discord_token: env_or("DISCORD_TOKEN", ""),
        discord_channel: env_or("DISCORD_CHANNEL_ID", ""),
        retention_days: env_or("STATE_RETENTION_DAYS", "7").parse().unwrap_or(7),
        state_path: PathBuf::from("data/state.json"),
        fail_alert_n: env_or("DISCORD_FAIL_ALERT_N", "3").parse().unwrap_or(3),
        indicators: signal::builtin_indicators(),
    })
}

/// 5 份热更文件的路径集中一处，便于测试注入临时路径。
#[derive(Debug, Clone)]
pub struct ConfigPaths {
    pub env: PathBuf,
    pub alerts: PathBuf,
    pub watchlist: PathBuf,
    pub periods: PathBuf,
    pub overnight_disabled: PathBuf,
}

impl ConfigPaths {
    pub fn new(periods: &str) -> Self {
        Self {
            env: PathBuf::from("config/.env"),
            alerts: PathBuf::from("config/alerts.json"),
            watchlist: PathBuf::from("config/watchlist.txt"),
            periods: PathBuf::from(periods),
            overnight_disabled: PathBuf::from("config/overnight_disabled.txt"),
        }
    }
}

/// 一份完整的热更配置快照。所有可热更字段都在这一个结构里，杜绝第二处读法。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotConfig {
    pub session_mode: ibkr::SessionMode,
    pub alerts: api::Alerts,
    pub watchlist: Vec<String>,
    pub periods: signal::PeriodConfig,
    pub overnight_disabled: HashSet<String>,
}

impl HotConfig {
    /// 一次读齐 5 份配置，产出一份冻结快照。
    /// 任一文件读/解析失败 → Err（启动时报错退出；运行中保留上一份快照，不半更新）。
    pub fn load(paths: &ConfigPaths) -> Result<Self> {
        Ok(Self {
            session_mode: read_session_mode_from(&paths.env)?,
            alerts: api::read_alerts(&paths.alerts),
            watchlist: read_watchlist(paths.watchlist.to_str().ok_or_else(|| anyhow!("bad watchlist path"))?)?,
            periods: signal::PeriodConfig::load(&paths.periods)?,
            overnight_disabled: read_overnight_disabled(&paths.overnight_disabled),
        })
    }
}

/// 把新快照应用到展示层与调度器，统一按字段 diff 记日志。
/// `old = None` 表示启动首次应用（全量写一次）。
pub fn apply_hot(
    new: &HotConfig,
    old: Option<&HotConfig>,
    shared: &api::SharedSnapshot,
    sched: &mut crate::scheduler::Scheduler,
) {
    if old.map_or(true, |o| o.session_mode != new.session_mode) {
        sched.set_full_session(new.session_mode == ibkr::SessionMode::FullSession);
        shared.write().unwrap().session_mode = new.session_mode.as_str().into();
        info!(from = old.map(|o| o.session_mode.as_str()), to = new.session_mode.as_str(), "config: session_mode");
    }
    if old.map_or(true, |o| o.alerts != new.alerts) {
        shared.write().unwrap().alerts = new.alerts.clone();
        info!("config: alerts.json reloaded");
    }
    if old.map_or(true, |o| o.watchlist != new.watchlist) {
        shared.write().unwrap().watchlist = new.watchlist.clone();
        info!(n = new.watchlist.len(), "config: watchlist.txt reloaded");
    }
    if old.map_or(true, |o| o.periods != new.periods) {
        info!(groups = new.periods.groups.len(), "config: periods.json reloaded");
    }
    if old.map_or(true, |o| o.overnight_disabled != new.overnight_disabled) {
        info!(n = new.overnight_disabled.len(), "config: overnight_disabled.txt reloaded");
    }
}

/// 从指定 .env 读 SESSION_MODE（不经进程 env 快照，支持运行时切换）。
pub fn read_session_mode_from(path: &Path) -> Result<ibkr::SessionMode> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| anyhow!("read {}: {e}", path.display()))?;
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

/// 从默认路径 config/.env 读 SESSION_MODE（Tauri get_session_mode 用）。
pub fn read_session_mode() -> Result<ibkr::SessionMode> {
    read_session_mode_from(Path::new("config/.env"))
}

/// 写 SESSION_MODE 到默认路径：只替换那一行。原子写。
pub fn write_session_mode(mode: ibkr::SessionMode) -> Result<()> {
    write_session_mode_to(Path::new("config/.env"), mode)
}

/// 实际写实现（可测：传临时路径）。
fn write_session_mode_to(path: &Path, mode: ibkr::SessionMode) -> Result<()> {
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

/// 读标的清单：一行一个，转大写、trim，# 注释与空行忽略。
pub fn read_watchlist(path: &str) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| anyhow!("read watchlist {path}: {e}"))?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.to_ascii_uppercase())
        .collect())
}

/// 读人工标记的「不支持夜盘」清单。文件不存在 = 空集合（都当支持，拉不到再报缺）。
pub fn read_overnight_disabled(path: &Path) -> HashSet<String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return HashSet::new(),
    };
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.to_ascii_uppercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overnight_disabled_parses_tickers_and_ignores_comments() {
        let path = std::env::temp_dir().join("ibkr_overnight_disabled_test.txt");
        std::fs::write(&path, "# comment\nTSLA\nbaba\n\n  aapl  \n").unwrap();
        let set = read_overnight_disabled(&path);
        assert!(set.contains("TSLA"));
        assert!(set.contains("BABA")); // 转大写
        assert!(set.contains("AAPL")); // trim
        assert_eq!(set.len(), 3);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn overnight_disabled_missing_file_is_empty() {
        assert!(read_overnight_disabled(Path::new("/nonexistent/overnight_disabled.txt")).is_empty());
    }

    #[test]
    fn write_session_mode_replaces_only_that_line() {
        let path = std::env::temp_dir().join("ibkr_session_mode_test.env");
        std::fs::write(&path, "IBKR_PORT=4002\nSESSION_MODE=regular\nRUST_LOG=info\n").unwrap();
        write_session_mode_to(&path, ibkr::SessionMode::FullSession).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("SESSION_MODE=full"));
        assert!(text.contains("IBKR_PORT=4002"));
        assert!(text.contains("RUST_LOG=info"));
        assert_eq!(text.lines().filter(|l| l.starts_with("SESSION_MODE=")).count(), 1);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn hot_config_loads_all_five_from_paths() {
        let dir = std::env::temp_dir().join("ibkr_hot_config_test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("env"), "SESSION_MODE=extended\n").unwrap();
        std::fs::write(dir.join("alerts.json"), r#"{"QQQ":{"alarm":true,"periods":{"daily":{"5m":["cd_buy"]}}}}"#).unwrap();
        std::fs::write(dir.join("watchlist.txt"), "# c\nqqq\nSPY\n").unwrap();
        std::fs::write(dir.join("periods.json"), r#"{"groups":[{"id":"daily","enabled":true,"members":[{"period":"5m","enabled":true}]}]}"#).unwrap();
        std::fs::write(dir.join("overnight_disabled.txt"), "TSLA\n").unwrap();
        let paths = ConfigPaths {
            env: dir.join("env"),
            alerts: dir.join("alerts.json"),
            watchlist: dir.join("watchlist.txt"),
            periods: dir.join("periods.json"),
            overnight_disabled: dir.join("overnight_disabled.txt"),
        };
        let hot = HotConfig::load(&paths).unwrap();
        assert_eq!(hot.session_mode, ibkr::SessionMode::RegularExtended);
        assert_eq!(hot.watchlist, vec!["QQQ", "SPY"]);
        assert!(hot.alerts.contains_key("QQQ"));
        assert_eq!(hot.periods.groups.len(), 1);
        assert!(hot.overnight_disabled.contains("TSLA"));

        // 热更新：往 watchlist.txt 加一只票，不重启 → 下一轮 load 拿到新快照
        std::fs::write(dir.join("watchlist.txt"), "# c\nqqq\nSPY\nNVDA\n").unwrap();
        let fresh = HotConfig::load(&paths).unwrap();
        assert_eq!(fresh.watchlist, vec!["QQQ", "SPY", "NVDA"]);
        assert_ne!(fresh, hot, "watchlist 变化应产生新快照，触发 apply_hot");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn broken_file_keeps_previous_snapshot_instead_of_half_update() {
        let dir = std::env::temp_dir().join("ibkr_hot_broken_test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("env"), "SESSION_MODE=full\n").unwrap();
        std::fs::write(dir.join("alerts.json"), "{}").unwrap();
        std::fs::write(dir.join("watchlist.txt"), "QQQ\n").unwrap();
        std::fs::write(dir.join("periods.json"), r#"{"groups":[]}"#).unwrap();
        std::fs::write(dir.join("overnight_disabled.txt"), "").unwrap();
        let paths = ConfigPaths {
            env: dir.join("env"),
            alerts: dir.join("alerts.json"),
            watchlist: dir.join("watchlist.txt"),
            periods: dir.join("periods.json"),
            overnight_disabled: dir.join("overnight_disabled.txt"),
        };
        let good = HotConfig::load(&paths).unwrap();
        // 破坏 periods.json → load 返回 Err，调用方保留 good（不半更新其它 4 项）
        std::fs::write(dir.join("periods.json"), "{ broken").unwrap();
        assert!(HotConfig::load(&paths).is_err());
        assert_eq!(good.watchlist, vec!["QQQ"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
