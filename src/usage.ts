// Reads the status-line JSON Claude Code hands to Corral's status script.
// Field names are matched loosely so small CLI changes don't break the view.

export interface Window {
  left: number; // percent left, 0–100
  resetsAt: number | null; // ms epoch
  /** Claude's own wording, e.g. "Nov 14 at 11:50am", when it gives no timestamp. */
  resetsText?: string;
}

export interface Usage {
  session?: Window;
  weekly?: Window;
  /** Model-only weekly cap (Opus / Sonnet), the tightest one. */
  modelWeekly?: Window & { name: string };
  model?: string;
  at: number;
}

export const SESSION_MS = 5 * 3600_000;
export const WEEK_MS = 7 * 24 * 3600_000;

type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => !!v && typeof v === "object" && !Array.isArray(v);

function num(o: Obj, keys: string[]): number | undefined {
  for (const k of keys) if (typeof o[k] === "number") return o[k] as number;
  return undefined;
}

function time(v: unknown): number | null {
  if (typeof v === "number") return v < 1e12 ? v * 1000 : v;
  if (typeof v === "string") {
    const t = Date.parse(v);
    return Number.isNaN(t) ? null : t;
  }
  return null;
}

function win(o: unknown): Window | undefined {
  if (!isObj(o)) return undefined;
  let used = num(o, ["used_percentage", "used_percent", "percent_used", "usage_percent", "utilization"]);
  const rem = num(o, ["remaining_percentage", "left_percentage", "percent_left", "remaining_percent"]);
  if (used == null && rem == null) return undefined;
  if (used != null && used <= 1 && "utilization" in o && !("used_percentage" in o)) used *= 100;
  const left = Math.max(0, Math.min(100, rem ?? 100 - (used ?? 0)));
  const resetsAt = time(o.resets_at ?? o.reset_at ?? o.resets ?? o.resetsAt);
  // Past its reset the window is full again, whatever the last reading said.
  if (resetsAt && resetsAt <= Date.now()) return { left: 100, resetsAt: null };
  return {
    left,
    resetsAt,
    resetsText: typeof o.resets_text === "string" && o.resets_text ? o.resets_text : undefined,
  };
}

export function parseUsage(json: string, at = Date.now()): Usage | null {
  let d: unknown;
  try {
    d = JSON.parse(json);
  } catch {
    return null;
  }
  if (!isObj(d)) return null;
  // Prefer the time Corral fetched these numbers (ms), when the file says.
  const out: Usage = { at: typeof d.at === "number" && d.at > 1e12 ? d.at : at };
  if (isObj(d.model) && typeof d.model.display_name === "string") out.model = d.model.display_name;
  const rl = d.rate_limits ?? d.rateLimits ?? d.limits;
  if (isObj(rl)) {
    for (const [k, v] of Object.entries(rl)) {
      const key = k.toLowerCase();
      const m = key.match(/opus|sonnet|fable|haiku/);
      if (m) {
        const w = win(v);
        if (w && (!out.modelWeekly || w.left < out.modelWeekly.left)) out.modelWeekly = { ...w, name: m[0][0].toUpperCase() + m[0].slice(1) };
        continue;
      }
      if (!out.session && /five|5h|session|hour/.test(key)) out.session = win(v);
      else if (!out.weekly && /seven|week|7d/.test(key)) out.weekly = win(v);
    }
  }
  return out;
}

/** Points ahead (+) or behind (−) of spending evenly across the window. */
export function pace(w: Window | undefined, periodMs: number): number | null {
  if (!w || !w.resetsAt) return null;
  const remaining = Math.max(0, Math.min(periodMs, w.resetsAt - Date.now()));
  const even = (100 * remaining) / periodMs;
  return Math.round(w.left - even);
}

export function evenMark(w: Window | undefined, periodMs: number): number | null {
  if (!w || !w.resetsAt) return null;
  const remaining = Math.max(0, Math.min(periodMs, w.resetsAt - Date.now()));
  return (100 * remaining) / periodMs;
}

export function until(ts: number | null): string {
  if (!ts) return "";
  const m = Math.max(0, Math.round((ts - Date.now()) / 60000));
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h}h ${m % 60}m`;
  return `${Math.floor(h / 24)}d ${h % 24}h`;
}

export function ago(ts: number): string {
  const s = Math.round((Date.now() - ts) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  return `${Math.floor(s / 86400)}d ago`;
}

/** Usage readings older than this are shown as stale. */
export const STALE_MS = 20 * 60_000;

/**
 * When the limit runs out at the current burn rate (ms), or null if it lasts
 * until the reset (or there's too little data). Uses readings from the last hour
 * inside the current window.
 */
export function eta(
  samples: { at: number; v?: number }[],
  w: Window | undefined,
  periodMs: number,
  now = Date.now(),
): number | null {
  if (!w || w.left <= 0) return null;
  const start = w.resetsAt ? w.resetsAt - periodMs : now - periodMs;
  const from = Math.max(start, now - 3600_000);
  const pts = samples.filter((s) => s.v != null && s.at >= from) as { at: number; v: number }[];
  if (pts.length < 2) return null;
  const a = pts[0];
  const b = pts[pts.length - 1];
  const dt = b.at - a.at;
  const dv = b.v - a.v;
  if (dt < 5 * 60_000 || dv <= 0) return null;
  const at = now + ((100 - (100 - w.left)) / dv) * dt;
  return w.resetsAt && at >= w.resetsAt ? null : at;
}

/** "2026-01-31" where you are (toISOString would say what day it is in London). */
export const localDay = (d = new Date()) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

export const clockTime = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

/** "12.3k", "1.2M". */
export function short(n: number): string {
  if (n < 1000) return String(n);
  if (n < 1e6) return `${(n / 1000).toFixed(n < 1e4 ? 1 : 0)}k`;
  return `${(n / 1e6).toFixed(1)}M`;
}

/**
 * Rough API-equivalent cost in USD, from per-model token counts. List prices per
 * million tokens by model family (input, output); cache writes cost 1.25x input,
 * cache reads 0.1x input. An estimate for comparing chats, not a bill: plan
 * usage isn't charged per token. Update the table when prices change.
 */
const PRICES: [RegExp, number, number][] = [
  [/opus/i, 5, 25],
  [/sonnet/i, 3, 15],
  [/haiku/i, 1, 5],
  [/fable/i, 3, 15],
];
export function cost(byModel: [string, { input: number; output: number; cacheWrite: number; cacheRead: number }][]): number {
  let usd = 0;
  for (const [model, t] of byModel) {
    const p = PRICES.find(([re]) => re.test(model));
    if (!p) continue;
    const [, i, o] = p;
    usd += (t.input * i + t.output * o + t.cacheWrite * i * 1.25 + t.cacheRead * i * 0.1) / 1e6;
  }
  return usd;
}
export const dollars = (usd: number) => (usd < 0.01 ? "<$0.01" : usd < 100 ? `$${usd.toFixed(2)}` : `$${Math.round(usd)}`);
