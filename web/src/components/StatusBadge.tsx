export default function StatusBadge({ s }: { s: string }) {
  if (s === 'normal') return <span className="text-emerald-300 font-mono text-[11px]">正常</span>;
  if (s === 'pending') return <span className="text-slate-400 font-mono text-[11px]">待首扫</span>;
  if (s === 'skipped') return <span className="text-amber-300 font-mono text-[11px]">已跳过</span>;
  if (s === 'push_failed') return <span className="text-rose-300 font-mono text-[11px]">推送失败</span>;
  return <span className="text-slate-400 font-mono text-[11px]">{s}</span>;
}
