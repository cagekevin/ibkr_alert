//! 信号组合 + 周期分组映射。Owner：`src/signal.rs`（AGENTS.md §五）。
//!
//! 把 `cd.rs`（CD buy）与 `pivot.rs`（趋势）的结果组合成「趋势在 AND CD buy」。
//! 只组合，不重写公式、不推送。周期分组与趋势参照唯一从 `config/periods.json` 读，
//! 不硬编码——用户可配置组、两级开关（整组 / 组内成员）。
//!
//! 定义：`docs/PRD.md` §4.2/§4.3；验证：`agents/公式移植师.md`。

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::cd::CdFrame;
use crate::pivot::{Pivot, Trend};

// ---------- 可配置分组（config/periods.json） ----------

/// 组内一个信号周期及其开关。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub period: String,
    pub enabled: bool,
}

/// 一组：按 id 组织若干信号周期。趋势周期不在这里——由 signals.json 的
/// TrendUp{period} 唯一指定，避免两处配置同一概念（架构闭环）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    /// 整组开关。false → 组内全部成员都不拉、不推。
    pub enabled: bool,
    pub members: Vec<Member>,
}

/// 全部周期配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeriodConfig {
    pub groups: Vec<Group>,
}

impl PeriodConfig {
    /// 从 config/periods.json 加载。文件不存在/损坏 → 报错，不静默用默认（诚实优先）。
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow!("read {}: {e}", path.display()))?;
        let cfg: Self = serde_json::from_str(&text)
            .map_err(|e| anyhow!("parse {}: {e}", path.display()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// 原子写回配置文件：临时文件（带 pid）→ fsync → rename（AGENTS.md §六.6）。
    /// 写前先 validate，非法配置不落盘。
    pub fn save(&self, path: &std::path::Path) -> Result<()> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// 校验：组 id 唯一、成员周期不重复；违规报错不静默。
    /// POST 配置接口用同一个校验，保证前端写的和本地改的守同一套规则（不产生第二套口径）。
    pub fn validate(&self) -> Result<()> {
        let mut ids = std::collections::HashSet::new();
        for g in &self.groups {
            if !ids.insert(g.id.as_str()) {
                return Err(anyhow!("duplicate group id: {}", g.id));
            }
            let mut periods = std::collections::HashSet::new();
            for m in &g.members {
                if !periods.insert(m.period.as_str()) {
                    return Err(anyhow!("group {} duplicate member: {}", g.id, m.period));
                }
            }
        }
        Ok(())
    }

    /// 本组是否活跃（整组开 且 至少一个成员开）。
    pub fn group_active(&self, group: &Group) -> bool {
        group.enabled && group.members.iter().any(|m| m.enabled)
    }

    /// 活跃组需要拉数的所有周期（去重）：只有成员周期。
    /// 趋势周期由 signals.json 的 TrendUp{period} 单独指定，不在这里。
    pub fn required_periods(&self) -> Vec<String> {
        let mut out = Vec::new();
        for g in &self.groups {
            if !self.group_active(g) { continue; }
            for m in &g.members {
                if m.enabled && !out.contains(&m.period) {
                    out.push(m.period.clone());
                }
            }
        }
        out
    }

    /// 查找某成员周期所属组；找不到返回 None（该周期未配置）。
    pub fn group_for_member(&self, period: &str) -> Option<&Group> {
        self.groups.iter().find(|g| {
            g.enabled && g.members.iter().any(|m| m.period == period && m.enabled)
        })
    }
}

/// 把信号 bar 的 ET 日期映射到趋势参照序列的 as_of 下标，再判趋势。
///
/// 取趋势序列中 `date <= signal_date` 的最后一根作为考察点，只认 `confirm_i <= as_of`
/// 的 pivot，无未来函数。信号日期早于第一根趋势 bar → `Unknown`（报缺，不猜）。
pub fn trend_for_signal_date(
    pivots: &[Pivot],
    trend_dates: &[NaiveDate],
    signal_date: NaiveDate,
) -> Trend {
    if trend_dates.is_empty() || signal_date < trend_dates[0] {
        return Trend::Unknown;
    }
    let as_of = trend_dates
        .iter()
        .rposition(|d| *d <= signal_date)
        .unwrap_or(0);
    crate::pivot::trend_at(pivots, as_of)
}

// ---------- 指标（config/signals.json）：一条指标 = 一条完整判定，内部零件不对外 ----------

/// 指标内部零件（不对外暴露，用户只看到「指标」）。参数只放数值（零正则、结构优先）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "indicator", rename_all = "snake_case")]
pub enum Condition {
    /// CD buy 当根命中（本周期，evaluator 在当前成员 bar 上算）。
    CdBuy,
    /// 指定周期的趋势在（如 "daily"/"weekly"）。周期写在配置里，是拉数的唯一来源。
    TrendUp { period: String },
    /// 价格靠近 EMA：|close − EMA(n)| ≤ atr_mult × ATR(atr_n)。参数全在配置里。
    Ema50Near { ema_n: usize, atr_n: usize, atr_mult: f64 },
    /// MACD 金叉：DIF（CdFrame.d）上穿 DEA（CdFrame.a），当根命中。
    MacdCross,
}

/// 一条指标：所有内部零件同时命中才算命中。用户看到的就是这一条。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Indicator {
    pub id: String,
    /// 展示文案（推送标题/前端），如「日线趋势 + CD 买入」。
    pub label: String,
    pub all: Vec<Condition>,
}

