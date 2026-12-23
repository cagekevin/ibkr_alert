// 每票提醒配置树的纯变更：深拷贝 + 清空空节点，不碰 IPC、不碰 React 状态。
import type { Snapshot } from './types';

export type Alerts = Snapshot['alerts'];

const clone = (a: Alerts): Alerts => JSON.parse(JSON.stringify(a)) as Alerts;

/** 切换某票某组某周期下某个指标的订阅；返回新树与切换方向。 */
export function toggleIndicatorIn(
  alerts: Alerts,
  ticker: string,
  groupId: string,
  period: string,
  indicatorId: string,
): { next: Alerts; turningOn: boolean } {
  const next = clone(alerts);
  const entry = next[ticker] ?? { alarm: false, periods: {} };
  const groups = { ...entry.periods };
  const ps = { ...(groups[groupId] ?? {}) };
  const ids = [...(ps[period] ?? [])];
  const turningOn = !ids.includes(indicatorId);
  if (turningOn) {
    ids.push(indicatorId);
  } else {
    const i = ids.indexOf(indicatorId);
    if (i >= 0) ids.splice(i, 1);
  }
  if (ids.length === 0) delete ps[period];
  else ps[period] = ids;
  if (Object.keys(ps).length === 0) delete groups[groupId];
  else groups[groupId] = ps;
  entry.periods = groups;
  if (entry.alarm === false && Object.keys(groups).length === 0) delete next[ticker];
  else next[ticker] = entry;
  return { next, turningOn };
}

/** 切换某票 Discord 闹钟总开关；返回新树与切换方向。 */
export function toggleAlarmIn(alerts: Alerts, ticker: string): { next: Alerts; turningOn: boolean } {
  const next = clone(alerts);
  const entry = next[ticker] ?? { alarm: false, periods: {} };
  entry.alarm = !entry.alarm;
  const turningOn = entry.alarm;
  next[ticker] = entry;
  return { next, turningOn };
}
