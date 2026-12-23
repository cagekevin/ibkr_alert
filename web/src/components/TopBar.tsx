import { Clock, RefreshCw } from 'lucide-react';
import { SESSION_MODES, connMeta } from '../format';

interface TopBarProps {
  sessionMode: string;
  connState: string;
  clock: string;
  retrying: boolean;
  onSwitchMode: (mode: string) => void;
  onRetry: () => void;
}

export default function TopBar({
  sessionMode, connState, clock, retrying, onSwitchMode, onRetry,
}: TopBarProps) {
  const cm = connMeta[connState] ?? connMeta.failed;
  return (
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
                const active = sessionMode === m.id;
                return (
                  <button
                    key={m.id}
                    type="button"
                    onClick={() => onSwitchMode(m.id)}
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

        {connState === 'failed' && (
          <button
            type="button"
            disabled={retrying}
            onClick={onRetry}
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
  );
}
