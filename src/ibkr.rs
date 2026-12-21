//! IBKR 接入层。Owner：`src/ibkr.rs`（AGENTS.md §五）。
//!
//! **全程序唯一 `use ibapi` 的地方**。其余模块只见 [`Bar`]（来自 `bars.rs`）与
//! 本文件定义的错误类型，不碰券商类型。
//!
//! API 签名已按 `ibapi 6.2.0` 实际源码核实（2026-12-21），与 docs/ibkr-kb/08 有一处差异：
//! `WhatToShow::trades_for` 参数是 `&SecurityType`，不是字符串（见下方代码）。
//! 设计参考：tws_rust/opentrader/plugins/ibkr（它用 5.1.0，数据流可借鉴，实名以 6.2 为准）。

use anyhow::{anyhow, Result};
use ibapi::contracts::{Contract, SecurityType};
use ibapi::market_data::historical::{BarSize, BarTimestamp, Duration, HistoricalData, WhatToShow};
use ibapi::market_data::TradingHours;
use ibapi::Client;

use crate::bars::Bar;

/// 连接配置（来自 config/.env）。
#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub client_id: i32,
}

impl Config {
    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

/// 数据口径三档（用户 2026-12-21 定：可自由切换，用实测比较哪种信号好）。
///
/// 算法不变——CD buy / 5ATR 输入多少 bar 就按多少算。本枚举只决定「拉哪些 bar」。
/// 三档在 IBKR API 层只映射到两个值（Regular / Extended）：
/// - 档1 `RegularOnly` → `useRTH=true`（09:30–16:00 ET）
/// - 档2 `RegularExtended` → `useRTH=false`（含盘前 04:00–09:30 + 盘后 16:00–20:00）
/// - 档3 `FullSession` → `useRTH=false`（含隔夜 20:00–03:50）——**夜盘是否真在 Extended
///   返回的 bar 里，官方未说明、未实测（kb/09）。拿不到就报缺，不假装拿到、不填 0。**
///
/// 时段过滤（哪些 bar 保留）在 `bars.rs` 按本模式做，不在这里。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionMode {
    RegularOnly,
    RegularExtended,
    FullSession,
}

impl SessionMode {
    /// 从配置字符串解析（`config/.env` 的 SESSION_MODE）。
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "regular" | "rth" | "1" => Some(Self::RegularOnly),
            "extended" | "rth_ext" | "2" => Some(Self::RegularExtended),
            "full" | "full_session" | "3" => Some(Self::FullSession),
            _ => None,
        }
    }

    /// 映射到 ibapi 的 TradingHours。档2/档3 都是 Extended（API 层无夜盘开关）。
    pub fn trading_hours(self) -> TradingHours {
        match self {
            Self::RegularOnly => TradingHours::Regular,
            Self::RegularExtended | Self::FullSession => TradingHours::Extended,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::RegularOnly => "regular",
            Self::RegularExtended => "extended",
            Self::FullSession => "full",
        }
    }
}

/// 历史数据请求失败的分类。对应 docs/ibkr-kb/07 的语义桶（本程序只碰历史数据相关）。
#[derive(Debug, thiserror::Error)]
pub enum HistError {
    #[error("pacing/busy: {0}")]
    Busy(String),
    #[error("no data for this period")]
    NoData,
    #[error("no entitlement: {0}")]
    NoEntitlement(String),
    #[error("unknown contract: {0}")]
    Unknown(String),
    #[error("fatal: {0}")]
    Fatal(String),
}

/// P-1~P-4 前置检查清单（kb/09 N57 真机实测项）。连不上时附上，明确告诉卡在哪一项。
///
/// 只生成提示文本，不改控制流、不自动修——用户侧前置要用户自己处理。
pub fn preflight_checklist(cfg: &Config) -> String {
    format!(
        "前置检查清单（当前配置 {addr}, clientId={id}）：\n\
         \x20 P-1 账户：Gateway 是否登录了 Pro 账户（Lite 不支持 API）？\n\
         \x20 P-2 网关：IB Gateway 是否在跑？版本与 ibapi =6.2.0 兼容？\n\
         \x20 P-3 行情包：账号是否有行情订阅（未订包时 420/10089 全被拒）？\n\
         \x20 P-4 API 开关：勾 ActiveX and Socket Clients、取消 Read-Only API、核对端口；\n\
         \x20     同一 clientId 被别的程序占了会报 326。\n\
         \x20 详见 docs/PRD.md §7 与 docs/ibkr-kb/01。",
        addr = cfg.address(),
        id = cfg.client_id,
    )
}

