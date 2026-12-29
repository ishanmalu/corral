import { useEffect, useState } from "react";
// Per-device look & feel. Small, non-critical: localStorage is fine, and every
// read/write is guarded so a blocked store just means defaults.
import * as T from "./terms";

export interface Prefs {
  /** Which round of defaults this was saved with. */
  v: number;
  fontSize: number;
  density: "compact" | "comfortable" | "spacious";
  accent: string;
  motion: boolean;
  theme: ThemeId;
  uiFont: UiFont;
  /** Interface text size in px (the terminal has its own). */
  uiSize: number;
  radius: "sharp" | "soft" | "round";
  sideSide: "left" | "right";
  sideStyle: "solid" | "blend" | "floating";
  /** Frosted sidebar and top bar. */
  glass: boolean;
  /** Sidebar parts the user turned off. */
  sideHide: string[];
  /** Top bar parts the user turned off. */
  topHide: string[];
  /** Counters stay out of the top bar until they have something to say. */
  topQuiet: boolean;
  /** Home sections the user turned off. */
  homeHide: string[];
  /** The line of counts and shortcuts at the bottom of the window. */
  statusLine: boolean;
  /** Brain, news, design and so on: named rows, or one row of icons. */
  sideTools: "list" | "icons";
  /** Background colour of the Custom theme. */
  customBg: string;
  /** A whole-app style: shapes, materials and type, on top of the theme. */
  skin: SkinId;
  /** Liquid glass: blur in px and how see-through panels are (0–100). */
  glassBlur: number;
  glassClear: number;
  /** Small icons beside sidebar items. */
  icons: boolean;
  /** Eased scrolling. */
  smoothScroll: boolean;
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

/** Three sizes of top bar. What a set hides is always in the bar's "…" menu. */
const SIMPLE = ["reset", "view", "next", "auto", "undo", "cost", "split", "path", "account", "badges", "turn"];
export const TOP_SETS: { id: "simple" | "title" | "all"; label: string; hint: string; p: Pick<Prefs, "topHide" | "topQuiet"> }[] = [
  { id: "simple", label: "Simple", hint: "the chat, its model and what needs you", p: { topHide: SIMPLE, topQuiet: true } },
  { id: "title", label: "Title only", hint: "just the name, and what needs you", p: { topHide: [...SIMPLE, "activity", "search", "rings", "options", "plan", "context", "changes", "branch"], topQuiet: true } },
  { id: "all", label: "Everything", hint: "every button and counter", p: { topHide: [], topQuiet: false } },
];
/** Which set the bar matches now, if any. */
export const topSet = (p: Pick<Prefs, "topHide" | "topQuiet">) =>
  TOP_SETS.find((s) => s.p.topQuiet === p.topQuiet && s.p.topHide.length === p.topHide.length && s.p.topHide.every((x) => p.topHide.includes(x)))?.id;
const HOME_HIDE = ["tiles", "activity", "tokens", "web"];

export const DEFAULT_PREFS: Prefs = {
  fontSize: 13,
  density: "comfortable",
  accent: "#7c9cff",
  v: 4,
  motion: true,
  theme: "dark",
  uiFont: "sans",
  uiSize: 13,
  radius: "soft",
  sideSide: "left",
  sideStyle: "blend",
  glass: true,
  sideHide: [],
  topHide: SIMPLE,
  topQuiet: true,
  homeHide: HOME_HIDE,
  statusLine: false,
  sideTools: "list",
  customBg: "#14161c",
  skin: "none",
  glassBlur: 22,
  glassClear: 30,
  icons: true,
  smoothScroll: true,
  termFont: "JetBrains Mono",
  cursor: "block",
  backdrop: "none",
  intensity: 60,
  speed: 1,
  reviewAt: 8,
  reviewAuto: false,
};

export type ThemeId = "dark" | "oled" | "dim" | "graphite" | "midnight" | "mocha" | "forest" | "plum" | "apple" | "appleLight" | "vintage" | "windows" | "win95" | "nokia" | "custom";
export type UiFont = "sans" | "rounded" | "serif" | "avenir" | "helvetica" | "mono" | "sfmono" | "typewriter" | "segoe" | "classic" | "pixel";
export type SkinId = "none" | "apple" | "vintage" | "windows" | "win95" | "nokia";
type Theme = { bg: string; side: string; line: string; hover: string; sel: string; t1?: string; onSel?: string; t2?: string; t3?: string };

export const THEMES: Record<Exclude<ThemeId, "custom">, Theme & { label: string }> = {
  dark: { label: "Dark", bg: "#0d0e11", side: "#121317", line: "#22242b", hover: "#191b20", sel: "#22242c", t1: "#eeeef1", t2: "#adaeb8", t3: "#8a8b96" },
  oled: { label: "Pure black", bg: "#000000", side: "#050506", line: "#18181b", hover: "#101013", sel: "#16161a" },
  dim: { label: "Dim", bg: "#16171b", side: "#1a1b20", line: "#2a2b31", hover: "#22232a", sel: "#2a2b33" },
  graphite: { label: "Graphite", bg: "#1c1c1e", side: "#232325", line: "#323236", hover: "#2c2c2f", sel: "#38383c", t1: "#f2f2f4", t2: "#b4b4bb", t3: "#8e8e96" },
  midnight: { label: "Midnight", bg: "#0b1020", side: "#0e1428", line: "#1d2740", hover: "#151d35", sel: "#1c2742", t1: "#e6ebf7", t2: "#a3afc8", t3: "#8090b0" },
  mocha: { label: "Mocha", bg: "#1a1614", side: "#201b18", line: "#332b26", hover: "#2a231f", sel: "#352c27", t1: "#f1e9e2", t2: "#bfb1a6", t3: "#9a8b80" },
  forest: { label: "Forest", bg: "#0e1512", side: "#121b17", line: "#203029", hover: "#18241f", sel: "#1f2f28", t1: "#e5f0ea", t2: "#a5bcb0", t3: "#83a091" },
  plum: { label: "Plum", bg: "#150f1a", side: "#1a1321", line: "#2c2236", hover: "#22192a", sel: "#2c2137", t1: "#efe6f5", t2: "#b9a9c6", t3: "#9a88a9" },
  apple: { label: "Glass", bg: "#101018", side: "#1c1c24", line: "#ffffff1f", hover: "#ffffff14", sel: "#ffffff24", t1: "#f5f5f7", t2: "#c7c7cc", t3: "#98989f" },
  appleLight: { label: "Glass light", bg: "#eef0f6", side: "#ffffff", line: "#0000001a", hover: "#0000000d", sel: "#0000001a", t1: "#1d1d1f", t2: "#424245", t3: "#5a5a60" },
  vintage: { label: "Vintage", bg: "#f1e8d4", side: "#e8dcc2", line: "#c9b994", hover: "#e2d4b6", sel: "#d8c7a2", t1: "#2b2118", t2: "#4f4030", t3: "#5c4c3a" },
  windows: { label: "Windows", bg: "#202020", side: "#1c1c1c", line: "#2f2f2f", hover: "#2d2d2d", sel: "#383838", t1: "#ffffff", t2: "#c5c5c5", t3: "#9d9d9d" },
  win95: { label: "Win 95", bg: "#c0c0c0", side: "#c0c0c0", line: "#808080", hover: "#d4d0c8", sel: "#000080", onSel: "#ffffff", t1: "#000000", t2: "#202020", t3: "#404040" },
  nokia: { label: "Nokia", bg: "#c3d4a0", side: "#b7c995", line: "#43523d", hover: "#aabd88", sel: "#43523d", onSel: "#c3d4a0", t1: "#1b2410", t2: "#2c3a1e", t3: "#3c4a2e" },
};

/** Builds a full palette from one background colour (the Custom theme). */
export function themeFrom(bg: string): Theme {
  const m = /^#?([0-9a-f]{6})$/i.exec(bg.trim());
  const n = m ? parseInt(m[1], 16) : 0x14161c;
  const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  const mix = (k: number) => "#" + ch.map((c) => Math.round(c + (255 - c) * k).toString(16).padStart(2, "0")).join("");
  const lum = (0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2]) / 255;
  if (lum > 0.55) {
    // Light background: darken for panels and use dark text.
    const dk = (k: number) => "#" + ch.map((c) => Math.round(c * (1 - k)).toString(16).padStart(2, "0")).join("");
    return { bg: dk(0), side: dk(0.03), line: dk(0.14), hover: dk(0.06), sel: dk(0.1), t1: "#1c1c1e", t2: "#45454a", t3: "#6b6b72" };
  }
  return { bg: mix(0), side: mix(0.025), line: mix(0.09), hover: mix(0.05), sel: mix(0.085) };
}

