import { useCallback, useEffect, useMemo, useState } from 'react';
import { AlertOctagon, CheckCircle2, WifiOff } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { useSnapshot } from './useSnapshot';
import { usePeriodConfig } from './usePeriodConfig';
import { useTouchedDraft } from './useTouchedDraft';
import { useCommit } from './useCommit';
import { toggleAlarmIn, toggleIndicatorIn, type Alerts } from './alerts';
import { bjDate, groupAlertsByDay, periodLabel, SESSION_MODES } from './format';
import type { PeriodConfig, TickerRow } from './types';
import TopBar from './components/TopBar';
import SideNav, { type Tab } from './components/SideNav';
import StatCard from './components/StatCard';
import AlertList from './components/AlertList';
import TickerMatrix, { type Col } from './components/TickerMatrix';
import LogPanel from './components/LogPanel';
import ConfigPanel from './components/ConfigPanel';
import TickerDrawer from './components/TickerDrawer';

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
  const [activeTab, setActiveTab] = useState<Tab>('monitor');
  const { draft: alerts, edit: editAlerts } = useTouchedDraft(data?.alerts, {} as Alerts);
  const { draft: watchlist, edit: editWatchlist } = useTouchedDraft(data?.watchlist, [] as string[]);
  const [newTicker, setNewTicker] = useState('');
  const [retrying, setRetrying] = useState(false);

  const notify = useCallback((msg: string, tone: 'ok' | 'err' = 'ok') => setToast({ msg, tone }), []);
  const commit = useCommit(notify);

  const refreshSessionMode = () =>
    invoke<string>('get_session_mode').then(setSessionMode).catch(() => {});

  useEffect(() => { refreshSessionMode(); }, []);

  useEffect(() => {
    const tick = () =>
      setClock(
        new Intl.DateTimeFormat('zh-CN', {
          timeZone: 'Asia/Shanghai',
          hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false,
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
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') setSelected(null); };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [selected]);

  const configDirty = useMemo(() => {
    if (!cfgDraft || !periodCfg.config) return false;
    return JSON.stringify(cfgDraft) !== JSON.stringify(periodCfg.config);
  }, [cfgDraft, periodCfg.config]);

  // 所有配置写入经 useCommit 一条路：乐观草稿 → invoke → 失败回滚 + toast。
  const toggleIndicator = (ticker: string, groupId: string, period: string, indicatorId: string) => {
    const { next, turningOn } = toggleIndicatorIn(alerts, ticker, groupId, period, indicatorId);
    commit(alerts, next, editAlerts, 'set_alerts', { alerts: next },
      `${ticker} · ${periodLabel(period)} · ${indicatorId} 已${turningOn ? '添加' : '移除'}`);
  };

  const toggleAlarm = (ticker: string) => {
    const { next, turningOn } = toggleAlarmIn(alerts, ticker);
    commit(alerts, next, editAlerts, 'set_alerts', { alerts: next },
      `${ticker} Discord 闹钟已${turningOn ? '开启' : '关闭'}`);
  };

  const saveWatchlist = (next: string[]) =>
    commit(watchlist, next, editWatchlist, 'set_watchlist', { watchlist: next },
      '标的清单已更新 · 下一轮扫描生效');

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

  const switchSessionMode = (mode: string) =>
    invoke('set_session_mode', { mode })
      .then(() => refreshSessionMode())
      .then(() => notify(`已切到 ${SESSION_MODES.find((m) => m.id === mode)?.label ?? mode} · 下一轮扫描生效`))
      .catch((e) => notify(`切换失败: ${e instanceof Error ? e.message : String(e)}`, 'err'));

  const retryEngine = () => {
    if (retrying) return;
    setRetrying(true);
    invoke('restart_engine')
      .then(() => notify('正在尝试重启信号引擎…'))
      .catch((e) => {
        setRetrying(false);
        notify(`重试失败: ${e instanceof Error ? e.message : String(e)}`, 'err');
      });
  };

  const savePeriods = async () => {
    if (!cfgDraft) return;
    const ok = await periodCfg.save(cfgDraft);
    notify(ok ? '周期配置已保存' : '保存失败', ok ? 'ok' : 'err');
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

  const snap = data;
  const cfg = periodCfg.config;
  const cols: Col[] =
    cfg?.groups.flatMap((g) => g.members.map((m) => ({ group: g.id, period: m.period, enabled: m.enabled }))) ?? [];
  const byDay = groupAlertsByDay(snap.messages);
  const today = bjDate(new Date());
  const todayAlertCount = byDay.get(today)?.length ?? 0;
  const activeAlarmCount = Object.values(alerts).filter((a) => a?.alarm).length;
  const failedPushCount = snap.tickers.filter((t) => t.alertStatus === 'push_failed').length;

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

      <TopBar
        sessionMode={sessionMode ?? snap.sessionMode}
        connState={snap.connState}
        clock={clock}
        retrying={retrying}
        onSwitchMode={switchSessionMode}
        onRetry={retryEngine}
      />

      <div className="flex flex-1 min-h-0">
        <SideNav
          activeTab={activeTab}
          todayAlertCount={todayAlertCount}
          configDirty={configDirty}
          farmMarketAt={snap.farmMarketAt}
          farmHistoricalAt={snap.farmHistoricalAt}
          onTab={setActiveTab}
        />

        <main className="flex-1 min-w-0 p-4 space-y-4 overflow-y-auto">
          {activeTab === 'monitor' && (
            <>
              <div className="grid grid-cols-2 lg:grid-cols-4 gap-2.5">
                <StatCard label="监控标的" value={snap.tickers.length} />
                <StatCard label="已启闹钟" value={activeAlarmCount} tone="amber" />
                <StatCard label="今日告警" value={todayAlertCount} tone="emerald" />
                <StatCard label="推送异常" value={failedPushCount} tone={failedPushCount ? 'rose' : 'default'} />
              </div>

              <AlertList byDay={byDay} historyOpen={historyOpen} onToggleHistory={() => setHistoryOpen((v) => !v)} />

              <TickerMatrix
                tickers={snap.tickers}
                cfg={cfg}
                cols={cols}
                alerts={alerts}
                indicators={snap.indicators}
                newTicker={newTicker}
                onNewTicker={setNewTicker}
                onAddTicker={addTicker}
                onRemoveTicker={removeTicker}
                onToggleAlarm={toggleAlarm}
                onToggleIndicator={toggleIndicator}
                onSelect={setSelected}
              />
            </>
          )}

          {activeTab === 'logs' && (
            <LogPanel
              logs={snap.logs}
              logFilter={logFilter}
              farmMarketAt={snap.farmMarketAt}
              farmHistoricalAt={snap.farmHistoricalAt}
              onLogFilter={setLogFilter}
            />
          )}

          {activeTab === 'config' && (
            <ConfigPanel
              cfgDraft={cfgDraft}
              configDirty={configDirty}
              error={periodCfg.error}
              saving={periodCfg.saving}
              indicators={snap.indicators}
              onCfgDraft={setCfgDraft}
              onReload={periodCfg.reload}
              onSave={savePeriods}
            />
          )}
        </main>
      </div>

      {selected && (
        <TickerDrawer
          selected={selected}
          alerts={alerts}
          indicators={snap.indicators}
          onClose={() => setSelected(null)}
        />
      )}
    </div>
  );
}
