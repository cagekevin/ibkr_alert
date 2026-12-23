import { X, AlertOctagon, AlertTriangle } from 'lucide-react';
import type { TickerRow, IndicatorConfig } from '../types';
import type { Alerts } from '../alerts';
import { periodLabel } from '../format';
import StatusBadge from './StatusBadge';

interface TickerDrawerProps {
  selected: TickerRow;
  alerts: Alerts;
  indicators: IndicatorConfig;
  onClose: () => void;
}

export default function TickerDrawer({
  selected, alerts, indicators, onClose,
}: TickerDrawerProps) {
  const cfg = alerts[selected.symbol];
  const periodSummary = Object.entries(cfg?.periods ?? {})
    .flatMap(([g, ps]) =>
      Object.entries(ps).map(
        ([p, ids]) =>
          `${g}:${periodLabel(p)}[${ids.map((id) => indicators.indicators?.find((i) => i.id === id)?.label ?? id).join(',')}]`
      )
    )
    .join(' ') || '未配置';

  return (
    <div
      className="fixed inset-0 z-40 flex justify-end bg-black/60 backdrop-blur-[1px]"
      onClick={onClose}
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
            onClick={onClose}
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
              <span className={cfg?.alarm ? 'text-amber-300' : 'text-slate-500'}>
                {cfg?.alarm ? '已开启' : '未开启'}
              </span>
            </div>
            <div className="flex justify-between items-start gap-3">
              <span className="text-slate-500 shrink-0">周期·指标</span>
              <span className="text-emerald-300 text-right break-all">{periodSummary}</span>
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
  );
}
