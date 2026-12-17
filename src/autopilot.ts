// UI helpers for the autopilot (the engine itself lives in corral-core/autopilot.rs):
// limit alerts, the prompt-cache window, next-step prompts.
import type { Profile } from "./api";
import { until, type Usage } from "./usage";

/** Claude keeps a prompt cached for about 5 minutes after the last turn. */
export const CACHE_MS = 5 * 60_000;

const ALERTED = "corral.alerted";

function load<T>(key: string, empty: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : empty;
  } catch {
    return empty;
  }
}
function store(key: string, v: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(v));
  } catch {
    /* next launch starts fresh */
  }
}

export interface Alert {
  title: string;
  body: string;
}

/** New 80% / 95% crossings since the last call; each fires once per reset window. */
export function limitAlerts(profiles: Profile[], usage: Record<string, Usage>): Alert[] {
  const seen = new Set(load<string[]>(ALERTED, []));
  const out: Alert[] = [];
  for (const p of profiles) {
    const u = usage[p.id];
    if (!u) continue;
    for (const [w, label] of [[u.session, "5-hour"], [u.weekly, "weekly"]] as const) {
      if (!w) continue;
      const used = 100 - w.left;
      const th = used >= 95 ? 95 : used >= 80 ? 80 : 0;
      if (!th) continue;
      const key = `${p.id}:${label}:${w.resetsAt ?? w.resetsText ?? ""}:${th}`;
      if (seen.has(key)) continue;
      seen.add(key);
      // Suggest the same kind of account with the most of this limit left.
      const alt = profiles
        .filter((o) => o.agent === p.agent && o.id !== p.id)
        .map((o) => ({ o, left: (label === "5-hour" ? usage[o.id]?.session : usage[o.id]?.weekly)?.left }))
        .filter((x): x is { o: Profile; left: number } => x.left != null && x.left > 20)
        .sort((a, b) => b.left - a.left)[0];
      const reset = w.resetsAt ? `resets in ${until(w.resetsAt)}` : w.resetsText ? `resets ${w.resetsText}` : "";
      out.push({
        title: `${p.name} · ${Math.round(used)}% of the ${label} limit used`,
        body: alt ? `${alt.o.name} has ${Math.round(alt.left)}% left${reset ? ` · ${reset}` : ""}` : reset || "Close to the limit",
      });
    }
  }
  if (out.length) store(ALERTED, [...seen].slice(-200));
  return out;
}

/** "fix the tests x20" → text + turn limit (default 10, at most 50). */
export function parseTurns(t: string): { text: string; max: number } {
  const m = t.trim().match(/^(.*?)\s+[x×](\d{1,2})$/i);
  if (!m) return { text: t.trim(), max: 10 };
  return { text: m[1].trim(), max: Math.min(50, Math.max(1, Number(m[2]))) };
}

export const clock = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

/** One-click prompts after a turn, typed into the chat. */
export const NEXT_STEPS: { label: string; text: string }[] = [
  { label: "Continue", text: "continue" },
  { label: "Run tests", text: "Run the tests and fix anything that fails." },
  { label: "Review", text: "Review your changes for bugs and edge cases, then fix what you find." },
  { label: "Commit", text: "Commit the changes with a clear message." },
];

/** "fix the tests until: bun test x10" → text, turn limit and the command that must pass. */
export function parseRun(t: string): { text: string; max: number; check: string | null } {
  const { text, max } = parseTurns(t);
  const m = text.match(/^(.*?)\s+until:\s*(.+)$/i);
  return m ? { text: m[1].trim(), max, check: m[2].trim() } : { text, max, check: null };
}
