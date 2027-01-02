// One xterm per chat, kept alive while hidden so switching is instant.
// Output carries byte offsets so re-attaching after a reload never duplicates or drops.
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { api, b64 } from "./api";
import { draftAfter, isFocusReport, isReport, optionSign, promptAt, promptText } from "./termDraft";
import { Feed } from "./termFeed";
import { track, untrack, visible, type Painted } from "./termPaint";

interface Entry {
  term: Terminal;
  fit: FitAddon;
  el: HTMLDivElement;
  feed: Feed;
  paint: Painted;
}

const entries = new Map<string, Entry>();
let fontSize = 13;

let look = { fontFamily: '"JetBrains Mono", ui-monospace, Menlo, monospace', cursor: "block" as "block" | "bar" | "underline", bg: "#0b0b0c", transparent: false };

/** Appearance: font, cursor, and see-through background when a backdrop is on. */
export function setLook(l: { fontFamily: string; cursor: "block" | "bar" | "underline"; bg: string; transparent: boolean }) {
  const next = { ...l, fontFamily: `"${l.fontFamily}", ui-monospace, Menlo, monospace` };
  // Every other preference comes through here too (a slider, many times a second).
  if (JSON.stringify(next) === JSON.stringify(look)) return;
  look = next;
  for (const [id, e] of entries) {
    e.term.options.fontFamily = look.fontFamily;
    e.term.options.cursorStyle = look.cursor;
    e.term.options.theme = { ...theme, background: look.transparent ? "#00000000" : look.bg, cursorAccent: look.bg };
    if (e.el.style.display !== "none") fitNow(id);
  }
}

/** Appearance setting: applies to open terminals and new ones. */
export function setFontSize(n: number) {
  const next = Math.max(10, Math.min(20, n));
  if (next === fontSize) return;
  fontSize = next;
  for (const [id, e] of entries) {
    e.term.options.fontSize = fontSize;
    if (e.el.style.display !== "none") fitNow(id);
  }
}
const lastOut = new Map<string, number>();
const lastIn = new Map<string, number>();
/** When you last typed in each chat. (lastIn also moves on resizes and focus.) */
const typed = new Map<string, number>();
const drafts = new Map<string, boolean>();
/** The terminal's prompt may hold words you haven't sent yet. */
export const hasDraft = (id: string) => drafts.get(id) ?? false;

const theme = {
  background: "#0b0b0c",
  foreground: "#d4d4d8",
  cursor: "#d4d4d8",
  cursorAccent: "#0b0b0c",
  selectionBackground: "#ffffff2e",
  black: "#1b1b1f", red: "#e0707a", green: "#7fcf9a", yellow: "#e6c07b",
  blue: "#7c9cff", magenta: "#c49cff", cyan: "#6cc7d9", white: "#d4d4d8",
  brightBlack: "#5c5c66", brightRed: "#f08a93", brightGreen: "#98e0b0", brightYellow: "#f2d08f",
  brightBlue: "#9bb4ff", brightMagenta: "#d6b6ff", brightCyan: "#8fd8e6", brightWhite: "#fafafa",
};

let hidesFocus: ((id: string) => boolean) | null = null;
/** Which chats' programs aren't told that you left the window or came back. */
export const onHidesFocus = (cb: (id: string) => boolean) => (hidesFocus = cb);

