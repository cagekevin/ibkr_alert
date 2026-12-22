import { useEffect, useRef, useState } from 'react';
import {
  Clock, AlertTriangle, X, AlertOctagon, Settings2, Save,
  RotateCcw as ReloadIcon, CheckCircle2, WifiOff, Terminal, ChevronDown,
  Activity, MessageSquare, Bell,
} from 'lucide-react';
import { useSnapshot } from './useSnapshot';
import { usePeriodConfig } from './usePeriodConfig';
import type { Snapshot, TickerRow, DiscordMessage, PeriodConfig, IndicatorConfig, SignalCondition } from './types';
import { invoke } from '@tauri-apps/api/core';

const SESSION_MODES = [
  { id: 'regular', label: '档1 日内' },
  { id: 'extended', label: '档2 盘前盘后' },
  { id: 'full', label: '档3 全时段' },
] as const;

const PERIOD_LABEL: Record<string, string> = {
  '5m': '5分钟', '30m': '30分钟', '1h': '1小时', '2h': '2小时',
  '4h': '4小时', 'daily': '日线', 'weekly': '周线',
};
const periodLabel = (p: string) => PERIOD_LABEL[p] ?? p;

const connMeta: Record<string, { label: string; cls: string }> = {
  connected: { label: '已连接', cls: 'text-emerald-400 border-emerald-500/30 bg-emerald-500/10' },
  connecting: { label: '连接中…', cls: 'text-amber-400 border-amber-500/30 bg-amber-500/10' },
  failed: { label: '引擎未就绪 · 看日志', cls: 'text-rose-400 border-rose-500/30 bg-rose-500/10' },
};

const bjDate = (d: Date) => new Intl.DateTimeFormat('en-CA', {
  timeZone: 'Asia/Shanghai', year: 'numeric', month: '2-digit', day: '2-digit',
}).format(d);

function farmTime(at: string): string {
  return at ? at.slice(11, 19) : '--';
}

