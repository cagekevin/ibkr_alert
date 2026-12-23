//! 一轮扫描的编排与展示组装。Owner：`src/scan.rs`。
//!
//! 单向数据流管道（PLAN-004）：
//! Stage 1 `ScanPlan::build` → Stage 2 `BarsTable::fetch_all` → Stage 3 `evaluate_signals`
//! → Stage 4 `filter_hits` → Stage 5 `dispatch_side_effects` → Stage 6 `project_to_snapshot`。
//! 阶段间以不可变 DTO 传递；`tickers/messages/state_records` 只在 Stage 6 一次写锁内投影，
//! Stage 2/5 仅追加型 `push_log`/`add_pacing`（契约 2/3）。
//! 主循环 `lib.rs::run_resident` 只管热更与调度，不碰扫描细节。

use anyhow::Result;
use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::America::New_York;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use time::OffsetDateTime;
use tracing::{info, warn};

use crate::{api, bars, cd, config, ibkr, pivot, scheduler, signal, state};
use bars::Bar;

/// 从 state.json 的已推历史重建前端 messages：让命中/推送记录展示全量真实历史，
/// 而非仅本次进程内存累计。历史记录只有去重键与推送时刻，没有 DIF/趋势等富字段，
/// 故这些字段标「—」，不编造。展示时间统一走 api::bj_time（北京时间）。
/// indicator_label 把 state 里的指标 id 映射回内置指标库的 label，与实时命中口径一致；
/// 映射不到（旧 id 已删）才退回 id，不编造。
pub(crate) fn rebuild_messages_from_state(
    shared: &Arc<std::sync::RwLock<api::Snapshot>>,
    st: &state::State,
    indicators: &signal::IndicatorConfig,
) {
    // seen_at 是审计日志，同 key 可多条；展示只留每条信号最新一条（按 dedup_key 收口）。
    let mut by_key: BTreeMap<String, (i64, api::DiscordMessage)> = BTreeMap::new();
    for (k, at) in &st.seen_at {
        let bar_ts = k.bar_ts.parse::<i64>().unwrap_or(0);
        let signal_time = api::bj_time(bar_ts);
        let sent_at = api::bj_time(at.timestamp());
        let dedup_key = format!("{}|{}|{}|{}", k.ticker, k.period, k.indicator, k.bar_ts);
        let indicator_label = indicators.indicators.iter()
            .find(|i| i.id == k.indicator)
            .map(|i| i.label.clone())
            .unwrap_or_else(|| if k.indicator.is_empty() { "历史信号".into() } else { k.indicator.clone() });
        let row = (
            at.timestamp(),
            api::DiscordMessage {
                id: String::new(),
                ticker: k.ticker.clone(),
                timeframe: k.period.clone(),
                signal_time: signal_time.clone(),
                trend_ref: "高一级 5ATR 高低点抬高".into(),
                count: 0,
                dedup_key: dedup_key.clone(),
                status: "delivered".into(),
                indicator_label,
                dif_change: "—".into(),
                sent_at,
            },
        );
        // 同 key 保留推送时间最新的一条（不假设 seen_at 有序）。
        match by_key.get(&dedup_key) {
            Some((prev_ts, _)) if *prev_ts >= row.0 => {}
            _ => { by_key.insert(dedup_key, row); }
        }
    }
    let mut rows: Vec<(i64, api::DiscordMessage)> = by_key.into_values().collect();
    rows.sort_by_key(|(ts, _)| *ts);
    let mut s = shared.write().unwrap();
    s.messages = rows
        .into_iter()
        .enumerate()
        .map(|(i, (_, mut m))| {
            m.id = format!("msg-{}", i + 1);
            m
        })
        .collect();
    // state_records 从全量 messages 重建，口径一致。
    s.state_records = s
        .messages
        .iter()
        .map(|m| api::StateRecord {
            key: m.dedup_key.clone(),
            ticker: m.ticker.clone(),
            tf: m.timeframe.clone(),
            pushed_at: m.sent_at.clone(),
            ttl: "7d".into(),
        })
        .collect();
}

// ========== Stage 1：输入与计划生成（纯逻辑，零 I/O） ==========

/// 本轮冻结的扫描计划。复用 `signal::needed_pairs` 唯一拉数口径（契约 4）。
#[derive(Debug)]
struct ScanPlan {
    session_mode: ibkr::SessionMode,
    target_groups: Vec<String>,
    tickers: Vec<String>,
    required_pairs: Vec<(String, String)>,
    now: DateTime<Utc>,
}

