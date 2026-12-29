// macOS can replace WebKit's graphics process at any time (low memory, a driver
// reset). Everything drawn on a canvas is gone after that, and nothing redraws
// what isn't moving. Anything that draws once and then holds still listens here.
const EVENT = "corral-graphics";

/** Say that canvases may have lost their picture. */
export const graphicsReset = () => window.dispatchEvent(new Event(EVENT));

/** Redraw after a graphics reset, and whenever the window comes back into view. */
export function onGraphicsReset(redraw: () => void, canvas?: HTMLCanvasElement | null) {
  const shown = () => !document.hidden && redraw();
  window.addEventListener(EVENT, redraw);
  document.addEventListener("visibilitychange", shown);
  canvas?.addEventListener("contextrestored", redraw);
  return () => {
    window.removeEventListener(EVENT, redraw);
    document.removeEventListener("visibilitychange", shown);
    canvas?.removeEventListener("contextrestored", redraw);
  };
}
