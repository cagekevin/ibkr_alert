//! Discord 推送。Owner：`src/notify.rs`（AGENTS.md §五）。
//!
//! 移植仓库 `l3-analysis/trading_system/notify_discord.py::_post` 的 Bot API 通道：
//! `POST https://discord.com/api/v10/channels/{channelId}/messages`，
//! `Authorization: Bot {token}`，embed 结构化卡片。凭据与仓库机器人同一份
//! （`DISCORD_TOKEN` / `DISCORD_CHANNEL_ID`，config/.env，不进 git）。
//!
//! **token 只写不回显**：日志/错误/返回里都不许出现 token 或 URL（照搬仓库纪律）。
//! 只格式化 + 推送 + 报结果，不判断信号、不算公式。

use anyhow::{anyhow, Result};
use serde_json::json;

use crate::signal::Signal;

const API: &str = "https://discord.com/api/v10/channels/{}/messages";
const COLOR_ALERT: u32 = 0xE67E22; // 告警橙，与仓库 notify_discord.py 一致

/// 推送客户端（持 Bot 凭据）。凭据不参与 Debug/Clone 输出。
#[derive(Clone)]
pub struct Notifier {
    token: String,
    channel_id: String,
    client: reqwest::Client,
    /// 连续失败计数（跨 clone 共享）；成功清零，达阈值时 should_alert 返回 true 一次。
    consecutive_failures: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// 告警阈值（PRD FR-5「连续失败 N 次告警」，N 配置）。
    alert_threshold: u32,
    /// 本轮是否已因连续失败告警过（避免每次失败都刷告警）。
    alerted: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl std::fmt::Debug for Notifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Notifier { token: [REDACTED], channel_id: [REDACTED] }")
    }
}

impl Notifier {
    pub fn new(token: impl Into<String>, channel_id: impl Into<String>) -> Self {
        Self::with_threshold(token, channel_id, 3)
    }

