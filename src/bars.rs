//! Bar 归桶、缺口、时区、时段过滤。Owner（AGENTS.md §五）：本文件是 bar 语义唯一处。
//!
//! 纯函数：不碰 IO、不碰 ibapi、不碰系统时间。`ibkr.rs` 在 adapter 边界把
//! ibapi 的 Bar 转成这里的 [`Bar`]，之后算数层只用本结构。
//!
//! 已核实的 IBKR 事实（docs/ibkr-kb/04 §6）：
//! - `Bar.date` 是 UTC，`HistoricalData.start/end` 窗口按 TWS 登录时区——两者不同源。
//! - 归桶统一用交易所时区 ET（America/New_York，有夏令时）的整分，转换只在本文件发生。
//! - 缺口保留空洞不压缩；指标遇缺口 → `Unknown`，不填 0。

use chrono::{NaiveDate, Timelike};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use time::OffsetDateTime;

use crate::ibkr::SessionMode;

/// 与券商无关的 bar 结构。adapter 边界转换后，算数层只认这个。
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// 在原始序列中的下标。缺口不压缩，下标即位置。
    pub index: usize,
    /// UTC 时间戳（IBKR 的 Bar.date 实测是 UTC）。
    pub ts_utc: OffsetDateTime,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: Option<f64>,
}

/// 缺口标记：按 ET 整分归桶后，两个相邻 bar 之间缺了几根。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gap {
    pub before_index: usize,
    pub after_index: usize,
    pub missing_bars: usize,
}

/// 时段过滤结果：保留的 bar + 档3 夜盘缺失标记。
#[derive(Debug, Clone, PartialEq)]
pub struct SessionResult {
    pub bars: Vec<Bar>,
    /// 档3（FullSession）请求了夜盘但数据里一根夜盘 bar 都没有 → true（报缺，不假装拿到）。
    pub night_data_missing: bool,
}

/// 把 UTC 时间戳（time crate）转成 ET（chrono_tz）的整分，向下取整到 period_minutes。
///
/// 转换只在这一处发生，别处不许自己对 `ts_utc` 做时区运算。
/// time::OffsetDateTime → chrono::DateTime<Utc> 用 UNIX 秒桥接（两库类型不同源）。
pub fn to_exchange_minute(ts_utc: OffsetDateTime, tz: Tz, period_minutes: u32) -> DateTime<Tz> {
    let unix = ts_utc.unix_timestamp();
    let utc = DateTime::<Utc>::from_timestamp(unix, 0).expect("valid unix timestamp");
    let local = utc.with_timezone(&tz);
    let minute = (local.minute() / period_minutes as u32) * period_minutes as u32;
    local
        .with_minute(minute)
        .expect("minute 0..59")
        .with_second(0)
        .expect("second 0")
        .with_nanosecond(0)
        .expect("nanosecond 0")
}

/// ET 本地时间（小时:分钟）落在哪个时段。用交易所时区判断，不受 TWS 登录时区影响。
fn et_hour_minute(ts_utc: OffsetDateTime, tz: Tz) -> (u32, u32) {
    let unix = ts_utc.unix_timestamp();
    let local = DateTime::<Utc>::from_timestamp(unix, 0)
        .expect("valid unix timestamp")
        .with_timezone(&tz);
    (local.hour(), local.minute())
}

/// 把 IBKR 日线/周线的纯日期（time::Date）转成 UTC 时刻，供 adapter 构造 Bar。
///
/// 用该日期的 **ET 正午**（不是午夜）转 UTC：ET 午夜在夏令时切换附近可能与相邻日
/// 混淆，正午稳定。`et_date()` 再按 ET 解释能还原回同一天。时区逻辑只在 bars.rs。
pub fn trading_date_to_utc(date: time::Date, tz: Tz) -> OffsetDateTime {
    let naive = NaiveDate::from_ymd_opt(
        date.year(),
        date.month() as u32,
        date.day() as u32,
    )
    .expect("valid IBKR date");
    let et_noon = naive.and_hms_opt(12, 0, 0)
        .expect("noon")
        .and_local_timezone(tz)
        .earliest()
        .expect("ET noon exists");
    let unix = et_noon.timestamp();
    OffsetDateTime::from_unix_timestamp(unix).expect("valid unix timestamp")
}

