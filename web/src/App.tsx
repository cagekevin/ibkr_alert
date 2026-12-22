import { useEffect, useMemo, useState } from 'react';
import {
  Clock,
  AlertTriangle,
  X,
  AlertOctagon,
  Settings2,
  Save,
  RotateCcw as ReloadIcon,
  CheckCircle2,
  WifiOff,
  Terminal,
  ChevronDown,
  Activity,
  Bell,
  Plus,
  RefreshCw,
} from 'lucide-react';
import { useSnapshot } from './useSnapshot';
import { usePeriodConfig } from './usePeriodConfig';
import { useTouchedDraft } from './useTouchedDraft';
import type { Snapshot, TickerRow, DiscordMessage, PeriodConfig } from './types';
import { invoke } from '@tauri-apps/api/core';

const SESSION_MODES = [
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
const periodLabel = (p: string) => PERIOD_LABEL[p] ?? p;

const LOG_BUCKETS = ['全部', 'Fatal', 'Recoverable', 'NoData', 'Warn', 'Info', 'Unknown'] as const;

const connMeta: Record<string, { label: string; dot: string; cls: string }> = {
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

const bucketBadgeCls: Record<string, string> = {
  Fatal: 'text-rose-300 bg-rose-500/15 border-rose-500/30',
  Recoverable: 'text-amber-300 bg-amber-500/15 border-amber-500/30',
  NoData: 'text-slate-300 bg-slate-500/15 border-slate-500/30',
  Warn: 'text-amber-200 bg-amber-500/10 border-amber-500/25',
  Info: 'text-sky-300 bg-sky-500/10 border-sky-500/25',
  Unknown: 'text-gray-400 bg-gray-500/10 border-gray-500/25',
};

const bjDate = (d: Date) =>
  new Intl.DateTimeFormat('en-CA', {
    timeZone: 'Asia/Shanghai',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(d);

function farmTime(at: string): string {
  return at ? at.slice(11, 19) : '--:--:--';
}

export default function App() {
  const { data, error } = useSnapshot();
  const periodCfg = usePeriodConfig();
  const [cfgDraft, setCfgDraft] = useState<PeriodConfig | null>(null);
  const [selected, setSelected] = useState<TickerRow | null>(null);
  const [logFilter, setLogFilter] = useState<string>('全部');
  const [toast, setToast] = useState<{ msg: string; tone: 'ok' | 'err' } | null>(null);
  const [sessionMode, setSessionMode] = useState<string | null>(null);
  const [clock, setClock] = useState('');
  const [historyOpen, setHistoryOpen] = useState(false);
  const [expandedGroups, setExpandedGroups] = useState<Set<string>>(new Set());
  const [activeTab, setActiveTab] = useState<'monitor' | 'logs' | 'config'>('monitor');
  const { draft: alerts, edit: editAlerts } = useTouchedDraft(
    data?.alerts,
    {} as Record<string, { alarm: boolean; periods: Record<string, Record<string, string[]>> }>
  );
  const { draft: watchlist, edit: editWatchlist } = useTouchedDraft(data?.watchlist, [] as string[]);
  const [newTicker, setNewTicker] = useState('');
  const [retrying, setRetrying] = useState(false);

  const notify = (msg: string, tone: 'ok' | 'err' = 'ok') => setToast({ msg, tone });

  const refreshSessionMode = () =>
    invoke<string>('get_session_mode')
      .then(setSessionMode)
      .catch(() => {});

  useEffect(() => {
    refreshSessionMode();
  }, []);

  useEffect(() => {
    const tick = () =>
      setClock(
        new Intl.DateTimeFormat('zh-CN', {
          timeZone: 'Asia/Shanghai',
          hour: '2-digit',
          minute: '2-digit',
          second: '2-digit',
          hour12: false,
        }).format(new Date())
      );
    tick();
    const t = window.setInterval(tick, 1000);
    return () => window.clearInterval(t);
  }, []);

  useEffect(() => {
    if (periodCfg.config) setCfgDraft(JSON.parse(JSON.stringify(periodCfg.config)));
  }, [periodCfg.config]);

  useEffect(() => {
    if (!toast) return;
    const t = window.setTimeout(() => setToast(null), 3000);
    return () => window.clearTimeout(t);
  }, [toast]);

  useEffect(() => {
    if (data && data.connState !== 'failed') setRetrying(false);
  }, [data?.connState]);

  useEffect(() => {
    if (!selected) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setSelected(null);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [selected]);

  const configDirty = useMemo(() => {
    if (!cfgDraft || !periodCfg.config) return false;
    return JSON.stringify(cfgDraft) !== JSON.stringify(periodCfg.config);
  }, [cfgDraft, periodCfg.config]);

  const toggleIndicator = async (ticker: string, groupId: string, period: string, indicatorId: string) => {
    const prev = alerts;
    const next = JSON.parse(JSON.stringify(alerts)) as typeof alerts;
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

    editAlerts(next);
    try {
      await invoke('set_alerts', { alerts: next });
      notify(`${ticker} · ${periodLabel(period)} · ${indicatorId} 已${turningOn ? '添加' : '移除'}`);
    } catch (e) {
      editAlerts(prev);
      notify(`保存失败: ${e instanceof Error ? e.message : String(e)}`, 'err');
    }
  };

  if (!data) {
    return (
      <div className="min-h-screen bg-[#090C12] text-slate-300 flex items-center justify-center font-mono text-sm p-6">
        <div className="max-w-sm w-full rounded-xl border border-slate-800 bg-[#0F1420] p-6 text-center space-y-3 shadow-2xl">
          <div className="flex items-center justify-center gap-2 text-rose-400">
            <WifiOff className="w-5 h-5" />
            <span className="font-semibold">连不上信号引擎</span>
          </div>
          <p className="text-slate-500 text-xs break-all">{error ?? '正在等待快照推送…'}</p>
        </div>
      </div>
    );
  }

  const snap: Snapshot = data;
  const cm = connMeta[snap.connState] ?? connMeta.failed;
  const cfg = periodCfg.config;
  const cols =
    cfg?.groups.flatMap((g) => g.members.map((m) => ({ group: g.id, period: m.period, enabled: m.enabled }))) ?? [];

  const byDay = new Map<string, DiscordMessage[]>();
  for (const m of snap.messages) {
    const day = m.signalTime.slice(0, 10);
    const arr = byDay.get(day) ?? [];
    arr.push(m);
    byDay.set(day, arr);
  }
  const days = [...byDay.keys()].sort((a, b) => b.localeCompare(a));
  const today = bjDate(new Date());
  const yesterday = bjDate(new Date(Date.now() - 86400000));
  const recentDays = days.filter((d) => d === today || d === yesterday);
  const historyDays = days.filter((d) => d !== today && d !== yesterday);
  const historyCount = historyDays.reduce((n, d) => n + byDay.get(d)!.length, 0);

  const todayAlertCount = byDay.get(today)?.length ?? 0;
  const activeAlarmCount = Object.values(alerts).filter((a) => a?.alarm).length;
  const failedPushCount = snap.tickers.filter((t) => t.alertStatus === 'push_failed').length;

  const toggleAlarm = async (ticker: string) => {
    const prev = alerts;
    const next = JSON.parse(JSON.stringify(alerts)) as typeof alerts;
    const entry = next[ticker] ?? { alarm: false, periods: {} };
    entry.alarm = !entry.alarm;
    const turningOn = entry.alarm;
    next[ticker] = entry;
    editAlerts(next);
    try {
      await invoke('set_alerts', { alerts: next });
      notify(`${ticker} Discord 闹钟已${turningOn ? '开启' : '关闭'}`);
    } catch (e) {
      editAlerts(prev);
      notify(`保存失败: ${e instanceof Error ? e.message : String(e)}`, 'err');
    }
  };

  const saveWatchlist = async (next: string[]) => {
    const prev = watchlist;
    editWatchlist(next);
    try {
      await invoke('set_watchlist', { watchlist: next });
      notify('标的清单已更新 · 下一轮扫描生效');
    } catch (e) {
      editWatchlist(prev);
      notify(`保存失败: ${e instanceof Error ? e.message : String(e)}`, 'err');
    }
  };

  const addTicker = () => {
    const t = newTicker.trim().toUpperCase();
    if (!t) return;
    if (watchlist.some((w) => w.toUpperCase() === t)) {
      notify(`${t} 已在监控清单中`, 'err');
      return;
    }
    setNewTicker('');
    saveWatchlist([...watchlist, t]);
  };

  const removeTicker = (t: string) => saveWatchlist(watchlist.filter((w) => w !== t));

  const filteredLogs =
    logFilter === '全部' ? snap.logs : snap.logs.filter((l) => l.bucket === logFilter);

  // 同票+周期+指标 合成一组：折叠态显示次数/时间跨度/迷你时间轴，展开态按小时列时刻。
  const groupKey = (m: DiscordMessage) => `${m.ticker}|${m.timeframe}|${m.indicatorLabel}`;
  const minuteOf = (s: string) => {
    const h = Number(s.slice(11, 13));
    const mi = Number(s.slice(14, 16));
    return h * 60 + mi;
  };
  const renderSignalGroup = (key: string, items: DiscordMessage[]) => {
    const sorted = items.slice().sort((a, b) => a.signalTime.localeCompare(b.signalTime));
    const first = sorted[0];
    const last = sorted[sorted.length - 1];
    const failCount = sorted.filter((m) => m.status === 'failed').length;
    const open = expandedGroups.has(key);
    const span = Math.max(1, minuteOf(last.signalTime) - minuteOf(first.signalTime));
    const minute = (m: DiscordMessage) => minuteOf(m.signalTime);
    const byHour = new Map<number, DiscordMessage[]>();
    for (const m of sorted) {
      const h = Number(m.signalTime.slice(11, 13));
      const arr = byHour.get(h) ?? [];
      arr.push(m);
      byHour.set(h, arr);
    }
    const hours = [...byHour.entries()].sort(([a], [b]) => b - a);
    return (
      <div key={key} className="border-b border-slate-800/60 last:border-b-0">
        <button
          type="button"
          onClick={() => setExpandedGroups((prev) => {
            const next = new Set(prev);
            if (next.has(key)) next.delete(key); else next.add(key);
            return next;
          })}
          className="w-full px-3.5 py-2 text-left hover:bg-slate-800/40 transition"
        >
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs font-mono tabular-nums">
            <span className="font-semibold text-white">{last.ticker}</span>
            <span className="px-1.5 py-0.5 rounded bg-sky-500/10 text-sky-300 text-[10px]">{periodLabel(last.timeframe)}</span>
            <span className={failCount ? 'text-rose-300' : 'text-emerald-300'}>{last.indicatorLabel}</span>
            <span className="text-slate-400">×{sorted.length}</span>
            <span className="text-slate-500 text-[11px]">{first.signalTime.slice(11, 16)} → {last.signalTime.slice(11, 16)}</span>
            {failCount > 0 && <span className="text-rose-300 text-[10px]">失败 {failCount}</span>}
            <span className={`ml-auto text-slate-500 transition-transform ${open ? 'rotate-180' : ''}`}>▾</span>
          </div>
          <div className="mt-1.5 relative h-2 ml-0.5">
            <span className="absolute left-0 right-0 top-1/2 h-px bg-slate-700/70" />
            {sorted.map((m, i) => (
              <span
                key={m.id + i}
                title={`${m.signalTime.slice(11, 16)} ${m.status === 'failed' ? '推送失败' : ''}`}
                className={`absolute top-1/2 w-1.5 h-1.5 rounded-full -translate-y-1/2 -translate-x-1/2 ${
                  m.status === 'failed' ? 'bg-rose-400' : 'bg-emerald-400/80'
                }`}
                style={{ left: `${((minute(m) - minuteOf(first.signalTime)) / span) * 100}%` }}
              />
            ))}
          </div>
        </button>
        {open && (
          <div className="px-3.5 pb-2 space-y-1 bg-[#090C12]/50">
            {hours.map(([h, ms]) => (
              <div key={h} className="flex items-start gap-2 text-[11px] font-mono tabular-nums">
                <span className="text-slate-500 shrink-0 w-12">{String(h).padStart(2, '0')} 时 · {ms.length} 次</span>
                <span className="flex flex-wrap gap-1.5">
                  {ms.map((m, i) => (
                    <span key={m.id + i} className={m.status === 'failed' ? 'text-rose-300' : 'text-slate-300'}>
                      {m.signalTime.slice(14, 16)}{m.status === 'failed' ? '!' : ''}
                    </span>
                  ))}
                </span>
              </div>
            ))}
          </div>
        )}
      </div>
    );
  };

  const alertGroup = (day: string) => {
    const groups = new Map<string, DiscordMessage[]>();
    for (const m of byDay.get(day)!) {
      const k = groupKey(m);
      const arr = groups.get(k) ?? [];
      arr.push(m);
      groups.set(k, arr);
    }
    const keys = [...groups.keys()].sort((a, b) => {
      const la = groups.get(a)![groups.get(a)!.length - 1].signalTime;
      const lb = groups.get(b)![groups.get(b)!.length - 1].signalTime;
      return lb.localeCompare(la);
    });
    const msgCount = byDay.get(day)!.length;
    return (
      <div key={day}>
        <div className="px-3.5 py-1 text-[10px] font-mono tabular-nums text-slate-400 bg-[#090C12]/80 border-y border-slate-800/80 flex items-center justify-between">
          <span>{day}</span>
          <span>{msgCount} 条 · {keys.length} 组信号</span>
        </div>
        <div>
          {keys.map((k) => renderSignalGroup(k, groups.get(k)!))}
        </div>
      </div>
    );
  };

  return (
    <div className="h-screen flex flex-col bg-[#090C12] text-slate-200 font-sans overflow-hidden select-none">
      {toast && (
        <div
          className={`fixed bottom-5 right-5 z-50 px-3.5 py-2 rounded-lg border shadow-2xl flex items-center gap-2 text-xs font-mono ${
            toast.tone === 'err'
              ? 'bg-[#190F14] border-rose-500/40 text-rose-200'
              : 'bg-[#0F1722] border-emerald-500/40 text-emerald-200'
          }`}
        >
          {toast.tone === 'err' ? (
            <AlertOctagon className="w-4 h-4 shrink-0 text-rose-400" />
          ) : (
            <CheckCircle2 className="w-4 h-4 shrink-0 text-emerald-400" />
          )}
          <span>{toast.msg}</span>
        </div>
      )}

      {/* 顶部栏 */}
      <header className="shrink-0 z-30 bg-[#0B0F18]/95 backdrop-blur border-b border-slate-800/90 px-4 py-2 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3 min-w-0">
          <div className="w-8 h-8 rounded-lg bg-emerald-500/15 border border-emerald-500/35 flex items-center justify-center text-emerald-300 font-mono font-bold text-xs shrink-0">
            CD
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2.5 flex-wrap">
              <h1 className="text-sm font-semibold text-white tracking-tight">CD buy 盘中提醒</h1>
              <div className="inline-flex items-center rounded-md bg-[#090C12] border border-slate-800 p-0.5">
                {SESSION_MODES.map((m) => {
                  const active = (sessionMode ?? snap.sessionMode) === m.id;
                  return (
                    <button
                      key={m.id}
                      type="button"
                      onClick={async () => {
                        try {
                          await invoke('set_session_mode', { mode: m.id });
                          await refreshSessionMode();
                          notify(`已切到 ${m.label} · 下一轮扫描生效`);
                        } catch (e) {
                          notify(`切换失败: ${e instanceof Error ? e.message : String(e)}`, 'err');
                        }
                      }}
                      className={`px-2 py-0.5 rounded text-[10px] font-mono transition ${
                        active
                          ? 'bg-sky-500/20 text-sky-200 border border-sky-500/40'
                          : 'text-slate-400 hover:text-slate-200 border border-transparent'
                      }`}
                    >
                      {m.label}
                    </button>
                  );
                })}
              </div>
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <span
            className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md border text-[11px] font-mono ${cm.cls}`}
          >
            <span className={`w-1.5 h-1.5 rounded-full ${cm.dot}`} />
            {cm.label}
          </span>

          {snap.connState === 'failed' && (
            <button
              type="button"
              disabled={retrying}
              onClick={async () => {
                if (retrying) return;
                setRetrying(true);
                try {
                  await invoke('restart_engine');
                  notify('正在尝试重启信号引擎…');
                } catch (e) {
                  setRetrying(false);
                  notify(`重试失败: ${e instanceof Error ? e.message : String(e)}`, 'err');
                }
              }}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-md border border-rose-500/40 bg-rose-500/10 text-rose-200 text-[11px] font-mono hover:bg-rose-500/20 disabled:opacity-50"
            >
              <RefreshCw className={`w-3 h-3 ${retrying ? 'animate-spin' : ''}`} />
              {retrying ? '重试中…' : '重试'}
            </button>
          )}

          <div className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-[#0F1420] border border-slate-800 text-[11px] font-mono tabular-nums text-slate-200">
            <Clock className="w-3.5 h-3.5 text-emerald-400" />
            <span>{clock || '--:--:--'}</span>
            <span className="text-[10px] text-slate-500">BJT</span>
          </div>
        </div>
      </header>

      <div className="flex flex-1 min-h-0">
        {/* 侧边导航 */}
        <aside className="w-14 md:w-44 shrink-0 bg-[#0B0F18] border-r border-slate-800/90 py-3 px-2 flex flex-col justify-between">
          <nav className="space-y-1">
            {(
              [
                { id: 'monitor', label: '盘中监控', icon: Activity, badge: todayAlertCount || undefined },
                { id: 'logs', label: '运行日志', icon: Terminal, badge: undefined },
                { id: 'config', label: '周期配置', icon: Settings2, badge: configDirty ? '改' : undefined },
              ] as const
            ).map((t) => {
              const Icon = t.icon;
              const active = activeTab === t.id;
              return (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => setActiveTab(t.id)}
                  className={`w-full flex items-center justify-between px-2.5 py-2 rounded-lg text-xs font-medium transition ${
                    active
                      ? 'bg-emerald-500/15 text-emerald-200 border border-emerald-500/35'
                      : 'text-slate-400 hover:bg-slate-800/60 hover:text-slate-200 border border-transparent'
                  }`}
                >
                  <span className="flex items-center gap-2.5">
                    <Icon className="w-4 h-4 shrink-0" />
                    <span className="hidden md:inline">{t.label}</span>
                  </span>
                  {t.badge !== undefined && (
                    <span
                      className={`hidden md:inline-flex px-1.5 py-0.5 rounded text-[10px] font-mono tabular-nums ${
                        active ? 'bg-emerald-500/25 text-emerald-200' : 'bg-slate-800 text-slate-300'
                      }`}
                    >
                      {t.badge}
                    </span>
                  )}
                </button>
              );
            })}
          </nav>

          <div className="hidden md:block px-2.5 py-2 rounded-lg bg-[#090C12] border border-slate-800/80 text-[10px] font-mono tabular-nums text-slate-500 space-y-0.5">
            <div>2104: {farmTime(snap.farmMarketAt)}</div>
            <div>2106: {farmTime(snap.farmHistoricalAt)}</div>
          </div>
        </aside>

        {/* 主内容 */}
        <main className="flex-1 min-w-0 p-4 space-y-4 overflow-y-auto">
          {activeTab === 'monitor' && (
            <>
              {/* 概览条 */}
              <div className="grid grid-cols-2 lg:grid-cols-4 gap-2.5">
                <StatCard label="监控标的" value={snap.tickers.length} />
                <StatCard label="已启闹钟" value={activeAlarmCount} tone="amber" />
                <StatCard label="今日告警" value={todayAlertCount} tone="emerald" />
                <StatCard label="推送异常" value={failedPushCount} tone={failedPushCount ? 'rose' : 'default'} />
              </div>

              {/* 告警记录 */}
              <section className="bg-[#0F1420] border border-slate-800/90 rounded-xl overflow-hidden">
                <div className="px-3.5 py-2.5 border-b border-slate-800/90 flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <h2 className="text-xs font-semibold text-white tracking-wide">告警记录</h2>
                    <span className="text-[10px] font-mono text-slate-500">近两天展开 · 更早折叠</span>
                  </div>
                  <span className="text-[10px] font-mono tabular-nums text-slate-400">
                    共 {snap.messages.length} 条
                  </span>
                </div>

                {recentDays.length === 0 && historyDays.length === 0 ? (
                  <div className="py-8 text-center text-xs font-mono text-slate-500">暂无告警推送</div>
                ) : (
                  <>
                    {recentDays.map(alertGroup)}
                    {historyDays.length > 0 && (
                      <div>
                        <button
                          type="button"
                          onClick={() => setHistoryOpen((v) => !v)}
                          className="w-full px-3.5 py-2 text-left text-[11px] font-mono text-slate-400 hover:bg-slate-800/50 flex items-center gap-2 border-t border-slate-800/80"
                        >
                          <ChevronDown
                            className={`w-3.5 h-3.5 transition-transform ${historyOpen ? 'rotate-180' : ''}`}
                          />
                          历史记录 ({historyCount} 条)
                        </button>
                        {historyOpen && historyDays.map(alertGroup)}
                      </div>
                    )}
                  </>
                )}
              </section>

              {/* 标的矩阵 */}
              <section className="bg-[#0F1420] border border-slate-800/90 rounded-xl overflow-hidden">
                <div className="px-3.5 py-2.5 border-b border-slate-800/90 flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <h2 className="text-xs font-semibold text-white tracking-wide">标的矩阵 · 指标订阅与闹钟</h2>
                    <p className="text-[10px] font-mono text-slate-500 mt-0.5">
                      铃铛控制 Discord 推送；周期格内管理指标与拉取状态（点击票名查看详情）
                    </p>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <input
                      value={newTicker}
                      onChange={(e) => setNewTicker(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') addTicker();
                      }}
                      placeholder="添加代码 如 MSFT"
                      className="w-32 px-2.5 py-1.5 rounded-md bg-[#090C12] border border-slate-800 text-xs font-mono text-white placeholder-slate-600 focus:border-emerald-500/60 outline-none"
                    />
                    <button
                      type="button"
                      onClick={addTicker}
                      className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-md bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-mono transition"
                    >
                      <Plus className="w-3.5 h-3.5" />
                      添加
                    </button>
                  </div>
                </div>

                <div className="overflow-x-auto">
                  <table className="w-full text-left border-collapse text-[11px] font-mono tabular-nums">
                    <thead>
                      <tr className="bg-[#090C12] text-slate-400 border-b border-slate-800">
                        <th className="sticky left-0 z-20 bg-[#090C12] py-2 px-3 border-r border-slate-800/80">
                          标的
                        </th>
                        {cfg?.groups.map((g) => (
                          <th
                            key={g.id}
                            colSpan={g.members.length}
                            className="py-1.5 px-2 text-center border-r border-slate-800/80 text-sky-300"
                          >
                            {g.id} 组 {!g.enabled && <span className="text-slate-500">(停用)</span>}
                          </th>
                        ))}
                        <th className="py-2 px-3 text-right border-r border-slate-800/80">状态</th>
                        <th className="py-2 px-2.5 text-center text-amber-300">操作</th>
                      </tr>
                      <tr className="bg-[#090C12]/90 text-slate-500 border-b border-slate-800">
                        <th className="sticky left-0 z-20 bg-[#090C12] py-1 px-3 border-r border-slate-800/80" />
                        {cols.map((c) => (
                          <th
                            key={`${c.group}-${c.period}`}
                            className={`py-1 px-2 text-center border-r border-slate-800/60 ${
                              c.enabled ? 'text-slate-300' : 'text-slate-600 line-through'
                            }`}
                          >
                            {periodLabel(c.period)}
                          </th>
                        ))}
                        <th className="py-1 px-3 border-r border-slate-800/80" />
                        <th className="py-1 px-2.5" />
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-800/70">
                      {snap.tickers.map((t) => {
                        const alarmOn = Boolean(alerts[t.symbol]?.alarm);
                        return (
                          <tr key={t.symbol} className="group hover:bg-slate-800/35 transition-colors">
                            <td className="sticky left-0 z-10 bg-[#0F1420] group-hover:bg-[#151D2E] py-2 px-3 font-bold text-white whitespace-nowrap border-r border-slate-800/80">
                              <button
                                type="button"
                                onClick={() => setSelected(t)}
                                className="hover:text-emerald-300 transition text-left"
                              >
                                {t.symbol}
                              </button>
                            </td>

                            {cols.map((c) => {
                              const selectedIds = alerts[t.symbol]?.periods?.[c.group]?.[c.period] ?? [];
                              const selectedInds = selectedIds
                                .map((id) => snap.indicators?.indicators.find((i) => i.id === id))
                                .filter((i): i is NonNullable<typeof i> => Boolean(i));
                              const available = (snap.indicators?.indicators ?? []).filter(
                                (i) => !selectedIds.includes(i.id)
                              );
                              const bars = t.barCounts?.[c.period] ?? '—';
                              const bad = /缺口|无权限|无数据|失败/.test(bars);

                              return (
                                <td
                                  key={`${c.group}-${c.period}`}
                                  className="py-1.5 px-2 text-center border-r border-slate-800/60 align-top min-w-[96px]"
                                >
                                  <div className="flex flex-wrap gap-1 justify-center items-center">
                                    {selectedInds.map((ind) => (
                                      <span
                                        key={ind.id}
                                        className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded border bg-sky-500/15 border-sky-500/40 text-sky-200 text-[10px]"
                                        title={ind.label}
                                      >
                                        {ind.label}
                                        <button
                                          type="button"
                                          onClick={() => toggleIndicator(t.symbol, c.group, c.period, ind.id)}
                                          title={`移除 ${ind.label}`}
                                          className="text-sky-300/70 hover:text-rose-300 ml-0.5"
                                        >
                                          <X className="w-2.5 h-2.5" />
                                        </button>
                                      </span>
                                    ))}
                                    {available.length > 0 && (
                                      <select
                                        value=""
                                        onChange={(e) => {
                                          if (e.target.value) {
                                            toggleIndicator(t.symbol, c.group, c.period, e.target.value);
                                          }
                                        }}
                                        title="添加指标"
                                        className="px-1 py-0.5 rounded border border-slate-800 bg-[#090C12] text-slate-400 text-[10px] outline-none hover:border-slate-600"
                                      >
                                        <option value="" disabled>
                                          +
                                        </option>
                                        {available.map((ind) => (
                                          <option key={ind.id} value={ind.id}>
                                            {ind.label}
                                          </option>
                                        ))}
                                      </select>
                                    )}
                                  </div>
                                  <div
                                    className={`mt-1 text-[9px] ${
                                      bad
                                        ? 'text-rose-400'
                                        : bars === '—'
                                          ? 'text-slate-600'
                                          : 'text-emerald-300/90'
                                    }`}
                                  >
                                    {bars}
                                  </div>
                                </td>
                              );
                            })}

                            <td className="py-2 px-3 text-right border-r border-slate-800/80 whitespace-nowrap">
                              <StatusBadge s={t.alertStatus} />
                            </td>

                            <td className="py-1.5 px-2.5 text-center whitespace-nowrap">
                              <div className="inline-flex items-center gap-1">
                                <button
                                  type="button"
                                  onClick={() => toggleAlarm(t.symbol)}
                                  title={alarmOn ? '关闭 Discord 闹钟' : '开启 Discord 闹钟'}
                                  className={`p-1.5 rounded-md border transition ${
                                    alarmOn
                                      ? 'border-amber-500/50 bg-amber-500/15 text-amber-300'
                                      : 'border-slate-800 text-slate-500 hover:text-slate-300 hover:border-slate-700'
                                  }`}
                                >
                                  <Bell className={`w-3.5 h-3.5 ${alarmOn ? 'fill-amber-300' : ''}`} />
                                </button>
                                <button
                                  type="button"
                                  onClick={() => removeTicker(t.symbol)}
                                  title="从监控清单移除"
                                  className="p-1.5 rounded-md border border-slate-800 text-slate-500 hover:text-rose-300 hover:border-rose-500/40 hover:bg-rose-500/10 transition"
                                >
                                  <X className="w-3.5 h-3.5" />
                                </button>
                              </div>
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              </section>
            </>
          )}

          {activeTab === 'logs' && (
            <section className="bg-[#0F1420] border border-slate-800/90 rounded-xl overflow-hidden">
              <div className="px-4 py-3 border-b border-slate-800/90 flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-3">
                  <h2 className="text-xs font-semibold text-white tracking-wide">运行日志</h2>
                  <span className="text-[10px] font-mono tabular-nums text-slate-500">
                    farm 2104: {farmTime(snap.farmMarketAt)} · 2106: {farmTime(snap.farmHistoricalAt)}
                  </span>
                </div>
                <div className="flex flex-wrap gap-1">
                  {LOG_BUCKETS.map((b) => (
                    <button
                      key={b}
                      type="button"
                      onClick={() => setLogFilter(b)}
                      className={`px-2 py-1 rounded text-[10px] font-mono border transition ${
                        logFilter === b
                          ? 'bg-sky-500/20 border-sky-500/40 text-sky-200'
                          : 'border-slate-800 text-slate-400 hover:text-slate-200'
                      }`}
                    >
                      {b}
                    </button>
                  ))}
                </div>
              </div>
              <div className="p-3 space-y-1 font-mono text-[11px] tabular-nums max-h-[68vh] overflow-y-auto bg-[#090C12]">
                {filteredLogs.length === 0 ? (
                  <div className="py-8 text-center text-slate-500">当前筛选下无日志</div>
                ) : (
                  filteredLogs.map((l) => (
                    <div
                      key={l.id}
                      className="flex items-start gap-2.5 px-2 py-1 rounded hover:bg-[#0F1420]"
                    >
                      <span className="text-slate-500 shrink-0">{l.ts}</span>
                      <span
                        className={`px-1.5 py-0.2 rounded border text-[10px] shrink-0 ${
                          bucketBadgeCls[l.bucket] ?? bucketBadgeCls.Unknown
                        }`}
                      >
                        {l.code}
                      </span>
                      <span className="text-slate-200 break-all">{l.msg}</span>
                    </div>
                  ))
                )}
              </div>
            </section>
          )}

          {activeTab === 'config' && (
            <div className="space-y-3 max-w-4xl">
              <div className="p-3.5 rounded-xl bg-[#0F1420] border border-slate-800/90">
                <h3 className="text-xs font-semibold text-white">内置指标</h3>
                <p className="text-[11px] font-mono text-emerald-300/90 mt-1">
                  {(snap.indicators?.indicators ?? []).map((i) => i.label).join(' · ') || '—'}
                </p>
                <p className="text-[10px] font-mono text-slate-500 mt-1">
                  指标由引擎内置；在「盘中监控」各周期格子内按需勾选或移除。
                </p>
              </div>

              {periodCfg.error && (
                <div className="p-3 rounded-xl bg-rose-500/10 border border-rose-500/30 text-xs font-mono text-rose-200">
                  {periodCfg.error}
                </div>
              )}

              <div className="flex items-center justify-between flex-wrap gap-2">
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => periodCfg.reload()}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[#0F1420] border border-slate-800 text-slate-300 text-xs hover:border-slate-700"
                  >
                    <ReloadIcon className="w-3.5 h-3.5" />
                    重载配置
                  </button>
                  <button
                    type="button"
                    disabled={!cfgDraft || periodCfg.saving || !configDirty}
                    onClick={async () => {
                      if (!cfgDraft) return;
                      const ok = await periodCfg.save(cfgDraft);
                      notify(ok ? '周期配置已保存' : '保存失败', ok ? 'ok' : 'err');
                    }}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white text-xs disabled:opacity-40"
                  >
                    <Save className="w-3.5 h-3.5" />
                    {periodCfg.saving ? '保存中…' : '保存配置'}
                  </button>
                </div>
                {configDirty && (
                  <span className="text-[11px] font-mono text-amber-300">有未保存的更改</span>
                )}
              </div>

              {cfgDraft?.groups.map((g, gi) => (
                <div
                  key={g.id}
                  className="p-3.5 rounded-xl bg-[#0F1420] border border-slate-800/90 space-y-2.5"
                >
                  <button
                    type="button"
                    onClick={() =>
                      setCfgDraft({
                        ...cfgDraft,
                        groups: cfgDraft.groups.map((x, i) =>
                          i === gi ? { ...x, enabled: !x.enabled } : x
                        ),
                      })
                    }
                    className="inline-flex items-center gap-2 text-xs font-mono font-semibold text-white"
                  >
                    <span
                      className={`w-4 h-4 rounded border flex items-center justify-center text-[10px] ${
                        g.enabled
                          ? 'bg-emerald-500/20 border-emerald-500/50 text-emerald-300'
                          : 'border-slate-700 text-slate-600'
                      }`}
                    >
                      {g.enabled ? '✓' : ''}
                    </span>
                    {g.id} 组
                  </button>
                  <div className="flex flex-wrap gap-1.5">
                    {g.members.map((m, mi) => (
                      <button
                        key={m.period}
                        type="button"
                        onClick={() =>
                          setCfgDraft({
                            ...cfgDraft,
                            groups: cfgDraft.groups.map((x, i) =>
                              i === gi
                                ? {
                                    ...x,
                                    members: x.members.map((y, j) =>
                                      j === mi ? { ...y, enabled: !y.enabled } : y
                                    ),
                                  }
                                : x
                            ),
                          })
                        }
                        className={`px-2.5 py-1 rounded-md text-[11px] font-mono border transition ${
                          m.enabled
                            ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-200'
                            : 'bg-[#090C12] border-slate-800 text-slate-500'
                        }`}
                      >
                        {periodLabel(m.period)} · {m.enabled ? '开' : '关'}
                      </button>
                    ))}
                  </div>
                </div>
              ))}
            </div>
          )}
        </main>
      </div>

      {/* 标详情抽屉 */}
      {selected && (
        <div
          className="fixed inset-0 z-40 flex justify-end bg-black/60 backdrop-blur-[1px]"
          onClick={() => setSelected(null)}
        >
          <div
            className="w-full max-w-md bg-[#0F1420] border-l border-slate-800 h-full flex flex-col shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="px-4 py-3 border-b border-slate-800 flex items-center justify-between">
              <div>
                <div className="font-mono font-bold text-lg text-white">{selected.symbol}</div>
                <div className="text-[10px] font-mono text-slate-400">
                  {selected.secType} · conId: {selected.conId ?? '未解析'}
                </div>
              </div>
              <button
                type="button"
                onClick={() => setSelected(null)}
                className="p-1.5 rounded-md text-slate-400 hover:text-white hover:bg-slate-800"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="p-4 space-y-3 overflow-y-auto">
              {selected.errorMsg && (
                <div className="p-3 rounded-lg bg-rose-500/10 border border-rose-500/30 text-xs font-mono text-rose-200 flex gap-2">
                  <AlertOctagon className="w-4 h-4 shrink-0 mt-0.5 text-rose-400" />
                  <span className="break-all">{selected.errorMsg}</span>
                </div>
              )}

              <div className="p-3.5 rounded-lg bg-[#090C12] border border-slate-800 space-y-2.5 font-mono text-[11px]">
                <div className="flex justify-between items-center">
                  <span className="text-slate-500">状态</span>
                  <StatusBadge s={selected.alertStatus} />
                </div>
                <div className="flex justify-between items-center">
                  <span className="text-slate-500">Discord 闹钟</span>
                  <span className={alerts[selected.symbol]?.alarm ? 'text-amber-300' : 'text-slate-500'}>
                    {alerts[selected.symbol]?.alarm ? '已开启' : '未开启'}
                  </span>
                </div>
                <div className="flex justify-between items-start gap-3">
                  <span className="text-slate-500 shrink-0">周期·指标</span>
                  <span className="text-emerald-300 text-right break-all">
                    {Object.entries(alerts[selected.symbol]?.periods ?? {})
                      .flatMap(([g, ps]) =>
                        Object.entries(ps).map(
                          ([p, ids]) =>
                            `${g}:${periodLabel(p)}[${ids
                              .map(
                                (id) =>
                                  snap.indicators?.indicators.find((i) => i.id === id)?.label ?? id
                              )
                              .join(',')}]`
                        )
                      )
                      .join(' ') || '未配置'}
                  </span>
                </div>
              </div>

              <div className="p-3.5 rounded-lg bg-amber-500/10 border border-amber-500/30 text-[11px] text-amber-100 leading-relaxed">
                <div className="font-mono font-semibold mb-1 flex items-center gap-1.5 text-amber-300">
                  <AlertTriangle className="w-3.5 h-3.5" />
                  精度提醒
                </div>
                盘中用 IBKR 非合并 Trades bar（整点切分），富途合并 kline 半点切分、数据源不同。两边 CD buy
                落点会有差异，收盘后需用本地合并数据复核。
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

function StatCard({
  label,
  value,
  tone = 'default',
}: {
  label: string;
  value: number;
  tone?: 'default' | 'emerald' | 'amber' | 'rose';
}) {
  const toneCls = {
    default: 'text-white',
    emerald: 'text-emerald-300',
    amber: 'text-amber-300',
    rose: 'text-rose-400',
  }[tone];
  return (
    <div className="px-3.5 py-2.5 rounded-xl bg-[#0F1420] border border-slate-800/90 flex items-center justify-between">
      <span className="text-[11px] font-mono text-slate-400">{label}</span>
      <span className={`text-base font-mono font-semibold tabular-nums ${toneCls}`}>{value}</span>
    </div>
  );
}

function StatusBadge({ s }: { s: string }) {
  if (s === 'normal') return <span className="text-emerald-300 font-mono text-[11px]">正常</span>;
  if (s === 'pending') return <span className="text-slate-400 font-mono text-[11px]">待首扫</span>;
  if (s === 'skipped') return <span className="text-amber-300 font-mono text-[11px]">已跳过</span>;
  if (s === 'push_failed') return <span className="text-rose-300 font-mono text-[11px]">推送失败</span>;
  return <span className="text-slate-400 font-mono text-[11px]">{s}</span>;
}