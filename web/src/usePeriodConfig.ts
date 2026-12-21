import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { PeriodConfig } from './types';

/** 周期配置读写：Tauri IPC，文件是唯一真相源，改了立即生效（后端每轮 reload）。 */
export function usePeriodConfig() {
  const [config, setConfig] = useState<PeriodConfig | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const reload = useCallback(async () => {
    try {
      setConfig(await invoke<PeriodConfig>('get_periods'));
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setConfig(null);
    }
  }, []);

  useEffect(() => { reload(); }, [reload]);

  const save = useCallback(async (next: PeriodConfig): Promise<boolean> => {
    setSaving(true);
    try {
      setConfig(await invoke<PeriodConfig>('set_periods', { cfg: next }));
      setError(null);
      return true;
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      return false;
    } finally {
      setSaving(false);
    }
  }, []);

  return { config, error, saving, reload, save };
}
