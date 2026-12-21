#!/usr/bin/env python3
"""导出 Python 测试向量，供 Rust 公式移植逐根比对（agents/公式移植师.md）。

唯一公式来源 = 仓库 l2-compute/indicators.py 的 owner 函数（ema / cd_signals /
swing_pivots）。本脚本**只调用、不重写公式**——重算一遍就成第二套实现了。

用法（在 ibkr-alert 项目根跑）：
    python3 tools/export_vectors.py
    python3 tools/export_vectors.py --symbols QQQ,AAPL --periods 30m,daily

输出：test_vectors/<period>_<symbol>.json，每根 bar 一组逐根字段：
    index, time_key, close/high/low, D, A, M, cdBuy, pivots[]（含 confirm_i）

前置：本地 kline 在 ../im/l1-base/data/kline/<period>/US.<SYMBOL>.json
（公式移植的输入是本地合并数据；IBKR 非合并数据只用于盘中 alert，不用于验证基准）。
"""
import argparse
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
REPO = HERE.parent / "im"  # /Users/kevin/Documents/Project/im
INDICATORS = REPO / "l2-compute"
KLINE = REPO / "l1-base" / "data" / "kline"
OUT = HERE / "test_vectors"

sys.path.insert(0, str(INDICATORS))
import indicators  # noqa: E402  (owner 公式，唯一来源)

PERIODS = ("30m", "60m", "daily", "weekly")
DEFAULT_SYMBOLS = ("QQQ", "AAPL", "TSLA", "NVDA")


def vector_for(period: str, symbol: str) -> dict:
    path = KLINE / period / f"US.{symbol}.json"
    data = json.loads(path.read_text(encoding="utf-8"))
    bars = data["bars"]
    closes = [b["close"] for b in bars]
    highs = [b["high"] for b in bars]
    lows = [b["low"] for b in bars]

    # --- owner 公式：只调用，不重写 ---
    # 注意真实签名：cd_signals(closes, highs, lows)；swing_pivots(highs, lows, closes, n, mult)
    cd = indicators.cd_signals(closes, highs, lows)
    pivots = indicators.swing_pivots(highs, lows, closes, n=14, mult=5)
    # D/A/M 用 owner 的 ema 算（cd_signals 不返回中间态，这里不重写公式，只是
    # 把同一份 EMA 定义单独调出来给 Rust 逐根比对，见公式移植师.md §三）
    D = [a - b for a, b in zip(indicators.ema(closes, 12), indicators.ema(closes, 26))]
    A = indicators.ema(D, 9)
    M = [(d - a) * 2 for d, a in zip(D, A)]

    # confirm_i 是绝对下标；转成"每根的 pivot 列表"便于 Rust 按 as_of 对齐
    pivots_by_i = {}
    for direction, idx, price, confirm_i in pivots:
        pivots_by_i.setdefault(idx, []).append({
            "direction": direction,  # 1 高点 / -1 低点
            "price": price,
            "confirm_i": confirm_i,
        })

    frames = []
    for i, b in enumerate(bars):
        frames.append({
            "index": i,
            "time_key": b.get("time_key"),
            "date": b.get("date"),
            "close": closes[i],
            "high": highs[i],
            "low": lows[i],
            "D": D[i],
            "A": A[i],
            "M": M[i],
            "cdBuy": cd["buy"][i],
            "cdSell": cd["sell"][i],
            "pivots": pivots_by_i.get(i, []),
        })

    return {
        "symbol": symbol,
        "period": period,
        "source": "im/l2-compute/indicators.py (ema/cd_signals/swing_pivots)",
        "kline": f"im/l1-base/data/kline/{period}/US.{symbol}.json",
        "conventions": {
            "cd_signals_args": "closes, highs, lows",
            "swing_pivots_args": "highs, lows, closes, n=14, mult=5",
            "pivot_direction": "1=high, -1=low",
            "confirm_i": "absolute bar index; valid when confirm_i <= as_of",
        },
        "count": len(frames),
        "cdBuy_count": sum(1 for f in frames if f["cdBuy"]),
        "pivot_count": len(pivots),
        "frames": frames,
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--symbols", default=",".join(DEFAULT_SYMBOLS))
    ap.add_argument("--periods", default=",".join(PERIODS))
    args = ap.parse_args()
    symbols = [s.strip() for s in args.symbols.split(",") if s.strip()]
    periods = [p.strip() for p in args.periods.split(",") if p.strip()]

    OUT.mkdir(parents=True, exist_ok=True)
    exported = []
    for period in periods:
        for symbol in symbols:
            v = vector_for(period, symbol)
            dest = OUT / f"{period}_{symbol}.json"
            dest.write_text(json.dumps(v, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
            exported.append((dest.name, v["count"], v["cdBuy_count"], v["pivot_count"]))
            print(f"[ok] {dest.name}: {v['count']} bars, {v['cdBuy_count']} cdBuy, {v['pivot_count']} pivots")

    print(f"\n导出 {len(exported)} 份到 {OUT}")


if __name__ == "__main__":
    main()