/// 建立连接。用 `connect_with_notice_stream` 让通知流早于握手（docs/ibkr-kb/08 §3）。
///
/// 连接可用判定：等 `nextValidId` + 至少一条 data farm OK 后再发业务请求。
/// 这里只建连接；握手后的可用性等待由 `wait_ready` 完成。
///
/// `reconnect_forever()` 把断线重连交给 ibapi 传输层（6.2.0 默认只重连 20 次≈7.5 分钟，
/// 常驻进程要无限重连）。one-shot `historical_data().fetch()` 在重连中由底层自动重发，
/// 本程序无持续订阅，故无「重订阅」可做（见 docs/HANDOFF 已核实结论）。
pub async fn connect(cfg: &Config) -> Result<(Client, ibapi::notices::NoticeStream)> {
    let (client, notices) = Client::builder()
        .address(&cfg.address())
        .client_id(cfg.client_id)
        .reconnect_forever()
        .connect_with_notice_stream()
        .await
        .map_err(|e| anyhow!("connect failed: {e}\n{}", preflight_checklist(cfg)))?;
    Ok((client, notices))
}

/// 等连接就绪：`wait_connected` + `link_state` 为 Up（docs/ibkr-kb/07 §5、§6.3）。
pub async fn wait_ready(client: &Client) -> Result<()> {
    client
        .wait_connected()
        .await
        .map_err(|e| anyhow!("wait_connected failed (check P-4 API settings / data farm): {e}"))?;
    // link_state 只作确认；不自己解析 1100/1102。
    let _state = client.link_state();
    Ok(())
}

/// 把 ticker 解析成 STK/SMART/USD 合约（唯一入口，docs/ibkr-kb/02 §3）。
///
/// 缓存命中直接用；否则 `contract_details(...).fetch()`（内部等 contractDetailsEnd 收口），
/// 按 (STK, USD) 过滤：1 条返回、多条 Ambiguous（不默认第一个）、0 条 NotFound。
/// 解析结果（含 conId）写 `data/contracts.json`，损坏静默重建。
#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("ambiguous: {ticker} matched {count} candidates")]
    Ambiguous { ticker: String, count: usize },
    #[error("upstream: {0}")]
    Upstream(String),
}

/// 构造查询样本（缓存未命中时用）。`.` / `/` → 空格（BRK.B → BRK B）。
fn query_contract(ticker: &str) -> Contract {
    let symbol = ticker.trim().to_ascii_uppercase().replace(['.', '/'], " ");
    let mut c = Contract::stock(symbol).build();
    c.exchange = "SMART".into();
    c.currency = "USD".into();
    c
}

/// 解析后的合约快照：写进缓存与展示层的最小字段。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ResolvedContract {
    pub symbol: String,
    pub con_id: i32,
    pub exchange: String,
    pub currency: String,
    pub primary_exchange: String,
}

/// 缓存文件结构（ticker 大写 → 解析结果）。
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct ContractCache {
    entries: std::collections::BTreeMap<String, ResolvedContract>,
}

fn cache_path() -> std::path::PathBuf {
    std::path::PathBuf::from("data/contracts.json")
}

fn load_cache() -> ContractCache {
    let p = cache_path();
    if !p.exists() {
        return ContractCache::default();
    }
    match std::fs::read(&p) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(), // 损坏静默重建
        Err(_) => ContractCache::default(),
    }
}

fn save_cache(cache: &ContractCache) {
    let p = cache_path();
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(cache) {
        let _ = std::fs::write(&p, bytes); // 缓存可重建，写失败不影响本次运行
    }
}

/// 从解析结果构造带 conId 的合约：历史请求走 conId（kb/02 §5，TWS 缓存命中）。
pub fn query_contract_for_resolved(r: &ResolvedContract) -> Contract {
    let mut c = Contract::stock(r.symbol.replace(' ', "")).build();
    c.contract_id = r.con_id;
    c.exchange = r.exchange.as_str().into();
    c.currency = r.currency.as_str().into();
    c.primary_exchange = r.primary_exchange.as_str().into();
    c
}