export default function App() {
  const { data, error } = useSnapshot();
  const periodCfg = usePeriodConfig();
  const [cfgDraft, setCfgDraft] = useState<PeriodConfig | null>(null);
  const [indicatorsDraft, setIndicatorsDraft] = useState<IndicatorConfig | null>(null);
  const indicatorsTouched = useRef(false);
  const [selected, setSelected] = useState<TickerRow | null>(null);
  const [logFilter, setLogFilter] = useState('全部');
  const [toast, setToast] = useState<string | null>(null);
  const [sessionMode, setSessionMode] = useState<string | null>(null);
  const [clock, setClock] = useState('');
  const [historyOpen, setHistoryOpen] = useState(false);
  const [activeTab, setActiveTab] = useState<'monitor' | 'push' | 'logs' | 'config'>('monitor');
  const [alerts, setAlerts] = useState<Record<string, { alarm: boolean; periods: Record<string, string[]>; indicator_ids: string[] }>>({});
  const alertsTouched = useRef(false);
  const [watchlist, setWatchlist] = useState<string[]>([]);
  const watchlistTouched = useRef(false);
  const [newTicker, setNewTicker] = useState('');

  const refreshSessionMode = () => invoke<string>('get_session_mode').then(setSessionMode).catch(() => {});
  useEffect(() => { refreshSessionMode(); }, []);
  useEffect(() => {
    const tick = () => setClock(new Intl.DateTimeFormat('zh-CN', {
      timeZone: 'Asia/Shanghai', hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false,
    }).format(new Date()));
    tick();
    const t = window.setInterval(tick, 1000);
    return () => window.clearInterval(t);
  }, []);
  useEffect(() => {
    if (periodCfg.config) setCfgDraft(JSON.parse(JSON.stringify(periodCfg.config)));
  }, [periodCfg.config]);
  // 首次从快照初始化；用户编辑过之后以草稿为准，不再被 3 秒轮询的旧快照覆盖。
  useEffect(() => {
    if (data && !indicatorsTouched.current) setIndicatorsDraft(JSON.parse(JSON.stringify(data.indicators ?? { indicators: [] })));
  }, [data?.indicators]);
  useEffect(() => {
    if (!toast) return;
    const t = window.setTimeout(() => setToast(null), 3200);
    return () => window.clearTimeout(t);
  }, [toast]);
  // 首次从快照初始化；用户点过之后以 UI 状态为准，不再被 3 秒轮询的旧快照覆盖。
  useEffect(() => {
    if (data && !alertsTouched.current) setAlerts(data.alerts ?? {});
    if (data && !watchlistTouched.current) setWatchlist(data.watchlist ?? []);
  }, [data]);

  // 指标库草稿：所有编辑都走这里，统一标记「用户已动过」，挡住轮询覆盖。
  const editIndicators = (next: IndicatorConfig) => {
    indicatorsTouched.current = true;
    setIndicatorsDraft(next);
  };

  const toggleIndicator = async (ticker: string, indicatorId: string) => {
    alertsTouched.current = true;
    const next = JSON.parse(JSON.stringify(alerts)) as typeof alerts;
    const entry = next[ticker] ?? { alarm: false, periods: {}, indicator_ids: [] };
    const ids = new Set(entry.indicator_ids ?? []);
    const turningOn = !ids.has(indicatorId);
    if (turningOn) ids.add(indicatorId); else ids.delete(indicatorId);
    entry.indicator_ids = [...ids];
    next[ticker] = entry;
    setAlerts(next); // 乐观更新
    try {
      await invoke('set_alerts', { alerts: next });
      setToast(`${ticker} 指标 ${indicatorId} 已${turningOn ? '加上' : '去掉'}`);
    } catch (e) {
      setAlerts(alerts); // 失败回滚
      setToast(`保存失败: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  if (!data) {
    return (
      <div className="min-h-screen bg-[#0B0E14] text-gray-300 flex items-center justify-center font-mono text-sm">
        <div className="text-center space-y-3">
          <div className="flex items-center justify-center gap-2 text-rose-400">
            <WifiOff className="w-5 h-5" /><span>连不上信号引擎</span>
          </div>
          <p className="text-gray-500 text-xs">{error ?? '加载中…'}</p>
        </div>
      </div>
    );
  }

  const snap: Snapshot = data;
  const cm = connMeta[snap.connState] ?? connMeta.failed;
  const cfg = periodCfg.config;
  const cols = cfg?.groups.flatMap((g) => g.members.map((m) => ({ group: g.id, period: m.period }))) ?? [];

  // 告警按北京时间自然日分块：今天/昨天展开，更早折叠进历史。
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

  const toggleAlert = async (ticker: string, groupId: string, period: string) => {
    alertsTouched.current = true;
    const next = JSON.parse(JSON.stringify(alerts)) as typeof alerts;
    const entry = next[ticker] ?? { alarm: false, periods: {}, indicator_ids: ['cd_daily_trend'] };
    const groups = { ...entry.periods };
    const cur = new Set(groups[groupId] ?? []);
    const turningOn = !cur.has(period);
    if (turningOn) cur.add(period); else cur.delete(period);
    if (cur.size === 0) delete groups[groupId]; else groups[groupId] = [...cur];
    entry.periods = groups;
    if (entry.alarm === false && Object.keys(groups).length === 0) delete next[ticker];
    else next[ticker] = entry;
    setAlerts(next); // 乐观更新
    try {
      await invoke('set_alerts', { alerts: next });
      setToast(`${ticker} ${periodLabel(period)} 周期已${turningOn ? '加上' : '去掉'}`);
    } catch (e) {
      setAlerts(alerts); // 失败回滚
      setToast(`保存失败: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  const toggleAlarm = async (ticker: string) => {
    alertsTouched.current = true;
    const next = JSON.parse(JSON.stringify(alerts)) as typeof alerts;
    const entry = next[ticker] ?? { alarm: false, periods: {}, indicator_ids: ['cd_daily_trend'] };
    entry.alarm = !entry.alarm;
    const turningOn = entry.alarm;
    next[ticker] = entry;
    setAlerts(next); // 乐观更新
    try {
      await invoke('set_alerts', { alerts: next });
      setToast(`${ticker} 闹钟已${turningOn ? '开启' : '关闭'}`);
    } catch (e) {
      setAlerts(alerts); // 失败回滚
      setToast(`保存失败: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  const saveWatchlist = async (next: string[]) => {
    watchlistTouched.current = true;
    setWatchlist(next);
    try {
      await invoke('set_watchlist', { watchlist: next });
      setToast('标的清单已更新 · 下一轮扫描生效');
    } catch (e) {
      setToast(`保存失败: ${e instanceof Error ? e.message : String(e)}`);
    }
  };
  const addTicker = () => {
    const t = newTicker.trim().toUpperCase();
    if (!t) return;
    if (watchlist.some((w) => w.toUpperCase() === t)) { setToast(`${t} 已在清单`); return; }
    setNewTicker('');
    saveWatchlist([...watchlist, t]);
  };
  const removeTicker = (t: string) => saveWatchlist(watchlist.filter((w) => w !== t));

  const renderAlert = (m: DiscordMessage) => (
    <div key={m.id} className="px-3 py-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs font-mono hover:bg-[#172033]">
      <span className="text-gray-300">{m.signalTime.slice(11, 16)}</span>
      <span className="font-bold text-white">{m.ticker}</span>
      <span className="text-blue-300">{periodLabel(m.timeframe)}</span>
      <span className="text-emerald-300">{m.indicatorLabel}</span>
      {m.status === 'failed' && <span className="text-rose-400 text-[10px]">推送失败</span>}
    </div>
  );

  const alertGroup = (day: string) => (
    <div key={day}>
      <div className="px-3 py-1 text-[10px] font-mono text-gray-500 bg-[#0B0E14]/60 border-y border-[#1F2937]">{day}</div>
      <div className="divide-y divide-[#1F2937]/60">{byDay.get(day)!.slice().sort((a, b) => b.signalTime.localeCompare(a.signalTime)).map(renderAlert)}</div>
    </div>
  );

  return (
    <div className="min-h-screen bg-[#0B0E14] text-gray-200 font-sans">
      {toast && (
        <div className="fixed bottom-5 right-5 z-50 px-4 py-2.5 rounded-lg bg-[#111622] border border-emerald-500/40 shadow-2xl flex items-center gap-2 text-xs font-mono text-emerald-300">
          <CheckCircle2 className="w-4 h-4 shrink-0" />{toast}
        </div>
      )}

      <header className="sticky top-0 z-30 bg-[#0B0E14]/95 backdrop-blur border-b border-[#1F2937] px-3 py-1.5 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-3">
          <div className="w-8 h-8 rounded-lg bg-emerald-500/15 border border-emerald-500/40 flex items-center justify-center text-emerald-400 font-mono font-bold text-sm">CD</div>
          <div>
            <div className="flex items-center gap-2">
              <h1 className="text-sm font-semibold text-white">CD buy 盘中提醒</h1>
            </div>
            <div className="flex items-center gap-1.5 mt-0.5">
              <span className="text-[10px] font-mono text-gray-500">口径</span>
              {SESSION_MODES.map((m) => {
                const active = (sessionMode ?? snap.sessionMode) === m.id;
                return (
                  <button key={m.id}
                    onClick={async () => {
                      try {
                        await invoke('set_session_mode', { mode: m.id });
                        await refreshSessionMode();
                        setToast(`已切到 ${m.label} · 下一轮扫描起生效`);
                      } catch (e) { setToast(`切换失败: ${e instanceof Error ? e.message : String(e)}`); }
                    }}
                    className={`px-1.5 py-0.5 rounded text-[10px] font-mono border transition ${active ? 'bg-blue-500/20 border-blue-500/50 text-blue-300' : 'bg-[#0B0E14] border-[#1F2937] text-gray-500 hover:text-gray-300'}`}
                  >{m.label}</button>
                );
              })}
            </div>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <span className={`inline-flex items-center gap-1.5 px-2 py-1 rounded-md border text-[11px] font-mono ${cm.cls}`}>
            <span className="w-1.5 h-1.5 rounded-full bg-current" />{cm.label}
          </span>
          <span className="inline-flex items-center gap-1 px-2 py-1 rounded-md bg-[#111622] border border-[#1F2937] text-[11px] font-mono text-gray-300"><Clock className="w-3 h-3 text-emerald-400" />{clock}</span>
        </div>
      </header>

      <div className="flex flex-1 min-h-0">
        <aside className="w-16 md:w-44 shrink-0 bg-[#111622] border-r border-[#1F2937] py-3">
          <nav className="space-y-1 px-2">
            {([
              { id: 'monitor', label: '盘中监控', icon: Activity },
              { id: 'push', label: '推送记录', icon: MessageSquare },
              { id: 'logs', label: '运行日志', icon: Terminal },
              { id: 'config', label: '周期配置', icon: Settings2 },
            ] as const).map((t) => {
              const Icon = t.icon;
              const active = activeTab === t.id;
              return (
                <button key={t.id} onClick={() => setActiveTab(t.id)}
                  className={`w-full flex items-center gap-2.5 px-3 py-2.5 rounded-lg text-xs font-medium transition ${active ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30' : 'text-gray-400 hover:bg-[#1A2233] border border-transparent'}`}>
                  <Icon className="w-4 h-4" /><span className="hidden md:inline">{t.label}</span>
                </button>
              );
            })}
          </nav>
        </aside>
        <main className="flex-1 min-w-0 p-3 space-y-3 max-w-6xl mx-auto">
        {activeTab === 'monitor' && (
          <>
        {/* 告警 */}
        <section className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
          <div className="px-3 py-2 border-b border-[#1F2937] flex items-center justify-between">
            <h2 className="text-sm font-semibold text-white">告警</h2>
            <span className="text-[10px] font-mono text-gray-500">北京时间 · 近两天</span>
          </div>
          {recentDays.length === 0 && historyDays.length === 0 ? (
            <div className="p-8 text-center text-xs font-mono text-gray-500">暂无告警</div>
          ) : (
            <>
              {recentDays.map(alertGroup)}
              {historyDays.length > 0 && (
                <div>
                  <button onClick={() => setHistoryOpen(!historyOpen)} className="w-full px-3 py-2 text-left text-[11px] font-mono text-gray-400 hover:bg-[#172033] flex items-center gap-2">
                    <ChevronDown className={`w-3.5 h-3.5 transition ${historyOpen ? 'rotate-180' : ''}`} />
                    历史 ({historyCount} 条) · 点开查看
                  </button>
                  {historyOpen && historyDays.map(alertGroup)}
                </div>
              )}
            </>
          )}
        </section>

        {/* 标的 · 闹钟开关 + 行内周期 */}
        <section className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
          <div className="px-3 py-2 border-b border-[#1F2937]">
            <div className="flex items-center justify-between flex-wrap gap-2">
              <div>
                <h2 className="text-sm font-semibold text-white">标的 · 🔔 闹钟 + 周期</h2>
                <p className="text-[10px] font-mono text-gray-500 mt-0.5">铃铛亮 = 命中推 Discord；周期勾 = 拉该周期数据。互不绑定</p>
              </div>
              <div className="flex items-center gap-1.5">
                <input value={newTicker} onChange={(e) => setNewTicker(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') addTicker(); }} placeholder="加股票 如 MSFT" className="w-28 px-2 py-1 rounded bg-[#0B0E14] border border-[#1F2937] text-[11px] font-mono text-white placeholder-gray-600 focus:border-emerald-500/50 outline-none" />
                <button onClick={addTicker} className="px-2 py-1 rounded bg-emerald-600 text-white text-[11px] font-mono">+</button>
              </div>
            </div>
          </div>
          <div className="overflow-x-auto">
            <table className="w-full text-left border-collapse text-[11px] font-mono">
              <thead>
                <tr className="bg-[#0B0E14] text-gray-400 border-b border-[#1F2937]">
                  <th className="py-1.5 px-3">票</th>
                  <th className="py-1.5 px-2 text-center border-l border-[#1F2937] text-amber-300">🔔</th>
                  <th className="py-1 px-2 text-center border-l border-[#1F2937] text-blue-300">指标</th>
                  {cfg?.groups.map((g) => (
                    <th key={g.id} colSpan={g.members.length} className="py-1 px-2 text-center border-l border-[#1F2937] text-blue-300">{g.id} 组</th>
                  ))}
                  <th className="py-1.5 px-3 text-right border-l border-[#1F2937]">状态</th>
                </tr>
                <tr className="bg-[#0B0E14] text-gray-500 border-b border-[#1F2937]">
                  <th className="py-1 px-3" />
                  <th className="py-1 px-2 text-center border-l border-[#1F2937]/60" />
                  <th className="py-1 px-2 text-center border-l border-[#1F2937]/60" />
                  {cols.map((c) => <th key={`${c.group}-${c.period}`} className="py-1 px-2 text-center border-l border-[#1F2937]/60">{periodLabel(c.period)}</th>)}
                  <th className="py-1 px-3" />
                </tr>
              </thead>
              <tbody className="divide-y divide-[#1F2937]/70">
                {snap.tickers.map((t) => (
                  <tr key={t.symbol} className="hover:bg-[#172033]">
                    <td className="py-1.5 px-3 font-bold text-white whitespace-nowrap">
                      <span className="cursor-pointer" onClick={() => setSelected(t)}>{t.symbol}</span>
                      <button onClick={() => removeTicker(t.symbol)} title="从清单删除" className="ml-2 text-gray-600 hover:text-rose-400 font-normal">×</button>
                    </td>
                    <td className="py-1 px-2 text-center border-l border-[#1F2937]/60">
                      <button onClick={() => toggleAlarm(t.symbol)} title="闹钟：命中是否推 Discord"
                        className={`p-1 rounded transition ${alerts[t.symbol]?.alarm ? 'text-amber-300' : 'text-transparent hover:text-gray-600'}`}>
                        <Bell className={`w-3.5 h-3.5 ${alerts[t.symbol]?.alarm ? 'fill-amber-300' : ''}`} />
                      </button>
                    </td>
                    <td className="py-1 px-2 text-center border-l border-[#1F2937]/60">
                      <div className="flex flex-wrap gap-1 justify-center">
                        {(snap.indicators?.indicators ?? []).map((ind) => {
                          const on = (alerts[t.symbol]?.indicator_ids ?? []).includes(ind.id);
                          return (
                            <button key={ind.id} onClick={() => toggleIndicator(t.symbol, ind.id)} title={ind.label}
                              className={`px-1.5 py-0.5 rounded border text-[10px] transition ${on ? 'bg-blue-500/20 border-blue-500/50 text-blue-300' : 'bg-[#0B0E14] border-[#1F2937] text-gray-600 hover:text-gray-400'}`}>
                              {ind.label}
                            </button>
                          );
                        })}
                      </div>
                    </td>
                    {cols.map((c) => {
                      const on = (alerts[t.symbol]?.periods?.[c.group] ?? []).includes(c.period);
                      return (
                        <td key={`${c.group}-${c.period}`} className="py-1 px-2 text-center border-l border-[#1F2937]/60">
                          <button onClick={() => toggleAlert(t.symbol, c.group, c.period)} className={`px-2 py-0.5 rounded border transition ${on ? 'bg-emerald-500/20 border-emerald-500/50 text-emerald-300' : 'bg-[#0B0E14] border-[#1F2937] text-gray-600 hover:text-gray-400'}`}>
                            {on ? '✓' : '□'}
                          </button>
                        </td>
                      );
                    })}
                    <td className="py-1.5 px-3 text-right border-l border-[#1F2937]"><StatusBadge s={t.alertStatus} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>

        {/* 扫描进度 */}
        <ProgressCard snap={snap} cfg={cfg} />

          </>
        )}

        {activeTab === 'push' && (
          <section className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
            <div className="px-3 py-2 border-b border-[#1F2937]">
              <h2 className="text-sm font-semibold text-white">推送记录 · 全部</h2>
              <p className="text-[10px] font-mono text-gray-500 mt-0.5">全部已推历史，按日倒序 · 北京时间</p>
            </div>
            {days.length === 0 ? (
              <div className="p-8 text-center text-xs font-mono text-gray-500">暂无推送</div>
            ) : days.map(alertGroup)}
          </section>
        )}

        {activeTab === 'logs' && (
          <section className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
            <div className="px-4 py-3 border-b border-[#1F2937] flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-3">
                <h2 className="text-sm font-semibold text-white">运行日志</h2>
                <span className="hidden md:inline text-[10px] font-mono text-gray-500">farm 2104:{farmTime(snap.farmMarketAt)} / 2106:{farmTime(snap.farmHistoricalAt)}</span>
              </div>
              <div className="flex flex-wrap gap-1.5">
                {['全部', 'Fatal', 'Recoverable', 'NoData', 'Warn', 'Info', 'Unknown'].map((b) => (
                  <button key={b} onClick={() => setLogFilter(b)} className={`px-2 py-1 rounded text-[10px] font-mono border ${logFilter === b ? 'bg-blue-500/20 border-blue-500/50 text-blue-300' : 'border-[#1F2937] text-gray-400'}`}>{b}</button>
                ))}
              </div>
            </div>
            <div className="p-3 space-y-1 font-mono text-[11px] max-h-[65vh] overflow-y-auto bg-[#0B0E14]">
              {(logFilter === '全部' ? snap.logs : snap.logs.filter((l) => l.bucket === logFilter)).map((l) => (
                <div key={l.id} className="flex gap-2 px-2 py-1 rounded hover:bg-[#111622]">
                  <span className="text-gray-500 shrink-0">{l.ts}</span>
                  <span className="text-gray-400 w-12 shrink-0">{l.code}</span>
                  <span className="text-gray-200 break-all">{l.msg}</span>
                </div>
              ))}
            </div>
          </section>
        )}

        {activeTab === 'config' && (
          <div className="space-y-3">
            <div className="p-3 rounded-lg bg-[#111622] border border-[#1F2937]">
              <div className="flex items-center justify-between mb-2">
                <div>
                  <h3 className="text-xs font-mono font-bold text-white">指标库（signals.json）</h3>
                  <p className="text-[10px] font-mono text-gray-500">一条指标 = 一条完整判定；在标的那里选给哪只票用</p>
                </div>
                <div className="flex items-center gap-2">
                  <button onClick={() => { indicatorsTouched.current = false; setIndicatorsDraft(JSON.parse(JSON.stringify(snap.indicators ?? { indicators: [] }))); }} className="px-2 py-1 rounded text-[10px] font-mono border border-[#1F2937] text-gray-400">撤销</button>
                  <button onClick={async () => {
                    if (!indicatorsDraft) return;
                    if (indicatorsDraft.indicators.length === 0 && !window.confirm('当前无任何指标，将不会推送任何信号。确定保存？')) return;
                    try {
                      await invoke('set_indicators', { indicators: indicatorsDraft });
                      setToast('指标库已保存 · 下一轮生效');
                    } catch (e) { setToast(`保存失败: ${e instanceof Error ? e.message : String(e)}`); }
                  }} className="px-2 py-1 rounded text-[10px] font-mono bg-emerald-600 text-white">保存指标库</button>
                </div>
              </div>
              {indicatorsDraft?.indicators.map((ind, ii) => (
                <div key={ii} className="mb-2 p-2 rounded bg-[#0B0E14] border border-[#1F2937] space-y-2">
                  <div className="flex items-center gap-2">
                    <input value={ind.id} onChange={(e) => editIndicators({ ...indicatorsDraft!, indicators: indicatorsDraft!.indicators.map((x, i) => i === ii ? { ...x, id: e.target.value } : x) })} className="w-28 px-1.5 py-0.5 rounded bg-[#111622] border border-[#1F2937] text-[10px] font-mono text-gray-400" placeholder="id" />
                    <input value={ind.label} onChange={(e) => editIndicators({ ...indicatorsDraft!, indicators: indicatorsDraft!.indicators.map((x, i) => i === ii ? { ...x, label: e.target.value } : x) })} className="flex-1 px-1.5 py-0.5 rounded bg-[#111622] border border-[#1F2937] text-[11px] font-mono text-emerald-300" placeholder="指标名（推送标题）" />
                    <button onClick={() => editIndicators({ ...indicatorsDraft!, indicators: indicatorsDraft!.indicators.filter((_, i) => i !== ii) })} className="text-rose-400 text-[11px]">删</button>
                  </div>
                  <div className="pl-2 space-y-1">
                    {ind.all.map((c, ci) => {
                      const update = (next: SignalCondition) => editIndicators({
                        ...indicatorsDraft!,
                        indicators: indicatorsDraft!.indicators.map((x, i) => i === ii ? { ...x, all: x.all.map((y, j) => j === ci ? next : y) } : x),
                      });
                      const label = c.indicator === 'cd_buy' ? 'CD买入' : c.indicator === 'trend_up' ? '趋势在' : c.indicator === 'macd_cross' ? 'MACD金叉' : 'EMA靠近';
                      return (
                        <div key={ci} className="flex items-center gap-2 text-[10px] font-mono text-gray-300">
                          <span className="text-blue-400">AND</span>
                          <span className="flex-1">{label}</span>
                          {c.indicator === 'trend_up' && (
                            <input value={c.period} onChange={(e) => update({ indicator: 'trend_up', period: e.target.value })} placeholder="周期" className="w-14 px-1 py-0.5 rounded bg-[#111622] border border-[#1F2937] text-[10px] font-mono text-white" />
                          )}
                          {c.indicator === 'ema50_near' && (
                            <>
                              <input type="number" min="2" value={c.ema_n} onChange={(e) => update({ ...c, ema_n: Number(e.target.value) })} title="EMA周期" className="w-12 px-1 py-0.5 rounded bg-[#111622] border border-[#1F2937] text-[10px] font-mono text-white" />
                              <input type="number" min="2" value={c.atr_n} onChange={(e) => update({ ...c, atr_n: Number(e.target.value) })} title="ATR周期" className="w-12 px-1 py-0.5 rounded bg-[#111622] border border-[#1F2937] text-[10px] font-mono text-white" />
                              <input type="number" step="0.1" min="0.1" value={c.atr_mult} onChange={(e) => update({ ...c, atr_mult: Number(e.target.value) })} title="ATR倍数" className="w-12 px-1 py-0.5 rounded bg-[#111622] border border-[#1F2937] text-[10px] font-mono text-white" />
                            </>
                          )}
                          <button onClick={() => editIndicators({ ...indicatorsDraft!, indicators: indicatorsDraft!.indicators.map((x, i) => i === ii ? { ...x, all: x.all.filter((_, j) => j !== ci) } : x) })} className="text-gray-600 hover:text-rose-400">×</button>
                        </div>
                      );
                    })}
                    <div className="flex flex-wrap gap-1.5 pt-1">
                      {([
                        { key: 'trend_up', label: '+ 趋势在' },
                        { key: 'cd_buy', label: '+ CD买入' },
                        { key: 'macd_cross', label: '+ MACD金叉' },
                        { key: 'ema50_near', label: '+ EMA50靠近' },
                      ] as const).map((opt) => (
                        <button key={opt.key} onClick={() => {
                          const cond: SignalCondition = opt.key === 'ema50_near'
                            ? { indicator: 'ema50_near', ema_n: 50, atr_n: 14, atr_mult: 1.0 }
                            : opt.key === 'trend_up'
                            ? { indicator: 'trend_up', period: 'daily' }
                            : opt.key === 'macd_cross'
                            ? { indicator: 'macd_cross' }
                            : { indicator: 'cd_buy' };
                          editIndicators({ ...indicatorsDraft!, indicators: indicatorsDraft!.indicators.map((x, i) => i === ii ? { ...x, all: [...x.all, cond] } : x) });
                        }} className="px-1.5 py-0.5 rounded text-[10px] font-mono border border-[#1F2937] text-gray-400 hover:text-emerald-300">{opt.label}</button>
                      ))}
                    </div>
                  </div>
                </div>
              ))}
              <button onClick={() => {
                const id = `ind_${Date.now().toString(36)}`;
                editIndicators({ indicators: [...(indicatorsDraft?.indicators ?? []), { id, label: '新指标', all: [{ indicator: 'cd_buy' }] }] });
              }} className="px-2 py-1 rounded text-[10px] font-mono border border-emerald-500/40 text-emerald-300">+ 新建指标</button>
            </div>
            {periodCfg.error && <div className="p-2 rounded bg-rose-500/10 border border-rose-500/30 text-xs font-mono text-rose-300">{periodCfg.error}</div>}
            <div className="flex gap-2">
              <button onClick={() => periodCfg.reload()} className="px-3 py-1.5 rounded bg-[#1A2233] text-gray-300 text-xs"><ReloadIcon className="w-3 h-3 inline mr-1" />重载</button>
              <button onClick={async () => { if (!cfgDraft) return; const ok = await periodCfg.save(cfgDraft); setToast(ok ? '配置已保存' : '保存失败'); }} disabled={!cfgDraft || periodCfg.saving} className="px-3 py-1.5 rounded bg-emerald-600 text-white text-xs disabled:opacity-50"><Save className="w-3 h-3 inline mr-1" />保存</button>
            </div>
            {cfgDraft?.groups.map((g, gi) => (
              <div key={g.id} className="p-3 rounded-lg bg-[#111622] border border-[#1F2937] space-y-2">
                <button onClick={() => setCfgDraft({ ...cfgDraft, groups: cfgDraft.groups.map((x, i) => i === gi ? { ...x, enabled: !x.enabled } : x) })} className="text-xs font-mono font-bold text-white">
                  {g.enabled ? '✓' : '□'} {g.id} 组
                </button>
                <div className="flex flex-wrap gap-1.5">
                  {g.members.map((m, mi) => (
                    <button key={m.period} onClick={() => setCfgDraft({ ...cfgDraft, groups: cfgDraft.groups.map((x, i) => i === gi ? { ...x, members: x.members.map((y, j) => j === mi ? { ...y, enabled: !y.enabled } : y) } : x) })} className={`px-2 py-1 rounded text-[11px] font-mono border ${m.enabled ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-300' : 'border-[#1F2937] text-gray-500'}`}>{periodLabel(m.period)} {m.enabled ? '开' : '关'}</button>
                  ))}
                </div>
              </div>
            ))}
          </div>
        )}
        </main>
      </div>

      {selected && (
        <div className="fixed inset-0 z-40 flex justify-end bg-black/50" onClick={() => setSelected(null)}>
          <div className="w-full max-w-md bg-[#111622] border-l border-[#1F2937] h-full flex flex-col" onClick={(e) => e.stopPropagation()}>
            <div className="px-3 py-2 border-b border-[#1F2937] flex items-center justify-between">
              <div><div className="font-mono font-bold text-lg text-white">{selected.symbol}</div><div className="text-[10px] font-mono text-gray-500">{selected.secType} · conId: {selected.conId ?? '未解析'}</div></div>
              <button onClick={() => setSelected(null)} className="p-1.5 text-gray-400 hover:text-white"><X className="w-4 h-4" /></button>
            </div>
            <div className="p-4 space-y-3 overflow-y-auto">
              {selected.errorMsg && <div className="p-3 rounded-lg bg-rose-500/10 border border-rose-500/30 text-xs font-mono text-rose-300 flex gap-2"><AlertOctagon className="w-4 h-4 shrink-0" /><span>{selected.errorMsg}</span></div>}
              <div className="p-3 rounded-lg bg-[#0B0E14] border border-[#1F2937] space-y-2 font-mono text-[11px]">
                <div className="flex justify-between"><span className="text-gray-500">状态</span><StatusBadge s={selected.alertStatus} /></div>
                <div className="flex justify-between"><span className="text-gray-500">闹钟</span><span className={alerts[selected.symbol]?.alarm ? 'text-amber-300' : 'text-gray-600'}>{alerts[selected.symbol]?.alarm ? '已开启' : '未开启'}</span></div>
                <div className="flex justify-between"><span className="text-gray-500">周期</span><span className="text-emerald-300">{Object.entries(alerts[selected.symbol]?.periods ?? {}).flatMap(([g, ps]) => ps.map((p) => `${g}:${periodLabel(p)}`)).join(', ') || '未配置'}</span></div>
                <div className="flex justify-between"><span className="text-gray-500">指标</span><span className="text-blue-300">{(alerts[selected.symbol]?.indicator_ids ?? []).map((id) => snap.indicators?.indicators.find((i) => i.id === id)?.label ?? id).join(', ') || '未配置'}</span></div>
              </div>
              <div className="p-3 rounded-lg bg-amber-500/10 border border-amber-500/30 text-[11px] text-amber-200 leading-relaxed">
                <div className="font-mono font-bold mb-1 flex items-center gap-1.5"><AlertTriangle className="w-3.5 h-3.5" />精度提醒</div>
                盘中用 IBKR 非合并 Trades bar（整点切分），富途合并 kline 半点切分、数据源不同。两边 CD buy 落点会有差异，收盘后需用本地合并数据复核。
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

/// 读取进度卡片：一张矩阵，行=票、列=周期（按 periods.json 组分段标注），格=真实根数/状态。
function ProgressCard({ snap, cfg }: { snap: Snapshot; cfg: PeriodConfig | null }) {
  const [open, setOpen] = useState(true);
  if (!cfg) return null;
  const cols = cfg.groups.flatMap((g) => g.members.map((m) => ({ group: g.id, period: m.period })));
  return (
    <section className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
      <div className="px-4 py-3 border-b border-[#1F2937] flex items-center justify-between flex-wrap gap-2">
        <div className="flex items-center gap-3 flex-wrap">
          <h2 className="text-sm font-semibold text-white">扫描进度</h2>
        </div>
        <button onClick={() => setOpen(!open)} className="px-2 py-1 rounded text-[10px] font-mono border border-[#1F2937] text-gray-400 hover:text-gray-200">{open ? '收起' : '展开'}</button>
      </div>
      {open && (
        <div className="overflow-x-auto">
          <table className="w-full text-left border-collapse text-[11px] font-mono">
            <thead>
              <tr className="bg-[#0B0E14] text-gray-400 border-b border-[#1F2937]">
                <th className="py-1.5 px-3">票</th>
                {cfg.groups.map((g) => <th key={g.id} colSpan={g.members.length} className="py-1 px-2 text-center border-l border-[#1F2937] text-blue-300">{g.id} 组</th>)}
                <th className="py-1.5 px-3 text-right border-l border-[#1F2937]">更新于</th>
              </tr>
              <tr className="bg-[#0B0E14] text-gray-500 border-b border-[#1F2937]">
                <th className="py-1 px-3" />
                {cols.map((c) => <th key={`${c.group}-${c.period}`} className="py-1 px-2 text-center border-l border-[#1F2937]/60">{periodLabel(c.period)}</th>)}
                <th className="py-1 px-3" />
              </tr>
            </thead>
            <tbody className="divide-y divide-[#1F2937]/70">
              {snap.tickers.map((t) => (
                <tr key={t.symbol} className="hover:bg-[#172033]">
                  <td className="py-1.5 px-3 font-bold text-white">{t.symbol}</td>
                  {cols.map((c) => {
                    const v = t.barCounts?.[c.period] ?? '—';
                    const bad = /缺口|无权限|无数据|失败/.test(v);
                    return <td key={`${c.group}-${c.period}`} className={`py-1.5 px-2 text-center border-l border-[#1F2937]/60 ${bad ? 'text-rose-400' : v === '—' ? 'text-gray-600' : 'text-emerald-300'}`}>{v}</td>;
                  })}
                  <td className="py-1.5 px-3 text-right text-gray-500 border-l border-[#1F2937]">{t.updatedAt ? t.updatedAt.slice(11, 19) : '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

function StatusBadge({ s }: { s: string }) {
  if (s === 'normal') return <span className="text-emerald-400 font-mono text-[11px]">正常</span>;
  if (s === 'pending') return <span className="text-gray-400 font-mono text-[11px]">待首次扫描</span>;
  if (s === 'skipped') return <span className="text-amber-400 font-mono text-[11px]">已跳过</span>;
  if (s === 'push_failed') return <span className="text-rose-400 font-mono text-[11px]">推送失败</span>;
  return <span className="text-gray-500 font-mono text-[11px]">{s}</span>;
}