    /// 带自定义告警阈值（main 从 env DISCORD_FAIL_ALERT_N 读）。
    pub fn with_threshold(token: impl Into<String>, channel_id: impl Into<String>, threshold: u32) -> Self {
        Self {
            token: token.into(),
            channel_id: channel_id.into(),
            client: reqwest::Client::new(),
            consecutive_failures: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            alert_threshold: threshold,
            alerted: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// 连续失败是否达到告警阈值，且尚未告警过（返回 true 一次，之后不再报直到成功重置）。
    pub fn should_alert(&self) -> bool {
        let n = self.consecutive_failures.load(std::sync::atomic::Ordering::Relaxed);
        n >= self.alert_threshold
            && !self.alerted.swap(true, std::sync::atomic::Ordering::Relaxed)
    }

    /// 当前连续失败次数（展示用）。
    pub fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 把一条信号格式化成 embed（纯函数，可测）。
    /// Discord embed 的 title 不支持 markdown，故重点三要素（时间/谁/什么事）放 description
    /// 用粗体；fields 是辅助证据（行内代码 + emoji）。
    pub fn embed(s: &Signal) -> serde_json::Value {
        // signal_time 形如 "2026-12-21 23:30 北京时间"，标题取 "MM-DD HH:MM" 段。
        let short_time = s.signal_time.get(5..16).unwrap_or(&s.signal_time);
        let (dif, dif_trend) = match (s.dif_prev, s.dif_cur) {
            (Some(p), Some(c)) => {
                let trend = if c.abs() < p.abs() { "缩小 · 衰竭确认" } else if c.abs() > p.abs() { "放大" } else { "持平" };
                (format!("`|{:.2}| → |{:.2}|`", p.abs(), c.abs()), trend.to_string())
            }
            _ => ("`--`".into(), "--".into()),
        };
        json!({
            "title": format!("🎯 买入信号 · {}", s.ticker),
            "description": format!(
                "**时间**  {} 北京时间\n**标的**  `{}` · `{}`\n**事件**  **{}**（第 {} 次）",
                short_time, s.ticker, s.period, s.indicator_label, s.nth,
            ),
            "color": COLOR_ALERT,
            "fields": [
                {"name": "DIF", "value": format!("{} · **{}**", dif, dif_trend), "inline": true},
                {"name": "趋势参照", "value": "高一级 5ATR 高低点抬高", "inline": true},
            ],
        })
    }

    /// 推送一条信号。成功返回 Ok，失败返回 Err（调用方据此决定是否写 state）。
    /// 错误说明只含状态码 + message 前 80 字，绝不回显 token 或 URL。
    ///
    /// 退避重试 3 次（1s → 2s → 4s），只重试网络/5xx/429；4xx 是请求本身错，重试无用。
    /// 全部失败才返回 Err，调用方据 Err 不写 state（下次重跑补推，真丢不了）。
    pub async fn send(&self, s: &Signal) -> Result<()> {
        let mut last = String::new();
        for attempt in 0..3 {
            match self.send_once(s).await {
                Ok(()) => {
                    // 成功：清零连续失败与告警标记（PRD FR-5）。
                    self.consecutive_failures.store(0, std::sync::atomic::Ordering::Relaxed);
                    self.alerted.store(false, std::sync::atomic::Ordering::Relaxed);
                    return Ok(());
                }
                Err(e) => {
                    last = e.to_string();
                    let retryable = e.to_string().contains("timeout")
                        || e.to_string().contains("connect error")
                        || e.to_string().contains("network error")
                        || e.to_string().contains("HTTP 429")
                        || e.to_string().contains("HTTP 5");
                    if !retryable || attempt == 2 {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(1 << attempt)).await;
                }
            }
        }
        // 全部失败：连续失败 +1（供 should_alert 判定）。
        self.consecutive_failures.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Err(anyhow!("discord send failed after retries: {last}"))
    }

    async fn send_once(&self, s: &Signal) -> Result<()> {
        let url = API.replace("{}", &self.channel_id);
        let body = json!({
            "embeds": [Self::embed(s)],
            "allowed_mentions": {"parse": []},
        });
        let resp = self
            .client
            .post(&url)
            .header("Authorization", format!("Bot {}", self.token))
            .header("User-Agent", "DiscordBot (ibkr-alert, 0.1)")
            .json(&body)
            .send()
            .await
            .map_err(|e| anyhow!("discord send failed: {}", type_name(&e)))?;

        let status = resp.status();
        if !status.is_success() {
            let detail = resp
                .text()
                .await
                .unwrap_or_default()
                .replace('\n', " ")
                .chars()
                .take(80)
                .collect::<String>();
            return Err(anyhow!("discord HTTP {} {}", status.as_u16(), detail));
        }
        Ok(())
    }
}

/// 只取错误类型名，不回显可能含 URL/token 的 error text。
fn type_name(e: &reqwest::Error) -> &'static str {
    if e.is_timeout() {
        "timeout"
    } else if e.is_connect() {
        "connect error"
    } else if e.is_request() {
        "request error"
    } else {
        "network error"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_credentials() {
        let n = Notifier::new("SECRET_TOKEN", "SECRET_CHANNEL");
        let s = format!("{:?}", n);
        assert!(!s.contains("SECRET_TOKEN"));
        assert!(!s.contains("SECRET_CHANNEL"));
    }

    #[test]
    fn consecutive_failure_alert_fires_once_then_resets_on_success() {
        use std::sync::atomic::Ordering;
        let n = Notifier::with_threshold("t", "c", 3);
        assert_eq!(n.consecutive_failures(), 0);
        assert!(!n.should_alert());
        // 模拟 3 次失败（直接改原子计数，不真发网络）
        n.consecutive_failures.store(3, Ordering::Relaxed);
        assert_eq!(n.consecutive_failures(), 3);
        assert!(n.should_alert());   // 首次达阈值 → 告警
        assert!(!n.should_alert());  // 不重复告警
        n.consecutive_failures.store(0, Ordering::Relaxed);
        n.alerted.store(false, Ordering::Relaxed);
        assert!(!n.should_alert());  // 重置后不告警
    }
}
