//! CD buy 状态机。Owner：`src/cd.rs`（AGENTS.md §五）。
//!
//! 逐行翻译自 Python `l2-compute/indicators.py::cd_signals`（公式的第三套实现）。
//! 可信来源 = 16 份 Python 测试向量逐根比对全一致（`agents/公式移植师.md`）。
//! 纯函数：不碰 IO、不碰 ibapi、不碰系统时间。
//!
//! Python 参数顺序 `cd_signals(closes, highs, lows)`——closes 在前（kb/09 N43）。

/// 单根 bar 的 CD 中间态与结果。字段对齐 Python 测试向量：D/A/M/cdBuy/cdSell。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CdFrame {
    /// D = EMA(close,12) − EMA(close,26)，即 DIF。
    pub d: f64,
    /// A = EMA(D,9)，信号线 DEA。
    pub a: f64,
    /// M = (D − A) × 2，MACD 能量柱。
    pub m: f64,
    /// 该根是否出现 CD buy（跌势衰竭第一根）。
    pub buy: bool,
    /// 该根是否出现 CD sell（涨势衰竭第一根，向量里有，本程序不用但导出供比对）。
    pub sell: bool,
}

/// EMA：首值取第一个样本（通达信口径，Python `indicators.ema`）。
fn ema(values: &[f64], n: usize) -> Vec<f64> {
    if values.is_empty() {
        return Vec::new();
    }
    let k = 2.0 / (n + 1) as f64;
    let mut out = Vec::with_capacity(values.len());
    out.push(values[0]);
    for &v in &values[1..] {
        out.push(v * k + out[out.len() - 1] * (1.0 - k));
    }
    out
}

/// BARSLAST：距上次条件成立的根数；从未成立返回大数（视为无穷）。Python `_barslast`。
fn bars_last(cond: &[bool]) -> Vec<i32> {
    let mut out = Vec::with_capacity(cond.len());
    let mut last: i32 = -1;
    for (i, &c) in cond.iter().enumerate() {
        if c {
            last = i as i32;
        }
        out.push(if last >= 0 { i as i32 - last } else { 1_000_000 });
    }
    out
}

/// REF(arr, N)：N 逐根变化时的动态偏移。越界返回 None。Python `_ref_dyn`。
fn ref_dyn(arr: &[Option<f64>], offsets: &[i32]) -> Vec<Option<f64>> {
    (0..arr.len())
        .map(|i| {
            let o = offsets[i];
            if (o as i64) < 100_000 && i as i64 - o as i64 >= 0 {
                arr[(i as i64 - o as i64) as usize]
            } else {
                None
            }
        })
        .collect()
}

/// HHV：N 根内最高，N 逐根变化。Python `_hhv`。
fn hhv(arr: &[f64], n_arr: &[i32]) -> Vec<Option<f64>> {
    (0..arr.len())
        .map(|i| {
            let n = n_arr[i];
            if n >= 100_000 {
                None
            } else {
                let start = (i as i64 - n as i64 + 1).max(0) as usize;
                Some(arr[start..=i].iter().copied().fold(f64::NEG_INFINITY, f64::max))
            }
        })
        .collect()
}

/// LLV：N 根内最低，N 逐根变化。Python `_llv`。
fn llv(arr: &[f64], n_arr: &[i32]) -> Vec<Option<f64>> {
    (0..arr.len())
        .map(|i| {
            let n = n_arr[i];
            if n >= 100_000 {
                None
            } else {
                let start = (i as i64 - n as i64 + 1).max(0) as usize;
                Some(arr[start..=i].iter().copied().fold(f64::INFINITY, f64::min))
            }
        })
        .collect()
}

