import { useEffect, useRef, useState, type ReactNode } from "react";
import { fitIn } from "./designUi";

/** Size of a box on screen, kept current. */
export function useRoom() {
  const ref = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState({ w: 0, h: 0 });
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const read = () => setRoom({ w: el.clientWidth, h: el.clientHeight });
    // Measured now too: a window on another desktop doesn't tick observers until it's shown.
    read();
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return [ref, room] as const;
}

/** One design on the canvas: its real size, drawn small enough to see whole, with room around it. */
export function Board({ name, w, h, full, children }: { name: string; w: number; h: number; full?: boolean; children: (k: number) => ReactNode }) {
  const [ref, room] = useRoom();
  const f = fitIn(room.w, room.h, w, h);
  const k = full ? 1 : f.k;
  return (
    <div className="bd" ref={ref}>
      {room.w > 0 && (
        <figure className="bd-in" style={full ? { width: w, margin: "14px auto 28px" } : { width: f.w, position: "absolute", left: f.x, top: f.y - 26 }}>
          <figcaption><b>{name}</b><span>{Math.round(w)} × {Math.round(h)}</span><span>{Math.round(k * 100)}%</span></figcaption>
          <div className="bd-paper" style={{ width: w * k, height: h * k }}>{children(k)}</div>
        </figure>
      )}
    </div>
  );
}
