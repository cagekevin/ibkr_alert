import { Save, RotateCcw as ReloadIcon } from 'lucide-react';
import type { PeriodConfig, IndicatorConfig } from '../types';
import { periodLabel } from '../format';

interface ConfigPanelProps {
  cfgDraft: PeriodConfig | null;
  configDirty: boolean;
  error: string | null;
  saving: boolean;
  indicators: IndicatorConfig;
  onCfgDraft: (next: PeriodConfig) => void;
  onReload: () => void;
  onSave: () => void;
}

export default function ConfigPanel({
  cfgDraft, configDirty, error, saving, indicators, onCfgDraft, onReload, onSave,
}: ConfigPanelProps) {
  return (
    <div className="space-y-3 max-w-4xl">
      <div className="p-3.5 rounded-xl bg-[#0F1420] border border-slate-800/90">
        <h3 className="text-xs font-semibold text-white">内置指标</h3>
        <p className="text-[11px] font-mono text-emerald-300/90 mt-1">
          {(indicators.indicators ?? []).map((i) => i.label).join(' · ') || '—'}
        </p>
        <p className="text-[10px] font-mono text-slate-500 mt-1">
          指标由引擎内置；在「盘中监控」各周期格子内按需勾选或移除。
        </p>
      </div>

      {error && (
        <div className="p-3 rounded-xl bg-rose-500/10 border border-rose-500/30 text-xs font-mono text-rose-200">
          {error}
        </div>
      )}

      <div className="flex items-center justify-between flex-wrap gap-2">
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onReload}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[#0F1420] border border-slate-800 text-slate-300 text-xs hover:border-slate-700"
          >
            <ReloadIcon className="w-3.5 h-3.5" />
            重载配置
          </button>
          <button
            type="button"
            disabled={!cfgDraft || saving || !configDirty}
            onClick={onSave}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white text-xs disabled:opacity-40"
          >
            <Save className="w-3.5 h-3.5" />
            {saving ? '保存中…' : '保存配置'}
          </button>
        </div>
        {configDirty && (
          <span className="text-[11px] font-mono text-amber-300">有未保存的更改</span>
        )}
      </div>

      {cfgDraft?.groups.map((g, gi) => (
        <div key={g.id} className="p-3.5 rounded-xl bg-[#0F1420] border border-slate-800/90 space-y-2.5">
          <button
            type="button"
            onClick={() =>
              onCfgDraft({
                ...cfgDraft,
                groups: cfgDraft.groups.map((x, i) =>
                  i === gi ? { ...x, enabled: !x.enabled } : x
                ),
              })
            }
            className="inline-flex items-center gap-2 text-xs font-mono font-semibold text-white"
          >
            <span
              className={`w-4 h-4 rounded border flex items-center justify-center text-[10px] ${
                g.enabled
                  ? 'bg-emerald-500/20 border-emerald-500/50 text-emerald-300'
                  : 'border-slate-700 text-slate-600'
              }`}
            >
              {g.enabled ? '✓' : ''}
            </span>
            {g.id} 组
          </button>
          <div className="flex flex-wrap gap-1.5">
            {g.members.map((m, mi) => (
              <button
                key={m.period}
                type="button"
                onClick={() =>
                  onCfgDraft({
                    ...cfgDraft,
                    groups: cfgDraft.groups.map((x, i) =>
                      i === gi
                        ? {
                            ...x,
                            members: x.members.map((y, j) =>
                              j === mi ? { ...y, enabled: !y.enabled } : y
                            ),
                          }
                        : x
                    ),
                  })
                }
                className={`px-2.5 py-1 rounded-md text-[11px] font-mono border transition ${
                  m.enabled
                    ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-200'
                    : 'bg-[#090C12] border-slate-800 text-slate-500'
                }`}
              >
                {periodLabel(m.period)} · {m.enabled ? '开' : '关'}
              </button>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}