export const FONTS: Record<UiFont, { label: string; stack: string }> = {
  sans: { label: "SF Pro", stack: '-apple-system, BlinkMacSystemFont, "SF Pro Text", "Helvetica Neue", sans-serif' },
  rounded: { label: "SF Rounded", stack: 'ui-rounded, "SF Pro Rounded", -apple-system, sans-serif' },
  serif: { label: "New York", stack: 'ui-serif, "New York", Georgia, serif' },
  avenir: { label: "Avenir Next", stack: '"Avenir Next", Avenir, -apple-system, sans-serif' },
  helvetica: { label: "Helvetica", stack: '"Helvetica Neue", Helvetica, Arial, sans-serif' },
  mono: { label: "JetBrains Mono", stack: '"JetBrains Mono", ui-monospace, "SF Mono", Menlo, monospace' },
  sfmono: { label: "SF Mono", stack: 'ui-monospace, "SF Mono", Menlo, monospace' },
  typewriter: { label: "Typewriter", stack: '"American Typewriter", "Courier New", Courier, serif' },
  segoe: { label: "Segoe", stack: '"Segoe UI Variable Text", "Segoe UI", -apple-system, sans-serif' },
  classic: { label: "Classic", stack: '"MS Sans Serif", Tahoma, Geneva, Verdana, sans-serif' },
  pixel: { label: "Pixel", stack: '"Silkscreen", "Press Start 2P", Monaco, "Courier New", monospace' },
};

