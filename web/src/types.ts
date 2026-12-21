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
export interface PeriodConfig {
  groups: {
    id: string;
    trend_ref: string;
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
  connState: string;
  tickers: TickerRow[];
  messages: DiscordMessage[];
  stateRecords: StateRecord[];
  logs: LogEntry[];
  pacingCount: number;
}
