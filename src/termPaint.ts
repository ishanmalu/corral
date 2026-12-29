// Draws terminals on the graphics card. Terminals that look alike share one picture
// of every letter (the "atlas"), which can go wrong in ways the library doesn't mend:
//  · macOS replaces the graphics process: the picture is blank, and the library only
//    makes a new one if a single terminal used it. Older letters would stay missing.
//  · after days of colourful output the picture gets so big that the library starts
//    merging it, and from then on redraws everything on every frame.
//  · WebKit allows 16 of these at once and silently takes the oldest away.
// So: only recently shown terminals get one, and the picture is made anew when needed.
import type { Terminal } from "@xterm/xterm";
import { WebglAddon } from "@xterm/addon-webgl";
import { graphicsReset } from "./graphics";

export interface Painted { term: Terminal; el: HTMLElement; gl?: WebglAddon; seen?: number; lost?: number[] }

const KEEP = 6;
const MAX_PAGES = 12;
const all = new Set<Painted>();
let clock = 0;
let watching = false;
let timer: number | undefined;

const shown = (p: Painted) => p.el.style.display !== "none" && p.el.isConnected;
const pages = (gl: WebglAddon): number => (gl as any)._renderer?._charAtlas?.pages?.length ?? 1;

function drop(p: Painted) {
  const gl = p.gl;
  if (!gl) return;
  p.gl = undefined;
  const canvases = [...p.el.querySelectorAll("canvas")];
  // Without it the terminal draws with plain page text, so it's never left empty.
  try { gl.dispose(); } catch { /* the terminal went first */ }
  // Hand the slot back now instead of whenever memory is next cleaned up.
  for (const c of canvases) c.getContext("webgl2")?.getExtension("WEBGL_lose_context")?.loseContext();
}

function attach(p: Painted) {
  if (p.gl) return;
  // Taken away three times in ten minutes: stay with plain text for now.
  const now = Date.now();
  p.lost = (p.lost ?? []).filter((t) => now - t < 600_000);
  if (p.lost.length >= 3) return;
  try {
    const gl = new WebglAddon();
    gl.onContextLoss(() => {
      p.lost?.push(Date.now());
      drop(p);
      window.setTimeout(() => all.has(p) && shown(p) && attach(p), 2000);
    });
    gl.onAddTextureAtlasCanvas(() => pages(gl) >= MAX_PAGES && repaint());
    p.term.loadAddon(gl);
    p.gl = gl;
  } catch {
    /* no graphics card drawing here: plain text it is */
  }
}

/** Starts looking after a terminal. */
export function track(p: Painted) {
  if (!watching) {
    watching = true;
    document.addEventListener("visibilitychange", checkLetters);
    window.addEventListener("focus", checkLetters);
  }
  all.add(p);
  p.el.addEventListener("webglcontextrestored", () => { repaint(); graphicsReset(); }, true);
}

export function untrack(p: Painted) {
  all.delete(p);
  drop(p);
}

/** Call after showing or hiding terminals. */
export function visible() {
  for (const p of all) if (shown(p)) { p.seen = ++clock; attach(p); }
  const idle = [...all].filter((p) => p.gl && !shown(p)).sort((a, b) => (b.seen ?? 0) - (a.seen ?? 0));
  for (const p of idle.slice(KEEP)) drop(p);
}

/** Makes the letters anew. All terminals let go first, or the old picture would live on. */
export function repaint() {
  window.clearTimeout(timer);
  timer = window.setTimeout(() => {
    for (const p of all) drop(p);
    visible();
  }, 0);
}

/** The shared picture has no letters on it at all. */
function blank(gl: WebglAddon): boolean {
  const c = gl.textureAtlas;
  const x = c?.getContext("2d");
  if (!c || !x) return false;
  const px = new Uint32Array(x.getImageData(0, 0, c.width, c.height).data.buffer);
  return px.every((v) => v === 0);
}

/** A second look when you come back to the window, in case nothing told us. */
export function checkLetters() {
  if (document.hidden) return;
  const p = [...all].find((q) => q.gl && shown(q));
  if (p?.gl && blank(p.gl)) { repaint(); graphicsReset(); }
}
