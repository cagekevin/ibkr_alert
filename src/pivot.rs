//! 5ATR 摆动点 + 趋势。Owner：`src/pivot.rs`（AGENTS.md §五）。
//!
//! 逐行翻译自 Python `l2-compute/indicators.py::atr` + `swing_pivots`（第三套实现）。
//! 可信来源 = 16 份 Python 测试向量逐根比对全一致（`agents/公式移植师.md`）。
//! 纯函数：不碰 IO、不碰 ibapi、不碰系统时间。

/// 摆动点方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotKind {
    High,
    Low,
}

/// 一个已确认的 5ATR 摆动点。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pivot {
    pub index: usize,
    pub kind: PivotKind,
    pub price: f64,
    /// 该 pivot 被确认的下标。防未来函数：信号只能用它 `confirm_i <= 当前根`。
    pub confirm_i: usize,
}

/// 趋势状态。等值闭合 → `NotUp`（不高点抬高且低点抬高都算不在）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trend {
    /// 高点抬高且低点抬高。
    Up,
    /// 其余（含等值闭合、下降、数据不足）。
    NotUp,
    /// 缺口或数据缺失导致算不出。
    Unknown,
}

/// Wilder ATR：TR 的 RMA。返回与输入等长，前 n-1 个为 None。Python `indicators.atr`。
/// 长度不齐或 size < n 返回 None（不补 0）。
pub fn atr(highs: &[f64], lows: &[f64], closes: &[f64], n: usize) -> Option<Vec<Option<f64>>> {
    let size = closes.len();
    if size != highs.len() || size != lows.len() || size < n {
        return None;
    }
    let tr: Vec<f64> = (0..size)
        .map(|i| {
            if i == 0 {
                highs[0] - lows[0]
            } else {
                (highs[i] - lows[i])
                    .max((highs[i] - closes[i - 1]).abs())
                    .max((lows[i] - closes[i - 1]).abs())
            }
        })
        .collect();
    let mut out: Vec<Option<f64>> = vec![None; size];
    let mut seed: f64 = tr[..n].iter().sum::<f64>() / n as f64;
    out[n - 1] = Some(seed);
    for i in n..size {
        seed = (seed * (n - 1) as f64 + tr[i]) / n as f64;
        out[i] = Some(seed);
    }
    Some(out)
}

/// 5ATR 单向状态机（dir/ext/confirm）求摆动点。参数顺序与 owner 一致：
/// `highs, lows, closes, n, mult`。
///
/// 长度不等返回 `None`。`n`=ATR 周期（默认 14）、`mult`=确认倍数（默认 5，即 5ATR）。
/// 返回 `[(direction, index, price, confirm_i)]` 对应 Rust [`Pivot`]；
/// direction=1 高点 / -1 低点，confirm_i 是绝对下标（kb/09 N44/N45）。
pub fn swing_pivots(
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    n: usize,
    mult: usize,
) -> Option<Vec<Pivot>> {
    let size = closes.len();
    if size != highs.len() || size != lows.len() || size <= n {
        return None;
    }
    let atr_vals = atr(highs, lows, closes, n)?;
    let mut pivots: Vec<Pivot> = Vec::new();
    let mut direction: i32 = 1;
    let mut ext = highs[0];
    let mut ext_i = 0usize;
    for i in n..size {
        let threshold = mult as f64 * atr_vals[i]?;
        if direction == 1 {
            if highs[i] > ext {
                ext = highs[i];
                ext_i = i;
            } else if ext - lows[i] >= threshold {
                pivots.push(Pivot {
                    index: ext_i,
                    kind: PivotKind::High,
                    price: ext,
                    confirm_i: i,
                });
                direction = -1;
                ext = lows[i];
                ext_i = i;
            }
        } else if lows[i] < ext {
            ext = lows[i];
            ext_i = i;
        } else if highs[i] - ext >= threshold {
            pivots.push(Pivot {
                index: ext_i,
                kind: PivotKind::Low,
                price: ext,
                confirm_i: i,
            });
            direction = 1;
            ext = highs[i];
            ext_i = i;
        }
    }
    Some(pivots)
}