impl ScanPlan {
    fn build(
        fired_groups: &[String],
        hot: &config::HotConfig,
        indicators: &signal::IndicatorConfig,
    ) -> Self {
        let required_pairs = signal::needed_pairs(
            &hot.periods, indicators, &hot.alerts, &hot.watchlist, fired_groups,
        );
        Self {
            session_mode: hot.session_mode,
            target_groups: fired_groups.to_vec(),
            tickers: hot.watchlist.clone(),
            required_pairs,
            now: Utc::now(),
        }
    }
}

// ========== Stage 2：K 线集中物化（BarsTable 唯一产出点） ==========

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct BarsKey {
    ticker: String,
    period: String,
}

#[derive(Debug, Clone, PartialEq)]
enum BarsValue {
    Ready(Vec<Bar>),
    Failed,
}

/// 拉数期产生的展示态增量，交 Stage 6 一次性投影到 `s.tickers`。
/// Stage 2 不写 `s.tickers`（除追加型 `push_log`/`add_pacing`）。
#[derive(Debug, Default, Clone)]
struct BarsView {
    con_id: Option<i64>,
    sec_type: Option<String>,
    alert_status: Option<String>,
    error_msg: Option<String>,
    night_data_missing: Option<bool>,
    promote_pending: bool,
    touched: bool,
    bar_status: Vec<(String, String)>,
}

fn merge_view(into: &mut BarsView, from: BarsView) {
    if from.con_id.is_some() { into.con_id = from.con_id; }
    if from.sec_type.is_some() { into.sec_type = from.sec_type; }
    if from.alert_status.is_some() { into.alert_status = from.alert_status; }
    if from.error_msg.is_some() { into.error_msg = from.error_msg; }
    if from.night_data_missing.is_some() { into.night_data_missing = from.night_data_missing; }
    into.promote_pending |= from.promote_pending;
    into.touched |= from.touched;
    into.bar_status.extend(from.bar_status);
}

/// 一次扫描内 (ticker, period) → Bars 的唯一产出点；绑定本轮 session_mode，不跨 tick。
/// session 存表级一份（一轮内全局冻结，所有 key 共用），get 显式校验档位，
/// 跨档读取直接 panic（诚实可见，不静默 miss、不跨档串味）。
#[derive(Debug)]
struct BarsTable {
    session: ibkr::SessionMode,
    entries: HashMap<BarsKey, BarsValue>,
    views: HashMap<String, BarsView>,
}

impl BarsTable {
    fn get(&self, ticker: &str, period: &str, session: ibkr::SessionMode) -> Option<&BarsValue> {
        assert_eq!(self.session, session, "BarsTable 跨档读取（表绑定 {:?}，请求 {:?}）", self.session, session);
        self.entries.get(&BarsKey { ticker: ticker.into(), period: period.into() })
    }

    /// 纯组装：把 (ticker, period, BarsValue) 列表物化成唯一表，重复 key 覆盖不新增。
    /// 与 fetch_all 共用这一条装配路径，可被单测直接覆盖。
    fn from_rows(
        session: ibkr::SessionMode,
        rows: Vec<(String, String, BarsValue)>,
        views: HashMap<String, BarsView>,
    ) -> Self {
        let mut entries = HashMap::new();
        for (ticker, period, value) in rows {
            entries.insert(BarsKey { ticker, period }, value);
        }
        Self { session, entries, views }
    }

    /// 按 plan.required_pairs 逐 (ticker, period) 拉一次，物化本轮唯一 Bars 表。
    async fn fetch_all(
        plan: &ScanPlan,
        client: &ibapi::Client,
        overnight_disabled: &std::collections::HashSet<String>,
        shared: &api::SharedSnapshot,
    ) -> Self {
        let mut rows = Vec::with_capacity(plan.required_pairs.len());
        let mut views: HashMap<String, BarsView> = HashMap::new();
        for (ticker, period) in &plan.required_pairs {
            let started = std::time::Instant::now();
            let (value, view) = fetch_live_bars(
                ticker, period, client, plan.session_mode, overnight_disabled, shared,
            ).await;
            match &value {
                BarsValue::Ready(v) => info!(
                    ticker, period, bars = v.len(),
                    latest_bar_ts = ?v.last().map(|b| b.ts_utc.unix_timestamp()),
                    elapsed_ms = started.elapsed().as_millis(), "bars fetched"
                ),
                BarsValue::Failed => warn!(
                    ticker, period, elapsed_ms = started.elapsed().as_millis(), "bars fetch failed"
                ),
            }
            merge_view(views.entry(ticker.clone()).or_default(), view);
            rows.push((ticker.clone(), period.clone(), value));
        }
        Self::from_rows(plan.session_mode, rows, views)
    }
}

