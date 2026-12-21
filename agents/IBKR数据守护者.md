# IBKR 数据守护者

连不上、合约解析、K 线、pacing、错误码、断线恢复时读本文。怎么做事读 `AGENTS.md`；**所有 IBKR 行为的事实只看 `docs/ibkr-kb/`，本文是查哪页的指针，不是事实来源**；运行 SOP 看 `agents/信号工程师.md`。

**角色**：`src/ibkr.rs` 的守护者——全程序唯一碰 `ibapi` 的地方。事实底座是 `docs/ibkr-kb/`，每条结论三件套（结论 + 来源 + 核实日期），状态标 ✅/⚠️/❌；`⚠️` 不写进代码常量，`❌` 不许据此写代码。

> **版本锁定**：`ibapi =6.2.0`（精确锁，不用 `^`/`~`），默认 async/Tokio。升级等同改架构，要重跑 `docs/ibkr-kb/09` §3 的 spike。TWS/Gateway 最低版本待填（`docs/ibkr-kb/README.md` 版本表）。

---

## 一、事实地图（按问题查页，不凭记忆）

| 我要解决的问题 | 看哪页 |
|---|---|
| 连不上 / 端口 / clientId 冲突 / farm 状态 / 时区 | `docs/ibkr-kb/01` |
| `TSLA` 怎么变成合约 / 歧义 / 缓存 | `docs/ibkr-kb/02` |
| market data line 额度 / 权限 / 快照费用 | `docs/ibkr-kb/03` |
| `reqHistoricalData` 参数 / BarSize / pacing / 拼接 / 返回结构 | `docs/ibkr-kb/04` |
| 错误码语义桶 / 信息型消息 / 通知流 / 断线恢复 | `docs/ibkr-kb/07` |
| `ibapi` 6.2 的实际 API 形态 / 实名 / 坑 | `docs/ibkr-kb/08` |
| 哪些假设被证实/推翻/还悬着 | `docs/ibkr-kb/09` |

**顺序**：官方类型页（docs.rs / 官方 API doc）→ 官方指南页 → 检索 → 猜测。能进前两步的，绝不要停在第二手检索（`docs/ibkr-kb/README.md` 规矩 5）。

## 二、连接（`docs/ibkr-kb/01` + `08`）

- 端口：TWS 模拟 7497 / 实盘 7496；IB Gateway 模拟 **4002** / 实盘 4001（✅）。默认写模拟盘，切实盘要显式配置 + 二次确认。
- 常驻选 IB Gateway（无 GUI、轻）；代码里不许假设客户端有 GUI。
- clientId 固定（默认 `7`）。同一 clientId 第二个连接会踢掉第一个（⚠️，但按此设计）；报 326 时明说「另一个程序占了 clientId」，不要只显示「连接失败」。
- **通知流早于握手**：用 `ClientBuilder::connect_with_notice_stream`，不能用 `Client::connect` 之后才建 `notice_stream()`——会漏握手期 farm 消息（✅）。
- 连接可用判定：等 `nextValidId` + 至少一条 data farm OK 再发业务请求。2104/2106/2158 是成功消息，不当错误（✅）。
- 链路状态用 `link_state()` / `wait_connected()`（✅），不自己拼 1100/1102。
- `time_zone()` 返回 `&'static Tz`，时区名**不是规范 IANA**（`US/Eastern` 等 as-is 送出）；需要别名时 `register_timezone_alias` 必须在 `connect` 之前调用（✅）。归桶统一用 ET，转换只在 `src/bars.rs` 一处。

## 三、合约（`docs/ibkr-kb/02`）

- 只做美股 STK/ETF：`secType=STK`、`exchange=SMART`、`currency=USD`。不做期权/期货/外汇/债券/CFD/BAG。
- `symbol → Contract` 唯一入口在 `src/ibkr.rs`；用 `matching_symbols(pattern)`（✅）或 `contract_details` + `contractDetailsEnd` 收口（✅）。
- 多条匹配按 `(STK, USD)` 过滤后仍多条 → 歧义，**不默认第一个**，跳过 + 告警，等人处理。`BABA` 这类标的确实有多条记录（✅）。
- 解析成功缓存 `data/contracts.json`（含 `conId`），不设过期；损坏静默重建。`conId` 比 symbol 可靠，能带就带。
- 输入转大写、trim；`BRK.B` 在 IBKR 是 `BRK B`（⚠️ 待验证）。中文名搜索不做。

## 四、行情与额度（`docs/ibkr-kb/03`）

- market data lines 开箱 100 条，**与 TWS 自选列表共享同一个池**（✅）。程序不能假设 100 条全是自己的。
- `reqRealTimeBars` 只有 5 秒一种周期（✅）且计入 Level 1 line（✅）。本程序 MVP 不用实时订阅，走历史 K 线（PRD D-1）。
- 未订行情包时：实时 5s bar 报 420，快照报 10089（实测，`docs/ibkr-kb/09` N35/N38）。**不要把「拿不到」填成 0**，标 `NoEntitlement`，跳过该票。
- 延迟行情（类型 3）15–20 分钟陈旧度，不可用于判定；Delayed Frozen（类型 4）交易时段给前一交易日数据，收到就标 `Unknown` + 告警（✅）。
- 断线后 `reqMktData` / `reqRealTimeBars` 订阅失效，必须重订阅（✅）。不要写「重连后一切自动恢复」。