/// CD buy/sell 序列。参数顺序与 owner 一致：`closes, highs, lows`。
///
/// 与 Python `indicators.cd_signals` 逐行对齐：EMA 首值取第一样本；
/// `n < 30` 返回全 false（Python 同样短路）。长度不等返回 `None`。
pub fn cd_signals(closes: &[f64], highs: &[f64], lows: &[f64]) -> Option<Vec<CdFrame>> {
    let n = closes.len();
    if n != highs.len() || n != lows.len() {
        return None;
    }
    if n < 30 {
        return Some(vec![CdFrame::default(); n]);
    }
    let _ = highs;
    let _ = lows;

    let e12 = ema(closes, 12);
    let e26 = ema(closes, 26);
    let d: Vec<f64> = e12.iter().zip(e26.iter()).map(|(a, b)| a - b).collect();
    let a = ema(&d, 9);
    let m: Vec<f64> = d.iter().zip(a.iter()).map(|(x, y)| (x - y) * 2.0).collect();

    // Mprev = [None] + M[:-1]; Dprev = [None] + D[:-1]
    let mut mprev: Vec<Option<f64>> = Vec::with_capacity(n);
    mprev.push(None);
    mprev.extend(m[..n - 1].iter().copied().map(Some));
    let mut dprev: Vec<Option<f64>> = Vec::with_capacity(n);
    dprev.push(None);
    dprev.extend(d[..n - 1].iter().copied().map(Some));

    // cond_n1 = i>0 and Mprev[i]>=0 and M[i]<0 ; cond_mm1 = i>0 and Mprev[i]<=0 and M[i]>0
    let cond_n1: Vec<bool> = (0..n)
        .map(|i| i > 0 && mprev[i].is_some_and(|x| x >= 0.0) && m[i] < 0.0)
        .collect();
    let cond_mm1: Vec<bool> = (0..n)
        .map(|i| i > 0 && mprev[i].is_some_and(|x| x <= 0.0) && m[i] > 0.0)
        .collect();

    // N1p1 = barslast(cond_n1)+1 ; MM1p1 = barslast(cond_mm1)+1
    let n1p1: Vec<i32> = bars_last(&cond_n1).iter().map(|x| x + 1).collect();
    let mm1p1: Vec<i32> = bars_last(&cond_mm1).iter().map(|x| x + 1).collect();

    let cc1 = llv(closes, &n1p1);
    let difl1 = llv(&d, &n1p1);
    let ch1 = hhv(closes, &mm1p1);
    let difh1 = hhv(&d, &mm1p1);

    let cc2 = ref_dyn(&cc1, &mm1p1);
    let cc3 = ref_dyn(&cc2, &mm1p1);
    let difl2 = ref_dyn(&difl1, &mm1p1);
    let difl3 = ref_dyn(&difl2, &mm1p1);
    let ch2 = ref_dyn(&ch1, &n1p1);
    let ch3 = ref_dyn(&ch2, &n1p1);
    let difh2 = ref_dyn(&difh1, &n1p1);
    let difh3 = ref_dyn(&difh2, &n1p1);

    // ---- 抄底 ----
    let aaa: Vec<bool> = (0..n)
        .map(|i| {
            let (Some(c1), Some(c2), Some(l1), Some(l2), Some(mp)) =
                (cc1[i], cc2[i], difl1[i], difl2[i], mprev[i])
            else {
                return false;
            };
            c1 < c2 && l1 > l2 && mp < 0.0 && d[i] < 0.0
        })
        .collect();
    let bbb: Vec<bool> = (0..n)
        .map(|i| {
            let (Some(c1), Some(c3), Some(l1), Some(l2), Some(l3), Some(mp)) =
                (cc1[i], cc3[i], difl1[i], difl2[i], difl3[i], mprev[i])
            else {
                return false;
            };
            c1 < c3 && l1 < l2 && l1 > l3 && mp < 0.0 && d[i] < 0.0
        })
        .collect();
    let ccc: Vec<bool> = (0..n).map(|i| (aaa[i] || bbb[i]) && d[i] < 0.0).collect();

    let mut cccprev = vec![false];
    cccprev.extend_from_slice(&ccc[..n - 1]);
    let jjj: Vec<bool> = (0..n)
        .map(|i| cccprev[i] && dprev[i].is_some_and(|dp| dp.abs() >= d[i].abs() * 1.01))
        .collect();
    let mut jjjprev = vec![false];
    jjjprev.extend_from_slice(&jjj[..n - 1]);
    let buy: Vec<bool> = (0..n).map(|i| !jjjprev[i] && jjj[i]).collect();

    // ---- 卖出 ----
    let zjdbl: Vec<bool> = (0..n)
        .map(|i| {
            let (Some(h1), Some(h2), Some(l1), Some(l2), Some(mp)) =
                (ch1[i], ch2[i], difh1[i], difh2[i], mprev[i])
            else {
                return false;
            };
            h1 > h2 && l1 < l2 && mp > 0.0 && d[i] > 0.0
        })
        .collect();
    let gxdbl: Vec<bool> = (0..n)
        .map(|i| {
            let (Some(h1), Some(h3), Some(l1), Some(l2), Some(l3), Some(mp)) =
                (ch1[i], ch3[i], difh1[i], difh2[i], difh3[i], mprev[i])
            else {
                return false;
            };
            h1 > h3 && l1 > l2 && l1 < l3 && mp > 0.0 && d[i] > 0.0
        })
        .collect();
    let dbbl: Vec<bool> = (0..n).map(|i| (zjdbl[i] || gxdbl[i]) && d[i] > 0.0).collect();

    let mut dbblprev = vec![false];
    dbblprev.extend_from_slice(&dbbl[..n - 1]);
    let dbjg: Vec<bool> = (0..n)
        .map(|i| dbblprev[i] && dprev[i].is_some_and(|dp| dp >= d[i] * 1.01))
        .collect();
    let mut dbjgprev = vec![false];
    dbjgprev.extend_from_slice(&dbjg[..n - 1]);
    let sell: Vec<bool> = (0..n).map(|i| !dbjgprev[i] && dbjg[i]).collect();

    Some(
        (0..n)
            .map(|i| CdFrame {
                d: d[i],
                a: a[i],
                m: m[i],
                buy: buy[i],
                sell: sell[i],
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // 契约 1：长度不等返回 None（不静默截断）。
    #[test]
    fn length_mismatch_returns_none() {
        assert!(cd_signals(&[1.0, 2.0], &[1.0], &[1.0, 2.0]).is_none());
    }

    // 契约 2：n<30 全 false（与 Python 短路一致）。
    #[test]
    fn short_input_all_false() {
        let v = vec![1.0; 29];
        let r = cd_signals(&v, &v, &v).unwrap();
        assert_eq!(r.len(), 29);
        assert!(r.iter().all(|f| !f.buy && !f.sell));
    }

    // 契约 3：逐根比对 Python 测试向量——这是第三套实现唯一可信来源。
    // 比对 4 个周期 × 1 只票；D/A/M 用相对误差，buy/sell 布尔精确。
    #[test]
    fn matches_python_vectors() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/test_vectors");
        // 全量 16 份（4 票 × 4 周期），不是只测一只票。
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
            let got = cd_signals(&closes, &highs, &lows).unwrap();
            assert_eq!(got.len(), frames.len(), "{period}: length");

            let mut mismatch_d = 0;
            let mut mismatch_a = 0;
            let mut mismatch_m = 0;
            let mut mismatch_buy = 0;
            let mut mismatch_sell = 0;
            for (g, f) in got.iter().zip(frames.iter()) {
                let close_enough = |x: f64, y: f64| (x - y).abs() <= 1e-9 * y.abs().max(1.0);
                if !close_enough(g.d, f["D"].as_f64().unwrap()) { mismatch_d += 1; }
                if !close_enough(g.a, f["A"].as_f64().unwrap()) { mismatch_a += 1; }
                if !close_enough(g.m, f["M"].as_f64().unwrap()) { mismatch_m += 1; }
                if g.buy != f["cdBuy"].as_bool().unwrap() { mismatch_buy += 1; }
                if g.sell != f["cdSell"].as_bool().unwrap() { mismatch_sell += 1; }
            }
            assert_eq!((mismatch_d, mismatch_a, mismatch_m, mismatch_buy, mismatch_sell),
                       (0, 0, 0, 0, 0),
                       "{period}_{symbol}: D/A/M/buy/sell mismatches");
            }
        }
    }
}
