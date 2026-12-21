import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { Snapshot } from './types';

const REFRESH_MS = 3000;

/** 通过 Tauri IPC 拿真实快照（无 HTTP、无浏览器跨域）。 */
export function useSnapshot() {
  const [data, setData] = useState<Snapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [connected, setConnected] = useState(false);

  useEffect(() => {
    let alive = true;
    const fetchOnce = async () => {
      try {
        const json = await invoke<Snapshot>('get_snapshot');
        if (!alive) return;
        setData(json);
        setConnected(true);
        setError(null);
      } catch (e) {
        if (!alive) return;
        setConnected(false);
        setError(e instanceof Error ? e.message : String(e));
      }
    };
    fetchOnce();
    const timer = window.setInterval(fetchOnce, REFRESH_MS);
    return () => { alive = false; window.clearInterval(timer); };
  }, []);

  return { data, error, connected };
}