/// 指标库配置。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct IndicatorConfig {
    pub indicators: Vec<Indicator>,
}

impl IndicatorConfig {
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow!("read {}: {e}", path.display()))?;
        let cfg: Self = serde_json::from_str(&text)
            .map_err(|e| anyhow!("parse {}: {e}", path.display()))?;
        cfg.validate()?;
        Ok(cfg)
    }
    pub fn save(&self, path: &std::path::Path) -> Result<()> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
    fn validate(&self) -> Result<()> {
        let mut ids = std::collections::HashSet::new();
        for ind in &self.indicators {
            if ind.id.trim().is_empty() { return Err(anyhow!("empty indicator id")); }
            if !ids.insert(ind.id.as_str()) { return Err(anyhow!("duplicate indicator id: {}", ind.id)); }
            if ind.all.is_empty() { return Err(anyhow!("indicator {} has no parts", ind.id)); }
            for c in &ind.all {
                match c {
                    Condition::TrendUp { period } => {
                        if crate::ibkr::period_minutes(period).is_none() {
                            return Err(anyhow!("indicator {}: unknown trend period '{period}'", ind.id));
                        }
                    }
                    Condition::Ema50Near { ema_n, atr_n, atr_mult } => {
                        if *ema_n < 2 || *atr_n < 2 || !atr_mult.is_finite() || *atr_mult <= 0.0 {
                            return Err(anyhow!("indicator {}: ema_n/atr_n ≥2, atr_mult positive finite", ind.id));
                        }
                    }
                    Condition::CdBuy | Condition::MacdCross => {}
                }
            }
        }
        Ok(())
    }
}

/// 所有指标里 `TrendUp{period}` 指定的趋势周期（去重，拉数的唯一来源）。
pub fn trend_periods(cfg: &IndicatorConfig) -> Vec<String> {
    let mut out = Vec::new();
    for ind in &cfg.indicators {
        for c in &ind.all {
            if let Condition::TrendUp { period } = c {
                if !out.contains(period) {
                    out.push(period.clone());
                }
            }
        }
    }
    out
}

/// 该 ticker 在该组勾选且两级开关都开的 member 周期（需求层与判定层共用唯一判据）。
pub fn active_periods_for(
    pcfg: &PeriodConfig,
    alerts: &crate::api::Alerts,
    ticker: &str,
    group: &Group,
) -> Vec<String> {
    if !pcfg.group_active(group) {
        return Vec::new();
    }
    let enabled = alerts
        .get(ticker)
        .and_then(|a| a.periods.get(group.id.as_str()))
        .cloned()
        .unwrap_or_default();
    group.members.iter()
        .filter(|m| m.enabled && enabled.iter().any(|p| p == &m.period))
        .map(|m| m.period.clone())
        .collect()
}

