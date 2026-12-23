// 乐观提交唯一入口：写草稿 → invoke → 失败回滚草稿 + 报错 toast。
// 所有「改配置」handler 都走这一条，不各自重复 try/catch 与回滚。
import { useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';

export type Notify = (msg: string, tone?: 'ok' | 'err') => void;

export function useCommit(notify: Notify) {
  return useCallback(
    async <T,>(
      prev: T,
      next: T,
      edit: (v: T) => void,
      cmd: string,
      args: Record<string, unknown>,
      okMsg: string,
    ) => {
      edit(next);
      try {
        await invoke(cmd, args);
        notify(okMsg);
      } catch (e) {
        edit(prev);
        notify(`保存失败: ${e instanceof Error ? e.message : String(e)}`, 'err');
      }
    },
    [notify],
  );
}
