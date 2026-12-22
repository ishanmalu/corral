import { useCallback, useEffect, useRef, useState } from "react";

/** Two clicks for what you can't undo: the first arms `key` for a moment (show it on the button), the second returns true. */
export function useArm(ms = 2500): [string | null, (key: string) => boolean] {
  const [armed, setArmed] = useState<string | null>(null);
  const now = useRef<string | null>(null);
  const timer = useRef(0);
  const set = useCallback((k: string | null) => { window.clearTimeout(timer.current); now.current = k; setArmed(k); }, []);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const arm = useCallback((key: string) => {
    const go = now.current === key;
    set(go ? null : key);
    if (!go) timer.current = window.setTimeout(() => set(null), ms);
    return go;
  }, [ms, set]);
  return [armed, arm];
}
