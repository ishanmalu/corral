import { useEffect, useRef } from "react";
import type { Prefs } from "./prefs";
import { onGraphicsReset } from "./graphics";

export const BACKDROPS = [
  { id: "none", label: "None" },
  { id: "aurora", label: "Aurora" },
  { id: "stars", label: "Stars" },
  { id: "rain", label: "Pixel rain" },
  { id: "grid", label: "Grid pulse" },
  { id: "waves", label: "Waves" },
  { id: "constellation", label: "Constellation" },
  { id: "fireflies", label: "Fireflies" },
  { id: "snow", label: "Pixel snow" },
] as const;

type Draw = (ctx: CanvasRenderingContext2D, w: number, h: number, t: number, accent: string) => void;

function hexToRgb(hex: string): [number, number, number] {
  const m = hex.replace("#", "").match(/.{2}/g) ?? ["7c", "9c", "ff"];
  return m.slice(0, 3).map((x) => parseInt(x, 16)) as [number, number, number];
}

// Each scene is deterministic in time `t` (seconds), so "motion off" can draw one still frame.
function scene(kind: string): Draw {
  const rand = (i: number) => {
    const x = Math.sin(i * 12.9898) * 43758.5453;
    return x - Math.floor(x);
  };
  switch (kind) {
    case "aurora":
      return (ctx, w, h, t, accent) => {
        const [r, g, b] = hexToRgb(accent);
        const blobs: [number, number, number, string][] = [
          [0.25 + 0.12 * Math.sin(t * 0.07), 0.3 + 0.1 * Math.cos(t * 0.05), 0.55, `${r},${g},${b}`],
          [0.75 + 0.1 * Math.cos(t * 0.06), 0.65 + 0.12 * Math.sin(t * 0.08), 0.5, "217,119,87"],
          [0.5 + 0.18 * Math.sin(t * 0.04 + 1), 0.9 + 0.06 * Math.cos(t * 0.05), 0.6, "16,163,127"],
        ];
        for (const [x, y, rad, c] of blobs) {
          const gr = ctx.createRadialGradient(x * w, y * h, 0, x * w, y * h, rad * Math.max(w, h));
          gr.addColorStop(0, `rgba(${c},0.22)`);
          gr.addColorStop(1, `rgba(${c},0)`);
          ctx.fillStyle = gr;
          ctx.fillRect(0, 0, w, h);
        }
      };
    case "stars":
      return (ctx, w, h, t) => {
        for (let i = 0; i < 140; i++) {
          const x = (rand(i) * w + t * (4 + rand(i + 9) * 6)) % w;
          const y = rand(i + 3) * h;
          const tw = 0.35 + 0.65 * Math.abs(Math.sin(t * (0.4 + rand(i + 5)) + i));
          ctx.fillStyle = `rgba(230,230,240,${0.5 * tw})`;
          const s = rand(i + 7) > 0.92 ? 2 : 1;
          ctx.fillRect(Math.round(x), Math.round(y), s, s);
        }
      };
    case "rain":
      return (ctx, w, h, t, accent) => {
        const [r, g, b] = hexToRgb(accent);
        const cell = 8;
        const cols = Math.ceil(w / cell);
        for (let c = 0; c < cols; c++) {
          if (rand(c) < 0.55) continue;
          const speed = 18 + rand(c + 1) * 40;
          const len = 4 + Math.floor(rand(c + 2) * 10);
          const head = ((t * speed + rand(c + 3) * h * 2) % (h + len * cell)) - len * cell;
          for (let k = 0; k < len; k++) {
            const y = Math.floor((head - k * cell) / cell) * cell;
            if (y < 0 || y > h) continue;
            ctx.fillStyle = `rgba(${r},${g},${b},${0.32 * (1 - k / len)})`;
            ctx.fillRect(c * cell + 1, y + 1, cell - 2, cell - 2);
          }
        }
      };
    case "grid":
      return (ctx, w, h, t, accent) => {
        const [r, g, b] = hexToRgb(accent);
        const step = 22;
        for (let y = step / 2; y < h; y += step)
          for (let x = step / 2; x < w; x += step) {
            const d = Math.hypot(x - w / 2, y - h / 2) / 60;
            const p = 0.5 + 0.5 * Math.sin(d - t * 0.9);
            ctx.fillStyle = `rgba(${r},${g},${b},${0.05 + 0.25 * p * p * p})`;
            ctx.fillRect(Math.round(x), Math.round(y), 2, 2);
          }
      };
    case "waves":
      return (ctx, w, h, t, accent) => {
        const [r, g, b] = hexToRgb(accent);
        ctx.lineWidth = 1;
        for (let i = 0; i < 7; i++) {
          ctx.strokeStyle = `rgba(${r},${g},${b},${0.06 + i * 0.025})`;
          ctx.beginPath();
          for (let x = 0; x <= w; x += 6) {
            const y = h * (0.35 + i * 0.07) + Math.sin(x / (140 + i * 20) + t * (0.3 + i * 0.05)) * (18 + i * 4);
            if (x === 0) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
          }
          ctx.stroke();
        }
      };
    case "constellation":
      return (ctx, w, h, t, accent) => {
        const [r, g, b] = hexToRgb(accent);
        const n = 46;
        const pts: [number, number][] = [];
        for (let i = 0; i < n; i++) {
          const x = (rand(i) * w + Math.sin(t * 0.05 + i) * 40 + w) % w;
          const y = (rand(i + 50) * h + Math.cos(t * 0.04 + i * 1.3) * 30 + h) % h;
          pts.push([x, y]);
        }
        const max = Math.min(w, h) * 0.22;
        ctx.lineWidth = 1;
        for (let i = 0; i < n; i++)
          for (let j = i + 1; j < n; j++) {
            const d = Math.hypot(pts[i][0] - pts[j][0], pts[i][1] - pts[j][1]);
            if (d > max) continue;
            ctx.strokeStyle = `rgba(${r},${g},${b},${0.22 * (1 - d / max)})`;
            ctx.beginPath();
            ctx.moveTo(pts[i][0], pts[i][1]);
            ctx.lineTo(pts[j][0], pts[j][1]);
            ctx.stroke();
          }
        for (const [x, y] of pts) {
          ctx.fillStyle = `rgba(${r},${g},${b},0.55)`;
          ctx.fillRect(Math.round(x) - 1, Math.round(y) - 1, 2, 2);
        }
      };
    case "fireflies":
      return (ctx, w, h, t) => {
        for (let i = 0; i < 38; i++) {
          const x = w * (0.5 + 0.45 * Math.sin(t * (0.05 + rand(i) * 0.08) + i * 2.1));
          const y = h * (0.5 + 0.45 * Math.cos(t * (0.04 + rand(i + 9) * 0.07) + i * 1.7));
          const glow = 0.25 + 0.75 * Math.max(0, Math.sin(t * (0.6 + rand(i + 4)) + i));
          const rad = 10 + rand(i + 2) * 14;
          const gr = ctx.createRadialGradient(x, y, 0, x, y, rad);
          gr.addColorStop(0, `rgba(242,214,120,${0.45 * glow})`);
          gr.addColorStop(1, "rgba(242,214,120,0)");
          ctx.fillStyle = gr;
          ctx.fillRect(x - rad, y - rad, rad * 2, rad * 2);
          ctx.fillStyle = `rgba(255,240,180,${0.8 * glow})`;
          ctx.fillRect(Math.round(x), Math.round(y), 2, 2);
        }
      };
    case "snow":
      return (ctx, w, h, t) => {
        const cell = 3;
        for (let i = 0; i < 160; i++) {
          const speed = 10 + rand(i) * 22;
          const y = ((rand(i + 20) * h + t * speed) % (h + 10)) - 5;
          const x = (rand(i + 40) * w + Math.sin(t * 0.6 + i) * 12 + w) % w;
          const s = rand(i + 60) > 0.8 ? cell * 2 : cell;
          ctx.fillStyle = `rgba(235,238,245,${0.25 + 0.35 * rand(i + 80)})`;
          ctx.fillRect(Math.round(x / cell) * cell, Math.round(y / cell) * cell, s, s);
        }
      };
    default:
      return () => {};
  }
}