export function ensure(id: string, stage: HTMLElement): Entry {
  let e = entries.get(id);
  if (e) {
    if (e.el.parentElement !== stage) stage.appendChild(e.el);
    return e;
  }
  const el = document.createElement("div");
  el.className = "term";
  el.style.display = "none";
  el.addEventListener("mousedown", () => focusCb?.(id));
  stage.appendChild(el);
  const term = new Terminal({
    fontFamily: look.fontFamily,
    cursorStyle: look.cursor,
    allowTransparency: true,
    fontSize,
    lineHeight: 1.2,
    customGlyphs: true,
    cursorBlink: true,
    scrollback: 10000,
    macOptionIsMeta: true,
    theme: { ...theme, background: look.transparent ? "#00000000" : look.bg, cursorAccent: look.bg },
  });
  // Links an agent prints behind their text (OSC 8), e.g. a named artifact.
  term.options.linkHandler = { activate: (_, url) => linkCb?.(id, { url }) };
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.open(el);
  // No cursor until a process starts here (prepareStart shows it).
  term.write("\x1b[?25l");
  // GPU renderer: crisp box-drawing (no gaps in agent UIs) and smooth scrolling.
  const paint: Painted = { term, el };
  track(paint);
  term.onData((d) => {
    if (isFocusReport(d) && hidesFocus?.(id)) return;
    lastIn.set(id, Date.now());
    if (!isReport(d)) typed.set(id, Date.now());
    drafts.set(id, draftAfter(hasDraft(id), d));
    api.write(id, d).catch(() => {});
  });
  // Tell the shell its size once things settle: one clean SIGWINCH, not a burst.
  let resizeTimer: number | undefined;
  term.onResize(({ cols, rows }) => {
    // A resize makes the shell redraw its prompt; that isn't "work" (no false ✓).
    lastIn.set(id, Date.now() + 400);
    window.clearTimeout(resizeTimer);
    resizeTimer = window.setTimeout(() => api.resize(id, cols, rows).catch(() => {}), 80);
  });
  // Each pane refits when *its own* box changes size (grid, panels, window).
  new ResizeObserver(() => {
    if (el.style.display !== "none" && el.clientWidth > 0) {
      try {
        fit.fit();
      } catch {
        /* not laid out */
      }
    }
  }).observe(el);
  // ⌘-shortcuts belong to the app; ⌘A selects, ⌘C copies a selection; ⌘V falls through to native paste.
  term.attachCustomKeyEventHandler((ev) => {
    const down = ev.type === "keydown";
    const mine = down ? chosen(id, term) : undefined;
    const done = () => { ev.preventDefault(); return false; };
    if (ev.metaKey) {
      if (!down || ev.ctrlKey || ev.altKey || ev.shiftKey) return false;
      if (ev.key === "a") {
        if (mine || !pickPrompt(id, term)) term.selectAll();
        return done();
      }
      if ((ev.key === "c" || (ev.key === "x" && mine)) && term.hasSelection()) {
        const copied = navigator.clipboard.writeText(mine?.text ?? term.getSelection());
        // Cut only what is safely on the clipboard.
        if (ev.key === "x" && mine) copied.then(() => empty(id, term, mine)).catch(() => {});
        else copied.catch(() => {});
        if (mine) return done();
      }
      return false;
    }
    if (mine) {
      if (ev.key === "Backspace" || ev.key === "Delete") { empty(id, term, mine); return done(); }
      if (ev.key === "Escape") { term.clearSelection(); return done(); } // not an Esc for the agent
      if (ev.key.length === 1 && !ev.ctrlKey && (!ev.altKey || optionSign(ev))) empty(id, term, mine);
    }
    if (optionSign(ev)) {
      if (down) term.input(ev.key);
      return done();
    }
    // ⌥¨ and the like start a sign (~): let the keyboard finish it. ⌥ with a letter stays a command.
    if (down && ev.altKey && ev.key === "Dead" && !ev.code.startsWith("Key")) return false;
    return true;
  });
  term.registerLinkProvider({
    provideLinks(y, cb) {
      const line = term.buffer.active.getLine(y - 1);
      if (!line) return cb(undefined);
      const text = line.translateToString(true);
      const found = parseLinks(text);
      cb(found.length ? found.map((f) => ({
        range: { start: { x: f.start + 1, y }, end: { x: f.end, y } },
        text: text.slice(f.start, f.end),
        decorations: { underline: true, pointerCursor: true },
        activate: (ev: MouseEvent) => { if (ev.metaKey || f.url) linkCb?.(id, f); },
      })) : undefined);
    },
  });
  watchPaste(id, el);
  const made: Entry = { term, fit, el, paint, feed: new Feed({
    write: (d) => draw(made, d),
    clear: () => { letGo(made); term.reset(); },
    fresh: (again) => {
      flush(made);
      if (again) term.write("\r\n\x1b[2m── new session ──\x1b[0m\r\n");
      awake(made);
      tellSize(id);
    },
    caughtUp: () => { awake(made); tellSize(id); },
  }, async () => { const b = await api.buffer(id); return { run: b.run, end: b.end, data: b64(b.data) }; }) };
  entries.set(id, made);
  return made;
}

