# 08 · Rust crate `ibapi`

> 覆盖：`ibapi` 的核实过的 API 形态、与本项目的接口、已知坑、版本锁定。
> **核实日期：2026-12-11**
> **核实方式：抓取 docs.rs 的 `ibapi 6.2.0` 与 `6.1.0` 页面原文**（不是记忆、不是二手博客）。

---

## 0. 结论速览（先看这张表）

| 问题 | 结论 | 状态 |
|---|---|---|
| 能设 `orderRef` 吗 | **能**：`Order.order_ref: String`（默认空串）；builder 有 `.order_ref(..)` | **✅ 已核实** |
| 送单前能拿到 orderId 吗 | **不能设，但 `submit()` 返回它**（`Result<i32>`） | **✅ 已核实** |
| 有全局通知流吗 | **有**：`Client::notice_stream()` | **✅ 已核实** |
| 有"链路状态"查询吗 | **有**：`Client::link_state()` → `TwsLink::Up/Lost/Unknown` | **✅ 已核实** |
| 能送单前预览保证金吗 | **能**：`analyze_order(..)` 或 builder 的 `.analyze()` | **✅ 已核实** |
| 有断线自动重订阅吗 | **有**：`Client::resubscribing(..)`（订单流不支持） | **✅ 已核实** |
| 有 5 秒实时 bar 吗 | **有**：`realtime_bars(&contract)`，默认 Trades/Regular | **✅ 已核实** |
| 有快照行情吗 | **有**：`market_data(&contract).snapshot()` | **✅ 已核实** |
| 枚举实名 | `BarSize` / `WhatToShow` / `HistoricalDataBuilder` | **✅ 已核实** |
| 能设 orderId 吗 | **不能**，builder 无 `order_id` setter | **✅ 已核实** |

**S1（幂等键能不能做）已经彻底解决：能做，而且是最干净的方式。**

---

## 1. 版本情况

| 项 | 事实 |
|---|---|
| crate 名 | `ibapi`（unofficial，社区维护） |
| 已核实的版本 | **6.1.0**（部分）、**6.2.0**（本次主要依据） |
| 默认特性 | **async（Tokio）**；blocking 客户端需开 `sync` feature |

**锁版本**：

```toml
[dependencies]
ibapi = "=6.2.0"     # 精确锁定，不用 ^
```

理由：v2 → v6 是重写，API 全变；枚举与方法名在小版本间改过（见 §7）。
**升级等同于改架构**，要重跑 `kb/09` §3 的清单。

---

## 2. 连接（✅ 已核实）

```rust
// 直接连
let client = Client::connect("127.0.0.1:4002", 100).await?;   // (地址, clientId)

// 或构建器
let client = Client::builder()
    .tcp_no_delay(..)                 // 参数名待确认
    .startup_callback(..)             // 握手期消息
    .connect(..)
```

相关方法（均已核实存在）：

| 方法 | 签名 | 说明 |
|---|---|---|
| `connect` | `async fn connect(address: &str, client_id: i32) -> Result<Client, Error>` | |
| `disconnect` | `async fn disconnect(&self)` | 所有订阅 `next()` 返回 `None` |
| `is_connected` | `fn is_connected(&self) -> bool` | |
| `client_id` / `server_version` | 同步 getter | |
| `server_time` / `server_time_millis` | async → `OffsetDateTime` | |
| `connection_time` | `fn -> Option<OffsetDateTime>` | 连接时的网关时钟 |
| **`time_zone`** | `fn time_zone(&self) -> Option<&'static Tz>` | 返回**已注册的 IANA 时区对象** |
| `wait_connected` | `async fn -> Result<(), Error>` | **等重连完成**（S4 相关） |

### 2.1 `time_zone()` 返回什么（S13 相关）