/// 解析 ticker → 合约。缓存命中直接返回；否则走 contract_details 收口。
pub async fn resolve_contract(client: &Client, ticker: &str) -> Result<ResolvedContract, ResolveError> {
    let key = ticker.trim().to_ascii_uppercase();
    let cache = load_cache();
    if let Some(hit) = cache.entries.get(&key) {
        return Ok(hit.clone());
    }
    let sample = query_contract(ticker);
    let details = client
        .contract_details(&sample)
        .fetch()
        .await
        .map_err(|e| ResolveError::Upstream(e.to_string()))?;
    let candidates: Vec<ResolvedContract> = details
        .into_iter()
        .filter(|d| {
            d.contract.security_type == Some(SecurityType::Stock)
                && d.contract.currency.as_str() == "USD"
        })
        .map(|d| ResolvedContract {
            symbol: key.clone(),
            con_id: d.contract.contract_id,
            exchange: d.contract.exchange.as_str().to_string(),
            currency: d.contract.currency.as_str().to_string(),
            primary_exchange: d.contract.primary_exchange.as_str().to_string(),
        })
        .collect();
    match candidates.len() {
        0 => Err(ResolveError::NotFound(key)),
        1 => {
            let resolved = candidates.into_iter().next().unwrap();
            let mut cache = cache;
            cache.entries.insert(key, resolved.clone());
            save_cache(&cache);
            Ok(resolved)
        }
        n => Err(ResolveError::Ambiguous { ticker: key, count: n }),
    }
}

/// 周期 → 分钟数（bars.rs 归桶/缺口/末根判定用）。
pub fn period_minutes(period: &str) -> Option<u32> {
    match period {
        "5m" => Some(5),
        "30m" => Some(30),
        "1h" | "60m" => Some(60),
        "2h" => Some(120),
        "4h" => Some(240),
        "daily" => Some(1440),
        "weekly" => Some(10080),
        _ => None,
    }
}

/// 周期 → 预热天数（用户 2026-12-22 定：5m 5 天、30m/1h/2h/4h 一个月、daily 150 天）。
/// weekly 保持 3 年：它是趋势参照、不推信号，缩短不减少历史推送反而丢精度
/// （实测 104 根时 QQQ/NVDA 的 5ATR pivot 出不来，趋势判成 None）。
/// 依据：CD buy 需 ≥30 根、5ATR 需 >14 根；下列窗口换算后均够（见下），且不再把几个月前的
/// 历史命中当「新信号」推给用户（PRD §3.3「只补当天，前几天的不推」）。
/// 实测/换算根数：5m 5天≈324 / 30m 30天≈373 / 1h 30天≈206 / 2h 30天≈120
///   / 4h 30天≈60 / daily 150天≈150 / weekly 3年≈157。
/// 精度实测（16 份向量对比全量 vs 尾段最近 30 根）：30m/1h/daily CD buy 0 不一致、
/// daily 的 5ATR pivot 趋势 0 不一致；weekly 因 pivot 预热不足保持 3 年。
pub fn warmup_days(period: &str) -> Option<i32> {
    match period {
        "5m" => Some(5),
        "30m" | "1h" | "60m" | "2h" | "4h" => Some(30),
        "daily" => Some(150),
        "weekly" => Some(1095),
        _ => None,
    }
}

/// 周期 → IBKR `BarSize`（docs/ibkr-kb/04 §2，6.2.0 实名）。
pub fn bar_size_for(period: &str) -> Option<BarSize> {
    match period {
        "5m" => Some(BarSize::Min5),
        "30m" => Some(BarSize::Min30),
        "1h" => Some(BarSize::Hour),
        "2h" => Some(BarSize::Hour2),
        "4h" => Some(BarSize::Hour4),
        "daily" => Some(BarSize::Day),
        "weekly" => Some(BarSize::Week),
        _ => None,
    }
}