/** The unsent words ⌘A selected, and the keys that delete them. Only while exactly that is still selected. */
const picked = new Map<string, { at: string; text: string; clear: string }>();
const chosen = (id: string, term: Terminal) => {
  const p = picked.get(id);
  return p && p.at === JSON.stringify(term.getSelectionPosition()) ? p : undefined;
};
function pickPrompt(id: string, term: Terminal): boolean {
  if (!hasDraft(id)) return false;
  const b = term.buffer.active;
  const lines = Array.from({ length: term.rows }, (_, i) => b.getLine(b.baseY + i));
  const rows = lines.map((l) => l?.translateToString(true) ?? "");
  const p = promptAt(rows, (i) => !!lines[i]?.isWrapped, b.cursorY);
  if (!p) return false;
  let end = term.cols;
  while (end > 0 && !lines[p.last]?.getCell(end - 1)?.getChars().trim()) end--;
  if (lines[p.last]?.getCell(end - 1)?.getWidth() === 2) end++;
  const n = p.last - p.row, length = n * term.cols + end - p.col;
  if (length <= 0) return false;
  term.select(p.col, b.baseY + p.row, length);
  // To the last row, then ⌃E ⌃U: delete each line, and the break before it.
  const down = term.modes.applicationCursorKeysMode ? "\x1bOB" : "\x1b[B";
  const clear = p.box ? down.repeat(n) + "\x05\x15".repeat(2 * n + 1) : "\x05\x15";
  picked.set(id, { at: JSON.stringify(term.getSelectionPosition()), text: promptText(rows, p, term.cols), clear });
  return true;
}
function empty(id: string, term: Terminal, p: { clear: string }) {
  picked.delete(id);
  term.clearSelection();
  lastIn.set(id, Date.now());
  typed.set(id, Date.now());
  drafts.set(id, false);
  api.write(id, p.clear).catch(() => {});
}
/** Presses keys in a chat's terminal, as if typed. */
export function type(id: string, keys: string) {
  const e = entries.get(id);
  if (!e) return;
  const mine = chosen(id, e.term);
  if (mine) empty(id, e.term, mine);
  e.term.input(keys);
  e.term.focus();
}

// Synchronized output (DEC 2026): agents like Claude Code wrap each repaint in
// BSU … ESU. xterm.js 5 ignores these, so half-drawn frames showed and the
// cursor jumped around. Hold a frame until it's complete, then draw it at once.
const BSU = [0x1b, 0x5b, 0x3f, 0x32, 0x30, 0x32, 0x36, 0x68]; // ESC[?2026h
const ESU = [0x1b, 0x5b, 0x3f, 0x32, 0x30, 0x32, 0x36, 0x6c]; // ESC[?2026l
const held = new WeakMap<Entry, { parts: Uint8Array[]; timer: number }>();

function lastIndex(d: Uint8Array, seq: number[]): number {
  outer: for (let i = d.length - seq.length; i >= 0; i--) {
    for (let j = 0; j < seq.length; j++) if (d[i + j] !== seq[j]) continue outer;
    return i;
  }
  return -1;
}

function flush(e: Entry) {
  const h = held.get(e);
  if (!h) return;
  window.clearTimeout(h.timer);
  held.delete(e);
  for (const p of h.parts) e.term.write(p);
}

/** Forgets a half-drawn frame. */
function letGo(e: Entry) {
  window.clearTimeout(held.get(e)?.timer);
  held.delete(e);
}

function awake(e: Entry) {
  e.term.options.cursorBlink = true;
  e.term.write("\x1b[?25h");
}

/** A program started elsewhere has its own idea of the size: tell it what's on screen here. */
function tellSize(id: string) {
  const e = entries.get(id);
  if (e && e.el.style.display !== "none" && e.el.clientWidth > 0) api.resize(id, e.term.cols, e.term.rows).catch(() => {});
}

function draw(e: Entry, d: Uint8Array) {
  const h = held.get(e);
  const begin = lastIndex(d, BSU);
  const end = lastIndex(d, ESU);
  if (h) {
    h.parts.push(d);
    // Frame finished (and no new one opened after it): draw everything.
    if (end >= 0 && end > begin) flush(e);
    return;
  }
  if (begin >= 0 && begin > end) {
    // A frame opened and isn't closed yet: draw what's before it, hold the rest.
    if (begin > 0) e.term.write(d.subarray(0, begin));
    // Never hold longer than 100 ms, in case the end marker never comes.
    held.set(e, { parts: [d.subarray(begin)], timer: window.setTimeout(() => flush(e), 100) });
    return;
  }
  e.term.write(d);
}

export function onOutput(id: string, run: number, offset: number, data: Uint8Array) {
  if (Date.now() - (lastIn.get(id) ?? 0) > 500) lastOut.set(id, Date.now());
  entries.get(id)?.feed.push(run, offset, data);
}

export async function hydrate(id: string) {
  await entries.get(id)?.feed.catchUp();
}

/** You're starting this chat from here. */
export function prepareStart(id: string) {
  drafts.delete(id);
  const e = entries.get(id);
  if (!e) return;
  awake(e);
  e.feed.begin();
}

let focusCb: ((id: string) => void) | null = null;

// ⌘-click a file path (src/App.tsx:42) or a web link in a chat to open it.
let linkCb: ((id: string, link: { path?: string; line?: number; col?: number; url?: string }) => void) | null = null;
export const onOpenLink = (cb: typeof linkCb) => (linkCb = cb);
import { parseLinks } from "./links";
export { parseLinks };
/** Called when you click into a terminal (split view uses it to pick the active side). */
export const onFocusChat = (cb: (id: string) => void) => (focusCb = cb);

