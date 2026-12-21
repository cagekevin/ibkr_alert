import { useEffect, useState, type ReactNode } from 'react';
import {
  Activity, MessageSquare, Terminal, Clock, AlertTriangle, Lock,
  X, AlertOctagon, Settings2, Save, RotateCcw as ReloadIcon, CheckCircle2, WifiOff,
} from 'lucide-react';
import { useSnapshot } from './useSnapshot';
import { usePeriodConfig } from './usePeriodConfig';
import type { Snapshot, TickerRow, DiscordMessage, LogEntry, PeriodConfig } from './types';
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
const periodLabel = (period: string) => PERIOD_LABEL[period] ?? period;
/** 从去重键 {票, 周期, bar_ts} 取信号 bar 的 unix 秒，用于按信号时间倒序。 */
const barTs = (m: DiscordMessage) => Number(m.dedupKey.split('|')[2]) || 0;

const connMeta: Record<string, { label: string; cls: string }> = {
  connected: { label: '已连接', cls: 'text-emerald-400 border-emerald-500/30 bg-emerald-500/10' },
  connecting: { label: '连接中…', cls: 'text-amber-400 border-amber-500/30 bg-amber-500/10' },
  failed: { label: '引擎未就绪 · 看日志', cls: 'text-rose-400 border-rose-500/30 bg-rose-500/10' },
};

/** farm 状态：显示最近一次该 code 的时刻（真实日志），不是「出现过就永久 OK」。 */
function farmState(logs: LogEntry[], code: string): string {
  const last = [...logs].reverse().find((l) => l.code === code);
  return last ? last.ts : '--';
}