/// live 单周期拉数：拉取 → 时段过滤（含夜盘报缺）→ 末根丢弃。
/// 返回 (BarsValue, BarsView)：展示态变化以 BarsView 数据回传，不直接写 `s.tickers`。
async fn fetch_live_bars(
    ticker: &str,
    period: &str,
    client: &ibapi::Client,
    session_mode: ibkr::SessionMode,
    overnight_disabled: &std::collections::HashSet<String>,
    shared: &api::SharedSnapshot,
) -> (BarsValue, BarsView) {
    let mut view = BarsView::default();
    let resolved = match ibkr::resolve_contract(client, ticker).await {
        Ok(r) => r,
        Err(e) => {
            let msg = e.to_string();
            api::push_log(shared, "Warn", "contract", &msg);
            view.alert_status = Some("skipped".into());
            view.error_msg = Some(msg);
            view.bar_status.push((period.into(), "合约失败".into()));
            view.touched = true;
            return (BarsValue::Failed, view);
        }
    };
    // 解析成功 → conId / sec_type 回传；pending 在 Stage 6 转「正常（监控中，无信号）」。
    view.con_id = Some(resolved.con_id as i64);
    view.sec_type = Some(format!("STK/{}/{}", resolved.exchange, resolved.currency));
    view.promote_pending = true;

    let contract = ibkr::query_contract_for_resolved(&resolved);
    let days = match ibkr::warmup_days(period) {
        Some(d) => d,
        None => {
            warn!(ticker, period, "no warmup_days");
            return (BarsValue::Failed, view);
        }
    };
    let mut data = match ibkr::fetch_history(client, &contract, period, days, session_mode, None).await {
        Ok(d) => d,
        Err(e) => {
            let label = match &e {
                ibkr::HistError::NoEntitlement(_) => "无权限",
                ibkr::HistError::NoData => "无数据",
                _ => "拉取失败",
            };
            view.bar_status.push((period.into(), label.into()));
            view.touched = true;
            return (BarsValue::Failed, view);
        }
    };
    api::add_pacing(shared, 1);
    // 档3：默认窗口不含隔夜段（N48），显式 between 拉昨夜窗口合并（N48b）。
    let disabled = overnight_disabled.contains(&ticker.to_ascii_uppercase());
    if session_mode == ibkr::SessionMode::FullSession
        && !matches!(period, "daily" | "weekly")
        && !disabled
    {
        let window = bars::overnight_window_utc(Utc::now());
        match ibkr::fetch_history(client, &contract, period, days, session_mode, Some(window)).await {
            Ok(night) => {
                api::add_pacing(shared, 1);
                bars::merge_bars(&mut data, night);
            }
            Err(e) => warn!(ticker, period, "overnight fetch failed: {e} (report gap, not fake)"),
        }
    }
    data.sort_by_key(|b| b.ts_utc.unix_timestamp());
    let filtered = bars::filter_by_session(&data, session_mode, New_York);
    if filtered.night_data_missing && !matches!(period, "daily" | "weekly") && !disabled {
        warn!(ticker, period, "session=full but no overnight bars returned (night data missing)");
    }
    view.night_data_missing = Some(filtered.night_data_missing && !disabled);
    if disabled {
        view.error_msg = Some("不支持夜盘（人工标记）· 已跳过隔夜拉取".into());
    }
    let mins = ibkr::period_minutes(period).unwrap_or(60);
    let gaps = bars::find_gaps(&filtered.bars, New_York, mins);
    if !gaps.is_empty() {
        // 缺口不压缩、不填充；指标遇缺口 → Unknown，本周期不推送（报缺，不猜）。
        warn!(ticker, period, count = gaps.len(), "gaps detected, skip this period (unknown, not pushing)");
        view.bar_status.push((period.into(), "缺口".into()));
        view.touched = true;
        return (BarsValue::Ready(Vec::new()), view);
    }
    let ready = bars::drop_incomplete_last(&filtered.bars, mins, OffsetDateTime::now_utc(), New_York);
    view.bar_status.push((period.into(), format!("{} 根", ready.len())));
    view.touched = true;
    (BarsValue::Ready(ready), view)
}