/// 取 bar 的 ET 交易日（跨周期对齐用）。转换只在本文件发生。
///
/// 隔夜段（ET 小时 ≥20）归到次日交易日——IBKR 官方把晚间 session 算作下一交易日，
/// 与 GLOBEX 同口径（kb/09 N48c，用户 2026-12-21 拍板）。这样整段隔夜 bar 不会被
/// 劈成两天，回补窗口「当交易日」也无需开例外。日内/盘前/盘后（小时 <20）归自然日。
pub fn et_date(ts_utc: OffsetDateTime, tz: Tz) -> NaiveDate {
    let unix = ts_utc.unix_timestamp();
    let local = DateTime::<Utc>::from_timestamp(unix, 0)
        .expect("valid unix timestamp")
        .with_timezone(&tz);
    if local.hour() >= 20 {
        local.date_naive() + chrono::Duration::days(1)
    } else {
        local.date_naive()
    }
}

/// 按口径三档过滤 bar，并检测档3 夜盘是否拿到。
///
/// 时段（ET，kb/09 N46-N49）：
/// - 档1 `RegularOnly`：仅 09:30–16:00（RTH）。
/// - 档2 `RegularExtended`：04:00–20:00（盘前 + 日内 + 盘后）。
/// - 档3 `FullSession`：全时段（含隔夜 20:00–03:50）。API 层 useRTH=false 若没返回
///   20:00–03:50 的 bar，标记 `night_data_missing=true` 报缺，不填 0、不假装拿到。
///
/// 边界：bar 的 ET 时间戳落在 [start, end) 内保留（结束整点不含，避免跨段重复）。
pub fn filter_by_session(bars: &[Bar], mode: SessionMode, tz: Tz) -> SessionResult {
    let mut kept = Vec::new();
    let mut night_seen = false;
    for b in bars {
        let (h, m) = et_hour_minute(b.ts_utc, tz);
        let hm = h * 100 + m; // 0930 → 930, 2000 → 2000
        let keep = match mode {
            SessionMode::RegularOnly => (930..1600).contains(&hm),
            SessionMode::RegularExtended => (400..2000).contains(&hm),
            SessionMode::FullSession => {
                if (2000..2400).contains(&hm) || hm < 350 {
                    night_seen = true;
                }
                true
            }
        };
        if keep {
            kept.push(b.clone());
        }
    }
    SessionResult {
        bars: kept,
        night_data_missing: mode == SessionMode::FullSession && !night_seen,
    }
}

/// 两 bar 之间是否跨过「已知市场空窗」（非数据缺口，不算 gap）。
///
/// 近 23 小时交易只有两处真实空窗（kb/09 N48d，实测）：
/// - ET 20:00–21:00：隔夜历史 feed 实际从 21:00 出 bar；
/// - ET 03:50–04:00：隔夜收 → 盘前开的 10 分钟。
/// 判定看「前一根在空窗前、后一根在空窗后」，与周期无关（5m/30m/1h 通用）。
fn crosses_market_break(a_hm: u32, b_hm: u32) -> bool {
    let before_overnight_start = (1900..2000).contains(&a_hm) && (2100..2400).contains(&b_hm);
    let before_premarket = a_hm < 400 && (350..400).contains(&a_hm) && b_hm >= 400;
    before_overnight_start || before_premarket
}


/// 检测相邻 bar 之间的缺口。缺口保留空洞，不压缩。
///
/// 输入已按 ET 整分归桶并排序；返回每个缺口的位置与缺失根数。
/// 只在同一自然日内算缺口（跨日/周末不算）；已知市场空窗（20:00–21:00、03:50–04:00）
/// 是市场真实间隙、非数据缺失，排除在缺口之外（kb/09 N48d）。
pub fn find_gaps(bars: &[Bar], tz: Tz, period_minutes: u32) -> Vec<Gap> {
    let mut out = Vec::new();
    for w in bars.windows(2) {
        let a = to_exchange_minute(w[0].ts_utc, tz, period_minutes);
        let b = to_exchange_minute(w[1].ts_utc, tz, period_minutes);
        if a.date_naive() != b.date_naive() {
            continue; // 跨自然日不算缺口（隔夜 23:55→00:00 是连续交易）
        }
        let a_hm = a.hour() * 100 + a.minute();
        let b_hm = b.hour() * 100 + b.minute();
        if crosses_market_break(a_hm, b_hm) {
            continue; // 已知市场空窗，非数据缺口
        }
        let step = (b.timestamp() - a.timestamp()) / 60;
        let expected = period_minutes as i64;
        if step > expected {
            out.push(Gap {
                before_index: w[0].index,
                after_index: w[1].index,
                missing_bars: (step / expected - 1) as usize,
            });
        }
    }
    out
}