export default function App() {
  const { data, error } = useSnapshot();
  const periodCfg = usePeriodConfig();
  const [cfgDraft, setCfgDraft] = useState<PeriodConfig | null>(null);
  const [activeTab, setActiveTab] = useState('monitor');
  const [selected, setSelected] = useState<TickerRow | null>(null);
  const [logFilter, setLogFilter] = useState('全部');
  const [toast, setToast] = useState<string | null>(null);
  const [sessionMode, setSessionMode] = useState<string | null>(null);
  const [clock, setClock] = useState('');

  // 档位从 .env 读（唯一真相源）：mount 读一次，切换后再读回，不靠本地猜。
  const refreshSessionMode = () => invoke<string>('get_session_mode').then(setSessionMode).catch(() => {});
  useEffect(() => { refreshSessionMode(); }, []);

  // 前端实时钟（北京时间，每秒走），不再依赖引擎每 20 秒 tick 才更新的快照时钟。
  useEffect(() => {
    const tick = () => setClock(
      new Intl.DateTimeFormat('zh-CN', {
        timeZone: 'Asia/Shanghai', year: 'numeric', month: '2-digit', day: '2-digit',
        hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false,
      }).format(new Date()).replace(/\//g, '-')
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
    const t = window.setTimeout(() => setToast(null), 3200);
    return () => window.clearTimeout(t);
  }, [toast]);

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
  const hits = snap.messages.filter((m) => m.status === 'delivered');
  const failures = snap.messages.filter((m) => m.status === 'failed');
  const activeTickers = snap.tickers.filter((t) => t.alertStatus === 'normal');
  const skipped = snap.tickers.filter((t) => t.alertStatus === 'skipped');
  const filteredLogs = logFilter === '全部' ? snap.logs : snap.logs.filter((l) => l.bucket === logFilter);

  const tabs = [
    { id: 'monitor', label: '盘中监控', icon: Activity },
    { id: 'push', label: '推送记录', icon: MessageSquare, badge: snap.messages.length },
    { id: 'logs', label: '运行日志', icon: Terminal },
    { id: 'config', label: '周期配置', icon: Settings2 },
  ];

  return (
    <div className="min-h-screen bg-[#0B0E14] text-gray-200 flex flex-col font-sans">
      {toast && (
        <div className="fixed bottom-5 right-5 z-50 px-4 py-2.5 rounded-lg bg-[#111622] border border-emerald-500/40 shadow-2xl flex items-center gap-2 text-xs font-mono text-emerald-300">
          <CheckCircle2 className="w-4 h-4 shrink-0" />{toast}
        </div>
      )}

      <header className="sticky top-0 z-30 bg-[#0B0E14]/95 backdrop-blur border-b border-[#1F2937] px-4 py-2.5 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <div className="w-8 h-8 rounded-lg bg-emerald-500/15 border border-emerald-500/40 flex items-center justify-center text-emerald-400 font-mono font-bold text-sm">CD</div>
          <div>
            <div className="flex items-center gap-2">
              <h1 className="text-sm md:text-base font-semibold text-white">IBKR Alert · CD buy 盘中提醒</h1>
              <span className="hidden sm:inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-slate-800 border border-[#1F2937] text-[10px] font-mono text-emerald-400">
                <Lock className="w-2.5 h-2.5" />只读行情
              </span>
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
                        await refreshSessionMode(); // 从 .env 读回真实值，失败/外部改动都能反映
                        setToast(`已切到 ${m.label} · 下一轮扫描起生效`);
                      } catch (e) {
                        setToast(`切换失败: ${e instanceof Error ? e.message : String(e)}`);
                      }
                    }}
                    className={`px-1.5 py-0.5 rounded text-[10px] font-mono border transition ${active ? 'bg-blue-500/20 border-blue-500/50 text-blue-300' : 'bg-[#0B0E14] border-[#1F2937] text-gray-500 hover:text-gray-300'}`}
                  >{m.label}</button>
                );
              })}
            </div>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <span className={`inline-flex items-center gap-2 px-2.5 py-1.5 rounded-md border text-xs font-mono ${cm.cls}`}>
            <span className="w-2 h-2 rounded-full animate-pulse bg-current" />{cm.label}
          </span>
          <span className="hidden md:inline-flex items-center gap-2 px-2.5 py-1.5 rounded-md bg-[#111622] border border-[#1F2937] text-[11px] font-mono text-gray-400">
            farm 2104:{farmState(snap.logs, '2104')} / 2106:{farmState(snap.logs, '2106')}
          </span>
          <span className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-md bg-[#111622] border border-[#1F2937] text-[11px] font-mono text-gray-300">
            <Clock className="w-3.5 h-3.5 text-emerald-400" />{clock || '—'}
          </span>
        </div>
      </header>

      <div className="flex flex-1 overflow-hidden">
        <aside className="w-16 md:w-48 shrink-0 bg-[#111622] border-r border-[#1F2937] py-3">
          <nav className="space-y-1 px-2">
            {tabs.map((t) => {
              const Icon = t.icon;
              const active = activeTab === t.id;
              return (
                <button key={t.id} onClick={() => setActiveTab(t.id)}
                  className={`w-full flex items-center justify-between px-3 py-2.5 rounded-lg text-xs font-medium transition ${
                    active ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30' : 'text-gray-400 hover:bg-[#1A2233] border border-transparent'
                  }`}>
                  <span className="flex items-center gap-2.5"><Icon className="w-4 h-4" /><span className="hidden md:inline">{t.label}</span></span>
                  {t.badge !== undefined && <span className="hidden md:inline font-mono text-[10px]">{t.badge}</span>}
                </button>
              );
            })}
          </nav>
        </aside>

        <main className="flex-1 overflow-y-auto p-4 md:p-5 space-y-5">
          {activeTab === 'monitor' && (
            <>
              <div className="grid grid-cols-2 lg:grid-cols-4 gap-3">
                <Kpi label="监控标的" value={String(activeTickers.length)} sub={`跳过 ${skipped.length}`} />
                <Kpi label="命中 (已送达)" value={String(hits.length)} sub="全部历史 · 北京时间" />
                <Kpi label="推送失败" value={String(failures.length)} sub="未写 state，待补推" tone={failures.length ? 'rose' : undefined} />
                <Kpi label="历史请求数" value={String(snap.pacingCount)} sub="本次运行累计" />
              </div>

              <ProgressCard snap={snap} cfg={periodCfg.config} />

              <div className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
                <div className="px-4 py-3 border-b border-[#1F2937]">
                  <h2 className="text-sm font-semibold text-white">命中记录</h2>
                  <p className="text-[11px] font-mono text-gray-500 mt-0.5">全部已推历史 · 北京时间 · 按信号时间倒序 · 点票看状态</p>
                </div>
                <GroupedRecords
                  messages={snap.messages}
                  cfg={periodCfg.config}
                  tickers={snap.tickers}
                  emptyText="暂无命中"
                  renderItem={(m) => (
                    <HitRow key={m.id} m={m} onClick={() => {
                      const t = snap.tickers.find((x) => x.symbol === m.ticker);
                      if (t) setSelected(t);
                    }} />
                  )}
                />
              </div>

              <div className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
                <div className="px-4 py-3 border-b border-[#1F2937]">
                  <h2 className="text-sm font-semibold text-white">标的清单</h2>
                  <p className="text-[11px] font-mono text-gray-500 mt-0.5">状态直接来自引擎；conId 解析成功后显示</p>
                </div>
                <div className="overflow-x-auto">
                  <table className="w-full text-left border-collapse">
                    <thead>
                      <tr className="bg-[#0B0E14] text-[11px] font-mono text-gray-400 border-b border-[#1F2937]">
                        <th className="py-2 px-4">Ticker</th>
                        <th className="py-2 px-3">conId</th>
                        <th className="py-2 px-3">合约</th>
                        <th className="py-2 px-3">状态</th>
                        <th className="py-2 px-3">最新 bar</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-[#1F2937]/70 text-xs">
                      {snap.tickers.map((t) => (
                        <tr key={t.symbol} onClick={() => setSelected(t)} className="hover:bg-[#172033] cursor-pointer">
                          <td className="py-2.5 px-4 font-mono font-bold text-white">
                            {t.symbol}
                            {snap.sessionMode === 'full' && t.nightDataMissing && (
                              <span className="ml-2 px-1.5 py-0.5 rounded bg-slate-500/15 text-[9px] text-slate-300">无夜盘</span>
                            )}
                          </td>
                          <td className="py-2.5 px-3 font-mono text-gray-300">{t.conId ?? '—'}</td>
                          <td className="py-2.5 px-3 font-mono text-gray-500">{t.secType}</td>
                          <td className="py-2.5 px-3"><StatusBadge s={t.alertStatus} /></td>
                          <td className="py-2.5 px-3 font-mono text-gray-500">{t.lastBarTs ?? '—'}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            </>
          )}

          {activeTab === 'push' && (
            <div className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
              <div className="px-4 py-3 border-b border-[#1F2937] flex items-center justify-between">
                <h2 className="text-sm font-semibold text-white">Discord 推送记录</h2>
                <span className="text-[11px] font-mono text-gray-500">delivered {hits.length} · failed {failures.length}</span>
              </div>
              <GroupedRecords
                messages={snap.messages}
                cfg={periodCfg.config}
                tickers={snap.tickers}
                emptyText="暂无推送"
                renderItem={(m) => <PushCard key={m.id} m={m} />}
              />
            </div>
          )}

          {activeTab === 'logs' && (
            <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
              <div className="lg:col-span-2 bg-[#111622] border border-[#1F2937] rounded-xl flex flex-col overflow-hidden">
                <div className="px-4 py-3 border-b border-[#1F2937] flex flex-wrap items-center justify-between gap-2">
                  <span className="text-sm font-semibold text-white">运行日志（语义分桶）</span>
                  <div className="flex flex-wrap gap-1.5">
                    {['全部', 'Fatal', 'Recoverable', 'NoData', 'Warn', 'Info', 'Unknown'].map((b) => (
                      <button key={b} onClick={() => setLogFilter(b)} className={`px-2 py-1 rounded text-[10px] font-mono border transition ${logFilter === b ? 'bg-blue-500/20 border-blue-500/50 text-blue-300' : 'bg-[#0B0E14] border-[#1F2937] text-gray-400'}`}>{b}</button>
                    ))}
                  </div>
                </div>
                <div className="p-3 space-y-1 font-mono text-[11px] max-h-[540px] overflow-y-auto bg-[#0B0E14]">
                  {filteredLogs.length === 0 ? (
                    <div className="p-4 text-center text-gray-500">暂无日志</div>
                  ) : filteredLogs.map((l) => (
                    <div key={l.id} className="flex gap-2 px-2 py-1.5 rounded hover:bg-[#111622]">
                      <span className="text-gray-500 shrink-0">{l.ts}</span>
                      <span className={`w-24 shrink-0 font-semibold ${bucketColor(l.bucket)}`}>[{l.bucket}]</span>
                      <span className="text-gray-400 w-12 shrink-0">{l.code}</span>
                      <span className="text-gray-200 break-all">{l.msg}</span>
                    </div>
                  ))}
                </div>
              </div>
              <div className="space-y-4">
                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4">
                  <h3 className="text-xs font-mono font-bold text-white mb-2">state.json 去重键</h3>
                  {snap.stateRecords.length === 0 ? (
                    <p className="text-[11px] text-gray-500">暂无已推记录</p>
                  ) : (
                    <div className="space-y-1 max-h-56 overflow-y-auto">
                      {snap.stateRecords.map((r, i) => (
                        <div key={i} className="p-2 rounded bg-[#0B0E14] font-mono text-[10px] text-emerald-300 truncate">{r.key}</div>
                      ))}
                    </div>
                  )}
                </div>
                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4">
                  <h3 className="text-xs font-mono font-bold text-white mb-2">已解析合约 conId</h3>
                  {snap.tickers.filter((t) => t.conId !== null).length === 0 ? (
                    <p className="text-[11px] text-gray-500">暂无</p>
                  ) : (
                    <div className="space-y-1 font-mono text-[10px] text-gray-400">
                      {snap.tickers.filter((t) => t.conId !== null).map((t) => (
                        <div key={t.symbol}>{t.symbol} → <span className="text-white">{t.conId}</span></div>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}

          {activeTab === 'config' && (
            <div className="space-y-4 max-w-3xl">
              <div className="flex items-center justify-between">
                <div>
                  <h2 className="text-sm font-mono font-bold text-white">周期分组与两级开关</h2>
                  <p className="text-[11px] text-gray-500 mt-1">改配置即时生效，不用重启。组关→整组跳过；成员关→单独跳过。</p>
                </div>
                <div className="flex gap-2">
                  <button onClick={() => periodCfg.reload()} className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-[#1A2233] text-gray-300 text-xs"><ReloadIcon className="w-3.5 h-3.5" />重载</button>
                  <button
                    onClick={async () => {
                      if (!cfgDraft) return;
                      const ok = await periodCfg.save(cfgDraft);
                      setToast(ok ? '配置已保存并即时生效' : '保存失败');
                    }}
                    disabled={periodCfg.saving || !cfgDraft}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-emerald-600 disabled:opacity-50 text-white text-xs"
                  ><Save className="w-3.5 h-3.5" />{periodCfg.saving ? '保存中' : '保存'}</button>
                </div>
              </div>
              {periodCfg.error && (
                <div className="p-3 rounded-lg bg-rose-500/10 border border-rose-500/30 text-xs font-mono text-rose-300 flex gap-2"><AlertOctagon className="w-4 h-4 shrink-0" /><span>{periodCfg.error}</span></div>
              )}
              {!cfgDraft ? (
                <div className="p-6 rounded-xl bg-[#111622] text-center text-xs font-mono text-gray-500">加载配置中…</div>
              ) : cfgDraft.groups.map((g, gi) => (
                <div key={g.id} className="bg-[#111622] border border-[#1F2937] rounded-xl p-4 space-y-3">
                  <div className="flex items-center justify-between">
                    <div className="flex items-center gap-3">
                      <button onClick={() => setCfgDraft({ ...cfgDraft, groups: cfgDraft.groups.map((x, i) => i === gi ? { ...x, enabled: !x.enabled } : x) })}
                        className={`w-9 h-5 rounded-full relative transition ${g.enabled ? 'bg-emerald-600' : 'bg-gray-600'}`}>
                        <span className={`absolute top-0.5 w-4 h-4 rounded-full bg-white transition ${g.enabled ? 'left-[18px]' : 'left-0.5'}`} />
                      </button>
                      <span className="font-mono font-bold text-white text-sm">{g.id}</span>
                      <span className="text-[10px] font-mono text-gray-500">trend_ref = {g.trend_ref}</span>
                    </div>
                    <span className={`text-[10px] font-mono ${g.enabled ? 'text-emerald-400' : 'text-gray-500'}`}>{g.enabled ? '开启' : '关闭'}</span>
                  </div>
                  <div className="grid grid-cols-2 md:grid-cols-4 gap-2 pl-3">
                    {g.members.map((m, mi) => (
                      <button key={m.period}
                        onClick={() => setCfgDraft({ ...cfgDraft, groups: cfgDraft.groups.map((x, i) => i === gi ? { ...x, members: x.members.map((y, j) => j === mi ? { ...y, enabled: !y.enabled } : y) } : x) })}
                        className={`flex items-center justify-between px-3 py-2 rounded-lg border text-xs font-mono ${m.enabled ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-300' : 'bg-[#0B0E14] border-[#1F2937] text-gray-500'}`}
                      ><span>{m.period}</span><span>{m.enabled ? '开' : '关'}</span></button>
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
            <div className="px-4 py-3 border-b border-[#1F2937] flex items-center justify-between">
              <div>
                <div className="font-mono font-bold text-lg text-white">{selected.symbol}</div>
                <div className="text-[10px] font-mono text-gray-500">{selected.secType} · conId: {selected.conId ?? '未解析'}</div>
              </div>
              <button onClick={() => setSelected(null)} className="p-1.5 text-gray-400 hover:text-white"><X className="w-4 h-4" /></button>
            </div>
            <div className="p-4 space-y-3 overflow-y-auto">
              {selected.errorMsg && (
                <div className="p-3 rounded-lg bg-rose-500/10 border border-rose-500/30 text-xs font-mono text-rose-300 flex gap-2"><AlertOctagon className="w-4 h-4 shrink-0" /><span>{selected.errorMsg}</span></div>
              )}
              <div className="p-3 rounded-lg bg-[#0B0E14] border border-[#1F2937] space-y-2 font-mono text-[11px]">
                <div className="flex justify-between"><span className="text-gray-500">状态</span><StatusBadge s={selected.alertStatus} /></div>
                <div className="flex justify-between"><span className="text-gray-500">最新 bar</span><span className="text-gray-200">{selected.lastBarTs ?? '—'}</span></div>
                <div className="flex justify-between"><span className="text-gray-500">命中周期</span><span className="text-emerald-300">{[...new Set(snap.messages.filter((m) => m.ticker === selected.symbol).map((m) => periodLabel(m.timeframe)))].join(', ') || '—'}</span></div>
              </div>
              <div className="p-3 rounded-lg bg-amber-500/10 border border-amber-500/30 text-[11px] text-amber-200 leading-relaxed">
                <div className="font-mono font-bold mb-1 flex items-center gap-1.5"><AlertTriangle className="w-3.5 h-3.5" />精度提醒</div>
                盘中用 IBKR 非合并 Trades bar，1h 按整点切分；富途合并 kline 按半点切分、数据也不同源。
                两边 CD buy 落点会有差异，收盘后需用本地合并 kline 复核，不拿盘中信号当最终结论。
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

/// 按股票折叠/展开，每只票只看自己的记录；展开后按 periods.json 的组分区
/// （两组对应不同趋势参照/交易方法）。票顺序跟标的清单，组归属唯一来自配置。
function GroupedRecords({
  messages,
  cfg,
  tickers,
  emptyText,
  renderItem,
}: {
  messages: DiscordMessage[];
  cfg: PeriodConfig | null;
  tickers: TickerRow[];
  emptyText: string;
  renderItem: (m: DiscordMessage) => ReactNode;
}) {
  const [open, setOpen] = useState<Record<string, boolean>>({});
  if (messages.length === 0) {
    return <div className="p-8 text-center text-xs font-mono text-gray-500">{emptyText}</div>;
  }
  if (!cfg) {
    return <div className="p-8 text-center text-xs font-mono text-gray-500">分组配置加载中…</div>;
  }
  const periodToGroup = new Map<string, string>();
  for (const g of cfg.groups) {
    for (const m of g.members) periodToGroup.set(m.period, g.id);
  }
  const methodLabel = (trendRef: string) =>
    trendRef === 'daily' ? '日线趋势 · 日内抄底' : trendRef === 'weekly' ? '周线趋势 · 波段抄底' : `趋势参照 ${trendRef}`;

  const byTicker = new Map<string, DiscordMessage[]>();
  for (const m of messages) {
    const arr = byTicker.get(m.ticker) ?? [];
    arr.push(m);
    byTicker.set(m.ticker, arr);
  }
  // 票顺序跟标的清单，清单外有历史记录的票排后面
  const order = [...tickers.map((t) => t.symbol), ...[...byTicker.keys()].filter((s) => !tickers.some((t) => t.symbol === s))];
  const symbols = order.filter((s) => byTicker.has(s));
  const allOpen = symbols.length > 0 && symbols.every((s) => open[s]);

  return (
    <div>
      <div className="px-4 py-2 bg-[#0B0E14]/60 border-b border-[#1F2937] flex items-center justify-between">
        <span className="text-[10px] font-mono text-gray-500">{symbols.length} 只票 · 点击展开看各自记录</span>
        <button
          onClick={() => {
            const next: Record<string, boolean> = {};
            for (const s of symbols) next[s] = !allOpen;
            setOpen(next);
          }}
          className="px-2 py-1 rounded text-[10px] font-mono border border-[#1F2937] text-gray-400 hover:text-gray-200"
        >{allOpen ? '全部收起' : '全部展开'}</button>
      </div>
      {symbols.map((sym) => {
        // 按信号时间倒序（bar_ts 越大越新），不是按推送/存储顺序。
        const mine = byTicker.get(sym)!.slice().sort((a, b) => barTs(b) - barTs(a));
        const isOpen = !!open[sym];
        return (
          <div key={sym} className="border-b border-[#1F2937] last:border-b-0">
            <button
              onClick={() => setOpen((o) => ({ ...o, [sym]: !o[sym] }))}
              className="w-full px-4 py-2.5 flex items-center gap-3 hover:bg-[#172033] text-left"
            >
              <span className="text-xs font-mono text-gray-500 w-3">{isOpen ? '▾' : '▸'}</span>
              <span className="font-mono font-bold text-white text-sm">{sym}</span>
              <span className="text-[10px] font-mono text-emerald-400">{mine.length} 条命中</span>
            </button>
            {isOpen && (
              <div>
                {cfg.groups.map((g) => {
                  const items = mine.filter((m) => periodToGroup.get(m.timeframe) === g.id);
                  if (items.length === 0) return null;
                  return (
                    <div key={g.id}>
                      <div className="px-4 py-1.5 bg-[#0B0E14]/60 flex flex-wrap items-center gap-x-3 gap-y-1 border-y border-[#1F2937]/70">
                        <span className="text-[10px] font-mono font-bold text-emerald-300">{g.id} 组</span>
                        <span className="text-[10px] font-mono text-blue-300">{methodLabel(g.trend_ref)}</span>
                        <span className="text-[10px] font-mono text-gray-500">{items.length} 条</span>
                      </div>
                      <DayTimeline items={items} renderItem={renderItem} />
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}

/// 读取进度卡片：一张矩阵，行=票、列=周期（按 periods.json 组分段标注），
/// 格=真实根数/状态串（引擎填），行末=该票最近扫描时刻。可折叠。
function ProgressCard({ snap, cfg }: { snap: Snapshot; cfg: PeriodConfig | null }) {
  const [open, setOpen] = useState(true);
  const [groupOpen, setGroupOpen] = useState<Record<string, boolean>>({});
  if (!cfg) return null;
  // 列顺序：按配置的组顺序，组内按成员顺序；合并成一张表，不拆两个区块。
  const cols = cfg.groups.flatMap((g) => g.members.map((m) => ({ group: g.id, period: m.period })));
  const lastUpdate = snap.lastScanAt ? snap.lastScanAt.slice(11, 19) : '—';

  return (
    <div className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
      <div className="px-4 py-3 border-b border-[#1F2937] flex items-center justify-between flex-wrap gap-2">
        <div className="flex items-center gap-3 flex-wrap">
          <h2 className="text-sm font-semibold text-white">读取进度</h2>
          <span className="text-[10px] font-mono text-gray-500">最后更新 {lastUpdate} · 每轮 tick 刷新</span>
        </div>
        <button onClick={() => setOpen(!open)} className="px-2 py-1 rounded text-[10px] font-mono border border-[#1F2937] text-gray-400 hover:text-gray-200">
          {open ? '收起' : '展开'}
        </button>
      </div>
      {open && (
        <div className="overflow-x-auto">
          <table className="w-full text-left border-collapse text-[11px] font-mono">
            <thead>
              <tr className="bg-[#0B0E14] text-gray-400 border-b border-[#1F2937]">
                <th className="py-1.5 px-3 sticky left-0 bg-[#0B0E14]">票</th>
                {cfg.groups.map((g) => (
                  <th key={g.id} colSpan={g.members.length} className="py-1 px-2 text-center border-l border-[#1F2937]">
                    <button onClick={() => setGroupOpen((o) => ({ ...o, [g.id]: o[g.id] === false }))} className="text-blue-300 hover:text-blue-200">
                      {g.id} 组 <span className="text-gray-600">{groupOpen[g.id] === false ? '▸' : '▾'}</span>
                    </button>
                  </th>
                ))}
                <th className="py-1.5 px-3 text-right border-l border-[#1F2937]">更新于</th>
              </tr>
              <tr className="bg-[#0B0E14] text-gray-500 border-b border-[#1F2937]">
                <th className="py-1 px-3" />
                {cols.map((c) => (
                  <th key={`${c.group}-${c.period}`} className="py-1 px-2 text-center border-l border-[#1F2937]/60">{periodLabel(c.period)}</th>
                ))}
                <th className="py-1 px-3" />
              </tr>
            </thead>
            <tbody className="divide-y divide-[#1F2937]/70">
              {snap.tickers.map((t) => (
                <tr key={t.symbol} className="hover:bg-[#172033]">
                  <td className="py-1.5 px-3 font-bold text-white sticky left-0 bg-[#111622]">{t.symbol}</td>
                  {cols.map((c) => {
                    if (groupOpen[c.group] === false) return null;
                    const v = t.barCounts?.[c.period] ?? '—';
                    const bad = v === '缺口' || v === '无权限' || v === '无数据' || v === '拉取失败' || v === '合约失败';
                    return (
                      <td key={`${c.group}-${c.period}`} className={`py-1.5 px-2 text-center border-l border-[#1F2937]/60 ${bad ? 'text-rose-400' : v === '—' ? 'text-gray-600' : 'text-emerald-300'}`}>{v}</td>
                    );
                  })}
                  <td className="py-1.5 px-3 text-right text-gray-500 border-l border-[#1F2937]">{t.updatedAt ? t.updatedAt.slice(11, 19) : '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

/// 北京时间自然日分块的竖线时间轴：每个节点直接写「时间 · 几小时 · CD buy」。
/// 按日倒序、日内倒序，点节点出详情。时间看得见、不重叠、一眼看懂。
function DayTimeline({
  items,
  renderItem,
}: {
  items: DiscordMessage[];
  renderItem: (m: DiscordMessage) => ReactNode;
}) {
  const [picked, setPicked] = useState<string | null>(null);
  // signalTime = "YYYY-MM-DD HH:MM:SS 北京时间"；按北京时间自然日分块。
  const byDay = new Map<string, DiscordMessage[]>();
  for (const m of items) {
    const day = m.signalTime.slice(0, 10);
    const arr = byDay.get(day) ?? [];
    arr.push(m);
    byDay.set(day, arr);
  }
  const days = [...byDay.keys()].sort((a, b) => b.localeCompare(a)); // 日倒序

  return (
    <div className="px-4 py-2 space-y-3">
      {days.map((day) => {
        // 日内也按信号时间倒序（signalTime 是北京时间串，字典序即时间序）。
        const rows = byDay.get(day)!.slice().sort((a, b) => b.signalTime.localeCompare(a.signalTime));
        return (
          <div key={day} className="bg-[#0B0E14] border border-[#1F2937] rounded-lg overflow-hidden">
            <div className="px-3 py-1.5 text-[11px] font-mono text-gray-300 border-b border-[#1F2937]">{day}（北京时间）· {rows.length} 条</div>
            <div className="px-3 py-2">
              <div className="border-l-2 border-emerald-500/30 ml-2 pl-4 space-y-1">
                {rows.map((m) => {
                  const hhmm = m.signalTime.slice(11, 16);
                  const isPicked = picked === m.id;
                  return (
                    <button
                      key={m.id}
                      onClick={() => setPicked(isPicked ? null : m.id)}
                      className={`relative w-full text-left flex items-center gap-3 px-2 py-1.5 rounded hover:bg-[#172033] ${isPicked ? 'bg-[#172033]' : ''}`}
                    >
                      <span className={`absolute -left-[21px] w-2.5 h-2.5 rounded-full border ${m.status === 'failed' ? 'bg-rose-500 border-rose-300' : 'bg-emerald-500 border-emerald-300'} ${isPicked ? 'ring-2 ring-white' : ''}`} />
                      <span className="text-[11px] font-mono text-gray-300">{hhmm}</span>
                      <span className="text-[11px] font-mono text-blue-300">{periodLabel(m.timeframe)}</span>
                      <span className="text-[11px] font-mono font-bold text-emerald-300">CD buy</span>
                      {m.status === 'failed' && <span className="text-[10px] font-mono text-rose-400">推送失败</span>}
                    </button>
                  );
                })}
              </div>
            </div>
            {picked && rows.some((m) => m.id === picked) && (
              <div className="border-t border-[#1F2937] bg-[#111622]">
                {renderItem(rows.find((m) => m.id === picked)!)}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}

function Kpi({ label, value, sub, tone }: { label: string; value: string; sub: string; tone?: 'rose' }) {
  return (
    <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4">
      <div className="text-xs text-gray-400">{label}</div>
      <div className="mt-2 text-2xl font-mono font-bold text-white">{value}</div>
      <div className={`mt-1 text-[10px] font-mono ${tone === 'rose' ? 'text-rose-400' : 'text-gray-500'}`}>{sub}</div>
    </div>
  );
}

function StatusBadge({ s }: { s: string }) {
  if (s === 'normal') return <span className="text-emerald-400 font-mono text-[11px]">正常</span>;
  if (s === 'pending') return <span className="text-gray-400 font-mono text-[11px]">待首次扫描</span>;
  if (s === 'skipped') return <span className="text-amber-400 font-mono text-[11px]">已跳过</span>;
  if (s === 'push_failed') return <span className="text-rose-400 font-mono text-[11px]">推送失败</span>;
  return <span className="text-gray-500 font-mono text-[11px]">{s}</span>;
}

/// 一句话说清：什么时间、几小时、出现了什么信号。送达时间不展示（对用户无意义）。
function HitRow({ m, onClick }: { m: DiscordMessage; onClick?: () => void }) {
  return (
    <div onClick={onClick} className={`px-4 py-2.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs font-mono ${onClick ? 'cursor-pointer hover:bg-[#172033]' : ''}`}>
      <span className="text-gray-300">{m.signalTime}</span>
      <span className="text-blue-300">{periodLabel(m.timeframe)}</span>
      <span className="font-bold text-emerald-300">CD buy 信号</span>
      {m.status === 'failed' && <span className="text-rose-400 text-[10px]">推送失败·待补推</span>}
    </div>
  );
}

function PushCard({ m }: { m: DiscordMessage }) {
  return (
    <div className={`p-3 border-l-4 ${m.status === 'failed' ? 'bg-rose-500/5 border-rose-500' : 'bg-[#0B0E14] border-emerald-500'}`}>
      <div className="text-xs font-mono text-gray-200">
        <span className="text-gray-300">{m.signalTime}</span>
        <span className="mx-2 text-blue-300">{periodLabel(m.timeframe)}</span>
        <span className="font-bold text-emerald-300">CD buy 信号</span>
        {m.status === 'failed' && <span className="ml-2 text-rose-400 text-[10px]">推送失败·待补推</span>}
      </div>
    </div>
  );
}

function bucketColor(b: LogEntry['bucket']) {
  return ({ Fatal: 'text-rose-400', Recoverable: 'text-amber-400', NoData: 'text-orange-300', Warn: 'text-yellow-300', Info: 'text-blue-400', Unknown: 'text-purple-300' } as const)[b] ?? 'text-gray-400';
}