// ========== Stage 3：只读信号求值（纯计算，不写锁、不推送、不落盘） ==========

/// 一条命中信号（推送的最小输入，含去重前留痕与只读 st 算出的 nth）。
struct RawHit {
    ticker: String,
    period: String,
    bar_ts: String,
    sig: signal::Signal,
    seen_key: state::SeenKey,
}

/// 按 (ticker, trend_period) 一次构建趋势参照，供本轮全部组/周期共用。
fn build_trend_cache(
    plan: &ScanPlan,
    table: &BarsTable,
    indicators: &signal::IndicatorConfig,
) -> HashMap<(String, String), (Vec<pivot::Pivot>, Vec<NaiveDate>)> {
    let mut cache = HashMap::new();
    for tp in signal::trend_periods(indicators) {
        for ticker in &plan.tickers {
            let Some(BarsValue::Ready(tbars)) = table.get(ticker, &tp, plan.session_mode) else { continue };
            let tc: Vec<f64> = tbars.iter().map(|b| b.close).collect();
            let th: Vec<f64> = tbars.iter().map(|b| b.high).collect();
            let tl: Vec<f64> = tbars.iter().map(|b| b.low).collect();
            let pivots = pivot::swing_pivots(&th, &tl, &tc, 14, 5).unwrap_or_default();
            let dates: Vec<NaiveDate> = tbars.iter().map(|b| bars::et_date(b.ts_utc, New_York)).collect();
            info!(ticker, trend_period = tp.as_str(), trend_n = tbars.len(), "trend loaded");
            cache.insert((ticker.clone(), tp.clone()), (pivots, dates));
        }
    }
    cache
}

fn evaluate_signals(
    plan: &ScanPlan,
    table: &BarsTable,
    hot: &config::HotConfig,
    indicators: &signal::IndicatorConfig,
    st: &state::State,
) -> Vec<RawHit> {
    let trend_cache = build_trend_cache(plan, table, indicators);
    let today_et = plan.now.with_timezone(&New_York).date_naive();
    // 两天窗口：只推当交易日和前一天的信号（PRD §3.3「只补当天」+ 用户定宽限 1 天防漏）。
    let cutoff_et = today_et - chrono::Duration::days(1);
    let mut hits = Vec::new();

    for gid in &plan.target_groups {
        let Some(group) = hot.periods.groups.iter().find(|g| &g.id == gid) else { continue };
        for ticker in &plan.tickers {
            let active = signal::active_periods_for(&hot.periods, &hot.alerts, ticker, group);
            for period in &active {
                let Some(BarsValue::Ready(mbars)) = table.get(ticker, period, plan.session_mode) else { continue };
                if mbars.len() < 30 {
                    warn!(ticker, period, n = mbars.len(), "warmup insufficient, skip");
                    continue;
                }
                info!(ticker, period, n = mbars.len(), "bars loaded");
                let closes: Vec<f64> = mbars.iter().map(|b| b.close).collect();
                let highs: Vec<f64> = mbars.iter().map(|b| b.high).collect();
                let lows: Vec<f64> = mbars.iter().map(|b| b.low).collect();
                let cd = match cd::cd_signals(&closes, &highs, &lows) {
                    Some(c) => c,
                    None => continue,
                };
                let ids = signal::enabled_indicator_ids(&hot.alerts, ticker, &group.id, period);
                let selected: Vec<&signal::Indicator> = indicators.indicators.iter()
                    .filter(|ind| ids.contains(&ind.id))
                    .collect();

                for (i, bar) in mbars.iter().enumerate() {
                    let date = bars::et_date(bar.ts_utc, New_York);
                    if date < cutoff_et { continue; }
                    for ind in &selected {
                        let trend = ind.trend_period.as_deref()
                            .and_then(|tp| trend_cache.get(&(ticker.clone(), tp.to_string())))
                            .map(|(pivots, dates)| signal::trend_for_signal_date(pivots, dates, date))
                            .unwrap_or(pivot::Trend::Unknown);
                        if !(ind.hit)(&cd, i, trend) { continue; }

                        let bar_ts = bar.ts_utc.unix_timestamp().to_string();
                        let key = state::SeenKey {
                            ticker: ticker.into(), period: period.into(),
                            indicator: ind.id.clone(), bar_ts: bar_ts.clone(),
                        };
                        // 命中即留痕（去重前）——事后据此判断信号「何时第一次出现」与「卡在哪一步」。
                        // 去重分流统一交给 Stage 4，本阶段只求值、产出全部命中。
                        info!(
                            ticker, period, bar_ts, indicator = ind.id.as_str(),
                            already_seen = st.seen(&key), et_date = %date,
                            "signal hit evaluated"
                        );
                        let sig = signal::Signal {
                            ticker: ticker.into(),
                            period: period.into(),
                            signal_time: api::bj_time(bar.ts_utc.unix_timestamp()),
                            nth: st.seen_at.iter()
                                .filter(|(k, _)| k.ticker == *ticker && k.period == *period && k.indicator == ind.id)
                                .count() as u32 + 1,
                            dif_prev: if i > 0 { Some(cd[i - 1].d) } else { None },
                            dif_cur: Some(cd[i].d),
                            indicator_id: ind.id.clone(),
                            indicator_label: ind.label.clone(),
                        };
                        hits.push(RawHit { ticker: ticker.into(), period: period.into(), bar_ts, sig, seen_key: key });
                    }
                }
            }
        }
    }
    hits
}