// An ambient layer behind chats and home. Capped at 30fps, paused when hidden.
export function Backdrop({ prefs }: { prefs: Prefs }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    if (!canvas || prefs.backdrop === "none") return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const draw = scene(prefs.backdrop);
    let raf = 0;
    let last = 0;
    const start = performance.now();
    const size = () => {
      const r = canvas.getBoundingClientRect();
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      canvas.width = Math.max(1, r.width * dpr);
      canvas.height = Math.max(1, r.height * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      return r;
    };
    let r = size();
    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      if (now - last < 33 || document.hidden) return;
      last = now;
      const t = ((now - start) / 1000) * prefs.speed + 40;
      ctx.clearRect(0, 0, r.width, r.height);
      ctx.globalAlpha = prefs.intensity / 100;
      draw(ctx, r.width, r.height, t, prefs.accent);
    };
    const still = () => {
      r = size();
      if (moves(prefs)) return;
      ctx.globalAlpha = prefs.intensity / 100;
      draw(ctx, r.width, r.height, 40, prefs.accent);
    };
    const ro = new ResizeObserver(still);
    ro.observe(canvas);
    const off = onGraphicsReset(still, canvas);
    if (moves(prefs)) raf = requestAnimationFrame(frame);
    else still();
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      off();
    };
  }, [prefs.backdrop, prefs.intensity, prefs.speed, prefs.motion, prefs.accent]);
  if (prefs.backdrop === "none") return null;
  return <canvas ref={ref} className="backdrop" aria-hidden />;
}

/** Animate only when motion is on and the system does not ask for reduced motion. */
const moves = (p: { motion: boolean }) => p.motion && !(typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches);