/// 本轮需要拉数的 (ticker, period) 去重集合。
/// 只含「到点组 + 该 ticker 在该组有 active member」的 active ∪ trend 周期；
/// 不笛卡尔积、不给未勾选的票多拉 trend 周期。
pub fn needed_pairs(
    pcfg: &PeriodConfig,
    indicators: &IndicatorConfig,
    alerts: &crate::api::Alerts,
    tickers: &[String],
    fired_groups: &[String],
) -> Vec<(String, String)> {
    let trends = trend_periods(indicators);
    let mut out: Vec<(String, String)> = Vec::new();
    for ticker in tickers {
        for g in &pcfg.groups {
            if !fired_groups.contains(&g.id) || !pcfg.group_active(g) {
                continue;
            }
            let active = active_periods_for(pcfg, alerts, ticker, g);
            if active.is_empty() {
                continue; // 与现状 scan_group_live 入口一致：整组跳过，不拉 trend
            }
            for p in active.iter().chain(trends.iter()) {
                let pair = (ticker.clone(), p.clone());
                if !out.contains(&pair) {
                    out.push(pair);
                }
            }
        }
    }
    out
}

/// 评估一条指标在某一根 bar 上是否命中。所有零件结果由调用方预计算好传进来（纯函数）。
/// `trend` 是 TrendUp{period} 指定周期的趋势（调用方已按该周期对齐并算好）。
/// `ema_near[i]` 是预计算好的 EMA 靠近命中序列。
pub fn indicator_hit(ind: &Indicator, i: usize, cd: &[CdFrame], trend: Trend, ema_near: &[bool]) -> bool {
    ind.all.iter().all(|c| match c {
        Condition::CdBuy => cd.get(i).map(|f| f.buy).unwrap_or(false),
        Condition::TrendUp { .. } => trend == Trend::Up,
        Condition::Ema50Near { .. } => ema_near.get(i).copied().unwrap_or(false),
        Condition::MacdCross => i > 0
            && cd.get(i - 1).is_some_and(|p| p.d < p.a)
            && cd.get(i).is_some_and(|c| c.d >= c.a),
    })
}