// Grid slots (percent of the stage): 1 = full, 2 = halves,
// 3 = main left + two stacked right, 4 = 2×2.
const LAYOUTS: Record<number, [number, number, number, number][]> = {
  1: [[0, 0, 100, 100]],
  2: [[0, 0, 50, 100], [50, 0, 50, 100]],
  3: [[0, 0, 50, 100], [50, 0, 50, 50], [50, 50, 50, 50]],
  4: [[0, 0, 50, 50], [50, 0, 50, 50], [0, 50, 50, 50], [50, 50, 50, 50]],
};

/** Shows the active chat, plus up to 3 others in a grid. */
export function show(id: string | null, others: string[] = []) {
  shown = id;
  const ids = id ? [id, ...others.filter((o) => o !== id)].slice(0, 4) : [];
  const slots = LAYOUTS[ids.length] ?? [];
  for (const [k, e] of entries) {
    const i = ids.indexOf(k);
    e.el.style.display = i >= 0 ? "block" : "none";
    if (i >= 0) {
      const [x, y, w, h] = slots[i];
      const gap = ids.length > 1 ? 6 : 0;
      e.el.style.left = `calc(${x}% + ${x ? gap : 14}px)`;
      e.el.style.top = `calc(${y}% + ${y ? gap : 10}px)`;
      e.el.style.width = `calc(${w}% - ${(x ? gap : 14) + (x + w < 100 ? gap : 6)}px)`;
      e.el.style.height = `calc(${h}% - ${(y ? gap : 10) + (y + h < 100 ? gap : 4)}px)`;
      e.el.dataset.slot = String(i);
    }
  }
  visible();
  // Measure after the browser has applied the new layout (two frames).
  requestAnimationFrame(() => requestAnimationFrame(() => ids.forEach((k) => fitNow(k))));
}

export function fitNow(id: string): { cols: number; rows: number } {
  const e = entries.get(id);
  if (!e || e.el.style.display === "none") return { cols: 100, rows: 30 };
  try {
    e.fit.fit();
  } catch {
    /* not laid out yet */
  }
  return { cols: e.term.cols, rows: e.term.rows };
}

export const lastTyped = (id: string) => typed.get(id) ?? 0;
export const focus = (id: string) => entries.get(id)?.term.focus();
export const isWorking = (id: string) => Date.now() - (lastOut.get(id) ?? 0) < 1500;
export const onExit = (id: string) => {
  lastOut.delete(id);
  const e = entries.get(id);
  if (e) { e.term.options.cursorBlink = false; e.term.write("\x1b[?25l"); }
};

export function dispose(id: string) {
  const e = entries.get(id);
  if (!e) return;
  letGo(e);
  untrack(e.paint);
  e.term.dispose();
  e.el.remove();
  entries.delete(id);
  for (const m of [lastOut, lastIn, typed, drafts, picked]) m.delete(id);
}

// ── Input helpers (file drop, image paste, voice) ──────────────────────────
let shown: string | null = null;
/** The chat whose terminal is front and centre (null when none is visible). */
export const shownChat = () => (shown && entries.get(shown)?.el.style.display !== "none" ? shown : null);
/** Which terminal pane is at this point of the window (CSS pixels), if any. */
export function chatAt(x: number, y: number): string | null {
  const el = document.elementFromPoint(x, y)?.closest(".term");
  for (const [k, e] of entries) if (e.el === el) return k;
  return null;
}
/** Types text at the terminal's cursor, as if it had been pasted (no Enter). */
export function insertText(id: string, text: string) {
  const e = entries.get(id);
  if (!e || !text) return;
  if (e.term.modes.bracketedPasteMode) text = `\x1b[200~${text}\x1b[201~`;
  lastIn.set(id, Date.now());
  typed.set(id, Date.now());
  drafts.set(id, true);
  api.write(id, text).catch(() => {});
  e.term.focus();
}
let pasteImage: ((id: string, file: File) => void) | null = null;
/** Pasting an image into a terminal hands it here (it becomes a file path). */
export const onPasteImage = (cb: (id: string, file: File) => void) => (pasteImage = cb);
function watchPaste(id: string, el: HTMLElement) {
  el.addEventListener(
    "paste",
    (ev) => {
      const e = entries.get(id), mine = e && chosen(id, e.term);
      if (e && mine) empty(id, e.term, mine);
      const items = Array.from(ev.clipboardData?.items ?? []);
      const img = items.find((it) => it.kind === "file" && it.type.startsWith("image/"))?.getAsFile();
      if (!img || !pasteImage) return;
      ev.preventDefault();
      ev.stopPropagation();
      pasteImage(id, img);
    },
    true,
  );
}

/** Selected text in a chat's terminal ("" when none). */
export function selection(id: string): string {
  return entries.get(id)?.term.getSelection() ?? "";
}
