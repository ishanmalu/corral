// Dragging rows and cards with pointer events: the Mac webview keeps HTML drag
// and drop for files from other apps, so `draggable` never fires there.
import type { PointerEvent as ReactPointerEvent } from "react";

/** `ids` with `from` moved to where `to` is now. */
export function moveTo(ids: string[], from: string, to: string): string[] {
  const at = ids.indexOf(to);
  if (at < 0 || from === to || !ids.includes(from)) return ids;
  const out = ids.filter((x) => x !== from);
  out.splice(at, 0, from);
  return out;
}

/**
 * Call from onPointerDown. `target` finds what can be dropped on under the pointer
 * (marked `data-drop` meanwhile); `drop` gets it and the exact element. Esc cancels.
 */
export function drag(e: ReactPointerEvent<HTMLElement>, target: (el: Element) => HTMLElement | null, drop: (t: HTMLElement, el: Element) => void) {
  const src = e.currentTarget;
  const pressed = (e.target as Element).closest("input, textarea, select, a, button, [role=button]");
  if (e.button !== 0 || (pressed && pressed !== src)) return;
  const x0 = e.clientX, y0 = e.clientY;
  let on = false;
  let over: HTMLElement | null = null;
  const mark = (t: HTMLElement | null) => { if (t === over) return; if (over) delete over.dataset.drop; over = t; if (t) t.dataset.drop = ""; };
  const move = (ev: PointerEvent) => {
    if (!on) {
      if (Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5) return;
      on = true;
      src.dataset.dragging = "";
      document.body.classList.add("is-dragging");
      window.getSelection()?.removeAllRanges();
    }
    const el = document.elementFromPoint(ev.clientX, ev.clientY);
    mark(el && target(el));
  };
  const end = (ev?: PointerEvent) => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", cancel);
    window.removeEventListener("blur", cancel);
    window.removeEventListener("keydown", key, true);
    if (!on) return;
    delete src.dataset.dragging;
    document.body.classList.remove("is-dragging");
    mark(null);
    // Letting go also "clicks" whatever is there: that isn't meant.
    const eat = (c: MouseEvent) => { c.preventDefault(); c.stopPropagation(); };
    window.addEventListener("click", eat, true);
    window.setTimeout(() => window.removeEventListener("click", eat, true), 60);
    const el = ev && document.elementFromPoint(ev.clientX, ev.clientY);
    const t = el && target(el);
    if (el && t) drop(t, el);
  };
  const cancel = () => end();
  const key = (ev: KeyboardEvent) => { if (on && ev.key === "Escape") { ev.preventDefault(); ev.stopImmediatePropagation(); end(); } };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", cancel);
  window.addEventListener("blur", cancel);
  window.addEventListener("keydown", key, true);
}