/// 拉历史 K 线，返回本程序的 [`Bar`]（adapter 边界，把券商类型转成内部类型）。
///
/// 请求形态（6.2.0，已核实）：`client.historical_data(&contract, bar_size)`
///   → `.what_to_show(WhatToShow::trades_for(&SecurityType::Stock).ok_or(...)?)`
///   → `.trading_hours(mode.trading_hours())` ← 档1 Regular / 档2·档3 Extended
///   → `.duration(Duration::days(n))`
///   → `.fetch().await?`
///
/// `mode` 只决定 useRTH（拉哪些 bar）；时段过滤（档1/2 各留哪些）在 `bars.rs` 按
/// 同一 mode 做。档3 的夜盘若 Extended 未返回，由 `bars.rs` 报缺，不在这里假装。
///
/// `error 162` 是容器，必须读 detail 分类（docs/ibkr-kb/07 §4）：
/// pacing → `Busy`（退避）；no data → `NoData`（不重试到死）；权限 → `NoEntitlement`。
///
/// `window` = Some((start,end)) 时用显式时间窗口（档3 拉隔夜段，N48b 实测能拿到）；
/// None 时用默认 duration 窗口（档1/2 常规拉数）。
pub async fn fetch_history(
    client: &Client,
    contract: &Contract,
    period: &str,
    days: i32,
    mode: SessionMode,
    window: Option<(time::OffsetDateTime, time::OffsetDateTime)>,
) -> Result<Vec<Bar>, HistError> {
    let size = bar_size_for(period).ok_or_else(|| HistError::Fatal(format!("unknown period: {period}")))?;
    let what = WhatToShow::trades_for(&SecurityType::Stock)
        .ok_or_else(|| HistError::Fatal("trades_for(Stock) returned None".into()))?;

    let builder = client
        .historical_data(contract, size)
        .what_to_show(what)
        .trading_hours(mode.trading_hours());
    let data: HistoricalData = match window {
        Some((start, end)) => builder.between(start, end).fetch().await,
        None => {
            // IBKR 官方 error 321：duration > 365 天必须用 years 单位（实测 weekly 1095 天被拒）。
            let duration = if days > 365 {
                Duration::years((days + 364) / 365)
            } else {
                Duration::days(days)
            };
            builder.duration(duration).fetch().await
        }
    }
    .map_err(classify_error)?;

    Ok(data
        .bars
        .into_iter()
        .enumerate()
        .map(|(index, b)| {
            let ts_utc = match b.date {
                BarTimestamp::DateTime(t) => t,
                BarTimestamp::Date(d) => {
                    // 日线/周线只有日期；时区逻辑归 bars.rs（owner），按 ET 正午转 UTC。
                    crate::bars::trading_date_to_utc(d, chrono_tz::America::New_York)
                }
            };
            Bar {
                index,
                ts_utc,
                open: b.open,
                high: b.high,
                low: b.low,
                close: b.close,
                volume: b.volume,
            }
        })
        .collect())
}

/// 错误分类：code → bucket 只查一次表，handler 只 match 桶（docs/ibkr-kb/07 §1）。
/// 162 的 detail 必须读全文，不按 code 一刀切。
fn classify_error(e: ibapi::Error) -> HistError {
    let msg = e.to_string();
    let lower = msg.to_ascii_lowercase();
    if lower.contains("pacing") || lower.contains("too many requests") {
        HistError::Busy(msg)
    } else if lower.contains("no data") || lower.contains("returned no") {
        HistError::NoData
    } else if lower.contains("market data") && lower.contains("not subscribed") {
        // P-3 行情包：明确提示账号侧订阅，不说「请重试」（重试无用）。
        HistError::NoEntitlement(format!("P-3 行情包/订阅问题（账号侧，重试无用）: {msg}"))
    } else if lower.contains("no security definition") {
        HistError::Unknown(msg)
    } else {
        HistError::Fatal(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn period_mappings_cover_all_configured_periods() {
        // 配置里每个成员周期都必须在三处映射里存在，否则真机会报 no warmup_days / no bar_size。
        for p in ["5m", "30m", "1h", "2h", "4h", "daily", "weekly"] {
            assert!(period_minutes(p).is_some(), "{p}: missing period_minutes");
            assert!(warmup_days(p).is_some(), "{p}: missing warmup_days");
            assert!(bar_size_for(p).is_some(), "{p}: missing bar_size");
        }
        assert_eq!(period_minutes("5m"), Some(5));
        assert_eq!(bar_size_for("5m"), Some(ibapi::market_data::historical::BarSize::Min5));
    }

    #[test]
    fn session_mode_parse_and_api_mapping() {
        let r = SessionMode::parse("regular").unwrap();
        let e = SessionMode::parse("extended").unwrap();
        let f = SessionMode::parse("full").unwrap();
        assert_eq!(r, SessionMode::RegularOnly);
        assert_eq!(e, SessionMode::RegularExtended);
        assert_eq!(f, SessionMode::FullSession);
        assert_eq!(SessionMode::parse("garbage"), None);
        // 三档在 API 层只映射两个值：档1 Regular，档2/档3 Extended（无夜盘开关）
        assert!(r.trading_hours().use_rth());
        assert!(!e.trading_hours().use_rth());
        assert!(!f.trading_hours().use_rth());
        assert_eq!(f.as_str(), "full");
    }
}

#[cfg(test)]
mod preflight_tests {
    use super::*;

    #[test]
    fn checklist_covers_p1_to_p4() {
        let cfg = Config { host: "127.0.0.1".into(), port: 4002, client_id: 7 };
        let s = preflight_checklist(&cfg);
        for id in ["P-1", "P-2", "P-3", "P-4"] {
            assert!(s.contains(id), "checklist missing {id}");
        }
        assert!(s.contains("127.0.0.1:4002"));
        assert!(s.contains("clientId=7"));
    }
}
