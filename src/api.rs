//! 本地展示接口。Owner：`src/api.rs`（AGENTS.md §五，输出层）。
//!
//! 为什么单独一个文件：`notify.rs` 是**单向外部推送**（Discord），这里是**本地拉取**
//! （前端查看状态），职责不同，不能捎带。原程序没有 HTTP 通道，本文件是新增的第 1 个接口。
//!
//! 边界：只组装与展示已有状态，**不判断信号、不算公式、不碰 ibapi**。
//! `Snapshot` 是前端唯一数据形状（owner 在此）；前端只消费，不另造字段。
//! **demo 数据带 `mode: "demo"` 标记**，前端必须显示醒目横幅，不许把假数据当真信号。

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use chrono_tz::Asia::Shanghai;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

// ---------- 展示时间（唯一格式化处，北京时间） ----------

/// 展示时间唯一格式化：北京时间（UTC+8）。
/// 计算/归桶/时段过滤一律用 ET（owner 在 `src/bars.rs`），本函数只格式化给人看的时间串。
pub fn bj_time(unix_sec: i64) -> String {
    DateTime::<Utc>::from_timestamp(unix_sec, 0)
        .map(|dt| {
            dt.with_timezone(&Shanghai)
                .format("%Y-%m-%d %H:%M:%S 北京时间")
                .to_string()
        })
        .unwrap_or_else(|| "--".into())
}

/// 当前时刻的北京时间串（展示用；与 `bj_time` 同一口径）。
pub fn bj_now_string() -> String {
    bj_time(Utc::now().timestamp())
}

// ---------- 每票提醒配置（config/alerts.json） ----------

/// 每票配置：闹钟总开关（命中是否推 Discord）+ 按组存的周期清单（拉哪些周期）。
/// 一个概念两个属性：格子管「拉什么」，铃铛管「推不推」。
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct TickerAlert {
    /// 闹钟开关：命中时是否推 Discord（整票总开关），缺省 false（没点就没色）。
    #[serde(default)]
    pub alarm: bool,
    /// 按组存的周期清单，与 periods.json 对齐：跨组周期重名也不歧义。
    #[serde(default)]
    pub periods: BTreeMap<String, Vec<String>>,
    /// 该票选中的指标 id 列表，缺省 [cd_daily_trend]（CD 默认）。
    #[serde(default = "default_indicator_ids")]
    pub indicator_ids: Vec<String>,
}

fn default_indicator_ids() -> Vec<String> { vec!["cd_daily_trend".into()] }

/// 每票提醒配置：{票: {alarm: bool, periods: {组id: [周期]}}}。
/// 文件不存在 / 票不在表里 = 闹钟关、不拉任何周期。
pub type Alerts = BTreeMap<String, TickerAlert>;

/// 读 alerts.json。文件不存在 = 空（默认全关）；损坏也返回空 + 由调用方记日志重建。
pub fn read_alerts(path: &std::path::Path) -> Alerts {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Alerts::new(), // 文件不存在 = 默认全关
    };
    serde_json::from_str(&text).unwrap_or_default() // 格式不符 = 空，不猜不造
}

/// 读 watchlist.txt：一行一个 ticker，# 注释/空行忽略。
pub fn read_watchlist(path: &std::path::Path) -> Vec<String> {
    let text = match std::fs::read_to_string(path) { Ok(t) => t, Err(_) => return Vec::new() };
    text.lines().map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.to_ascii_uppercase())
        .collect()
}

