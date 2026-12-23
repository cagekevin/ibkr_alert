import { ChevronDown } from 'lucide-react';
import type { DiscordMessage } from '../types';
import { bjDate, periodLabel } from '../format';

interface AlertListProps {
  byDay: Map<string, DiscordMessage[]>;
  historyOpen: boolean;
  onToggleHistory: () => void;
}

/// 告警记录：按时间倒序逐条列，不分组、不画点阵，一眼看清时刻/票/周期/指标/推送结果。
export default function AlertList({ byDay, historyOpen, onToggleHistory }: AlertListProps) {
  const days = [...byDay.keys()].sort((a, b) => b.localeCompare(a));
  const today = bjDate(new Date());
  const yesterday = bjDate(new Date(Date.now() - 86400000));
  const recentDays = days.filter((d) => d === today || d === yesterday);
  const historyDays = days.filter((d) => d !== today && d !== yesterday);
  const historyCount = historyDays.reduce((n, d) => n + byDay.get(d)!.length, 0);

  const alertGroup = (day: string) => {
    const ms = byDay.get(day)!.slice().sort((a, b) => b.signalTime.localeCompare(a.signalTime));
    return (
      <div key={day}>
        <div className="px-3.5 py-1 text-[10px] font-mono tabular-nums text-slate-400 bg-[#090C12]/80 border-y border-slate-800/80 flex items-center justify-between">
          <span>{day}</span>
          <span>{ms.length} 条</span>
        </div>
        <div className="divide-y divide-slate-800/60">
          {ms.map((m, i) => (
            <div
              key={m.id + i}
              className="px-3.5 py-1.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px] font-mono tabular-nums hover:bg-slate-800/40"
            >
              <span className="text-slate-300 w-11 shrink-0">{m.signalTime.slice(11, 16)}</span>
              <span className="font-semibold text-white w-14 shrink-0">{m.ticker}</span>
              <span className="px-1.5 py-0.5 rounded bg-sky-500/10 text-sky-300 text-[10px]">
                {periodLabel(m.timeframe)}
              </span>
              <span className={m.status === 'failed' ? 'text-rose-300' : 'text-emerald-300'}>
                {m.indicatorLabel}
              </span>
              {m.status === 'failed' && <span className="text-rose-300 text-[10px]">推送失败</span>}
            </div>
          ))}
        </div>
      </div>
    );
  };

  return (
    <section className="bg-[#0F1420] border border-slate-800/90 rounded-xl overflow-hidden">
      <div className="px-3.5 py-2.5 border-b border-slate-800/90 flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h2 className="text-xs font-semibold text-white tracking-wide">告警记录</h2>
          <span className="text-[10px] font-mono text-slate-500">近两天展开 · 更早折叠</span>
        </div>
        <span className="text-[10px] font-mono tabular-nums text-slate-400">
          共 {[...byDay.values()].reduce((n, arr) => n + arr.length, 0)} 条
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
                onClick={onToggleHistory}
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
  );
}