/** Whole-app styles. Picking one sets its theme, type and shape; each can be changed after. */
export const SKINS: { id: SkinId; label: string; hint: string; p: Partial<Prefs> }[] = [
  { id: "none", label: "Corral", hint: "the standard look", p: { skin: "none", theme: "dark", uiFont: "sans", radius: "soft", sideStyle: "blend", glass: true, icons: true, accent: "#7c9cff" } },
  { id: "apple", label: "Liquid Glass", hint: "Apple-style glass, big corners, icons", p: { skin: "apple", theme: "apple", uiFont: "sans", radius: "round", sideStyle: "floating", glass: true, icons: true, accent: "#0a84ff", density: "comfortable" } },
  { id: "vintage", label: "Vintage", hint: "cream paper, typewriter type", p: { skin: "vintage", theme: "vintage", uiFont: "typewriter", radius: "sharp", sideStyle: "solid", glass: false, icons: false, accent: "#a0522d" } },
  { id: "windows", label: "Windows 11", hint: "Mica, Segoe, blue accent", p: { skin: "windows", theme: "windows", uiFont: "segoe", radius: "soft", sideStyle: "solid", glass: true, icons: true, accent: "#4cc2ff" } },
  { id: "win95", label: "Windows 95", hint: "grey bevels, navy title bars", p: { skin: "win95", theme: "win95", uiFont: "classic", radius: "sharp", sideStyle: "solid", glass: false, icons: false, accent: "#000080", density: "compact" } },
  { id: "nokia", label: "Nokia", hint: "green LCD, pixels, Snake", p: { skin: "nokia", theme: "nokia", uiFont: "pixel", radius: "sharp", sideStyle: "solid", glass: false, icons: false, accent: "#1b2410", density: "compact" } },
];

