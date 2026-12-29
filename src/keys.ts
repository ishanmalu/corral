// Every shortcut Corral has, the ones you changed, and the pages you turned off.
// Stored per device. The windows share it (same origin); the main one also hands it to the app menu.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

/** `key` is the standard shortcut ("" = none until you pick one). */
export const ACTIONS: { id: string; label: string; key: string; group: string }[] = [
  { id: "new", label: "New chat", key: "Cmd+N", group: "Chats" },
  { id: "jump", label: "Search and commands", key: "Cmd+K", group: "Chats" },
  { id: "next", label: "Next chat that needs you", key: "Cmd+J", group: "Chats" },
  { id: "go", label: "Open chat 1 to 9", key: "Cmd+1", group: "Chats" },
  { id: "at", label: "Type @ to mention a file", key: "Cmd+Shift+2", group: "Chats" },
  { id: "terminal", label: "New terminal", key: "Cmd+T", group: "Chats" },
  { id: "review", label: "Show changes", key: "Cmd+D", group: "Chats" },
  { id: "fullreview", label: "Full-screen review", key: "Cmd+Shift+R", group: "Chats" },
  { id: "split", label: "Split view", key: "Cmd+Shift+S", group: "Chats" },
  { id: "archive", label: "Close or archive chat", key: "Cmd+W", group: "Chats" },
  { id: "home", label: "Home", key: "Cmd+0", group: "Pages" },
  { id: "inbox", label: "Inbox", key: "Cmd+Shift+J", group: "Pages" },
  { id: "brain", label: "Brain", key: "Cmd+B", group: "Pages" },
  { id: "news", label: "Model news", key: "", group: "Pages" },
  { id: "design", label: "Design studio", key: "Cmd+Shift+D", group: "Pages" },
  { id: "agents", label: "Brain: Agents", key: "Cmd+Shift+A", group: "Pages" },
  { id: "board", label: "Task board", key: "Cmd+Shift+T", group: "Pages" },
  { id: "settings", label: "Settings", key: "Cmd+Comma", group: "App" },
  { id: "customize", label: "Customize look", key: "Cmd+Shift+Comma", group: "App" },
  { id: "close", label: "Close window", key: "Cmd+Shift+W", group: "App" },
];
/** Pages you can turn off. */
export const PAGES = ["brain", "news", "design", "agents", "board"];

/** `keys` holds only what you changed; "" = no shortcut. */
export type Keys = { keys: Record<string, string>; off: string[] };
const KEY = "corral.keys";

export function loadKeys(): Keys {
  try {
    const s = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    const keys = Object.fromEntries(ACTIONS.filter((a) => typeof s.keys?.[a.id] === "string").map((a) => [a.id, s.keys[a.id] as string]));
    return { keys, off: Array.isArray(s.off) ? PAGES.filter((p) => s.off.includes(p)) : [] };
  } catch {
    return { keys: {}, off: [] };
  }
}
export function saveKeys(k: Keys) {
  localStorage.setItem(KEY, JSON.stringify(k));
  // Storage events only reach *other* windows; tell this one too.
  window.dispatchEvent(new CustomEvent("corral-keys"));
}
export function useKeys(): Keys {
  const [k, setK] = useState(loadKeys);
  useEffect(() => {
    const here = () => setK(loadKeys());
    const there = (e: StorageEvent) => { if (e.key === KEY) here(); };
    window.addEventListener("corral-keys", here);
    window.addEventListener("storage", there);
    return () => { window.removeEventListener("corral-keys", here); window.removeEventListener("storage", there); };
  }, []);
  return k;
}

/** The shortcut an action has now ("" = none, also when its page is off). */
export const keyFor = (id: string, k: Keys = loadKeys()) => (k.off.includes(id) ? "" : k.keys[id] ?? ACTIONS.find((a) => a.id === id)?.key ?? "");

/** The app menu's shortcuts: what's set, or none at all while a new one is being pressed. */
export function applyMenuKeys(none = false) {
  const k = loadKeys();
  return invoke<void>("menu_keys", { keys: Object.fromEntries(ACTIONS.map((a) => [a.id, none ? "" : keyFor(a.id, k)])) });
}
/** True while a shortcut button listens, so the press sets the key instead of running a command. */
export const recording = { on: false };

type Press = { key: string; code: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean };
/** Key event → "Cmd+Shift+K". `typed` reads letters as the keyboard layout has them, the way the app menu does;
 *  without it they are the physical keys, the way system-wide shortcuts work. */