`fn time_zone(&self) -> Option<&'static Tz>` —— 返回的是 **`time_tz` 的 `Tz` 对象**，不是字符串。
`kb/01` §8 里担心的"自定义时区名需要注册别名"，在 6.2 里是 `register_timezone_alias` 这个自由函数，
**必须在 `connect` 之前调用**（文档明确）。

`⚠️ 待验证`：网关实际返回的时区名是否是 IANA 标准名（如 `America/New_York`）。
→ 探针：打印 `time_zone()` 的结果，看是否是预期值。

---

## 3. 通知通道（✅ 已核实 —— 这是 S2 的答案）

```rust
fn notice_stream(&self) -> NoticeStream
```

> 全局 IB 通知订阅（1100/1101/1102 连通性、**2104–2108 farm 状态**等）；
> **每次调用返回独立流**；握手期通知需用 `ClientBuilder::connect_with_notice_stream` 捕获。

**这一条彻底解决了 `PRIM-02` §6.4 的实现方式**：
不必每个订阅点手写 `match Notice`，而是**建一条独立的全局通知流**。

同时还有：

```rust
fn link_state(&self) -> LinkState     // TwsLink::Up / Lost / Unknown（含数据 farm）
```

**这是 `PRIM-02` I10 最理想的输入**：比自己去解析 1100/1102/2104 更可靠。
`PRIM-02` §7.4 的 `LinkState` 可以直接映射到它，而不是自己拼。

**握手期通知的坑**：`Client::connect` 之后才建流，会漏掉连接过程中的 farm 消息。
→ 必须用 `ClientBuilder::connect_with_notice_stream` 才能从握手期就开始捕获。
**这正好印证了 `PRIM-02` §7.1 Step 3"订阅通知通道早于任何业务请求"**，而且比我们想的更严格：
**要早到握手之前。**

---

## 4. 订阅模型（✅ 已核实）

```rust
pub struct Subscription<T: StreamDecoder<T>>;
impl Stream for Subscription<T> {
    type Item = Result<SubscriptionItem<T>, Error>;
}

pub enum SubscriptionItem<T> {
    Data(T),
    Notice(..),     // 非致命通知，流保持开启
}
```

### 4.1 `iter_data()` / `filter_data()` 会丢弃 Notice（✅ 已核实）

文档原文：`filter_data` … 只保留数据项，**把 `Notice` 记录为 `warn!` 日志后丢弃**。

**所以本项目有两种合法用法**：
1. 数据订阅：用 `filter_data()` 拿数据（notice 已被全局流接走，丢弃无害）；
2. **通知：只从 `notice_stream()` 拿**，不从数据流里捞。

**这比原设计更简单**：`PRIM-02` §6.4 从"每个订阅点手写 match"降到"一条全局流"。

### 4.2 取消（✅ 已核实）

```rust
pub async fn cancel(&self)                       // 幂等，返回 ()
pub async fn cancel_and_drain(self, timeout) -> Result<Drained, Error>
```

| 值 | 含义 |
|---|---|
| `Drained::Ended` | TWS 发了 end marker / snapshot end |
| `Drained::Rejected(..)` | 期间收到 TWS 错误 |
| `Drained::Unconfirmed` | 超时或本地已因错误结束 → **应视 id 可能仍活跃** |

**实测结论（crate 文档给出）**：server 225 时**TWS 在 cancel 后仍继续发数据**；
**无 end marker 的流（market data）恒返回 `Unconfirmed`**。

### 4.3 重连自动重订阅（✅ 已核实）

```rust
fn resubscribing(..) -> impl Stream<..>    // 自动重连后重新订阅的包装流
```

**但文档明确：订单流不支持。**

`⚠️ 待验证`：`resubscribing` 对 `realtime_bars` / `market_data` 是否全覆盖、会不会丢配置。
→ 探针：订阅 2 个合约的 bar，拔线 30 秒，看恢复后是否两个都自动回来。

**本项目的立场不变**（`PRIM-02` §7.4）：**即使有自动重订阅，我们仍然手动重订阅一次**——
幂等无害，且能把"订阅是否成功"变成显式的、可观测的一步，而不是依赖库的隐式行为。