/// 历史末根若 `end >= now - bar_size` 视为未完成，丢弃。
///
/// `now_utc` 由调用方传入（不读系统时间，保持纯函数）。
pub fn drop_incomplete_last(
    bars: &[Bar],
    period_minutes: u32,
    now_utc: OffsetDateTime,
    tz: Tz,
) -> Vec<Bar> {
    let Some(last) = bars.last() else {
        return Vec::new();
    };
    let last_bar = to_exchange_minute(last.ts_utc, tz, period_minutes);
    let now_local = DateTime::<Utc>::from_timestamp(now_utc.unix_timestamp(), 0)
        .expect("valid unix timestamp")
        .with_timezone(&tz);
    if now_local.timestamp() - last_bar.timestamp() < period_minutes as i64 {
        bars[..bars.len() - 1].to_vec()
    } else {
        bars.to_vec()
    }
}

/// 昨夜隔夜窗口（UTC）：ET 昨天 20:00 → 今天 03:50。档3 显式 between 用（N48b）。
/// 用当前 UTC 时刻取 ET 日期；ET 20:00 归次日交易日，但窗口边界按自然时刻算。
pub fn overnight_window_utc(now_utc: DateTime<Utc>) -> (OffsetDateTime, OffsetDateTime) {
    use chrono::{Datelike, TimeZone};
    use chrono_tz::America::New_York;
    let et_today = now_utc.with_timezone(&New_York).date_naive();
    let to_utc = |date: NaiveDate, h: u32, m: u32| -> OffsetDateTime {
        let dt = New_York.with_ymd_and_hms(date.year(), date.month(), date.day(), h, m, 0).earliest()
            .expect("valid ET overnight boundary");
        OffsetDateTime::from_unix_timestamp(dt.timestamp()).expect("valid unix ts")
    };
    (to_utc(et_today - chrono::Duration::days(1), 20, 0), to_utc(et_today, 3, 50))
}