// ========== Stage 4：去重与状态过滤门禁（纯函数） ==========

struct UnseenHit {
    raw: RawHit,
    alarm_on: bool,
    seen_key: state::SeenKey,
}

struct FilteredHits {
    unseen: Vec<UnseenHit>,
    suppressed_by_alarm_off: Vec<RawHit>,
    duplicated: Vec<RawHit>,
}

fn filter_hits(hits: Vec<RawHit>, st: &state::State, hot: &config::HotConfig) -> FilteredHits {
    let mut out = FilteredHits {
        unseen: Vec::new(), suppressed_by_alarm_off: Vec::new(), duplicated: Vec::new(),
    };
    for raw in hits {
        if st.seen(&raw.seen_key) {
            out.duplicated.push(raw); // 已推，不进副作用
            continue;
        }
        let alarm_on = hot.alerts.get(&raw.ticker).map(|a| a.alarm).unwrap_or(false);
        if alarm_on {
            let seen_key = raw.seen_key.clone();
            out.unseen.push(UnseenHit { raw, alarm_on: true, seen_key });
        } else {
            out.suppressed_by_alarm_off.push(raw);
        }
    }
    out
}

// ========== Stage 5：集中副作用执行与 state 事务 ==========

struct DispatchOutcome {
    /// (未推送信号, 是否推送成功)
    results: Vec<(UnseenHit, bool)>,
    /// 闹钟关的命中，透传给 Stage 6 标 signals（不写 messages）
    suppressed: Vec<RawHit>,
}

/// 持久化 state：dry-run 不写（避免污染去重），baseline/正常写。原子写在 state.rs。
fn persist_state(cfg: &config::AppConfig, st: &state::State, mark: bool) -> Result<()> {
    if !mark { return Ok(()); }
    if let Some(parent) = cfg.state_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    st.save(&cfg.state_path)
}