---

## 5. 下单（✅ 已核实 —— 这一节解决了 I5）

### 5.1 `Order` 结构体（140 个字段，节选与本项目相关的）

```rust
pub struct Order {
    pub order_id: i32,
    pub action: Action,
    pub total_quantity: f64,          // f64！见 §5.4
    pub order_type: Option<OrderType>,
    pub limit_price: Option<f64>,
    pub tif: TimeInForce,
    pub outside_rth: bool,
    pub transmit: bool,
    pub what_if: bool,
    pub what_if_type: Option<WhatIfType>,
    pub filled_quantity: f64,
    pub perm_id: i64,
    pub account: String,
    // ── 幂等键 ──
    pub order_ref: String,            // ★ 默认空串，不是 Option
    pub conditions: Vec<OrderCondition>,
    ..
}
```

**`order_ref` 文档原文**：
> The order reference. Intended for institutional customers only, although all customers may use it
> to identify the API client that sent the order when multiple API clients are running.

### 5.2 builder 支持的所有相关方法（✅ 已核实）

```rust
pub fn order_ref(self, order_ref: impl Into<String>) -> Self
```

文档明确：**"TWS 会在活动订单、成交回执中原样回传"**。

| 方法 | 存在 | 说明 |
|---|---|---|
| `.order_ref(..)` | ✅ | **幂等键** |
| `.order_id(..)` | ❌ **不存在** | 见 §5.3 |
| `.submit()` | ✅ | `async fn -> Result<i32, Error>`（async 客户端） |
| `.limit(price)` | ✅ | → `limit_price` |
| `.market()` | ✅ | → `limit_price = None` |
| **`.stop(stop_price)`** | ✅ | **本项目用（ADR-033）**："Create a stop order at the specified stop price"；→ `order_type = OrderType::Stop`、`aux_price = stop_price` |
| `.stop_limit(stop, limit)` / `.trailing_stop(..)` / `.market_if_touched(..)` | ✅ | 存在但本期不用（见 PRD 不做清单） |
| `.time_in_force(tif)` / `.day_order()` / `.good_till_canceled()` | ✅ | |
| `.outside_rth()` / `.regular_hours_only()` / `.trading_hours(h)` | ✅ | |
| `.analyze()` | ✅ | **what-if 保证金/佣金测算，返回 `OrderState`** |
| `.bracket()` / `.preset_stop_loss()` / `.preset_profit_taker()` | ✅ | 本项目不用 |

**Typestate**：`OrderBuilder<T, S = Missing, O = Missing>`，方向与订单类型都设了才能 `build()/submit()`。
**编译期强制**——这正是 `PRIM-02` §5.2.2 想要的"参数缺失在编译期报错"。

### 5.3 关于 orderId（✅ 已核实，且是好消息）

> **没有 `order_id` setter。**
> 订单 ID 由客户端在提交阶段自动分配，**作为 `submit()` 的返回值**（`Result<i32>`）。

**这意味着**：
- 不能"先指定 id 再送单"，但
- **能拿到送出来的 id**——`submit().await?` 返回 `i32`。

**本项目的正确做法（重写 `PRIM-02` §7.3）**：

```rust
// 1. 先落盘意图（含 ClientOrderRef），不依赖 orderId
store.append_durable(IntentEvent { ref_: "c:{cond_id}", .. })?;

// 2. 送单，拿回 orderId
let order_id: i32 = client.order(&contract)
    .buy(qty).limit(px)
    .order_ref("c:{cond_id}")        // ← 幂等键
    .outside_rth(false)
    .time_in_force(TimeInForce::Day)
    .submit().await?;

// 3. 记下 orderId（用于会话内对齐）
store.append_durable(OrderSentEvent { ref_: "c:..", order_id })?;
```