/// 用截至 `as_of`（含）已确认的 pivot 判趋势。
///
/// 只取 `confirm_i <= as_of` 的最近两个高点与两个低点：高点抬高且低点抬高 → `Up`；
/// 等值闭合 → `NotUp`；不足两个 → `Unknown`。
pub fn trend_at(pivots: &[Pivot], as_of: usize) -> Trend {
    let confirmed: Vec<&Pivot> = pivots.iter().filter(|p| p.confirm_i <= as_of).collect();
    let highs: Vec<&Pivot> = confirmed.iter().filter(|p| p.kind == PivotKind::High).copied().collect();
    let lows: Vec<&Pivot> = confirmed.iter().filter(|p| p.kind == PivotKind::Low).copied().collect();
    if highs.len() < 2 || lows.len() < 2 {
        return Trend::Unknown;
    }
    let h2 = highs[highs.len() - 1].price;
    let h1 = highs[highs.len() - 2].price;
    let l2 = lows[lows.len() - 1].price;
    let l1 = lows[lows.len() - 2].price;
    // 等值闭合（>= 含等于）→ 抬高；严格按 HANDOFF「高点抬高且低点抬高，等值闭合算不在」。
    // 注意：这里「等值闭合」指抬高幅度为 0 不算抬高 → 用严格 >。
    if h2 > h1 && l2 > l1 {
        Trend::Up
    } else {
        Trend::NotUp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 契约 1：长度不等 / size<=n 返回 None。
    #[test]
    fn invalid_input_returns_none() {
        assert!(swing_pivots(&[1.0, 2.0], &[1.0], &[1.0, 2.0], 14, 5).is_none());
        let short = vec![1.0; 14];
        assert!(swing_pivots(&short, &short, &short, 14, 5).is_none());
    }

    // 契约 2：逐根比对 Python 测试向量（pivot 序列 direction/index/price/confirm_i）。
    #[test]
    fn matches_python_vectors() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/test_vectors");
        // 全量 16 份（4 票 × 4 周期）。
        for period in ["30m", "60m", "daily", "weekly"] {
            for symbol in ["QQQ", "AAPL", "TSLA", "NVDA"] {
            let path = format!("{dir}/{period}_{symbol}.json");
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("read {path}: {e}"));
            let json: serde_json::Value = serde_json::from_str(&text).unwrap();
            let frames = json["frames"].as_array().unwrap();
            let closes: Vec<f64> = frames.iter().map(|f| f["close"].as_f64().unwrap()).collect();
            let highs: Vec<f64> = frames.iter().map(|f| f["high"].as_f64().unwrap()).collect();
            let lows: Vec<f64> = frames.iter().map(|f| f["low"].as_f64().unwrap()).collect();
            let got = swing_pivots(&highs, &lows, &closes, 14, 5).unwrap();

            // Python 向量把 pivot 挂在对应 index 的 frame.pivots[] 上；还原成完整序列
            // （按 index 排序，与 swing_pivots 返回顺序一致）。
            let mut expected: Vec<(i32, usize, f64, usize)> = Vec::new();
            for f in frames {
                if let Some(list) = f["pivots"].as_array() {
                    for p in list {
                        expected.push((
                            p["direction"].as_i64().unwrap() as i32,
                            f["index"].as_u64().unwrap() as usize,
                            p["price"].as_f64().unwrap(),
                            p["confirm_i"].as_u64().unwrap() as usize,
                        ));
                    }
                }
            }
            assert_eq!(got.len(), expected.len(), "{period}_{symbol}: pivot count");
            for (g, (dir, idx, price, confirm_i)) in got.iter().zip(expected.iter()) {
                let gdir = if g.kind == PivotKind::High { 1 } else { -1 };
                assert_eq!(gdir, *dir, "{period}_{symbol}: pivot direction");
                assert_eq!(g.index, *idx, "{period}_{symbol}: pivot index");
                assert_eq!(g.confirm_i, *confirm_i, "{period}_{symbol}: pivot confirm_i");
                assert!((g.price - *price).abs() <= 1e-9 * price.abs().max(1.0),
                        "{period}_{symbol}: pivot price {} vs {}", g.price, price);
            }
            }
        }
    }

    // 契约 3：趋势判定——构造高低点抬高/等值/下降，验证 Up/NotUp/Unknown。
    #[test]
    fn trend_at_logic() {
        let p = |kind, price, confirm_i| Pivot { index: 0, kind, price, confirm_i };
        let rising = vec![
            p(PivotKind::Low, 10.0, 1), p(PivotKind::High, 20.0, 2),
            p(PivotKind::Low, 11.0, 3), p(PivotKind::High, 22.0, 4),
        ];
        assert_eq!(trend_at(&rising, 10), Trend::Up);
        // 等值闭合（低点相等）→ NotUp
        let equal_low = vec![
            p(PivotKind::Low, 10.0, 1), p(PivotKind::High, 20.0, 2),
            p(PivotKind::Low, 10.0, 3), p(PivotKind::High, 22.0, 4),
        ];
        assert_eq!(trend_at(&equal_low, 10), Trend::NotUp);
        // 未来 pivot 不算（confirm_i > as_of）
        assert_eq!(trend_at(&rising, 2), Trend::Unknown);
    }
}
