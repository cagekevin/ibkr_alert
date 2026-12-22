import { useEffect, useRef, useState } from 'react';

/// 从快照初始化草稿；用户编辑过之后以草稿为准，不再被轮询的旧快照覆盖。
/// 撤销 = 重置 touched 并从当前快照重载。
export function useTouchedDraft<T>(source: T | undefined, fallback: T) {
  const [draft, setDraft] = useState<T>(fallback);
  const touched = useRef(false);
  useEffect(() => {
    if (!touched.current && source !== undefined) setDraft(source);
  }, [source]);
  const edit = (next: T) => { touched.current = true; setDraft(next); };
  const reset = () => { touched.current = false; if (source !== undefined) setDraft(source); };
  return { draft, edit, reset };
}