**I4 依然成立**：先落盘意图 → 再送单。只是第 1 步写的是"我要买什么"（不依赖 orderId），
第 3 步才补上 orderId。**对账靠 `order_ref`，会话内对齐靠 `order_id`。**

**三级退化方案作废**：首选方案（`order_ref`）直接可用，不需要退化。

### 5.4 记录一个坑：数量与价格是 `f64`

`total_quantity: f64`、`limit_price: Option<f64>`。

**这与 `PRIM-02` ADR-006（禁 f64）冲突。**
处理：core 内部全用 `Decimal`，**只在 `adapter-ibkr` 送单的最后一步转 `f64`**，
并在转换处做 minTick 取整与范围校验（`Decimal → f64` 的精度损失不会影响下单，因为价格已被 quantize）。

### 5.5 前置校验与错误

`submit()` 的错误类型：`Validation`（输入校验失败）、`InvalidArgument`（必需参数缺失）、
`OrderIdInRequestRange`（订单 ID 达到 15 亿上限）。

---

## 6. 行情（✅ 已核实）

### 6.1 三个 builder

| 方法 | 签名 | 说明 |
|---|---|---|
| `realtime_bars` | `fn realtime_bars(&self, contract) -> RealtimeBarsBuilder<'_, Self>` | **5 秒** bar，默认 Trades / Regular |
| `market_data` | `fn market_data(&self, contract) -> MarketDataBuilder<'_, Self>` | Level-1 行情，**`.snapshot()` 切成一次性快照** |
| `tick_by_tick` | `fn tick_by_tick(&self, contract) -> TickByTickBuilder` | 逐笔（本项目不用） |

**`.snapshot()` 的存在 = `PRIM-02` §6.6 的 P2 方案有了直接支持**：
侧边栏用 `market_data(&c).snapshot()`，不占持续 line。（是否占 line 仍需 E1 实测。）

### 6.1.1 `Quote`：价格字段的真相（✅ 已核实，直接决定定价设计）

`ibapi::market_data::realtime::Quote` 的字段（docs.rs 6.2 原文）：

| 字段 | 类型 | 说明 |
|---|---|---|
| `bid` | `Option<f64>` | 最高买价 |
| `ask` | `Option<f64>` | 最低卖价 |
| `last` | `Option<f64>` | 最新成交价 |
| **midpoint** | **不存在** | **`Quote` 里没有这个字段** |

其他相关类型：`TickBidAsk`、`TickLast`、`TickMidpoint`、`TickPrice`、`TickPriceSize`、`QuoteSide`。
（注意：底层 tick 流**有** `TickMidpoint`，但折叠成的 `Quote` 快照**不带** midpoint。）

**这对本项目意味着**：

1. **判定价用 `last`：它是"已发生的一笔成交"，不是现在能买到的价**（`PRIM-02` §5.9）。
2. **成交价用 `ask`（买）/ `bid`（卖）**：这是此刻真能成交的价。
3. **中间价不用**：它不在 `Quote` 里，且不是任何人的报价。
   要用只能自己 `(bid+ask)/2`，但**它仍然不可成交**——所以干脆不算。
4. **`Option<f64>` 的自然语义正好对应三值判定**：`None` → `Unknown` / `NoOppositeQuote`，
   **不许 `.unwrap_or(0.0)`**。

`Quote` 是 `#[non_exhaustive]`，外部 crate 不能用结构体字面量构造，
需用 `Quote::default() + apply()` 或 `Quote::from_ticks()`。

### 6.1.2 最小变动单位（✅ 2026-12-11 官方页结案）

IBKR Campus "Market Price Increment" 官方页把链路讲全了：

| 步骤 | 官方字段 / 方法 | 说明 |
|---|---|---|
| 1 | `ContractDetails.minTick` | **所有交易所/价位上遇到的最小步长**——是下界，**不是当前价位适用的步长** |
| 2 | `ContractDetails.marketRuleIDs` | market rule id 列表，**与 `validExchanges` 同序**；按实际下单交易所取对应 id |
| 3 | `EClient.reqMarketRule(marketRuleId)` | 用上一步的 id 请求 |
| 4 | `EWrapper.marketRule(id, priceIncrements)` | `PriceIncrement[]`，每项带 **`lowEdge`** 与 **`increment`**——按价位分档 |

