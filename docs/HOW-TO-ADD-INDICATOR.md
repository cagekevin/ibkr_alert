# 如何新增或删除一个内置指标（给后续 AI）

> 指标是**代码内置**的，不是用户配置。用户只能在「盘中监控」每只票的周期格子里选/删指标（`config/alerts.json` 的 `periods[组][周期]` 列表），不能新建或改参数。
>
> **唯一入口：`src/signal.rs::builtin_indicators()`。** 一条指标 = `id` + `label` + `trend_period` + `hit` 判定函数，四者写在同一个 `Indicator` 字面量里。加/删指标只改这一处，不碰前端、不碰 `lib.rs`、不新增配置文件。

## 一、加一条指标

在 `builtin_indicators()` 的 `indicators: vec![...]` 里加一条：

```rust
Indicator {
    id: "macd_cross".into(), label: "MACD 金叉".into(),
    trend_period: None, // 或 Some("daily".into())：需要参照某周期趋势时填
    hit: |cd, i, trend| i > 0
        && cd.get(i - 1).is_some_and(|p| p.d < p.a)
        && cd.get(i).is_some_and(|c| c.d >= c.a),
},
```

- `hit` 签名固定 `fn(&[CdFrame], usize, Trend) -> bool`：`cd` 是本周期已算好的 CD 序列，`i` 是本根下标，`trend` 是 `trend_period` 指定周期的趋势（调用方按 ET 日期对齐后传入，拉不到则 `Trend::Unknown`）。
- `trend_period` 同时是拉数周期的唯一来源（`trend_periods()` 从所有指标收集去重），不需要另改拉数层。
- `id` 规则：小写蛇形、全局唯一、见名知意；`label` 是推送标题和前端展示名。
- 公式若需纯函数，写在 `src/cd.rs` / `src/pivot.rs`（算数层），`hit` 里只组合调用，不碰 IO、不碰系统时间。

完事——判定、拉数周期、前端下拉都由这一条数据驱动，前端 `Indicator` 只收 `id`/`label`（`trend_period`/`hit` 不序列化），无需同步改任何其他文件。

## 二、删一条指标

从 `builtin_indicators()` 删掉那一条即可。引用它的旧 `config/alerts.json` 条目会自然失效（不报错，只是不再判定）；`data/state.json` 里的历史推送记录如需清空，单独清空该文件（程序重启后生效）。

## 三、改完验证

```bash
cargo test --quiet                       # 全绿，含 16 份向量比对
npm run build --prefix web               # 前端类型同步
.\packaging\build.ps1                    # 出包（exe 被占用时先关掉程序）
```

## 四、不要做的事

- **不要**新增 `Condition` 枚举或「内部零件」层——指标就是自带判定的一条，拆成零件会逼出多处同步分支。
- **不要**新增 `signals.json` 或任何指标配置文件；**不要**加 `set_indicators` 之类的 IPC command。
- **不要**把 `hit` / `trend_period` 暴露给前端——前端只消费 `id` 与 `label`。
- **不要**在 `src/lib.rs` 里按指标 id 或零件分支——判定入口只有 `ind.hit(...)` 一处。