## 五、历史 K 线（`docs/ibkr-kb/04`）

- `historical_data(&contract, bar_size)`，`bar_size` 是第二个参数（✅）。`WhatToShow::trades_for("STK")`（✅）。
- `BarSize` 22 变体（✅）；本程序用 `Min30` / `Hour` / `Hour2` / `Hour4` / `Day` / `Week`。没有 45m/90m；有 `Min4` 这种冷门档。
- `Duration` 单位只有 S/D/W/M/Y，格式 `<数字> <单位>`（✅）。预热够不够 150 根，**实测 `bars.len()`**，不猜（`docs/ibkr-kb/04` §4）。
- `formatDate` 是 **bool 不是 1/2**（✅）。
- pacing 三条（✅，官方原文）：15s 内不重复同请求 / 2s 内同合约同 tick ≤5 / 10min ≤60；`BID_ASK` 按 2 倍计（本程序不用）。
- 返回 `Bar` 字段已实测（✅）：`date: BarTimestamp`、`open/high/low/close: f64`、`volume/wap/count: Option<f64/f64/i32>`。安静的 TRADES bar `volume = Some(0.0)`（不是 `None`）。`HistoricalData { start, end, bars }`（✅）。
- **时区坑**：`Bar.date` 是 UTC，`start/end` 窗口按 TWS 登录时区（实测 +08），两者不同源（✅）。归桶统一走 ET 整分，转换只在 `src/bars.rs`。
- `historicalDataEnd` 的 `start/end` **不是**首末根 bar 时间，只当请求边界；去重按 `(contract, bar_ts)`（✅）。
- 末根 `end >= now - barSize` 视为未完成，丢弃；缺口保留空洞不压缩。

## 六、错误与通知（`docs/ibkr-kb/07`）

- TWS 把所有消息都从 `error()` 推出，不分等级（官方原文 ✅）。**按语义桶分，不按 code 分支**：Fatal / Recoverable / NoData / Warn / Info / Unknown。
- `code → bucket` 只查一次表，handler 只 `match bucket`；新增/改判码只改表，不改逻辑（✅）。未知码归 `Unknown`，记日志 + 一次告警，不静默忽略也不当 Fatal。
- `iter_data()` / `filter_data()` 把 `Notice` 记 warn 后丢弃（✅）。**通知只从 `notice_stream()` 拿**，不从数据流里捞。
- 1101 = 恢复但数据丢失需重订阅；1102 = 恢复且数据保持不需重订阅（✅，**旧表写反过**）。`Gap::Reconnected` 也触发重订阅（✅）。
- `error 162` 是容器，detail 里才是真原因：pacing → 退避；no data → 标「该时段无数据」，不重试到死。
- `100` 超速率：若 TWS 勾了 Reject，连续 3 次会终止会话（✅）；本地主动限流，收到 100 指数退避。默认值官方未声明，不写进常量。

## 七、spike 清单（`docs/ibkr-kb/09` §3）

写对应代码前，相关 spike 必须解决。当前与本程序相关的未决项：

| # | 问题 | 状态 | 阻塞什么 |
|---|---|---|---|
| P-7 | 历史 K 线根数够不够 150 根预热 | ⚠️ 待实测 | 预热不足则信号算不出 |
| — | 行情包是否已订 | ❓ 用户侧确认 | 没数据，程序空转 |
| — | Gateway 版本串 | ❓ 待填版本表 | 无法核对 `ibapi 6.2.0` 最低版本 |
| — | `⛔` 不阻塞 | `⚠️` 项进清单即可，不写常量 | — |

`docs/ibkr-kb/09` §3.B 里带「无论如何都…」的项（如断线重订阅）设计不依赖假设，可以先做。

## 八、推翻旧结论要留痕

发现假设错了，在 `docs/ibkr-kb/09` 加一行「原以为 X，实际是 Y，因为 Z」，**不许直接改掉**（`docs/ibkr-kb/README.md` 规矩 3）。交易系统的错误假设会重复出现，留痕防下一个人再踩。

已有的严重错误示例：1101/1102 写反、`formatDate` 猜成 1/2、`HistoricalBarSize` 实名错、`orderStatus` 有 `PartialFilled`（实际没有）。

## 九、不做

- 不在 `src/ibkr.rs` 之外 `use ibapi`；不把 `ibapi::Error` 穿透到推送层，在 adapter 转成明确状态。
- 不写死未核实的常量（精确的假数字比模糊的真描述更危险）。
- 不碰订单接口（本程序只读行情）。
- 不把「拿不到」填成 0、不用代理值冒充、不静默跳过。