**架构后果**：PRIM-02 §5.9 已把标量 `min_tick` 改成 **`PriceRule`（分档表）**；
quantize 时先取 `low_edge <= 当前价` 中最大的那档的 `increment`。
**绝不能用 `minTick` 兜底**——它是最细值，在分档合约上会送券商不收的非法价格；
拿不到 marketRule 时用配置里的**偏粗**默认档（美股 0.01）+ UI 标"按默认档位"。

`⚠️ 待验证`（仅 Rust 侧实名）：`market_rule_ids` / `price_increments` / `low_edge` / `increment`
四个变量名需 `cargo doc` 抄一次；协议层字段名已由官方页确认，不会再推。

### 6.2 行情类型切换

```rust
async fn switch_market_data_type(market_data_type: MarketDataType) -> Result<(), Error>
```

**文档明确：重连后客户端会自动重发上次设置。**
（这是少见的"库帮我们处理了"的地方，但不要依赖它做状态判断。）

### 6.3 历史数据

```rust
fn historical_data(&self, contract, bar_size: BarSize) -> HistoricalDataBuilder<'_, Self>
```

**注意：`bar_size` 是 `historical_data` 的第二个参数**，不是 builder 方法。

终端方法：`.fetch()` / `.subscribe()` / `.subscribe_with_updates()`，
范围用 `.duration()` 或 `.between()`。

**`.subscribe_with_updates()` 就是 keep-up-to-date**（`kb/04` §8 里那条"听说过"的功能，确认存在）。

`head_timestamp(contract, what_to_show, trading_hours)` 可以查"最早可用时间"——
`⚠️ 待验证`：能否用它来确认"数据够不够 50 根"。

### 6.4 合约解析（S 相关，✅ 已核实存在）

| 方法 | 说明 |
|---|---|
| `contract_details(&contract)` | `.fetch()` 收全部 / `.subscribe()` 流式 |
| **`matching_symbols(pattern)`** | **股票代码模糊匹配** —— 比 `contract_details` 更适合 `symbol → Contract` |
| `smart_components(bbo_exchange)` | SMART 交易所成分 |

**`matching_symbols` 是 `kb/02` 实现"输入 TSLA 或 tesla 都能找到"的正解**，
不需要自己写模糊匹配。

---

## 7. 账户与持仓（部分核实）

### 7.1 账户摘要

```rust
async fn account_summary(group, tags) -> Result<Subscription<AccountSummaryResult>, Error>
async fn account_summary_snapshots(group, tags, quiet: Duration) -> Result<AccountSummarySnapshots, Error>
```

**`AccountSummaryResult`（✅ 已核实）**：

```rust
pub enum AccountSummaryResult {
    Summary(AccountSummary),
    End,
}
```

文档关键说明：**`End` 只标记初始快照的结束，TWS 之后继续推送的 `Summary` 行后面不再有 `End`。**

**这条对 `PRIM-02` §8.3 对账非常重要**：
- 用 `account_summary` → 只能确定"初始快照收完了"，无法知道某一批更新是否结束；
- 用 **`account_summary_snapshots(group, tags, quiet)`** → 静默期后产出完整快照，
  **这才是对账该用的那个**。

`⚠️ 待验证`：`AccountSummaryTags` 的具体常量名（模块页只说是"命名空间，本身无值"，没列值）。
→ 探针：看 `enum.AccountSummaryTags` 页，或直接拉 `tags = ALL` 打印返回的 tag 名。

### 7.2 持仓

```rust
async fn positions(&self) -> Result<Subscription<PositionUpdate>, Error>
fn positions_multi(&self) -> PositionsMultiBuilder
```

