// Opening animation, about 4.5 s: fence posts rise in a ring, the rails draw
// around them (the gate swings shut last), every agent wanders in from outside
// and settles inside the pen, then the wordmark appears. A corral: all your
// agents, kept together. Any click or key skips it; off when motion is off.
import { useEffect, useMemo, useState } from "react";
import { PixelLogo } from "./Logo";

const FALLBACK = ["claude", "openai", "gemini", "kimi", "grok", "deepseek", "ollama", "cursor", "qwen", "mistral"];
const TOTAL_MS = 3500;
const FADE_MS = 420;
/** The closing line, one per launch. Short, said like a promise. */
const LINES = ["Round them up.", "Herd. Ship. Repeat.", "Every agent. One pen.", "Let them run."];
const POSTS = 14;
const R = 104; // fence radius (px, in a 260 × 260 stage)

// Shown once per app launch (the main window stays alive while hidden).
let shown = false;

/** Small deterministic jitter so the herd looks loose but stays put between renders. */
const jit = (i: number, k: number) => (((i * 9301 + k * 49297) % 233280) / 233280) * 2 - 1;

export function Intro({ agents, enabled }: { agents: string[]; enabled: boolean }) {
  const reduced = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  const [phase, setPhase] = useState<"on" | "out" | "gone">(() => (shown || !enabled || reduced ? "gone" : "on"));

  const herd = useMemo(() => {
    const list = [...new Set([...agents, ...FALLBACK])].slice(0, 9);
    return list.map((id, i) => {
      // Settle in a loose cluster inside the pen…
      const a = (i / list.length) * Math.PI * 2 + jit(i, 1) * 0.4;
      const rr = i === 0 ? 0 : 34 + jit(i, 2) * 14 + (i % 2) * 10;
      // …arriving from well outside, mostly through the gate side (bottom right).
      const ia = Math.PI * 0.25 + jit(i, 3) * 1.4;
      const far = 300 + (i % 3) * 50;
      return {
        id,
        style: {
          "--sx": `${Math.cos(ia) * far}px`,
          "--sy": `${Math.sin(ia) * far}px`,
          "--mx": `${Math.cos(ia) * (R + 18)}px`,
          "--my": `${Math.sin(ia) * (R + 18)}px`,
          "--ex": `${Math.cos(a) * rr}px`,
          "--ey": `${Math.sin(a) * rr}px`,
          animationDelay: `${850 + i * 80}ms`,
        } as React.CSSProperties,
      };
    });
  }, [agents]);

  useEffect(() => {
    if (phase !== "on") return;
    shown = true;
    const out = window.setTimeout(() => setPhase("out"), TOTAL_MS - FADE_MS);
    const skip = () => setPhase("out");
    window.addEventListener("keydown", skip, { once: true });
    window.addEventListener("pointerdown", skip, { once: true });
    return () => {
      window.clearTimeout(out);
      window.removeEventListener("keydown", skip);
      window.removeEventListener("pointerdown", skip);
    };
  }, [phase]);

  useEffect(() => {
    if (phase !== "out") return;
    const t = window.setTimeout(() => setPhase("gone"), FADE_MS);
    return () => window.clearTimeout(t);
  }, [phase]);

  const line = useMemo(() => LINES[Math.floor(Math.random() * LINES.length)], []);
  if (phase === "gone") return null;
  const c = 2 * Math.PI * R;
  return (
    <div className={"intro" + (phase === "out" ? " out" : "")} aria-hidden>
      <div className="pen-glow" />
      <div className="pen">
        <svg className="pen-fence" width="260" height="260" viewBox="-130 -130 260 260">
          {/* Two rails; they draw clockwise from the gate and close it last. */}
          <circle r={R} className="pen-rail" style={{ strokeDasharray: c, strokeDashoffset: c }} transform="rotate(45)" />
          <circle r={R - 7} className="pen-rail r2" style={{ strokeDasharray: c, strokeDashoffset: c }} transform="rotate(45)" />
          {Array.from({ length: POSTS }, (_, i) => {
            const deg = (360 / POSTS) * i + 45;
            return (
              <g key={i} transform={`rotate(${deg}) translate(${R - 3.5} 0)`}>
                <rect className="pen-post" x={-5} y={-2.5} width={11} height={5} rx={1.6} style={{ animationDelay: `${120 + i * 45}ms` }} />
              </g>
            );
          })}
        </svg>
        <div className="pen-herd">
          {herd.map((h) => (
            <span key={h.id} className="pen-agent" style={h.style}>
              <PixelLogo id={h.id} size={22} />
            </span>
          ))}
        </div>
      </div>
      <div className="pen-word">
        {"corral".split("").map((ch, i) => (
          <span key={i} style={{ animationDelay: `${1900 + i * 45}ms` }}>
            {ch}
          </span>
        ))}
      </div>
      <div className="pen-line">{line}</div>
    </div>
  );
}
