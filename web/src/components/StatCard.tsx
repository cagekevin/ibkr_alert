interface StatCardProps {
  label: string;
  value: number;
  tone?: 'default' | 'emerald' | 'amber' | 'rose';
}

export default function StatCard({ label, value, tone = 'default' }: StatCardProps) {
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