export function shortcutOf(e: Press, typed = false): string | null {
  if (["Meta", "Control", "Alt", "Shift"].includes(e.key)) return null;
  const mods = [e.metaKey && "Cmd", e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift"].filter(Boolean) as string[];
  if (!mods.length) return null;
  // Option changes e.key on a Mac; the physical key is in e.code.
  const k = typed && !e.altKey && /^[a-z]$/i.test(e.key) ? e.key.toUpperCase() : e.code.startsWith("Key") ? e.code.slice(3) : e.code.startsWith("Digit") ? e.code.slice(5) : e.code;
  return [...mods, k].join("+");
}

/** The command a key press stands for: an action id, "go:3", or null. */
export function commandOf(e: Press, k: Keys): string | null {
  const s = shortcutOf(e, true);
  if (!s) return null;
  if (/\+[1-9]$/.test(s) && s.slice(0, -1) + "1" === keyFor("go", k)) return `go:${s.slice(-1)}`;
  return ACTIONS.find((a) => a.id !== "go" && keyFor(a.id, k) === s)?.id ?? null;
}

const SIGN: Record<string, string> = { cmd: "⌘", ctrl: "⌃", alt: "⌥", shift: "⇧", comma: ",", period: ".", slash: "/", backslash: "\\", semicolon: ";", quote: "'", backquote: "`", minus: "-", equal: "=", bracketleft: "[", bracketright: "]", arrowup: "↑", arrowdown: "↓", arrowleft: "←", arrowright: "→" };
/** "Alt+Shift+Space" → "⌥⇧Space". */
export const prettyShortcut = (s: string) => (s ? s.split("+").map((p) => SIGN[p.toLowerCase()] ?? p).join("") : "off");
/** An action's shortcut for a label or hint; "" when it has none. */
export const keyLabel = (id: string, k?: Keys) => { const s = keyFor(id, k); return s ? prettyShortcut(s) : ""; };
/** "Changes" → "Changes (⌘D)". */
export const withKey = (text: string, id: string) => { const s = keyLabel(id); return s ? `${text} (${s})` : text; };

const TAKEN: Record<string, string> = { "Cmd+C": "Copy", "Cmd+V": "Paste", "Cmd+X": "Cut", "Cmd+A": "Select all", "Cmd+Z": "Undo", "Cmd+Shift+Z": "Redo", "Cmd+Q": "Quit", "Cmd+H": "Hide", "Cmd+Alt+H": "Hide others", "Cmd+M": "Minimize", "Cmd+Ctrl+F": "Full screen", "Cmd+L": "the address box in Design studio" };
const KEYS = /^([A-Z0-9]|F\d{1,2}|Space|Comma|Period|Slash|Backslash|Semicolon|Quote|Backquote|Minus|Equal|Bracket(Left|Right)|Arrow(Up|Down|Left|Right))$/;

/** Why `s` can't be the shortcut for `id` ("quick" = the system-wide one), or null when it can. */
export function clash(id: string, s: string, k: Keys = loadKeys(), quick = ""): string | null {
  if (!s) return null;
  const parts = s.split("+"), key = parts[parts.length - 1], name = prettyShortcut(s);
  if (!KEYS.test(key)) return "Use a letter, number, sign, arrow or F key.";
  if (id === "quick" ? !/Cmd|Ctrl|Alt/.test(s) : !parts.includes("Cmd")) return id === "quick" ? "Add ⌘, ⌃ or ⌥, so it doesn't block typing." : "Add ⌘, so it doesn't block typing.";
  if (id === "go" && !/^[1-9]$/.test(key)) return "Press a number from 1 to 9 with ⌘.";
  if (TAKEN[s]) return `${name} is ${TAKEN[s]}.`;
  if (id !== "quick" && quick === s) return `${name} opens the quick chat box.`;
  const row = (x: string) => /\+[1-9]$/.test(x) ? x.slice(0, -1) + "1" : x;
  const other = ACTIONS.find((a) => { const has = keyFor(a.id, k); return a.id !== id && has && (a.id === "go" || id === "go" ? row(has) === row(s) : has === s); });
  return other ? `${name} is already “${other.label}”.` : null;
}

/** Apps that usually own a system-wide shortcut. macOS gives the press to both and tells neither. */
export const OFTEN: Record<string, string> = { "Alt+Space": "Raycast", "Cmd+Space": "Spotlight", "Ctrl+Space": "macOS (switch keyboard language)" };
