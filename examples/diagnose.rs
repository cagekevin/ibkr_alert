//! 诊断工具：按生产完整链路拉真实 K 线，自己算一遍 CD buy，逐根打印。
//!
//! 用法（在项目根目录）：
//!   cargo run --example diagnose                    # 默认 QQQ 5m 最近 20 根
//!   cargo run --example diagnose -- QQQ 5m 30       # 指定票/周期/根数
//!
//! 出问题先跑这个，拿真实数字说话，不要猜。
//! 拉数链复用 lib.rs 的 pub helper（overnight_window_utc / merge_bars），与生产同一条。

use ibkr_alert_lib::{bars, cd, ibkr, merge_bars, overnight_window_utc};
use ibkr_alert_lib::ibkr::SessionMode;
use chrono_tz::America::New_York;
use time::OffsetDateTime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ticker = args.get(0).map(String::as_str).unwrap_or("QQQ").to_ascii_uppercase();
    let period = args.get(1).map(String::as_str).unwrap_or("5m");
    let tail: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(20);

    let mins = ibkr::period_minutes(period)
        .ok_or_else(|| anyhow::anyhow!("unknown period: {period} (5m/30m/1h/2h/4h/daily/weekly)"))?;

    let cfg = ibkr::Config { host: "127.0.0.1".into(), port: 4002, client_id: 99 };
    let (client, _notices) = ibkr::connect(&cfg).await?;
    ibkr::wait_ready(&client).await?;

    let resolved = ibkr::resolve_contract(&client, &ticker).await?;
    let contract = ibkr::query_contract_for_resolved(&resolved);
    let days = ibkr::warmup_days(period)
        .ok_or_else(|| anyhow::anyhow!("no warmup_days for {period}"))?;

    // 与生产 fetch_live_bars 同一条链：默认窗口 + 档3 隔夜窗口合并 → 时段过滤 → 缺口 → 末根丢弃。
    let mut data = ibkr::fetch_history(&client, &contract, period, days, SessionMode::FullSession, None).await?;
    let window = overnight_window_utc(chrono::Utc::now());
    match ibkr::fetch_history(&client, &contract, period, days, SessionMode::FullSession, Some(window)).await {
        Ok(night) => merge_bars(&mut data, night),
        Err(e) => println!("overnight fetch failed: {e:?}"),
    }
    data.sort_by_key(|b| b.ts_utc.unix_timestamp());
    let filtered = bars::filter_by_session(&data, SessionMode::FullSession, New_York);
    let gaps = bars::find_gaps(&filtered.bars, New_York, mins);
    println!("{ticker} {period}: raw={} filtered={} gaps={}", data.len(), filtered.bars.len(), gaps.len());
    for g in &gaps {
        println!("  gap idx {}->{} missing={}", g.before_index, g.after_index, g.missing_bars);
    }
    let ready = bars::drop_incomplete_last(&filtered.bars, mins, OffsetDateTime::now_utc(), New_York);

    let closes: Vec<f64> = ready.iter().map(|b| b.close).collect();
    let highs: Vec<f64> = ready.iter().map(|b| b.high).collect();
    let lows: Vec<f64> = ready.iter().map(|b| b.low).collect();
    let frames = cd::cd_signals(&closes, &highs, &lows)
        .ok_or_else(|| anyhow::anyhow!("cd_signals length mismatch"))?;

    println!("ready={} (showing last {})", ready.len(), tail);
    println!("bar_ts      ET           北京时间      close     buy");
    let start = ready.len().saturating_sub(tail);
    for i in start..ready.len() {
        let b = &ready[i];
        let et = bars::to_exchange_minute(b.ts_utc, New_York, mins);
        let bj = chrono::DateTime::from_timestamp(b.ts_utc.unix_timestamp(), 0)
            .unwrap().with_timezone(&chrono_tz::Asia::Shanghai);
        println!(
            "{:<11} {}  {}  {:>8.2}  {}",
            b.ts_utc.unix_timestamp(),
            et.format("%m-%d %H:%M"),
            bj.format("%m-%d %H:%M"),
            b.close,
            frames[i].buy,
        );
    }
    Ok(())
}
