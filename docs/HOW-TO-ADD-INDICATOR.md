# 如何新增一个内置指标（给后续 AI）

> 指标是**代码内置**的，不是用户配置。用户只能在「盘中监控」每只票的周期格子里选/删指标（`config/alerts.json` 的 `periods[组][周期]` 列表），不能新建或改参数。
> 新增指标 = 改代码 + 加测试 + 重新出包，**不新增配置文件**。

## 一、先理解三层结构

| 层 | 名字 | 落点 | 谁能改 |
|---|---|---|---|
| 原子零件 | `Condition` | `src/signal.rs` 的 enum：`CdBuy` / `MacdCross` / `TrendUp{period}` / `Ema50Near{...}` | 只有 AI 加代码 |
| 内置指标 | `Indicator{id,label,all}` | `src/signal.rs::builtin_indicators()` 里的一条 | 只有 AI 加代码 |
| 每票选中 | `periods[组][周期] = [指标id]` | `config/alerts.json` | 用户（前端选/删） |

一条**指标** = 若干**零件**的 AND 组合，对外就是一个可勾选的提醒项。同一周期挂多个指标 = 分别出信号（各自判定、各自去重、各自推送）。

## 二、加一个指标的两条路

### 路 A：只用现有零件（最常见，只改一处）

适用：新指标 = 现有零件的不同组合或不同参数（如「EMA20 靠近」）。

1. 打开 `src/signal.rs::builtin_indicators()`，在 `indicators: vec![...]` 里加一条：
   ```rust
   Indicator {
       id: "ema20_near".into(), label: "EMA20 靠近".into(),
       all: vec![Condition::Ema50Near { ema_n: 20, atr_n: 14, atr_mult: 1.0 }],
   }
   ```
2. **id 规则**：小写蛇形、全局唯一、见名知意；`label` 是推送标题和前端展示名。
3. 完事——判定链（`indicator_hit` / `trend_periods` / 前端下拉）都是数据驱动，自动包含新指标。

> 注意：现有零件 `Ema50Near` 只是名字带 50，参数实际自由（`ema_n/atr_n/atr_mult`），改参数即可当 EMA20 用，不用新增零件。

### 路 B：需要新零件（改公式，多处）

适用：代码里还没有的公式（如 RSI 超卖、均线金叉）。按依赖顺序改：

1. **写纯函数**：在 `src/indicators.rs`（或 `src/cd.rs`）实现新公式，输入 `&[Bar]` 或已算好的序列，输出命中序列 `Vec<bool>`。
   - 纯函数：不碰 IO、不读系统时间、不写状态。
   - 公式必须能在 16 份测试向量上验证（`src/lib.rs` 的 `scan_period_replay` 路径）。
2. **加 `Condition` 变体**（`src/signal.rs`）：
   ```rust
   RsiOversold { period: usize, threshold: f64 },
   ```
   - 参数只放数值，不放任意 JSON 结构（零正则、结构优先）。
3. **加 `indicator_hit` 分支**（`src/signal.rs`）：从调用方预计算好的序列里取值，不在这里算公式。若新零件依赖预计算（像 `ema_near`），参照 `lib.rs::scan_group_live` 的 `ema_cache` 写法加一个按参数去重的局部预计算表。
4. **加 `builtin_indicators()` 一条**：照路 A。
5. **如需新拉数周期**：若新零件用 `TrendUp{period}` 的周期，`trend_periods()` 自动收集；若是独立周期，需确认 `needed_pairs` 已覆盖该周期（否则会缺 bars）。
6. **加单测**：在 `src/signal.rs` 的 `#[cfg(test)]` 里加一条命中/不命中测试（参照 `macd_cross_hit_on_dif_crossing_dea`）；公式本身在 `src/indicators.rs` 的测试里加向量验证。

## 三、改完必须验证

```bash
cargo test --quiet                       # 全绿，含 16 份向量比对
npm run build --prefix web               # 前端类型同步（Snapshot.indicators 自动带新指标）
.\packaging\build.ps1                    # 出包（exe 被占用时先关掉程序）
```

真机还要核：新指标出现在前端下拉里、选中后命中能推、推送标题是 `label`。

## 四、不要做的事

- **不要**新增 `signals.json` 或任何指标配置文件——指标是代码内置，用户不拥有它。
- **不要**加 `set_indicators` 之类的 IPC command——用户不能改指标定义。
- **不要**把参数暴露到前端让用户填——参数固定在 `builtin_indicators()` 里；要新参数就加一条内置指标（路 A）。
- **不要**在同一周期用「AND 多个指标」模拟组合——那应该是一条指标内部放多个零件（路 A）。

## 五、id 迁移注意

指标 id 存进 `config/alerts.json` 的字符串里。改 id 或删指标 = 所有引用它的票失效（不报错，只是不再判定）。加新指标不影响别人；删旧指标前先搜 `config/alerts.json` 有没有引用。