/** One-click looks for the Customize window. */
export const PRESETS: { id: string; label: string; hint: string; p: Partial<Prefs> }[] = [
  { id: "modern", label: "Modern", hint: "SF Pro, soft corners, frosted", p: { theme: "dark", uiFont: "sans", radius: "soft", sideStyle: "blend", glass: true, density: "comfortable", accent: "#7c9cff" } },
  { id: "terminal", label: "Terminal", hint: "mono, sharp, pure black", p: { theme: "oled", uiFont: "mono", radius: "sharp", sideStyle: "solid", glass: false, density: "compact", accent: "#6fcf97" } },
  { id: "cozy", label: "Cozy", hint: "rounded type, warm, roomy", p: { theme: "mocha", uiFont: "rounded", radius: "round", sideStyle: "floating", glass: true, density: "spacious", accent: "#f2b56b" } },
  { id: "minimal", label: "Minimal", hint: "simple bar, icon row, quiet Home", p: { sideHide: ["meta", "shortcuts"], sideTools: "icons", topHide: SIMPLE, topQuiet: true, homeHide: [...HOME_HIDE, "start"], statusLine: false, sideStyle: "blend" } },
  { id: "focus", label: "Focus", hint: "hides everything but chats", p: { sideHide: ["brain", "news", "design", "board", "pinned", "groupby"], topHide: TOP_SETS[1].p.topHide, topQuiet: true, statusLine: false, density: "compact" } },
  { id: "night", label: "Midnight", hint: "deep blue, floating sidebar", p: { theme: "midnight", uiFont: "sans", radius: "round", sideStyle: "floating", glass: true, accent: "#9bb4ff" } },
];
const KEY = "corral.prefs";

/** Prefs that stay in sync across every open editor (Settings, Customize). */
export function useLivePrefs(): [Prefs, (x: Partial<Prefs>) => void] {
  const [p, setP] = useState<Prefs>(loadPrefs);
  useEffect(() => {
    const h = (e: Event) => setP((e as CustomEvent<Prefs>).detail);
    window.addEventListener("corral-prefs", h);
    return () => window.removeEventListener("corral-prefs", h);
  }, []);
  // Merge with the saved prefs, never a stale local copy.
  const set = (x: Partial<Prefs>) => savePrefs({ ...loadPrefs(), ...x });
  return [p, set];
}

