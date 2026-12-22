import { useEffect, useRef, useState, type ReactNode } from "react";

/** Width of a box on screen, kept current. */
export function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(0);
  useEffect(() => {
    const ro = new ResizeObserver(([e]) => setW(e.contentRect.width));
    // Measured now too: a window on another desktop doesn't tick observers until it's shown.
    if (ref.current) { setW(ref.current.clientWidth); ro.observe(ref.current); }
    return () => ro.disconnect();
  }, []);
  return [ref, w] as const;
}

/** Old on the left, new on the right, with a bar in the middle to drag. Arrow keys move it too. */
export function Compare({ old, width, height, pad, backdrop, children }: { old: string; width: number; height?: number; pad?: boolean; backdrop?: string; children: (k: number, h: number) => ReactNode }) {
  const [ref, w] = useWidth();
  const [at, setAt] = useState(50);
  const [tall, setTall] = useState(0);
  const k = w ? Math.min(1, w / width) : 0;
  const inner = Math.max(tall, height ?? 0, 120);
  const left = (w - width * k) / 2;
  return (
    <div className="cmp" ref={ref}>
      {k > 0 && (
        <div className="cmp-in" style={{ width: width * k, height: inner * k, marginLeft: left }}>
          <div className="cmp-new">{children(k, inner)}</div>
          <div className="cmp-old" style={{ clipPath: `inset(0 ${100 - at}% 0 0)`, background: backdrop || "#fff", padding: pad ? 24 * k : 0 }}>
            <img src={old} alt="How it looked before" draggable={false} onLoad={(e) => { const i = e.currentTarget; setTall((i.naturalHeight / i.naturalWidth) * (width - (pad ? 48 : 0)) + (pad ? 48 : 0)); }} />
          </div>
          <span className="cmp-tag" style={{ left: 8, opacity: at > 12 ? 1 : 0 }}>Old</span>
          <span className="cmp-tag" style={{ right: 8, opacity: at < 88 ? 1 : 0 }}>New</span>
          <div className="cmp-bar" style={{ left: `${at}%` }}><i /></div>
          <input type="range" min={0} max={100} step={0.5} value={at} aria-label="Slide between old and new" onChange={(e) => setAt(+e.target.value)} />
        </div>
      )}
    </div>
  );
}