async fn dispatch_side_effects(
    filtered: FilteredHits,
    notifier: &crate::notify::Notifier,
    st: &mut state::State,
    push: bool,
    mark: bool,
    cfg: &config::AppConfig,
    shared: &api::SharedSnapshot,
) -> Result<DispatchOutcome> {
    let mut results = Vec::with_capacity(filtered.unseen.len());
    let mut suppressed_mark = Vec::new();
    for u in filtered.unseen {
        let raw = &u.raw;
        let sent = if push && u.alarm_on {
            match notifier.send(&raw.sig).await {
                Ok(()) => {
                    info!(ticker = raw.ticker, period = raw.period, bar_ts = raw.bar_ts,
                        nth = raw.sig.nth, indicator = raw.sig.indicator_id.as_str(), "pushed to Discord");
                    api::push_log(shared, "Info", "-",
                        format!("Discord 推送成功: {}|{}|{}|{}", raw.ticker, raw.period, raw.bar_ts, raw.sig.indicator_id));
                    true
                }
                Err(e) => {
                    let n = notifier.consecutive_failures();
                    warn!(ticker = raw.ticker, period = raw.period, bar_ts = raw.bar_ts, n,
                        indicator = raw.sig.indicator_id.as_str(), "{e} (not marked, will retry next scan)");
                    api::push_log(shared, "Recoverable", "-",
                        format!("推送失败（连续 {n} 次），下次补推: {}|{}|{}|{} — {}",
                            raw.ticker, raw.period, raw.bar_ts, raw.sig.indicator_id, e));
                    if notifier.should_alert() {
                        warn!(n, "consecutive Discord push failures reached alert threshold");
                        api::push_log(shared, "Fatal", "DISCORD",
                            format!("连续 {n} 次推送失败，Discord 通道可能故障；state 未标已推，恢复后补推"));
                    }
                    false
                }
            }
        } else {
            info!(ticker = raw.ticker, period = raw.period, bar_ts = raw.bar_ts,
                nth = raw.sig.nth, indicator = raw.sig.indicator_id.as_str(),
                alarm_on = u.alarm_on, "not pushed");
            false
        };
        // 写 state：dry-run 不写；baseline 写；正常模式只有闹钟开且推送成功才写。
        if mark && (!push || sent) {
            st.mark(u.seen_key.clone(), Utc::now());
        }
        results.push((u, sent));
    }
    // baseline 模式（push=false, mark=true）：闹钟关的命中也进 state，与现状一致。
    if mark && !push {
        suppressed_mark = filtered.suppressed_by_alarm_off.iter()
            .map(|raw| raw.seen_key.clone()).collect();
    }
    for key in suppressed_mark {
        st.mark(key, Utc::now());
    }
    persist_state(cfg, st, mark)?;
    Ok(DispatchOutcome { results, suppressed: filtered.suppressed_by_alarm_off })
}

// ========== Stage 6：UI 局部投影（一次写锁） ==========

fn update_signal_cell(s: &mut api::Snapshot, raw: &RawHit, sent: bool) {
    if let Some(row) = s.tickers.iter_mut().find(|r| r.symbol == raw.ticker) {
        row.signals.insert(
            raw.period.clone(),
            api::SignalCell {
                status: "hit".into(),
                count: raw.sig.nth,
                time: Some(raw.sig.signal_time.clone()),
                dif_prev: raw.sig.dif_prev,
                dif_cur: raw.sig.dif_cur,
                note: if sent { None } else { Some("推送失败，下次补推".into()) },
            },
        );
        row.last_bar_ts = Some(raw.bar_ts.clone());
        row.alert_status = if sent { "normal".into() } else { "push_failed".into() };
    }
}

