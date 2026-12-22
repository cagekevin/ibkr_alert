// 前端唯一数据契约 = Rust src/api.rs 的 Snapshot（camelCase 由 serde rename_all 产生）。
// 前端只消费，不另造字段。改字段先改 Rust owner，再同步这里。

export interface SignalCell {
  status: 'none' | 'hit' | 'trend_off' | 'unknown' | 'pending' | 'skip' | 'no_perm';
  count: number;
  time?: string | null;
  difPrev?: number | null;
  difCur?: number | null;
  note?: string | null;
}

export interface TickerRow {
  symbol: string;
  name: string;
  secType: string;
  conId: number | null;
  dailyTrend: boolean | null;
  weeklyTrend: boolean | null;
  price: number | null;
  change: string;
  signals: Record<string, SignalCell>;
  alertStatus: string;
  errorMsg?: string | null;
  lastBarTs?: string | null;
  /** 档3 下该票夜盘数据缺失（不支持夜盘或临时拉不到）；前端据此标注 */
  nightDataMissing?: boolean;
  /** 读取进度：周期 → 根数/状态串（"373 根" / "缺口" / "无权限" / ...） */
  barCounts: Record<string, string>;
  /** 本票最近一次被扫描时刻（北京时间串） */
  updatedAt: string;
}

export interface DiscordMessage {
  id: string;
  ticker: string;
  timeframe: string;
  signalTime: string;
  trendRef: string;
  count: number;
  dedupKey: string;
  status: 'delivered' | 'failed';
  /** 命中规则文案 */
  indicatorLabel: string;
  difChange: string;
  sentAt: string;
}

export interface StateRecord {
  key: string;
  ticker: string;
  tf: string;
  pushedAt: string;
  ttl: string;
}

export interface LogEntry {
  id: number;
  ts: string;
  bucket: 'Fatal' | 'Recoverable' | 'NoData' | 'Warn' | 'Info' | 'Unknown';
  code: string;
  msg: string;
}

/** 周期配置 = Rust signal.rs::PeriodConfig（camelCase 由 serde rename_all 产生） */
/** 一条规则的条件：tag=indicator，参数按指标不同 */
export type SignalCondition =
  | { indicator: 'cd_buy' }
  | { indicator: 'trend_up'; period: string }
  | { indicator: 'ema50_near'; ema_n: number; atr_n: number; atr_mult: number }
  | { indicator: 'macd_cross' };

/** 指标：一条完整判定，内部零件同时命中才算命中 */
export interface Indicator {
  id: string;
  label: string;
  all: SignalCondition[];
}

export interface IndicatorConfig { indicators: Indicator[]; }

export interface PeriodConfig {
  groups: {
    id: string;
    enabled: boolean;
    members: { period: string; enabled: boolean }[];
  }[];
}

export interface Snapshot {
  mode: 'demo' | 'live';
  /** 数据口径档位：regular（日内）/ extended（日内+盘前盘后）/ full（全时段+夜盘） */
  sessionMode: 'regular' | 'extended' | 'full';
  localTime: string;
  /** 引擎每轮 tick 的真实时刻（北京时间），读取进度卡片「最后更新」 */
  lastScanAt: string;
  /** farm 消息最近到达时刻（北京时间），由 notice 写入，不依赖滚动日志 */
  farmMarketAt: string;
  farmHistoricalAt: string;
  connState: string;
  tickers: TickerRow[];
  messages: DiscordMessage[];
  stateRecords: StateRecord[];
  logs: LogEntry[];
  pacingCount: number;
  /** 每票配置：{票: {alarm: 是否推, periods: {组id: [周期]}, indicator_ids: [指标id]}} */
  alerts: Record<string, { alarm: boolean; periods: Record<string, string[]>; indicator_ids: string[] }>;
  /** 当前标的清单 */
  watchlist: string[];
  /** 指标库（signals.json） */
  indicators: IndicatorConfig;
}