/// 原子写 watchlist.txt（临时文件带 pid → fsync → rename）。
pub fn write_watchlist(path: &std::path::Path, tickers: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let header = "# 标的清单（一行一个，无 US. 前缀）\n# 界面增删；也可手工编辑，下一轮扫描生效\n";
    let mut out = String::from(header);
    for t in tickers { out.push_str(&t.to_ascii_uppercase()); out.push('\n'); }
    let bytes = out.into_bytes();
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

/// 原子写 alerts.json（临时文件带 pid → fsync → rename，AGENTS.md §六.6）。
pub fn write_alerts(path: &std::path::Path, alerts: &Alerts) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = serde_json::to_vec_pretty(alerts)?;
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

// ---------- 数据形状（前端唯一契约） ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// "demo" = 演示数据（假）；"live" = 真实运行状态。前端必须据此显示横幅。
    pub mode: String,
    /// 当前数据口径档位：regular / extended / full（来自 SESSION_MODE）。
    pub session_mode: String,
    /// 当前时刻（北京时间，展示用）。
    pub local_time: String,
    /// 引擎每轮 tick 的真实时刻（北京时间）——读取进度卡片顶部「最后更新」。
    pub last_scan_at: String,
    /// farm 消息最近一次到达时刻（北京时间），由 notice 处理写入，不依赖滚动日志。
    pub farm_market_at: String,
    pub farm_historical_at: String,
    pub conn_state: String,
    pub tickers: Vec<TickerRow>,
    pub messages: Vec<DiscordMessage>,
    pub state_records: Vec<StateRecord>,
    pub logs: Vec<LogEntry>,
    pub pacing_count: u32,
    /// 每票提醒配置（{票: [周期]}），前端据此显示勾选；默认全关。
    pub alerts: Alerts,
    /// 当前标的清单（watchlist.txt），前端据此增删股票。
    pub watchlist: Vec<String>,
    /// 当前信号规则（signals.json），前端据此显示规则。
    pub indicators: crate::signal::IndicatorConfig,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TickerRow {
    pub symbol: String,
    pub name: String,
    pub sec_type: String,
    pub con_id: Option<i64>,
    pub daily_trend: Option<bool>,
    pub weekly_trend: Option<bool>,
    pub price: Option<f64>,
    pub change: String,
    pub signals: BTreeMap<String, SignalCell>,
    pub alert_status: String,
    pub error_msg: Option<String>,
    pub last_bar_ts: Option<String>,
    /// 档3 下该票是否拉不到夜盘 bar（不支持夜盘 / 临时缺）。前端据此标注，不填 0。
    pub night_data_missing: bool,
    /// 读取进度：每个周期拉到的根数或状态串（"N 根" / "缺口" / "合约失败"）。
    /// 由引擎在拉数后填真实值；未扫到的周期不出现在这个 map 里。
    pub bar_counts: BTreeMap<String, String>,
    /// 本票最近一次被扫描的时刻（北京时间串），进度视图行内「更新于」。
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalCell {
    /// none / hit / trend_off / unknown / pending / skip / no_perm
    pub status: String,
    pub count: u32,
    pub time: Option<String>,
    pub dif_prev: Option<f64>,
    pub dif_cur: Option<f64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordMessage {
    pub id: String,
    pub ticker: String,
    pub timeframe: String,
    pub signal_time: String,
    pub trend_ref: String,
    pub count: u32,
    pub dedup_key: String,
    /// delivered / failed
    pub status: String,
    /// 命中的规则展示文案（如「日线趋势 + CD 买入」）。
    pub indicator_label: String,
    pub dif_change: String,
    pub sent_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StateRecord {
    pub key: String,
    pub ticker: String,
    pub tf: String,
    pub pushed_at: String,
    pub ttl: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: u64,
    pub ts: String,
    /// Fatal / Recoverable / NoData / Warn / Info / Unknown（语义桶，kb/07 §1）
    pub bucket: String,
    pub code: String,
    pub msg: String,
}

pub type SharedSnapshot = Arc<RwLock<Snapshot>>;

/// 追加一条展示日志（live 运行时的真实事件；demo 不走这里）。
/// `bucket` 用 kb/07 §1 的语义桶：Fatal / Recoverable / NoData / Warn / Info / Unknown。
/// 保留最近 200 条，避免常驻进程无限增长。
pub fn push_log(shared: &SharedSnapshot, bucket: &str, code: &str, msg: impl Into<String>) {
    let mut s = shared.write().unwrap_or_else(|e| e.into_inner());
    let id = s.logs.last().map(|l| l.id + 1).unwrap_or(1);
    s.logs.push(LogEntry {
        id,
        ts: Utc::now()
            .with_timezone(&Shanghai)
            .format("%H:%M:%S.%3f")
            .to_string(), // 运行日志时间戳（北京时间，仅时分秒）

        bucket: bucket.into(),
        code: code.into(),
        msg: msg.into(),
    });
    if s.logs.len() > 200 {
        s.logs.remove(0);
    }
}

/// 累加历史数据请求计数（展示 pacing 水位；真实计数，不是假值）。
pub fn add_pacing(shared: &SharedSnapshot, n: u32) {
    let mut s = shared.write().unwrap_or_else(|e| e.into_inner());
    s.pacing_count = s.pacing_count.saturating_add(n);
}

// ---------- 路由 ----------

/// 应用状态：快照 + 周期配置路径（live 有、demo 无）。
#[derive(Clone)]
pub struct AppState {
    pub snapshot: SharedSnapshot,
    pub config_path: Option<std::path::PathBuf>,
}

async fn snapshot_handler(State(state): State<AppState>) -> Json<Snapshot> {
    let guard = state.snapshot.read().unwrap_or_else(|e| e.into_inner());
    Json(guard.clone())
}

/// GET /api/periods：返回当前周期配置（live 从文件读，demo 返回 404）。
async fn periods_get(State(state): State<AppState>) -> Result<Json<crate::signal::PeriodConfig>, axum::http::StatusCode> {
    let path = state.config_path.as_ref().ok_or(axum::http::StatusCode::NOT_FOUND)?;
    crate::signal::PeriodConfig::load(path)
        .map(Json)
        .map_err(|_| axum::http::StatusCode::INTERNAL_SERVER_ERROR)
}

/// POST /api/periods：校验后写回 config/periods.json（原子写，owner 在 signal.rs）。
/// 非法配置（重复组 id / 重复成员）返回 400，不落盘。
async fn periods_post(
    State(state): State<AppState>,
    axum::Json(cfg): axum::Json<crate::signal::PeriodConfig>,
) -> Result<Json<crate::signal::PeriodConfig>, (axum::http::StatusCode, String)> {
    let path = state.config_path.as_ref()
        .ok_or((axum::http::StatusCode::NOT_FOUND, "no config in demo mode".into()))?;
    cfg.save(path)
        .map_err(|e| (axum::http::StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(cfg))
}

/// 启动 HTTP 服务：GET /api/snapshot + GET/POST /api/periods（demo 无配置接口）。
/// 调用方持有 `SharedSnapshot` 的写端，可更新状态。
pub async fn spawn_api(state: AppState, addr: &str) -> Result<(), std::io::Error> {
    let app = Router::new()
        .route("/api/snapshot", get(snapshot_handler))
        .route("/api/periods", get(periods_get).post(periods_post))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(addr, "snapshot API listening");
    axum::serve(listener, app).await
}

// ---------- demo 数据（全部是假数据，mode=demo） ----------
// 事实来源：docs/PRD.md + docs/ibkr-kb/。分桶已按 kb/09 N13、N46 修正，
// 不用 mockup.tsx 里的旧文本（2106 HMDS / 10089=Fatal / 162=Warn 都是错的）。

fn cell(status: &str) -> SignalCell {
    SignalCell {
        status: status.into(),
        count: 0,
        time: None,
        dif_prev: None,
        dif_cur: None,
        note: None,
    }
}

fn hit(count: u32, time: &str, dif_prev: f64, dif_cur: f64, note: &str) -> SignalCell {
    SignalCell {
        status: "hit".into(),
        count,
        time: Some(time.into()),
        dif_prev: Some(dif_prev),
        dif_cur: Some(dif_cur),
        note: Some(note.into()),
    }
}

/// 构造真实运行快照（live 模式）。`mode="live"`，前端不显示 demo 横幅。
/// tickers / messages / stateRecords / logs / pacing 由主循环随扫描填入真实值。
pub fn live_snapshot(session_mode: &str, tickers: Vec<String>) -> Snapshot {
    let rows = tickers
        .into_iter()
        .map(|t| TickerRow {
            symbol: t.clone(),
            name: String::new(),
            sec_type: "STK/SMART/USD".into(),
            con_id: None,
            daily_trend: None,
            weekly_trend: None,
            price: None,
            change: "--".into(),
            signals: BTreeMap::new(),
            alert_status: "pending".into(),
            error_msg: None,
            last_bar_ts: None,
            night_data_missing: false, bar_counts: BTreeMap::new(), updated_at: String::new(),
        })
        .collect();
    Snapshot {
        mode: "live".into(),
        session_mode: session_mode.into(),
        local_time: String::new(),
        last_scan_at: String::new(),
        farm_market_at: String::new(),
        farm_historical_at: String::new(),
        conn_state: "connecting".into(),
        tickers: rows,
        messages: Vec::new(),
        state_records: Vec::new(),
        logs: Vec::new(),
        pacing_count: 0,
        alerts: Alerts::new(),
        watchlist: Vec::new(),
        indicators: crate::signal::IndicatorConfig { indicators: Vec::new() },
    }
}

/// 构造演示快照。这里的数字全是假的，只用于界面联调；`mode="demo"` 让前端必须标注。
pub fn demo_snapshot() -> Snapshot {
    let mut nvda = BTreeMap::new();
    nvda.insert("30m".into(), hit(2, "14:30 ET", -0.42, -0.39, "已收盘确认"));
    nvda.insert("1h".into(), cell("none"));
    nvda.insert("2h".into(), SignalCell { note: Some("未完成bar丢弃".into()), ..cell("pending") });
    nvda.insert("4h".into(), cell("none"));
    nvda.insert("Day".into(), cell("none"));

    let mut aapl = BTreeMap::new();
    aapl.insert("30m".into(), cell("none"));
    aapl.insert("1h".into(), hit(1, "14:00 ET", -0.81, -0.77, "已收盘确认"));
    aapl.insert("2h".into(), cell("none"));
    for tf in ["4h", "Day"] {
        aapl.insert(tf.into(), SignalCell { note: Some("周线趋势不在".into()), ..cell("trend_off") });
    }

    let mut msft = BTreeMap::new();
    for tf in ["30m", "1h", "4h", "Day"] {
        msft.insert(tf.into(), cell("none"));
    }
    msft.insert("2h".into(), SignalCell { note: Some("缺口不压缩/不推送".into()), ..cell("unknown") });

    let mut tsla = BTreeMap::new();
    for tf in ["30m", "1h", "2h", "4h", "Day"] {
        tsla.insert(tf.into(), cell("trend_off"));
    }

    let mut qqq = BTreeMap::new();
    for tf in ["30m", "1h", "4h", "Day"] {
        qqq.insert(tf.into(), cell("none"));
    }
    qqq.insert("2h".into(), hit(1, "12:00 ET", -1.12, -1.04, "已收盘确认"));

    let mut baba = BTreeMap::new();
    for tf in ["30m", "1h", "2h", "4h", "Day"] {
        baba.insert(tf.into(), cell("skip"));
    }

    let mut soun = BTreeMap::new();
    for tf in ["30m", "1h", "2h", "4h", "Day"] {
        soun.insert(tf.into(), cell("no_perm"));
    }

    let tickers = vec![
        TickerRow {
            symbol: "NVDA".into(), name: "NVIDIA Corp".into(), sec_type: "STK/SMART/USD".into(),
            con_id: Some(4815747), daily_trend: Some(true), weekly_trend: Some(true),
            price: Some(138.42), change: "+2.14%".into(), signals: nvda,
            alert_status: "normal".into(), error_msg: None,
            last_bar_ts: Some("2026-12-21T14:30:00-05:00".into()), night_data_missing: false, bar_counts: BTreeMap::new(), updated_at: String::new(),
        },
        TickerRow {
            symbol: "AAPL".into(), name: "Apple Inc".into(), sec_type: "STK/SMART/USD".into(),
            con_id: Some(265598), daily_trend: Some(true), weekly_trend: Some(false),
            price: Some(251.18), change: "+0.63%".into(), signals: aapl,
            alert_status: "normal".into(), error_msg: None,
            last_bar_ts: Some("2026-12-21T14:00:00-05:00".into()), night_data_missing: false, bar_counts: BTreeMap::new(), updated_at: String::new(),
        },
        TickerRow {
            symbol: "MSFT".into(), name: "Microsoft Corp".into(), sec_type: "STK/SMART/USD".into(),
            con_id: Some(272093), daily_trend: Some(true), weekly_trend: Some(true),
            price: Some(442.90), change: "+1.02%".into(), signals: msft,
            alert_status: "normal".into(), error_msg: None,
            last_bar_ts: Some("2026-12-21T14:00:00-05:00".into()), night_data_missing: false, bar_counts: BTreeMap::new(), updated_at: String::new(),
        },
        TickerRow {
            symbol: "TSLA".into(), name: "Tesla Inc".into(), sec_type: "STK/SMART/USD".into(),
            con_id: Some(76792991), daily_trend: Some(false), weekly_trend: Some(false),
            price: Some(418.05), change: "-1.85%".into(), signals: tsla,
            alert_status: "normal".into(), error_msg: None,
            last_bar_ts: Some("2026-12-21T14:30:00-05:00".into()), night_data_missing: false, bar_counts: BTreeMap::new(), updated_at: String::new(),
        },
        TickerRow {
            symbol: "QQQ".into(), name: "Invesco QQQ Trust".into(), sec_type: "STK/SMART/USD".into(),
            con_id: Some(320227571), daily_trend: Some(true), weekly_trend: Some(true),
            price: Some(526.74), change: "+0.78%".into(), signals: qqq,
            alert_status: "normal".into(), error_msg: None,
            last_bar_ts: Some("2026-12-21T12:00:00-05:00".into()), night_data_missing: false, bar_counts: BTreeMap::new(), updated_at: String::new(),
        },
        TickerRow {
            symbol: "BABA".into(), name: "Alibaba Group".into(), sec_type: "STK/多交易所歧义".into(),
            con_id: None, daily_trend: None, weekly_trend: None, price: None, change: "--".into(),
            signals: baba, alert_status: "ambiguous".into(),
            error_msg: Some("合约歧义 (NYSE/SEHK/SMART) · 不默认第一个，已跳过告警".into()),
            last_bar_ts: None, night_data_missing: false, bar_counts: BTreeMap::new(), updated_at: String::new(),
        },
        TickerRow {
            symbol: "SOUN".into(), name: "SoundHound AI".into(), sec_type: "STK/SMART/USD".into(),
            con_id: Some(55102931), daily_trend: None, weekly_trend: None, price: None,
            change: "--".into(), signals: soun, alert_status: "no_perm".into(),
            error_msg: Some("10089 无行情权限 · 跳过不填 0".into()), last_bar_ts: None, night_data_missing: false, bar_counts: BTreeMap::new(), updated_at: String::new(),
        },
    ];

    let messages = vec![
        DiscordMessage {
            id: "msg-1".into(), ticker: "NVDA".into(), timeframe: "30m".into(),
            signal_time: "2026-12-21 14:30 ET".into(),
            trend_ref: "日线趋势在 (5ATR 高低点抬高)".into(), count: 2,
            dedup_key: "NVDA|30m|1766345400".into(), status: "delivered".into(), indicator_label: "日线趋势 + CD 买入".into(),
            dif_change: "|DIF|: 0.42 → 0.39 (缩小 7.1% ≥ 1%)".into(), sent_at: "2026-12-22 03:31:04 北京时间".into(),
        },
        DiscordMessage {
            id: "msg-2".into(), ticker: "AAPL".into(), timeframe: "1h".into(),
            signal_time: "2026-12-21 14:00 ET".into(),
            trend_ref: "日线趋势在 (5ATR 高低点抬高)".into(), count: 1,
            dedup_key: "AAPL|1h|1766343600".into(), status: "delivered".into(), indicator_label: "日线趋势 + CD 买入".into(),
            dif_change: "|DIF|: 0.81 → 0.77 (缩小 4.9% ≥ 1%)".into(), sent_at: "2026-12-22 03:01:02 北京时间".into(),
        },
        DiscordMessage {
            id: "msg-3".into(), ticker: "QQQ".into(), timeframe: "2h".into(),
            signal_time: "2026-12-21 12:00 ET".into(),
            trend_ref: "日线趋势在 (5ATR 高低点抬高)".into(), count: 1,
            dedup_key: "QQQ|2h|1766336400".into(), status: "delivered".into(), indicator_label: "日线趋势 + CD 买入".into(),
            dif_change: "|DIF|: 1.12 → 1.04 (缩小 7.1% ≥ 1%)".into(), sent_at: "2026-12-22 01:01:05 北京时间".into(),
        },
    ];

    let state_records = vec![
        StateRecord { key: "NVDA|30m|1766345400".into(), ticker: "NVDA".into(), tf: "30m".into(), pushed_at: "2026-12-21 14:31:04 ET".into(), ttl: "6d 23h".into() },
        StateRecord { key: "AAPL|1h|1766343600".into(), ticker: "AAPL".into(), tf: "1h".into(), pushed_at: "2026-12-21 14:01:02 ET".into(), ttl: "6d 23h".into() },
        StateRecord { key: "QQQ|2h|1766336400".into(), ticker: "QQQ".into(), tf: "2h".into(), pushed_at: "2026-12-21 12:01:05 ET".into(), ttl: "6d 21h".into() },
    ];

    // 错误分桶按 kb/07 §1 + kb/09 N13 修正（mockup.tsx 里的旧文本是错的）：
    // - 2106 = "A historical data farm is connected"（不是 HMDS），Info 桶
    // - 10089 = NoData 桶（不是 Fatal），跳过不填 0
    // - 162 pacing = Recoverable 桶（不是 Warn）
    let logs = vec![
        LogEntry { id: 1, ts: "14:31:04.210".into(), bucket: "Info".into(), code: "-".into(), msg: "Discord POST 204 成功，写入 state.json: NVDA|30m|1766345400".into() },
        LogEntry { id: 2, ts: "14:31:01.008".into(), bucket: "Info".into(), code: "2104".into(), msg: "Market data farm connection is OK:usfarm (信息型，不改状态)".into() },
        LogEntry { id: 3, ts: "14:30:59.442".into(), bucket: "Info".into(), code: "2106".into(), msg: "A historical data farm is connected:usfarm (信息型，不改状态)".into() },
        LogEntry { id: 4, ts: "14:28:12.801".into(), bucket: "Recoverable".into(), code: "162".into(), msg: "Historical Market Data Service error: pacing violation (触发退避重试)".into() },
        LogEntry { id: 5, ts: "14:15:03.112".into(), bucket: "NoData".into(), code: "162".into(), msg: "162 detail: no data — MSFT 2h 窗口缺口 -> 标记 Unknown，不推送".into() },
        LogEntry { id: 6, ts: "14:01:02.667".into(), bucket: "Info".into(), code: "-".into(), msg: "Discord POST 204 成功，写入 state.json: AAPL|1h|1766343600".into() },
        LogEntry { id: 7, ts: "13:45:00.091".into(), bucket: "NoData".into(), code: "10089".into(), msg: "SOUN market data packages not subscribed -> 标「无行情权限」，跳过不填 0".into() },
        LogEntry { id: 8, ts: "11:22:18.504".into(), bucket: "Recoverable".into(), code: "1101".into(), msg: "Connectivity restored - data lost. 行情订阅已丢失，触发重订阅".into() },
        LogEntry { id: 9, ts: "10:05:44.019".into(), bucket: "Recoverable".into(), code: "1102".into(), msg: "Connectivity restored - data maintained. 无需重订阅".into() },
        LogEntry { id: 10, ts: "09:30:11.300".into(), bucket: "Warn".into(), code: "-".into(), msg: "合约解析歧义: BABA 返回多个交易所 (NYSE/SEHK/SMART)，已跳过并告警，不默认第一个".into() },
        LogEntry { id: 11, ts: "09:29:55.102".into(), bucket: "NoData".into(), code: "354".into(), msg: "Requested market data is not subscribed for secondary ticker check".into() },
        LogEntry { id: 12, ts: "09:29:55.102".into(), bucket: "Unknown".into(), code: "9999".into(), msg: "未登记错误码 -> 记日志 + 一次告警，不静默忽略，不当 Fatal".into() },
    ];

    // 档位从 env 读（demo 模式不经过 load_config，这里单独读一次，非法值回退 regular 并只影响展示）。
    let session = std::env::var("SESSION_MODE").ok().and_then(|s| crate::ibkr::SessionMode::parse(&s));
    Snapshot {
        mode: "demo".into(),
        session_mode: session.unwrap_or(crate::ibkr::SessionMode::RegularOnly).as_str().into(),
        local_time: "2026-12-22 03:35:00 北京时间".into(),
        last_scan_at: "2026-12-22 03:35:00 北京时间".into(),
        farm_market_at: "2026-12-22 03:35:01 北京时间".into(),
        farm_historical_at: "2026-12-22 03:35:02 北京时间".into(),
        conn_state: "connected".into(),
        tickers,
        messages,
        state_records,
        logs,
        pacing_count: 24,
        alerts: Alerts::new(),
        watchlist: Vec::new(),
        indicators: crate::signal::IndicatorConfig { indicators: Vec::new() },
    }
}
