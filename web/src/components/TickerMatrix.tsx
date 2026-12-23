import { Plus, X, Bell } from 'lucide-react';
import type { TickerRow, PeriodConfig, IndicatorConfig } from '../types';
import type { Alerts } from '../alerts';
import { periodLabel } from '../format';
import StatusBadge from './StatusBadge';

export interface Col {
  group: string;
  period: string;
  enabled: boolean;
}

interface TickerMatrixProps {
  tickers: TickerRow[];
  cfg: PeriodConfig | null;
  cols: Col[];
  alerts: Alerts;
  indicators: IndicatorConfig;
  newTicker: string;
  onNewTicker: (v: string) => void;
  onAddTicker: () => void;
  onRemoveTicker: (t: string) => void;
  onToggleAlarm: (t: string) => void;
  onToggleIndicator: (ticker: string, group: string, period: string, indicatorId: string) => void;
  onSelect: (t: TickerRow) => void;
}

export default function TickerMatrix({
  tickers, cfg, cols, alerts, indicators, newTicker,
  onNewTicker, onAddTicker, onRemoveTicker, onToggleAlarm, onToggleIndicator, onSelect,
}: TickerMatrixProps) {
  return (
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
            onChange={(e) => onNewTicker(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter') onAddTicker(); }}
            placeholder="添加代码 如 MSFT"
            className="w-32 px-2.5 py-1.5 rounded-md bg-[#090C12] border border-slate-800 text-xs font-mono text-white placeholder-slate-600 focus:border-emerald-500/60 outline-none"
          />
          <button
            type="button"
            onClick={onAddTicker}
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
            {tickers.map((t) => {
              const alarmOn = Boolean(alerts[t.symbol]?.alarm);
              return (
                <tr key={t.symbol} className="group hover:bg-slate-800/35 transition-colors">
                  <td className="sticky left-0 z-10 bg-[#0F1420] group-hover:bg-[#151D2E] py-2 px-3 font-bold text-white whitespace-nowrap border-r border-slate-800/80">
                    <button
                      type="button"
                      onClick={() => onSelect(t)}
                      className="hover:text-emerald-300 transition text-left"
                    >
                      {t.symbol}
                    </button>
                  </td>

                  {cols.map((c) => {
                    const allIndicators = indicators.indicators ?? [];
                    const selectedIds = alerts[t.symbol]?.periods?.[c.group]?.[c.period] ?? [];
                    const selectedInds = selectedIds
                      .map((id) => allIndicators.find((i) => i.id === id))
                      .filter((i): i is NonNullable<typeof i> => Boolean(i));
                    const available = allIndicators.filter((i) => !selectedIds.includes(i.id));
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
                                onClick={() => onToggleIndicator(t.symbol, c.group, c.period, ind.id)}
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
                                  onToggleIndicator(t.symbol, c.group, c.period, e.target.value);
                                }
                              }}
                              title="添加指标"
                              className="px-1 py-0.5 rounded border border-slate-800 bg-[#090C12] text-slate-400 text-[10px] outline-none hover:border-slate-600"
                            >
                              <option value="" disabled>+</option>
                              {available.map((ind) => (
                                <option key={ind.id} value={ind.id}>{ind.label}</option>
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
                        onClick={() => onToggleAlarm(t.symbol)}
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
                        onClick={() => onRemoveTicker(t.symbol)}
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
  );
}
