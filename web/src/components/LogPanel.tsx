import type { LogEntry } from '../types';
import { LOG_BUCKETS, bucketBadgeCls, farmTime } from '../format';

interface LogPanelProps {
  logs: LogEntry[];
  logFilter: string;
  farmMarketAt: string;
  farmHistoricalAt: string;
  onLogFilter: (b: string) => void;
}

export default function LogPanel({
  logs, logFilter, farmMarketAt, farmHistoricalAt, onLogFilter,
}: LogPanelProps) {
  const filtered = logFilter === '全部' ? logs : logs.filter((l) => l.bucket === logFilter);
  return (
    <section className="bg-[#0F1420] border border-slate-800/90 rounded-xl overflow-hidden">
      <div className="px-4 py-3 border-b border-slate-800/90 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-3">
          <h2 className="text-xs font-semibold text-white tracking-wide">运行日志</h2>
          <span className="text-[10px] font-mono tabular-nums text-slate-500">
            farm 2104: {farmTime(farmMarketAt)} · 2106: {farmTime(farmHistoricalAt)}
          </span>
        </div>
        <div className="flex flex-wrap gap-1">
          {LOG_BUCKETS.map((b) => (
            <button
              key={b}
              type="button"
              onClick={() => onLogFilter(b)}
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
        {filtered.length === 0 ? (
          <div className="py-8 text-center text-slate-500">当前筛选下无日志</div>
        ) : (
          filtered.map((l) => (
            <div key={l.id} className="flex items-start gap-2.5 px-2 py-1 rounded hover:bg-[#0F1420]">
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
  );
}
