import { Activity, Terminal, Settings2 } from 'lucide-react';
import { farmTime } from '../format';

export type Tab = 'monitor' | 'logs' | 'config';

interface SideNavProps {
  activeTab: Tab;
  todayAlertCount: number;
  configDirty: boolean;
  farmMarketAt: string;
  farmHistoricalAt: string;
  onTab: (t: Tab) => void;
}

export default function SideNav({
  activeTab, todayAlertCount, configDirty, farmMarketAt, farmHistoricalAt, onTab,
}: SideNavProps) {
  return (
    <aside className="w-14 md:w-44 shrink-0 bg-[#0B0F18] border-r border-slate-800/90 py-3 px-2 flex flex-col justify-between">
      <nav className="space-y-1">
        {(
          [
            { id: 'monitor', label: '盘中监控', icon: Activity, badge: todayAlertCount || undefined },
            { id: 'logs', label: '运行日志', icon: Terminal, badge: undefined },
            { id: 'config', label: '周期配置', icon: Settings2, badge: configDirty ? '改' : undefined },
          ] as const
        ).map((t) => {
          const Icon = t.icon;
          const active = activeTab === t.id;
          return (
            <button
              key={t.id}
              type="button"
              onClick={() => onTab(t.id)}
              className={`w-full flex items-center justify-between px-2.5 py-2 rounded-lg text-xs font-medium transition ${
                active
                  ? 'bg-emerald-500/15 text-emerald-200 border border-emerald-500/35'
                  : 'text-slate-400 hover:bg-slate-800/60 hover:text-slate-200 border border-transparent'
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Icon className="w-4 h-4 shrink-0" />
                <span className="hidden md:inline">{t.label}</span>
              </span>
              {t.badge !== undefined && (
                <span
                  className={`hidden md:inline-flex px-1.5 py-0.5 rounded text-[10px] font-mono tabular-nums ${
                    active ? 'bg-emerald-500/25 text-emerald-200' : 'bg-slate-800 text-slate-300'
                  }`}
                >
                  {t.badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="hidden md:block px-2.5 py-2 rounded-lg bg-[#090C12] border border-slate-800/80 text-[10px] font-mono tabular-nums text-slate-500 space-y-0.5">
        <div>2104: {farmTime(farmMarketAt)}</div>
        <div>2106: {farmTime(farmHistoricalAt)}</div>
      </div>
    </aside>
  );
}