/// 一次 `shared.write()` 内仅局部更新 last_scan_at / tickers / messages / state_records，
/// 不覆盖 alerts/watchlist/session_mode/farm_*/pacing_count/logs（契约 3）。
fn project_to_snapshot(
    shared: &api::SharedSnapshot,
    plan: &ScanPlan,
    table: &BarsTable,
    outcome: &DispatchOutcome,
    hot: &config::HotConfig,
    mark: bool,
) {
    let now_str = api::bj_now_string();
    let mut s = shared.write().unwrap();
    s.last_scan_at = now_str.clone();

    // 1) Stage 2 拉数展示态
    for ticker in &plan.tickers {
        let Some(view) = table.views.get(ticker) else { continue };
        let Some(row) = s.tickers.iter_mut().find(|r| r.symbol == *ticker) else { continue };
        if let Some(cid) = view.con_id { row.con_id = Some(cid); }
        if let Some(st) = &view.sec_type { row.sec_type = st.clone(); }
        if let Some(nm) = view.night_data_missing { row.night_data_missing = nm; }
        if let Some(em) = &view.error_msg { row.error_msg = Some(em.clone()); }
        if let Some(as_) = &view.alert_status { row.alert_status = as_.clone(); }
        if view.promote_pending && row.alert_status == "pending" {
            row.alert_status = "normal".into();
        }
        if view.touched {
            for (period, status) in &view.bar_status {
                row.bar_counts.insert(period.clone(), status.clone());
            }
            row.updated_at = now_str.clone();
        }
    }

    // 2) 清掉本组没勾选周期的读取进度（等价 clear_bar_status，不写 updated_at）
    for gid in &plan.target_groups {
        let Some(group) = hot.periods.groups.iter().find(|g| &g.id == gid) else { continue };
        for ticker in &plan.tickers {
            let active = signal::active_periods_for(&hot.periods, &hot.alerts, ticker, group);
            if let Some(row) = s.tickers.iter_mut().find(|r| r.symbol == *ticker) {
                for m in &group.members {
                    if !active.contains(&m.period) {
                        row.bar_counts.remove(&m.period);
                    }
                }
            }
        }
    }

    // 3) 命中与推送结果投影
    for (u, sent) in &outcome.results {
        let raw = &u.raw;
        if u.alarm_on {
            let dedup_key = format!("{}|{}|{}|{}", raw.ticker, raw.period, raw.sig.indicator_id, raw.bar_ts);
            let msg = api::DiscordMessage {
                id: String::new(),
                ticker: raw.ticker.clone(),
                timeframe: raw.period.clone(),
                signal_time: raw.sig.signal_time.clone(),
                trend_ref: "高一级 5ATR 高低点抬高".into(),
                count: raw.sig.nth,
                dedup_key: dedup_key.clone(),
                status: if *sent { "delivered" } else { "failed" }.into(),
                indicator_label: raw.sig.indicator_label.clone(),
                dif_change: match (raw.sig.dif_prev, raw.sig.dif_cur) {
                    (Some(p), Some(c)) => format!("|DIF|: {:.2} → {:.2}", p.abs(), c.abs()),
                    _ => "--".into(),
                },
                sent_at: now_str.clone(),
            };
            // 展示层按 dedup_key 唯一：同 key 更新（如失败→补推成功），不追加重复行。
            if let Some(existing) = s.messages.iter_mut().find(|m| m.dedup_key == dedup_key) {
                *existing = msg;
            } else {
                s.messages.push(msg);
            }
            for (i, m) in s.messages.iter_mut().enumerate() {
                m.id = format!("msg-{}", i + 1);
            }
        }
        update_signal_cell(&mut s, raw, *sent);
    }
    for raw in &outcome.suppressed {
        update_signal_cell(&mut s, raw, false);
    }
    s.state_records = s
        .messages
        .iter()
        .filter(|m| m.status == "delivered" || mark)
        .map(|m| api::StateRecord {
            key: m.dedup_key.clone(),
            ticker: m.ticker.clone(),
            tf: m.timeframe.clone(),
            pushed_at: m.sent_at.clone(),
            ttl: "7d".into(),
        })
        .collect();
}

// ========== 编排入口：Stage 1 → 6 直线型管道 ==========

/// 一轮扫描的冻结依赖：收口 run_scan 的长参数列表，避免顺序传错。
pub(crate) struct ScanCtx<'a> {
    pub(crate) hot: &'a config::HotConfig,
    pub(crate) client: &'a ibapi::Client,
    pub(crate) cfg: &'a config::AppConfig,
    pub(crate) st: &'a mut state::State,
    pub(crate) notifier: &'a crate::notify::Notifier,
    pub(crate) push: bool,
    pub(crate) mark: bool,
    pub(crate) shared: &'a api::SharedSnapshot,
}

/// 一次扫描的调度回写：seen = 本轮实际拿到的最新已收盘 bar ts（key=ticker|period），
/// attempted = 本轮尝试拉数的全部 key（含失败的）。调度器据此判「有进展 / 退避」。
pub(crate) struct ScanOutcome {
    pub(crate) seen: scheduler::LastBars,
    pub(crate) attempted: Vec<String>,
}

fn derive_outcome(plan: &ScanPlan, bars: &BarsTable) -> ScanOutcome {
    let mut seen = scheduler::LastBars::new();
    let mut attempted = Vec::with_capacity(plan.required_pairs.len());
    for (ticker, period) in &plan.required_pairs {
        let key = format!("{ticker}|{period}");
        attempted.push(key.clone());
        if let Some(BarsValue::Ready(v)) = bars.get(ticker, period, plan.session_mode) {
            if let Some(last) = v.last() {
                seen.insert(key, last.ts_utc.unix_timestamp());
            }
        }
    }
    ScanOutcome { seen, attempted }
}

