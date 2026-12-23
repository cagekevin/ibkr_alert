// 展示层纯常量与格式化函数：无状态、无 IPC、无 JSX。
import type { DiscordMessage } from './types';

export const SESSION_MODES = [
  { id: 'regular', label: '档1 日内' },
  { id: 'extended', label: '档2 盘前盘后' },
  { id: 'full', label: '档3 全时段' },
] as const;

const PERIOD_LABEL: Record<string, string> = {
  '5m': '5分',
  '30m': '30分',
  '1h': '1时',
  '2h': '2时',
  '4h': '4时',
  daily: '日线',
  weekly: '周线',
};
export const periodLabel = (p: string) => PERIOD_LABEL[p] ?? p;

export const LOG_BUCKETS = ['全部', 'Fatal', 'Recoverable', 'NoData', 'Warn', 'Info', 'Unknown'] as const;

export const connMeta: Record<string, { label: string; dot: string; cls: string }> = {
  connected: {
    label: '已连接',
    dot: 'bg-emerald-400',
    cls: 'text-emerald-300 border-emerald-500/30 bg-emerald-500/10',
  },
  connecting: {
    label: '连接中…',
    dot: 'bg-amber-400 animate-pulse',
    cls: 'text-amber-300 border-amber-500/30 bg-amber-500/10',
  },
  failed: {
    label: '引擎未就绪',
    dot: 'bg-rose-400',
    cls: 'text-rose-300 border-rose-500/30 bg-rose-500/10',
  },
};

export const bucketBadgeCls: Record<string, string> = {
  Fatal: 'text-rose-300 bg-rose-500/15 border-rose-500/30',
  Recoverable: 'text-amber-300 bg-amber-500/15 border-amber-500/30',
  NoData: 'text-slate-300 bg-slate-500/15 border-slate-500/30',
  Warn: 'text-amber-200 bg-amber-500/10 border-amber-500/25',
  Info: 'text-sky-300 bg-sky-500/10 border-sky-500/25',
  Unknown: 'text-gray-400 bg-gray-500/10 border-gray-500/25',
};

export const bjDate = (d: Date) =>
  new Intl.DateTimeFormat('en-CA', {
    timeZone: 'Asia/Shanghai',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(d);

export const farmTime = (at: string): string => (at ? at.slice(11, 19) : '--:--:--');

/** 把推送消息按北京日期分组，供告警列表与今日计数共用一份派生。 */
export function groupAlertsByDay(messages: DiscordMessage[]) {
  const byDay = new Map<string, DiscordMessage[]>();
  for (const m of messages) {
    const day = m.signalTime.slice(0, 10);
    const arr = byDay.get(day) ?? [];
    arr.push(m);
    byDay.set(day, arr);
  }
  return byDay;
}
