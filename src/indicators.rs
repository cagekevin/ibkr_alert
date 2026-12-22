//! 扩展指标（CD / pivot 之外）。Owner：`src/indicators.rs`（AGENTS.md §五：算数层纯函数）。
//! 纯函数：不碰 IO、不碰 ibapi、不碰系统时间；公式与 Python `indicators.py` 同口径。

/// EMA：首值取第一样本（通达信口径，与 Python `indicators.ema` 一致）。
pub fn ema(values: &[f64], n: usize) -> Vec<f64> {
    if values.is_empty() { return Vec::new(); }
    let k = 2.0 / (n + 1) as f64;
    let mut out = Vec::with_capacity(values.len());
    out.push(values[0]);
    for &v in &values[1..] {
        out.push(v * k + out[out.len() - 1] * (1.0 - k));
    }
    out
}

/// 价格靠近 EMA50：|close − EMA50| ≤ atr_mult × ATR(n=14) 的当根为 true。
/// ATR 用 `bars::atr` 同口径（Wilder RMA）；预热不足返回全 false（算不出 ≠ 没有，但此处
/// 是 bool 命中序列，预热不足自然不出命中，不填 0 也不猜）。
pub fn ema50_near(closes: &[f64], highs: &[f64], lows: &[f64], atr_mult: f64) -> Vec<bool> {
    let n = closes.len();
    if n != highs.len() || n != lows.len() || n < 50 { return vec![false; n]; }
    let e50 = ema(closes, 50);
    let atr = crate::pivot::atr(highs, lows, closes, 14).unwrap_or_default();
    (0..n)
        .map(|i| match (e50.get(i), atr.get(i)) {
            (Some(e), Some(Some(a))) => (closes[i] - e).abs() <= atr_mult * a,
            _ => false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ema_matches_python_seed() {
        let v = [1.0, 2.0, 3.0, 4.0];
        let e = ema(&v, 3);
        assert_eq!(e[0], 1.0); // 首值 = 第一样本
        let k = 2.0 / 4.0;
        assert!((e[1] - (2.0 * k + 1.0 * (1.0 - k))).abs() < 1e-12);
    }

    #[test]
    fn ema50_near_short_input_all_false() {
        let v = vec![1.0; 49];
        assert!(ema50_near(&v, &v, &v, 1.0).iter().all(|x| !*x));
    }
}