/// 一条命中信号（推送的最小输入）。
#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    pub ticker: String,
    pub period: String,
    /// 信号 bar 的展示时间串（北京时间，push 文案与前端用）。
    pub signal_time: String,
    /// 该票在趋势列表期间的命中计数（移除列表后重置为 1）。
    pub nth: u32,
    /// DIF 前一根 / 当前根（展示「|DIF| 缩小」用；首根没有前一根则为 None）。
    pub dif_prev: Option<f64>,
    pub dif_cur: Option<f64>,
    /// 命中的指标 id 与展示文案。
    pub indicator_id: String,
    pub indicator_label: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> PeriodConfig {
        PeriodConfig {
            groups: vec![
                Group {
                    id: "daily".into(), enabled: true,
                    members: vec![
                        Member { period: "30m".into(), enabled: true },
                        Member { period: "1h".into(), enabled: false },
                    ],
                },
                Group {
                    id: "weekly".into(), enabled: false,
                    members: vec![Member { period: "4h".into(), enabled: true }],
                },
            ],
        }
    }

    #[test]
    fn two_level_switch() {
        let c = cfg();
        // 整组关 → 4h 不活跃
        assert!(c.group_for_member("4h").is_none());
        // 成员关 → 1h 不活跃
        assert!(c.group_for_member("1h").is_none());
        // 组开 + 成员开 → 30m 活跃
        assert_eq!(c.group_for_member("30m").unwrap().id, "daily");
    }

    #[test]
    fn required_periods_dedup_and_exclude_disabled() {
        let c = cfg();
        let req = c.required_periods();
        // 30m 开（含）；1h 关（不含）；weekly 组整组关（4h 不含）
        assert_eq!(req, vec!["30m"]);
    }

    #[test]
    fn duplicate_group_id_rejected() {
        let mut c = cfg();
        c.groups[1].id = "daily".into();
        assert!(c.validate().is_err());
    }

    #[test]
    fn trend_alignment_uses_only_confirmed_pivots() {
        use crate::pivot::PivotKind;
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let p = |kind, price, confirm_i| Pivot { index: 0, kind, price, confirm_i };
        let pivots = vec![
            p(PivotKind::Low, 10.0, 0), p(PivotKind::High, 20.0, 1),
            p(PivotKind::Low, 11.0, 2), p(PivotKind::High, 22.0, 3),
        ];
        let dates = vec![d(2026, 12, 18), d(2026, 12, 19), d(2026, 12, 20), d(2026, 12, 21)];
        assert_eq!(trend_for_signal_date(&pivots, &dates, d(2026, 12, 20)), Trend::Unknown);
        assert_eq!(trend_for_signal_date(&pivots, &dates, d(2026, 12, 21)), Trend::Up);
        assert_eq!(trend_for_signal_date(&pivots, &dates, d(2026, 12, 17)), Trend::Unknown);
    }

    #[test]
    fn needed_pairs_dedup_and_excludes_unticked_tickers() {
        let pcfg = PeriodConfig {
            groups: vec![
                Group {
                    id: "daily".into(), enabled: true,
                    members: vec![
                        Member { period: "30m".into(), enabled: true },
                        Member { period: "daily".into(), enabled: true }, // 兼 trend 与 member
                    ],
                },
                Group {
                    id: "weekly".into(), enabled: true,
                    members: vec![Member { period: "daily".into(), enabled: true }], // 与 daily 组共用 trend
                },
            ],
        };
        let indicators = IndicatorConfig {
            indicators: vec![Indicator {
                id: "r".into(), label: "r".into(),
                all: vec![Condition::TrendUp { period: "daily".into() }, Condition::CdBuy],
            }],
        };
        let mut alerts = crate::api::Alerts::new();
        alerts.insert("QQQ".into(), crate::api::TickerAlert {
            alarm: true,
            periods: std::collections::BTreeMap::from([
                ("daily".into(), vec!["30m".into(), "daily".into()]),
                ("weekly".into(), vec!["daily".into()]),
            ]),
            indicator_ids: vec!["r".into()],
        });
        let tickers = vec!["QQQ".into(), "AAPL".into()]; // AAPL 未勾选
        let fired = vec!["daily".into(), "weekly".into()];
        let pairs = needed_pairs(&pcfg, &indicators, &alerts, &tickers, &fired);
        assert_eq!(pairs, vec![
            ("QQQ".into(), "30m".into()),
            ("QQQ".into(), "daily".into()),
        ]);
        // trend 周期只对有 active member 的 ticker 拉，AAPL 不出现
        assert!(!pairs.iter().any(|(t, _)| t == "AAPL"));
    }

    #[test]
    fn needed_pairs_skips_group_with_no_active_member() {
        let pcfg = cfg(); // daily 组 30m 开，weekly 组整组关
        let indicators = IndicatorConfig {
            indicators: vec![Indicator {
                id: "r".into(), label: "r".into(),
                all: vec![Condition::TrendUp { period: "daily".into() }, Condition::CdBuy],
            }],
        };
        let mut alerts = crate::api::Alerts::new();
        alerts.insert("QQQ".into(), crate::api::TickerAlert {
            alarm: true,
            periods: std::collections::BTreeMap::from([
                ("daily".into(), vec!["30m".into()]),
            ]),
            indicator_ids: vec!["r".into()],
        });
        let pairs = needed_pairs(&pcfg, &indicators, &alerts, &["QQQ".into()], &["daily".into()]);
        assert_eq!(pairs, vec![("QQQ".into(), "30m".into()), ("QQQ".into(), "daily".into())]);
        // 空组 fired 不产出任何 key（不拉 trend）
        assert!(needed_pairs(&pcfg, &indicators, &alerts, &["QQQ".into()], &["weekly".into()]).is_empty());
    }

    #[test]
    fn macd_cross_hit_on_dif_crossing_dea() {
        use crate::cd::CdFrame;
        let ind = Indicator {
            id: "macd".into(), label: "MACD 金叉".into(),
            all: vec![Condition::MacdCross],
        };
        let cd = vec![
            CdFrame { d: 1.0, a: 2.0, ..Default::default() }, // 前根 DIF<DEA
            CdFrame { d: 2.5, a: 2.0, ..Default::default() }, // 当根 DIF≥DEA → 金叉
        ];
        assert!(indicator_hit(&ind, 1, &cd, Trend::Unknown, &[]));
        assert!(!indicator_hit(&ind, 0, &cd, Trend::Unknown, &[])); // 首根无前根
    }
}
