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

/// 价格靠近 EMA：|close − EMA(ema_n)| ≤ atr_mult × ATR(atr_n) 的当根为 true。
/// 参数全由调用方（signals.json）传入；ATR 用 `pivot::atr` 同口径（Wilder RMA）。
/// 预热不足返回全 false——bool 命中序列里「没命中」是诚实结果，不填 0 不猜。
pub fn ema_near(
    closes: &[f64], highs: &[f64], lows: &[f64],
    ema_n: usize, atr_n: usize, atr_mult: f64,
) -> Vec<bool> {
    let n = closes.len();
    if n != highs.len() || n != lows.len() || n < ema_n { return vec![false; n]; }
    let e = ema(closes, ema_n);
    let atr = crate::pivot::atr(highs, lows, closes, atr_n).unwrap_or_default();
    (0..n)
        .map(|i| match (e.get(i), atr.get(i)) {
            (Some(v), Some(Some(a))) => (closes[i] - v).abs() <= atr_mult * a,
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
    fn ema_near_short_input_all_false() {
        let v = vec![1.0; 49];
        assert!(ema_near(&v, &v, &v, 50, 14, 1.0).iter().all(|x| !*x));
    }
}