export function loadPrefs(): Prefs {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return DEFAULT_PREFS;
    const saved = JSON.parse(raw);
    const p = { ...DEFAULT_PREFS, ...saved } as Prefs;
    // Icons became part of the standard look; a save from before that never chose to hide them.
    if (!(saved.v >= 2) && (saved.skin ?? "none") === "none") p.icons = true;
    // The top bar became simpler: keep what was already hidden, and start from the simple set.
    if (!(saved.v >= 3)) p.topHide = [...new Set([...SIMPLE, ...(Array.isArray(saved.topHide) ? saved.topHide : [])])];
    // Agents moved into the Brain: whoever hid only the Brain still needs a way there.
    if (!(saved.v >= 4) && Array.isArray(p.sideHide) && !p.sideHide.includes("agents")) p.sideHide = p.sideHide.filter((x) => x !== "brain");
    p.v = DEFAULT_PREFS.v;
    // Older saves: keep their pick, but fall back if a value no longer exists.
    if (!(p.uiFont in FONTS)) p.uiFont = DEFAULT_PREFS.uiFont;
    if (p.theme !== "custom" && !(p.theme in THEMES)) p.theme = DEFAULT_PREFS.theme;
    if (!Array.isArray(p.sideHide)) p.sideHide = [];
    if (!Array.isArray(p.topHide)) p.topHide = SIMPLE;
    if (!Array.isArray(p.homeHide)) p.homeHide = HOME_HIDE;
    p.homeHide = p.homeHide.filter((x) => typeof x === "string");
    p.topQuiet = p.topQuiet !== false;
    p.statusLine = p.statusLine === true;
    if (p.sideTools !== "icons") p.sideTools = "list";
    if (!SKINS.some((k) => k.id === p.skin)) p.skin = "none";
    // A hand-edited or corrupted save can't break the layout.
    const hex = /^#[0-9a-f]{6}$/i;
    if (!hex.test(p.accent)) p.accent = DEFAULT_PREFS.accent;
    if (!hex.test(p.customBg)) p.customBg = DEFAULT_PREFS.customBg;
    const clamp = (v: unknown, lo: number, hi: number, d: number) => { const n = Number(v); return Number.isFinite(n) ? Math.min(hi, Math.max(lo, n)) : d; };
    p.uiSize = clamp(p.uiSize, 11, 16, DEFAULT_PREFS.uiSize);
    p.fontSize = clamp(p.fontSize, 10, 20, DEFAULT_PREFS.fontSize);
    p.glassBlur = clamp(p.glassBlur, 0, 50, DEFAULT_PREFS.glassBlur);
    p.glassClear = clamp(p.glassClear, 0, 80, DEFAULT_PREFS.glassClear);
    if (!["sharp", "soft", "round"].includes(p.radius)) p.radius = DEFAULT_PREFS.radius;
    if (!["solid", "blend", "floating"].includes(p.sideStyle)) p.sideStyle = DEFAULT_PREFS.sideStyle;
    if (p.sideSide !== "right") p.sideSide = "left";
    p.sideHide = p.sideHide.filter((x) => typeof x === "string");
    p.topHide = p.topHide.filter((x) => typeof x === "string");
    return p;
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
  // Text that sits on the accent: black or white, whichever reads better on the colour picked.
  const [ar, ag, ab] = [1, 3, 5].map((i) => parseInt(p.accent.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  r.setProperty("--on-accent", 0.2126 * ar + 0.7152 * ag + 0.0722 * ab > 0.22 ? "#0b0b0c" : "#ffffff");
  r.setProperty("--row-h", p.density === "compact" ? "26px" : p.density === "spacious" ? "36px" : "30px");
  document.documentElement.dataset.motion = p.motion ? "on" : "off";
  document.documentElement.dataset.backdrop = p.backdrop === "none" ? "off" : "on";
  const th: Theme = p.theme === "custom" ? themeFrom(p.customBg) : (THEMES[p.theme] ?? THEMES.dark);
  const d = document.documentElement.dataset;
  d.radius = p.radius;
  d.side = p.sideSide;
  d.sidestyle = p.sideStyle;
  d.glass = p.glass ? "on" : "off";
  d.sidehide = p.sideHide.join(" ");
  d.sidetools = p.sideTools;
  // A light bar has room in narrow windows, so it keeps its few buttons.
  d.top = p.topHide.includes("auto") && p.topHide.includes("view") ? "light" : "full";
  d.skin = p.skin;
  d.icons = p.icons ? "on" : "off";
  d.scroll = p.smoothScroll ? "smooth" : "off";
  const light = ["appleLight", "vintage", "win95", "nokia"].includes(p.theme) || (p.theme === "custom" && !!th.t1);
  d.light = light ? "on" : "off";
  r.setProperty("--glass-blur", `${p.glassBlur}px`);
  r.setProperty("--glass-a", `${100 - p.glassClear}%`);
  r.setProperty("--ui-size", `${p.uiSize}px`);
  r.setProperty("--t1", th.t1 ?? "#e7e7ea");
  r.setProperty("--on-sel", th.onSel ?? th.t1 ?? "#e7e7ea");
  r.setProperty("--t2", th.t2 ?? "#a0a0a8");
  r.setProperty("--t3", th.t3 ?? "#85858f");
  r.setProperty("--bg", th.bg);
  r.setProperty("--side", th.side);
  r.setProperty("--line", th.line);
  r.setProperty("--hover", th.hover);
  r.setProperty("--sel", th.sel);
  r.setProperty("--font", (FONTS[p.uiFont] ?? FONTS.sans).stack);
  T.setFontSize(p.fontSize);
  // Terminal text is light, so light styles keep a dark terminal.
  const termBg = p.theme === "nokia" ? "#1b2410" : p.theme === "vintage" ? "#2b2118" : p.theme === "win95" ? "#000000" : light ? "#1d1d1f" : th.bg;
  r.setProperty("--term-bg", p.backdrop !== "none" ? "transparent" : termBg);
  T.setLook({ fontFamily: p.termFont, cursor: p.cursor, bg: termBg, transparent: p.backdrop !== "none" });
}
