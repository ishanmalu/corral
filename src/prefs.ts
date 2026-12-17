// Per-device look & feel. Small, non-critical: localStorage is fine, and every
// read/write is guarded so a blocked store just means defaults.
import * as T from "./terms";

export interface Prefs {
  fontSize: number;
  density: "compact" | "comfortable" | "spacious";
  accent: string;
  motion: boolean;
  theme: "dark" | "oled" | "dim";
  uiFont: "mono" | "sans";
  termFont: string;
  cursor: "block" | "bar" | "underline";
  backdrop: string;
  intensity: number;
  speed: number;
  /** Offer the full-screen review after a turn with at least this many changed chunks (0 = never). */
  reviewAt: number;
  /** Open the review by itself instead of only notifying. */
  reviewAuto: boolean;
}

export const DEFAULT_PREFS: Prefs = {
  fontSize: 13,
  density: "comfortable",
  accent: "#7c9cff",
  motion: true,
  theme: "dark",
  uiFont: "mono",
  termFont: "JetBrains Mono",
  cursor: "block",
  backdrop: "none",
  intensity: 60,
  speed: 1,
  reviewAt: 8,
  reviewAuto: false,
};

export const THEMES = {
  dark: { bg: "#0b0b0c", side: "#0e0e10", line: "#1c1c20", hover: "#151518", sel: "#1b1b20" },
  oled: { bg: "#000000", side: "#050506", line: "#18181b", hover: "#101013", sel: "#16161a" },
  dim: { bg: "#16171b", side: "#1a1b20", line: "#2a2b31", hover: "#22232a", sel: "#2a2b33" },
};
const KEY = "corral.prefs";

export function loadPrefs(): Prefs {
  try {
    const raw = localStorage.getItem(KEY);
    return raw ? { ...DEFAULT_PREFS, ...JSON.parse(raw) } : DEFAULT_PREFS;
  } catch {
    return DEFAULT_PREFS;
  }
}

export function savePrefs(p: Prefs) {
  try {
    localStorage.setItem(KEY, JSON.stringify(p));
  } catch {
    /* defaults next time */
  }
  applyPrefs(p);
  window.dispatchEvent(new CustomEvent("corral-prefs", { detail: p }));
}

export function applyPrefs(p: Prefs) {
  const r = document.documentElement.style;
  r.setProperty("--accent", p.accent);
  r.setProperty("--row-h", p.density === "compact" ? "26px" : p.density === "spacious" ? "36px" : "30px");
  document.documentElement.dataset.motion = p.motion ? "on" : "off";
  document.documentElement.dataset.backdrop = p.backdrop === "none" ? "off" : "on";
  const th = THEMES[p.theme] ?? THEMES.dark;
  r.setProperty("--bg", th.bg);
  r.setProperty("--side", th.side);
  r.setProperty("--line", th.line);
  r.setProperty("--hover", th.hover);
  r.setProperty("--sel", th.sel);
  r.setProperty(
    "--font",
    p.uiFont === "sans"
      ? '-apple-system, BlinkMacSystemFont, "SF Pro Text", "Helvetica Neue", sans-serif'
      : '"JetBrains Mono", ui-monospace, "SF Mono", Menlo, monospace',
  );
  T.setFontSize(p.fontSize);
  T.setLook({ fontFamily: p.termFont, cursor: p.cursor, bg: th.bg, transparent: p.backdrop !== "none" });
}