文档明确：**先重放完整持仓，再增量**；可能以 `Error::Notice`（2151 "Positions info is not available yet"）结束。

`❌ 未核实`：`PositionUpdateMessages` 的变体（是否有 end 标记）——docs.rs 该页 404，没拿到。
→ 但**文档说"先重放完整持仓再增量"**，这个行为描述本身已经能支撑"要等一轮完整重放"的设计。

`⚠️ 待验证`：`Position` 结构体字段（`avgCost`、可卖数量）。

### 7.3 PnL（有现成 API）

```rust
fn pnl(account) -> PnlBuilder            // 账户实时日 PnL
fn pnl_single(account, contract_id) -> PnlSingleBuilder   // 单个持仓的 PnL
```

**⚠️ 这条与 `PRIM-02` ADR-022 有冲突**：我们决定"不做当日盈亏"，但库给了现成的 `pnl`。

**ADR-022 的理由仍然成立**（口径不唯一、与 App 对不上时无法判断谁对），
但值得记一笔：**如果将来要显示当日盈亏，应该用 `pnl()` 而不是自己算**。

---

## 8. 订单查询与状态

| 方法 | 说明 |
|---|---|
| `open_orders()` | 本客户端的未成交订单 |
| `all_open_orders()` | **所有客户端**的未成交订单（对账有用） |
| `completed_orders(ApiOnly)` | 已完成订单 |
| `order_update_stream()` | **全局订单更新流（同一时间仅一个）**，含断线 `Gap::Reconnected` 事件 |
| `order_status_stream()` | 另一个流（名字已核实，语义未核实） |
| `next_order_id()` | 取下一个订单 ID（**每次调用消耗一个，递增**） |
| `next_valid_order_id()` | 下一个有效订单 ID |
| `find_order` / `find_order_by_perm_id` | 按 id / permId 查找 |
| `analyze_order(order_id, contract, order)` | what-if，返回 `OrderState` |
| `cancel_order(order_id)` | ✅ **单笔撤单**，收会话内 orderId，返回 `Subscription<CancelOrder>`；结果详见 `05` §7 |
| `cancel_order_with(order_id, &OrderCancel)` | ✅ 同上，可带 manual time / operator id（本项目不用） |
| `global_cancel()` / `global_cancel_with()` | 全局撤单（本项目不用，急停不撤单） |

**`order_update_stream` 的 `Gap::Reconnected` 事件是 I10 的又一个好输入**：
断线重连时它会告诉你"有一条 gap"，正是 `PRIM-02` 里 `Unknown` 状态的触发点。

**`next_order_id()` 每次调用消耗一个** —— 这是个坑：如果你只是"想看下一个 id"，
调用它就已经把 id 用掉了。**要拿 id 用于下单，应该用 `submit()` 的返回值，而不是先 `next_order_id()`。**

---

## 9. 枚举实名（✅ 已核实）

### `BarSize`（22 个变体）

`Sec` `Sec5` `Sec10` `Sec15` `Sec30` `Min` `Min2` `Min3` `Min4` `Min5` `Min10` `Min15` `Min20` `Min30`
`Hour` `Hour2` `Hour3` `Hour4` `Hour8` `Day` `Week` `Month`

`Display`/`Serialize` 用**线缆文本**（如 `"5 mins"`）；`FromStr` 大小写不敏感，也接受变体名（`"MIN5"`）。

### `WhatToShow`（11 个变体，✅ 已核实）

| 变体 | 说明 |
|---|---|
| **`Trades`** | 成交数据，含 OHLC 与成交量 ← **本项目用这个** |
| `MidPoint` | 中间价 |
| `Bid` / `Ask` / `BidAsk` | 买卖价 |
| `AggTrades` | 聚合交易（加密货币，线缆值 `AGGTRADES`） |
| `HistoricalVolatility` | 历史波动率 |
| `OptionImpliedVolatility` | 期权隐含波动率 |
| `FeeRate` | 交易所费率 |
| `Schedule` | 交易时间表 |
| `AdjustedLast` | 拆股调整后价格 |

