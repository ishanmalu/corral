import { useEffect, useState, type RefObject } from "react";

const CAN_FOCUS = 'button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

/** Where Tab goes next inside a box; undefined = let the browser do it. */
export function wrapTab(count: number, at: number, back: boolean): number | undefined {
  if (!count) return undefined;
  if (at < 0) return back ? count - 1 : 0;
  if (back && at === 0) return count - 1;
  if (!back && at === count - 1) return 0;
  return undefined;
}

/**
 * Keyboard focus for a page or dialog: moves in when it opens and back when it closes.
 * `trap` keeps Tab inside; use it for anything that covers the whole window.
 */
export function usePage(ref: RefObject<HTMLElement>, trap = true, open = true) {
  useEffect(() => {
    const el = ref.current;
    if (!el || !open) return;
    el.dataset.page = "";
    const before = document.activeElement as HTMLElement | null;
    if (!el.contains(before)) {
      if (!el.hasAttribute("tabindex")) el.tabIndex = -1;
      el.focus({ preventScroll: true });
    }
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Tab" || !trap || e.defaultPrevented) return;
      // Something in front of this page (the palette, a menu, a sheet of its own) looks after itself.
      const now = document.activeElement;
      if (now && now !== document.body && now.closest("[data-page]") !== el) return;
      const all = [...el.querySelectorAll<HTMLElement>(CAN_FOCUS)].filter((x) => x.getClientRects().length);
      const to = wrapTab(all.length, all.indexOf(now as HTMLElement), e.shiftKey);
      if (to === undefined) return;
      e.preventDefault();
      all[to].focus();
    };
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("keydown", key);
      const now = document.activeElement;
      if (before?.isConnected && before !== document.body && (!now || now === document.body || el.contains(now))) before.focus({ preventScroll: true });
    };
  }, [open, trap]);
}

/** Is there room for a page beside the sidebar? Then it isn't modal: the sidebar still works. Same width as in modern.css. */
export function useBeside(): boolean {
  const [on, set] = useState(() => window.matchMedia("(min-width: 1041px)").matches);
  useEffect(() => {
    const m = window.matchMedia("(min-width: 1041px)");
    const h = () => set(m.matches);
    m.addEventListener("change", h);
    return () => m.removeEventListener("change", h);
  }, []);
  return on;
}
