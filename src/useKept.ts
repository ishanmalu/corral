import { useCallback, useState, type SetStateAction } from "react";

const kept = new Map<string, unknown>();

/** Like useState, but the value waits in memory while its screen is closed, so nothing you typed is lost. */
export function useKept<T>(key: string, initial: T): [T, (v: SetStateAction<T>) => void] {
  const [v, setV] = useState<T>(() => (kept.has(key) ? (kept.get(key) as T) : initial));
  const set = useCallback((x: SetStateAction<T>) => {
    const old = kept.has(key) ? (kept.get(key) as T) : initial;
    const n = typeof x === "function" ? (x as (o: T) => T)(old) : x;
    kept.set(key, n);
    setV(n);
  }, [key]);
  return [v, set];
}

export const forget = (key: string) => { kept.delete(key); };

/** Adds words to a kept text whose screen is closed (dictation that finishes after you switched chats). */
export function addToKept(key: string, text: string) {
  const old = (kept.get(key) as string | undefined) ?? "";
  kept.set(key, old && !/\s$/.test(old) ? `${old} ${text}` : old + text);
}
