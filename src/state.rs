//! 去重状态。Owner：`src/state.rs`（AGENTS.md §五）。
//!
//! 去重键 `{票, 周期, 指标, 信号bar时间戳}`，保留 N 天。
//! 指标进 key：同一 bar 上不同指标各自命中各自推（分别出信号）。
//! **推送成功后才写 state**——推送失败但标记已推 = 真丢（docs/PRD.md §5）。

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

/// 一条已推信号。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SeenKey {
    pub ticker: String,
    pub period: String,
    /// 命中的指标 id，缺省兼容旧 state（serde default）。
    #[serde(default)]
    pub indicator: String,
    /// 信号 bar 时间戳（UTC ISO8601，跨重启稳定）。
    pub bar_ts: String,
}

/// 状态文件：已推集合 + 每条的初次推送时间（用于保留期清理）。
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct State {
    pub seen: HashSet<SeenKey>,
    #[serde(default)]
    pub seen_at: Vec<(SeenKey, DateTime<Utc>)>,
}

impl State {
    /// 从路径加载；文件不存在返回空（不报错）；损坏也返回空 + 由调用方记日志重建。
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let bytes = std::fs::read(path).with_context(|| format!("read state: {}", path.display()))?;
        serde_json::from_slice(&bytes).with_context(|| format!("parse state: {}", path.display()))
    }

    pub fn seen(&self, key: &SeenKey) -> bool {
        self.seen.contains(key)
    }

    /// 推送成功后标记已推。
    pub fn mark(&mut self, key: SeenKey, at: DateTime<Utc>) {
        self.seen.insert(key.clone());
        self.seen_at.push((key, at));
    }

    /// 清理超过 `days` 天的记录（保留期）。
    pub fn prune(&mut self, now: DateTime<Utc>, days: i64) {
        let cutoff = now - chrono::Duration::days(days);
        self.seen_at.retain(|(_, at)| *at >= cutoff);
        self.seen = self.seen_at.iter().map(|(k, _)| k.clone()).collect();
    }

    /// 原子写：临时文件（带 pid）→ fsync → rename（AGENTS.md §六.6）。
    pub fn save(&self, path: &Path) -> Result<()> {
        let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
        let bytes = serde_json::to_vec_pretty(self)?;
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, path).with_context(|| format!("rename state into {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_is_idempotent_and_prune_removes_old() {
        let mut s = State::default();
        let k = SeenKey { ticker: "QQQ".into(), period: "30m".into(), indicator: "cd_daily_trend".into(), bar_ts: "2026-12-21T10:30:00Z".into() };
        let now = Utc::now();
        s.mark(k.clone(), now);
        s.mark(k.clone(), now);
        assert!(s.seen(&k));
        assert_eq!(s.seen_at.len(), 2); // mark 本身不去重；prune/save 时集合语义才生效
        assert_eq!(s.seen.len(), 1);
        s.prune(now + chrono::Duration::days(8), 7);
        assert!(!s.seen(&k));
    }
}