**另外两个有用的关联函数**（✅ 已核实）：
- `WhatToShow::trades_for(security_type)` → 按证券类型自动选（股票 → `Trades`，加密 → `AggTrades`）；
- `WhatToShow::trades_for_updates(security_type)` → 用于 keep-up-to-date 场景
  （**因为 TWS 拒绝 `AGGTRADES` 配合实时更新，错误 321**）。

**本项目直接用 `WhatToShow::trades_for("STK")`，比自己写 `Trades` 更稳。**

**注意：`kb/04` §3 里我列的 `HISTORICAL_VOLATILITY` / `OPTION_IMPLIED_VOLATILITY` 名字是错的**，
实际是 `HistoricalVolatility` / `OptionImpliedVolatility`（Rust 枚举用 CamelCase）。

---

## 10. 与本项目设计的对照（核实后需要改的地方）

| 原设计 | 核实后 | 结论 |
|---|---|---|
| §7.3 幂等键三级退化 | `order_ref` 直接可用 | **降级方案作废，首选成立** |
| §6.4 每个订阅点手写 match Notice | 有全局 `notice_stream()` | **改走全局流** |
| §7.4 自己解析 1100/1102 拼 LinkState | 有 `link_state()` | **直接用，自己解析只作兜底** |
| §8.3 对账用 `account_summary` | `account_summary` 的 `End` 不代表批次结束 | **改用 `account_summary_snapshots`** |
| §7.3 "先取 next_valid_id 落盘再送单" | 无 `order_id` setter；`submit()` 返回 id | **改为"落盘意图 → submit → 补记 id"** |
| ADR-006 禁 f64 | `Order.total_quantity`/`limit_price` 是 f64 | **只在送单边界转一次** |
| 合约解析要自己模糊匹配 | 有 `matching_symbols()` | **用它** |

---

## 11. 待核实清单（本次没能拿到）

| # | 问题 | 为什么没拿到 | 影响 |
|---|---|---|---|
| 1 | `PositionUpdateMessages` 的变体（是否有 end） | docs.rs 该页 404 | 低——文档已描述"先重放再增量" |
| 2 | `Position` 结构体字段（`avgCost`、可卖） | 未抓该页 | **中**——影响盈亏与分数档分母 |
| 3 | `AccountSummaryTags` 的常量名 | 模块页说"无值命名空间"，未列 | 中——可用 `ALL` 兜底 |
| 4 | `realtime_bars` 是否额外占 line | 需实测 | **中**——影响订阅预算 |
| 5 | `MarketDataBuilder::snapshot()` 是否占 line | 需实测 | 中——同上 |
| 6 | `bar_size` 之后 `.duration()` 的具体取值格式 | 未抓 builder 方法表 | 低 |
| 7 | `resubscribing` 的完整签名 | 未抓 | 低 |
| 8 | 网关时区名是否标准 IANA | 需实测 | 低 |

**这 8 条都不阻塞**：其中 1/6/7 可以"按文档描述做，跑起来再调"；
2/3/4/5 有兜底方案（不显示均价、用 `ALL`、保守算额度）。

---

## 12. 本项目对 crate 的使用约定

1. **只在 `adapter-ibkr` 里 `use ibapi`**（`PRIM-02` I2）。
2. **只用 async 客户端**，不用 blocking。
3. **通知只从 `notice_stream()` 拿**；数据订阅可用 `filter_data()`。
4. **所有历史请求都经过 `RateLimiter` 或 `HistoricalPacer`**。
5. **`Decimal → f64` 只在送单边界发生一次**。
6. **crate 的 `Error` 不穿透到 UI**，在 adapter 层转成 `Fact::PortError` / `Fact::Notice`。
7. **版本 = 6.2.0，精确锁定**；升级走 ADR。