/// 合并隔夜 bar 到已拉序列：按 ts_utc 去重（默认窗口段优先），不做填充/压缩。
pub fn merge_bars(dst: &mut Vec<Bar>, src: Vec<Bar>) {
    let seen: std::collections::HashSet<i64> = dst.iter().map(|b| b.ts_utc.unix_timestamp()).collect();
    for b in src {
        if seen.contains(&b.ts_utc.unix_timestamp()) {
            continue;
        }
        dst.push(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::America::New_York;

    fn bar(index: usize, utc: &str) -> Bar {
        // utc 形如 "2026-12-21T15:30:00Z"（15:30 UTC = 10:30 ET 冬令时）
        let t = OffsetDateTime::parse(utc, &time::format_description::well_known::Rfc3339).unwrap();
        Bar { index, ts_utc: t, open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: None }
    }

    #[test]
    fn regular_only_filters_extended_hours() {
        // 冬令时 ET = UTC-5。09:30 ET = 14:30 UTC；16:00 ET = 21:00 UTC。
        let bars = vec![
            bar(0, "2026-12-21T13:00:00Z"), // 08:00 ET 盘前 → 档1 排除
            bar(1, "2026-12-21T15:00:00Z"), // 10:00 ET 日内 → 留
            bar(2, "2026-12-21T21:30:00Z"), // 16:30 ET 盘后 → 档1 排除
        ];
        let r = filter_by_session(&bars, SessionMode::RegularOnly, New_York);
        assert_eq!(r.bars.len(), 1);
        assert_eq!(r.bars[0].index, 1);
        assert!(!r.night_data_missing);
    }

    #[test]
    fn extended_keeps_pre_post() {
        let bars = vec![
            bar(0, "2026-12-21T09:30:00Z"), // 04:30 ET 盘前 → 档2 留
            bar(1, "2026-12-21T15:00:00Z"), // 10:00 ET 日内 → 留
            bar(2, "2026-12-21T20:30:00Z"), // 15:30 ET → 留
        ];
        let r = filter_by_session(&bars, SessionMode::RegularExtended, New_York);
        assert_eq!(r.bars.len(), 3);
    }

    #[test]
    fn full_session_reports_missing_night() {
        let bars = vec![bar(0, "2026-12-21T15:00:00Z")]; // 只有日内，无夜盘
        let r = filter_by_session(&bars, SessionMode::FullSession, New_York);
        assert!(r.night_data_missing, "档3 没拿到夜盘必须报缺");
        // 有夜盘 bar（01:00 ET = 06:00 UTC）→ 不报缺
        let with_night = vec![
            bar(0, "2026-12-21T06:00:00Z"), // 01:00 ET 夜盘
            bar(1, "2026-12-21T15:00:00Z"),
        ];
        let r2 = filter_by_session(&with_night, SessionMode::FullSession, New_York);
        assert!(!r2.night_data_missing);
    }

    #[test]
    fn gaps_not_compressed() {
        // 30m bar：10:00 ET 与 11:00 ET 之间缺一根（10:30）
        let bars = vec![
            bar(0, "2026-12-21T15:00:00Z"), // 10:00 ET
            bar(1, "2026-12-21T16:00:00Z"), // 11:00 ET
        ];
        let gaps = find_gaps(&bars, New_York, 30);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].missing_bars, 1);
    }

    #[test]
    fn exchange_minute_rounds_down() {
        // 15:41 UTC = 10:41 ET，30m 归桶 → 10:30 ET
        let t = bar(0, "2026-12-21T15:41:00Z").ts_utc;
        let bucket = to_exchange_minute(t, New_York, 30);
        assert_eq!(bucket.hour(), 10);
        assert_eq!(bucket.minute(), 30);
    }

    fn known_market_breaks_are_not_gaps() {
        // 冬令时 ET=UTC-5。20:00–21:00 空窗：19:55 ET → 21:00 ET 不算缺口
        let b = vec![
            bar(0, "2026-12-21T00:55:00Z"), // 19:55 ET
            bar(1, "2026-12-21T02:00:00Z"), // 21:00 ET
        ];
        assert!(find_gaps(&b, New_York, 5).is_empty());
        // 03:50–04:00 空窗：03:50 ET → 04:00 ET 不算缺口
        let b2 = vec![
            bar(0, "2026-12-21T08:50:00Z"), // 03:50 ET
            bar(1, "2026-12-21T09:00:00Z"), // 04:00 ET
        ];
        assert!(find_gaps(&b2, New_York, 5).is_empty());
        // 对照：同 session 内真缺一根仍要报（10:00 → 10:10，5m 缺一根）
        let b3 = vec![
            bar(0, "2026-12-21T15:00:00Z"), // 10:00 ET
            bar(1, "2026-12-21T15:10:00Z"), // 10:10 ET
        ];
        assert_eq!(find_gaps(&b3, New_York, 5).len(), 1);
    }

    #[test]
    fn overnight_bar_maps_to_ending_trading_day() {
        use chrono::NaiveDate;
        // 冬令时 ET=UTC-5。ET 21:00 = UTC 02:00（次日 02:00Z）
        let t = bar(0, "2026-12-21T02:00:00Z").ts_utc; // ET 12/20 21:00
        assert_eq!(et_date(t, New_York), NaiveDate::from_ymd_opt(2026, 12, 21).unwrap());
        // ET 03:50 = UTC 08:50（当天）→ 归 12/21
        let t2 = bar(0, "2026-12-21T08:50:00Z").ts_utc;
        assert_eq!(et_date(t2, New_York), NaiveDate::from_ymd_opt(2026, 12, 21).unwrap());
        // 日内 ET 10:00 = UTC 15:00 → 归当天 12/21
        let t3 = bar(0, "2026-12-21T15:00:00Z").ts_utc;
        assert_eq!(et_date(t3, New_York), NaiveDate::from_ymd_opt(2026, 12, 21).unwrap());
    }
}