pub(crate) async fn run_scan(fired_groups: &[String], ctx: &mut ScanCtx<'_>) -> Result<ScanOutcome> {
    let plan = ScanPlan::build(fired_groups, ctx.hot, &ctx.cfg.indicators);
    let table = BarsTable::fetch_all(&plan, ctx.client, &ctx.hot.overnight_disabled, ctx.shared).await;
    let outcome = derive_outcome(&plan, &table);
    let raw_hits = evaluate_signals(&plan, &table, ctx.hot, &ctx.cfg.indicators, ctx.st);
    let filtered = filter_hits(raw_hits, ctx.st, ctx.hot);
    let dispatch = dispatch_side_effects(
        filtered, ctx.notifier, ctx.st, ctx.push, ctx.mark, ctx.cfg, ctx.shared,
    ).await?;
    project_to_snapshot(ctx.shared, &plan, &table, &dispatch, ctx.hot, ctx.mark);
    Ok(outcome)
}

#[cfg(test)]
mod config_tests {
    use super::*;

    #[test]
    fn bars_table_from_rows_dedups_and_stores_two_states() {
        use ibkr::SessionMode;
        let row = |t: &str, p: &str, v: BarsValue| (t.into(), p.into(), v);
        // 走真实装配路径：重复 key 覆盖不新增；Ready / Failed 二态都进表
        let t = BarsTable::from_rows(SessionMode::RegularOnly, vec![
            row("QQQ", "30m", BarsValue::Ready(vec![])),
            row("QQQ", "30m", BarsValue::Failed),
            row("QQQ", "1h", BarsValue::Ready(vec![])),
        ], HashMap::new());
        assert_eq!(t.entries.len(), 2);
        assert_eq!(t.get("QQQ", "30m", SessionMode::RegularOnly), Some(&BarsValue::Failed));
        assert_eq!(t.get("QQQ", "1h", SessionMode::RegularOnly), Some(&BarsValue::Ready(vec![])));
        // 换票 / 换周期 → miss
        assert_eq!(t.get("AAPL", "30m", SessionMode::RegularOnly), None);
        assert_eq!(t.get("QQQ", "5m", SessionMode::RegularOnly), None);
    }

    #[test]
    #[should_panic(expected = "BarsTable 跨档读取")]
    fn bars_table_rejects_cross_session_read() {
        use ibkr::SessionMode;
        let t = BarsTable::from_rows(SessionMode::RegularOnly, vec![], HashMap::new());
        let _ = t.get("QQQ", "30m", SessionMode::FullSession);
    }

    #[test]
    fn filter_hits_gates_seen_and_alarm_off() {
        let hit = |ticker: &str, bar_ts: &str| RawHit {
            ticker: ticker.into(), period: "30m".into(), bar_ts: bar_ts.into(),
            sig: signal::Signal {
                ticker: ticker.into(), period: "30m".into(), signal_time: String::new(),
                nth: 1, dif_prev: None, dif_cur: None,
                indicator_id: "cd_buy".into(), indicator_label: String::new(),
            },
            seen_key: state::SeenKey {
                ticker: ticker.into(), period: "30m".into(),
                indicator: "cd_buy".into(), bar_ts: bar_ts.into(),
            },
        };
        let mut st = state::State::default();
        let seen_key = state::SeenKey {
            ticker: "QQQ".into(), period: "30m".into(),
            indicator: "cd_buy".into(), bar_ts: "100".into(),
        };
        st.mark(seen_key, Utc::now());
        let mut alerts = api::Alerts::new();
        alerts.insert("QQQ".into(), api::TickerAlert { alarm: true, periods: Default::default() });
        alerts.insert("SPY".into(), api::TickerAlert { alarm: false, periods: Default::default() });
        let hot = config::HotConfig {
            session_mode: ibkr::SessionMode::RegularOnly,
            alerts, watchlist: vec![], periods: signal::PeriodConfig { groups: vec![] },
            overnight_disabled: Default::default(),
        };
        // QQQ@100 已推 → duplicated；QQQ@200 闹钟开 → unseen；SPY@200 闹钟关 → suppressed
        let out = filter_hits(
            vec![hit("QQQ", "100"), hit("QQQ", "200"), hit("SPY", "200")],
            &st, &hot,
        );
        assert_eq!(out.duplicated.len(), 1);
        assert_eq!(out.duplicated[0].bar_ts, "100");
        assert!(out.unseen.iter().all(|u| u.raw.ticker == "QQQ" && u.raw.bar_ts == "200"));
        assert_eq!(out.unseen.len(), 1);
        assert_eq!(out.suppressed_by_alarm_off.len(), 1);
        assert_eq!(out.suppressed_by_alarm_off[0].ticker, "SPY");
    }
}
