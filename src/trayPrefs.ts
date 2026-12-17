// What the menu bar shows: the text beside the icon and what the usage panel lists.
// Stored per device; the main window and the panel share it (same origin), and a
// "storage" event tells the other window when it changes.
import type { Profile } from "./api";
import type { Usage, Window } from "./usage";

export interface TrayPrefs {
  /** Text beside the menu bar icon. */
  title: "icon" | "waiting" | "busiest" | "each" | "runsout" | "timeleft";
  /** Add "↓5:44" when an account is on pace to run out soon. Off by default: the title stays short. */
  forecast: boolean;
  /** Which limit the title uses. "tightest" = whichever of 5h / week is closer to full. */
  window: "5h" | "week" | "tightest";
  /** Show how much is used, or how much is left. */
  metric: "used" | "left";
  /** Also prefix the number of chats waiting for you. */
  waitingBadge: boolean;
  /** Panel rows. */
  show5h: boolean;
  showWeek: boolean;
  showReset: boolean;
  showPace: boolean;
  compact: boolean;
  /** Account ids left out of the panel and the title. */
  hidden: string[];
}

export const DEFAULT_TRAY: TrayPrefs = {
  title: "icon",
  forecast: false,
  window: "tightest",
  metric: "used",
  waitingBadge: true,
  show5h: true,
  showWeek: true,
  showReset: true,
  showPace: true,
  compact: false,
  hidden: [],
};

const KEY = "corral.tray";

export function loadTray(): TrayPrefs {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return DEFAULT_TRAY;
    const saved = JSON.parse(raw);
    // Before the style picker, the run-out time was always added to the title. Settings
    // saved then become "icon only"; the time is in the panel you get by clicking it.
    if (!("forecast" in saved)) return { ...DEFAULT_TRAY, ...saved, title: "icon", forecast: false };
    return { ...DEFAULT_TRAY, ...saved };
  } catch {
    return DEFAULT_TRAY;
  }
}

export function saveTray(p: TrayPrefs) {
  try {
    localStorage.setItem(KEY, JSON.stringify(p));
  } catch {
    /* defaults next time */
  }
  // Storage events only reach *other* windows; tell this one too.
  window.dispatchEvent(new CustomEvent("corral-tray", { detail: p }));
}

/** Calls `cb` when another window changes the menu bar settings. */
export function onTrayChange(cb: (p: TrayPrefs) => void): () => void {
  const h = (e: StorageEvent) => e.key === KEY && cb(loadTray());
  const here = (e: Event) => cb((e as CustomEvent<TrayPrefs>).detail);
  window.addEventListener("storage", h);
  window.addEventListener("corral-tray", here);
  return () => {
    window.removeEventListener("storage", h);
    window.removeEventListener("corral-tray", here);
  };
}

const used = (w?: Window) => (w ? 100 - w.left : null);

/** The window the title should use for one account, per the setting. */
export function pick(u: Usage | undefined, which: TrayPrefs["window"]): Window | undefined {
  if (!u) return undefined;
  if (which === "5h") return u.session;
  if (which === "week") return u.weekly;
  const s = used(u.session) ?? -1;
  const w = used(u.weekly) ?? -1;
  return s >= w ? u.session ?? u.weekly : u.weekly ?? u.session;
}

const fmt = (w: Window, metric: TrayPrefs["metric"]) => `${Math.round(metric === "used" ? 100 - w.left : w.left)}%`;

/** Longest title we put in the menu bar; anything longer crowds other apps' icons. */
export const TRAY_MAX = 18;
export const clampTray = (t: string) => (t.length > TRAY_MAX ? t.slice(0, TRAY_MAX - 1).trimEnd() + "…" : t);

const hm = (ms: number) => {
  const m = Math.max(1, Math.round(ms / 60000));
  return m < 60 ? `${m}m` : `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m`;
};
const clock = (t: number) => new Date(t).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" }).replace(/\s?[AP]M$/i, "");

/** The menu bar text. Empty = icon only. `runsOut` = soonest "runs out at" time across accounts, if any. */
export function trayTitle(p: TrayPrefs, profiles: Profile[], usage: Record<string, Usage>, waiting: number, runsOut?: number | null, now = Date.now()): string {
  if (p.title === "runsout" || p.title === "timeleft") {
    if (!runsOut || runsOut <= now) return waiting && p.waitingBadge ? `◍${waiting}` : "";
    const t = p.title === "runsout" ? `↓${clock(runsOut)}` : `${hm(runsOut - now)} left`;
    return clampTray(p.waitingBadge && waiting ? `◍${waiting} ${t}` : t);
  }
  return clampTray(baseTitle(p, profiles, usage, waiting));
}

function baseTitle(p: TrayPrefs, profiles: Profile[], usage: Record<string, Usage>, waiting: number): string {
  const metered = profiles.filter((a) => (a.agent === "claude" || a.agent === "codex") && !p.hidden.includes(a.id));
  const withData = metered.map((a) => ({ a, w: pick(usage[a.id], p.window) })).filter((x) => x.w) as { a: Profile; w: Window }[];
  let text = "";
  if (p.title === "busiest" && withData.length) {
    const top = withData.reduce((m, x) => (x.w.left < m.w.left ? x : m));
    text = fmt(top.w, p.metric);
  } else if (p.title === "each" && withData.length) {
    text = withData
      .slice(0, 4)
      .map((x) => `${x.a.name.slice(0, 1).toUpperCase()} ${fmt(x.w, p.metric)}`)
      .join("  ");
  } else if (p.title === "waiting") {
    return waiting ? `${waiting}` : "";
  }
  if (p.waitingBadge && waiting && text) text = `◍${waiting}  ${text}`;
  return text;
}
