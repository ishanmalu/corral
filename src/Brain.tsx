// The Brain: every account, agent, project, chat and the Markdown that steers them
// (CLAUDE.md, memory, skills, commands…), linked up and drawn as one live graph.
// Four looks share one layout; agents that are working right now glow at the
// folder they're in.
import { usePage } from "./usePage";
import { invoke } from "@tauri-apps/api/core";
import { forceCollide, forceLink, forceManyBody, forceSimulation, forceX, forceY, type Simulation } from "d3-force";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Chat, Snapshot } from "./api";
import { openDash } from "./projectDash";
import "./brain.css";

export type Kind = "account" | "agent" | "project" | "chat" | "rules" | "memory" | "skill" | "command" | "subagent" | "doc" | "plan";
export interface BrainNode { id: string; kind: Kind; label: string; path?: string; group?: string; active: boolean; chatId?: string; at: number }
export interface BrainEdge { a: string; b: string; kind: string }
export interface BrainGraph { nodes: BrainNode[]; edges: BrainEdge[]; truncated: boolean }
export type Live = string;

export const brainApi = {
  graph: () => invoke<BrainGraph>("brain_graph"),
  activity: () => invoke<Activity[]>("brain_activity"),
  file: (path: string) => invoke<string>("brain_file", { path }),
  reveal: (path: string) => invoke<void>("brain_reveal", { path }),
};

export type Activity = {
  chatId: string; title: string; project: string; cwd: string; state: string; since: number;
  tool: string; action: string; file: string | null;
  changed: { path: string; status: string; added: number; deleted: number }[];
};
type Opts = { labels: "few" | "all" | "none"; motion: boolean; links: boolean; liveOnly: boolean; size: "s" | "m" | "l"; curved: boolean; glow: boolean; stars: boolean };
const OPTS_KEY = "corral.brainOpts";
const DEF_OPTS: Opts = { labels: "few", motion: true, links: true, liveOnly: false, size: "m", curved: true, glow: true, stars: true };
const SIZE = { s: 0.75, m: 1, l: 1.35 };
// A fixed star field (screen-space fractions), drawn behind the graph with a slow twinkle.
const STARS = Array.from({ length: 140 }, (_, i) => ({ x: hash("sx" + i), y: hash("sy" + i), r: 0.4 + hash("sr" + i) * 1.1, p: hash("sp" + i) * 6.28 }));

type Style = "constellation" | "aurora" | "neon" | "atlas" | "paper";
const STYLE_KEY = "corral.brainStyle";
const STYLES: [Style, string][] = [["constellation", "Constellation"], ["aurora", "Aurora"], ["neon", "Neon"], ["atlas", "Atlas"], ["paper", "Paper"]];

export const KIND_LABEL: Record<Kind, string> = {
  account: "Accounts", agent: "Agents", project: "Projects", chat: "Chats", rules: "Rules", memory: "Memory",
  skill: "Skills", command: "Commands", subagent: "Subagents", doc: "Docs", plan: "Plans",
};
const SINGULAR: Record<Kind, string> = {
  account: "Account", agent: "Agent", project: "Project", chat: "Chat", rules: "Rules", memory: "Memory",
  skill: "Skill", command: "Command", subagent: "Subagent", doc: "Doc", plan: "Plan",
};
const ATLAS: Record<Kind, string> = {
  account: "#f2a65a", agent: "#ff8fb0", project: "#7c9cff", chat: "#5ad1e6", rules: "#ffd166", memory: "#b48cff",
  skill: "#3ddc84", command: "#ff7a59", subagent: "#e27bd8", doc: "#8f97a8", plan: "#c3e88d",
};
const BASE_R: Record<Kind, number> = { agent: 11, account: 9, project: 9, chat: 4.5, rules: 5, memory: 3.6, skill: 3.6, command: 3.4, subagent: 3.6, doc: 3, plan: 3 };
const HUB = new Set<Kind>(["agent", "account", "project"]);
const ORDER = Object.keys(KIND_LABEL) as Kind[];

interface P extends BrainNode { x: number; y: number; vx?: number; vy?: number; fx?: number | null; fy?: number | null; deg: number; r: number; born: number; seed: number }
interface L { source: P; target: P; kind: string }

interface Theme {
  bg: (x: CanvasRenderingContext2D, w: number, h: number) => void;
  edge: string; edgeHi: string; flow: string;
  node: (n: P) => string; label: string; pill: string; pillText: string; ring: string; work: string; wait: string;
  blend: GlobalCompositeOperation; glow: number; cards: boolean;
}
const radial = (a: string, b: string, cx = 0.5, cy = 0.45) => (x: CanvasRenderingContext2D, w: number, h: number) => {
  const g = x.createRadialGradient(w * cx, h * cy, 10, w * cx, h * cy, Math.max(w, h) * 0.75);
  g.addColorStop(0, a); g.addColorStop(1, b);
  x.fillStyle = g; x.fillRect(0, 0, w, h);
};
const THEMES: Record<Style, Theme> = {
  constellation: {
    bg: radial("#121a2e", "#05070c"), edge: "rgba(190,205,255,0.15)", edgeHi: "rgba(210,225,255,0.55)", flow: "#9fd4ff",
    node: (n) => (n.kind === "chat" ? "#9fb4ff" : HUB.has(n.kind) ? "#f4f6ff" : "#c9d3ee"),
    label: "rgba(235,240,255,.85)", pill: "rgba(14,20,36,.85)", pillText: "#e8eeff", ring: "#9fb4ff", work: "#5ef08f", wait: "#ffc44d",
    blend: "source-over", glow: 6, cards: false,
  },
  aurora: {
    bg: (x, w, h) => {
      radial("#08201f", "#03080b", 0.35, 0.3)(x, w, h);
      const g = x.createRadialGradient(w * 0.75, h * 0.8, 10, w * 0.75, h * 0.8, Math.max(w, h) * 0.6);
      g.addColorStop(0, "rgba(90,70,200,0.18)"); g.addColorStop(1, "rgba(90,70,200,0)");
      x.fillStyle = g; x.fillRect(0, 0, w, h);
    },
    edge: "rgba(120,255,220,0.1)", edgeHi: "rgba(140,255,225,0.6)", flow: "#7dffd4",
    node: (n) => (n.kind === "chat" ? "#7dffd4" : HUB.has(n.kind) ? "#e6fff8" : n.kind === "memory" || n.kind === "rules" ? "#a99bff" : "#8fd8ff"),
    label: "rgba(225,255,245,.88)", pill: "rgba(6,22,22,.86)", pillText: "#e6fff8", ring: "#7dffd4", work: "#7dffd4", wait: "#c3a6ff",
    blend: "lighter", glow: 7, cards: false,
  },
  neon: {
    bg: radial("#140b24", "#040309"), edge: "rgba(130,170,255,0.09)", edgeHi: "rgba(255,120,200,0.6)", flow: "#ff6fb5",
    node: (n) => (n.kind === "memory" || n.kind === "rules" ? "#ff6fb5" : n.kind === "chat" ? "#7cf0ff" : HUB.has(n.kind) ? "#b79cff" : "#6f8dff"),
    label: "rgba(245,235,255,.9)", pill: "rgba(20,10,34,.88)", pillText: "#f6e9ff", ring: "#ff6fb5", work: "#7cf0ff", wait: "#ff6fb5",
    blend: "lighter", glow: 9, cards: true,
  },
  atlas: {
    bg: radial("#11131a", "#0a0b0f"), edge: "rgba(255,255,255,0.1)", edgeHi: "rgba(255,255,255,0.5)", flow: "#ffffff",
    node: (n) => ATLAS[n.kind] ?? "#999",
    label: "rgba(240,240,245,.9)", pill: "rgba(18,19,25,.92)", pillText: "#f0f0f5", ring: "#ffffff", work: "#3ddc84", wait: "#ffb340",
    blend: "source-over", glow: 0, cards: false,
  },
  paper: {
    bg: radial("#f7f6f2", "#e9e7e0"), edge: "rgba(30,30,40,0.12)", edgeHi: "rgba(30,30,40,0.55)", flow: "#3b6cff",
    node: (n) => (n.kind === "chat" ? "#3b6cff" : HUB.has(n.kind) ? "#1d1f27" : n.kind === "memory" || n.kind === "rules" ? "#d4572a" : "#6b7080"),
    label: "rgba(25,27,35,.9)", pill: "rgba(255,255,255,.92)", pillText: "#1d1f27", ring: "#3b6cff", work: "#1aa260", wait: "#d4572a",
    blend: "source-over", glow: 0, cards: false,
  },
};

function hash(s: string) { let h = 2166136261; for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619); return ((h >>> 0) % 10000) / 10000; }
const ago = (t: number) => {
  if (!t) return "";
  const m = Math.round((Date.now() - t) / 60000);
  return m < 60 ? `${Math.max(1, m)}m ago` : m < 1440 ? `${Math.round(m / 60)}h ago` : `${Math.round(m / 1440)}d ago`;
};
const tilde = (p: string, home: string) => (home && p.startsWith(home) ? "~" + p.slice(home.length) : p);
const ease = (t: number) => 1 - (1 - t) ** 3;

export function Brain(props: {
  snap: Snapshot;
  statusOf: (c: Chat) => Live;
  onOpenChat: (id: string) => void;
  onClose: () => void;
  onToast: (s: string) => void;
}) {
  const page = useRef<HTMLDivElement>(null);
  usePage(page, false);
  const [graph, setGraph] = useState<BrainGraph | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [style, setStyle] = useState<Style>(() => { try { const v = localStorage.getItem(STYLE_KEY) as Style; return STYLES.some(([k]) => k === v) ? v : "constellation"; } catch { return "constellation"; } });
  const [hidden, setHidden] = useState<Set<Kind>>(new Set());
  const [q, setQ] = useState("");
  const [sel, setSel] = useState<string | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [acts, setActs] = useState<Activity[]>([]);
  const [openAct, setOpenAct] = useState<string | null>(null);
  const [showOpts, setShowOpts] = useState(false);
  const [opts, setOpts] = useState<Opts>(() => { try { return { ...DEF_OPTS, ...JSON.parse(localStorage.getItem(OPTS_KEY) || "{}") }; } catch { return DEF_OPTS; } });
  const optsRef = useRef(opts); optsRef.current = opts;
  const setOpt = <K extends keyof Opts>(k: K, v: Opts[K]) => setOpts((o) => { const n = { ...o, [k]: v }; try { localStorage.setItem(OPTS_KEY, JSON.stringify(n)); } catch { /* fine */ } return n; });
  useEffect(() => {
    let on = true;
    const tick = () => brainApi.activity().then((a) => { if (on) setActs(a ?? []); }).catch(() => { if (on) setActs([]); });
    tick(); const t = window.setInterval(() => !document.hidden && tick(), 4000);
    return () => { on = false; clearInterval(t); };
  }, []);
  const canvas = useRef<HTMLCanvasElement>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const fitRef = useRef<(animate: boolean) => void>(() => {});
  const RM = useMemo(() => matchMedia("(prefers-reduced-motion: reduce)").matches, []);

  // live status per chat, from the app: working, waiting for you, idle…
  const live = useMemo(() => {
    const m = new Map<string, Live>();
    for (const c of props.snap.chats) if (!c.archived) m.set(c.id, props.statusOf(c));
    return m;
  }, [props.snap, props.statusOf]);

  const load = useCallback(() => brainApi.graph().then((g) => { setGraph(g); setErr(null); }).catch((e) => setErr(String(e))), []);
  useEffect(() => { load(); const t = window.setInterval(() => !document.hidden && load(), 30_000); return () => clearInterval(t); }, [load]);
  useEffect(() => { try { localStorage.setItem(STYLE_KEY, style); } catch { /* a per-viewer nicety */ } }, [style]);

  // ---- layout: built per graph; nodes keep their places across rescans ----
  const sim = useRef<Simulation<P, L> | null>(null);
  const nodesRef = useRef<P[]>([]);
  const linksRef = useRef<L[]>([]);
  const byId = useRef(new Map<string, P>());
  const neigh = useRef(new Map<string, Set<string>>());
  const hubRef = useRef<string | null>(null);
  const view = useRef({ k: 1, x: 0, y: 0, fitted: false, fitBy: 0 });

  useEffect(() => {
    if (!graph) return;
    const old = byId.current;
    const deg = new Map<string, number>();
    for (const e of graph.edges) { deg.set(e.a, (deg.get(e.a) ?? 0) + 1); deg.set(e.b, (deg.get(e.b) ?? 0) + 1); }
    const now = performance.now();
    const nodes: P[] = graph.nodes.map((n, i) => {
      const prev = old.get(n.id);
      const d = deg.get(n.id) ?? 0;
      const r = (BASE_R[n.kind] ?? 3) + Math.min(9, Math.sqrt(d) * (HUB.has(n.kind) ? 1.1 : 0.7));
      const a = hash(n.id) * Math.PI * 2, rad = 40 + hash(n.id + "r") * 260;
      return { ...n, deg: d, r, seed: hash(n.id), born: prev ? prev.born : now + (RM ? 0 : Math.min(1400, i * 1.4)), x: prev?.x ?? Math.cos(a) * rad, y: prev?.y ?? Math.sin(a) * rad, vx: prev?.vx, vy: prev?.vy };
    });
    const m = new Map(nodes.map((n) => [n.id, n]));
    const links: L[] = graph.edges.filter((e) => m.has(e.a) && m.has(e.b)).map((e) => ({ source: m.get(e.a)!, target: m.get(e.b)!, kind: e.kind }));
    const nb = new Map<string, Set<string>>();
    for (const l of links) {
      if (!nb.has(l.source.id)) nb.set(l.source.id, new Set());
      if (!nb.has(l.target.id)) nb.set(l.target.id, new Set());
      nb.get(l.source.id)!.add(l.target.id); nb.get(l.target.id)!.add(l.source.id);
    }
    nodesRef.current = nodes; linksRef.current = links; byId.current = m; neigh.current = nb;
    hubRef.current = nodes.reduce<P | null>((b, n) => (!b || n.deg > b.deg ? n : b), null)?.id ?? null;
    sim.current?.stop();
    const fresh = old.size === 0;
    // Gravity on x and y keeps the whole brain in the middle instead of drifting off to a side.
    sim.current = forceSimulation<P, L>(nodes)
      .force("link", forceLink<P, L>(links).distance((l) => (l.kind === "links" ? 46 : l.kind === "runs" ? 70 : 38)).strength((l) => (l.kind === "links" ? 0.25 : 0.5)))
      .force("charge", forceManyBody<P>().strength((d) => -14 - d.r * 7).distanceMax(520).theta(0.9))
      .force("x", forceX<P>(0).strength((n) => (n.deg ? 0.055 : 0.3)))
      .force("y", forceY<P>(0).strength((n) => (n.deg ? 0.075 : 0.3)))
      .force("collide", forceCollide<P>((d) => d.r + 2.5).iterations(1))
      .alpha(fresh ? 1 : 0.25)
      .alphaDecay(0.028)
      .velocityDecay(0.38);
    if (fresh) { view.current.fitted = false; view.current.fitBy = performance.now() + 1600; }
    return () => { sim.current?.stop(); };
  }, [graph, RM]);

  // ---- what's highlighted ----
  const match = useMemo(() => {
    const s = q.trim().toLowerCase();
    if (!s || !graph) return null;
    return new Set(graph.nodes.filter((n) => n.label.toLowerCase().includes(s) || (n.path ?? "").toLowerCase().includes(s)).map((n) => n.id));
  }, [q, graph]);
  const hoverRef = useRef<string | null>(null);
  const selRef = useRef<string | null>(null); selRef.current = sel;
  const hiddenRef = useRef(hidden); hiddenRef.current = hidden;
  const matchRef = useRef(match); matchRef.current = match;
  const liveRef = useRef(live); liveRef.current = live;
  const styleRef = useRef(style); styleRef.current = style;

  // ---- drawing, pan, zoom, drag ----
  useEffect(() => {
    const cv = canvas.current!, box = wrap.current!;
    const x = cv.getContext("2d")!;
    let raf = 0, w = 0, h = 0, dpr = 1;
    const size = () => {
      dpr = Math.min(2, window.devicePixelRatio || 1);
      w = box.clientWidth; h = box.clientHeight;
      cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr);
      cv.style.width = w + "px"; cv.style.height = h + "px";
    };
    size();
    if (!view.current.fitted) { view.current.x = w / 2; view.current.y = h / 2 + 30; view.current.k = 0.7; }
    // keep the brain centred when the window or the sidebar changes size
    const ro = new ResizeObserver(() => { size(); if (view.current.fitted) fitRef.current(false); });
    ro.observe(box);

    const tween = (target: { k: number; x: number; y: number }, ms: number) => {
      if (RM) { Object.assign(view.current, target); return; }
      const v = view.current, from = { k: v.k, x: v.x, y: v.y }, t0 = performance.now();
      const step = () => {
        const t = Math.min(1, (performance.now() - t0) / ms), e = ease(t);
        v.k = from.k + (target.k - from.k) * e; v.x = from.x + (target.x - from.x) * e; v.y = from.y + (target.y - from.y) * e;
        if (t < 1) requestAnimationFrame(step);
      };
      step();
    };
    fitRef.current = (animate: boolean) => {
      const ns = nodesRef.current.filter((n) => !hiddenRef.current.has(n.kind));
      if (!ns.length || !w) return;
      let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
      for (const n of ns) { x0 = Math.min(x0, n.x - n.r); y0 = Math.min(y0, n.y - n.r); x1 = Math.max(x1, n.x + n.r); y1 = Math.max(y1, n.y + n.r); }
      const chips = (box.parentElement?.querySelector(".br-filters") as HTMLElement | null)?.getBoundingClientRect();
      const panel = selRef.current ? 340 : 0, top = chips ? chips.bottom - box.getBoundingClientRect().top + 16 : 110, bottom = 100, side = 60;
      const k = Math.max(0.12, Math.min(2.2, Math.min((w - panel - side * 2) / (x1 - x0 || 1), (h - top - bottom) / (y1 - y0 || 1))));
      const target = { k, x: (w - panel) / 2 - ((x0 + x1) / 2) * k, y: top + (h - top - bottom) / 2 - ((y0 + y1) / 2) * k };
      animate ? tween(target, 650) : Object.assign(view.current, target);
    };
    (box as any).__tween = tween;

    const draw = (now: number) => {
      const T = THEMES[styleRef.current];
      const v = view.current, s = sim.current;
      if (s && !v.fitted && nodesRef.current.length && (s.alpha() < 0.12 || now > v.fitBy)) { v.fitted = true; fitRef.current(true); }
      x.setTransform(dpr, 0, 0, dpr, 0, 0);
      x.globalCompositeOperation = "source-over";
      T.bg(x, w, h);
      if (optsRef.current.stars && styleRef.current !== "paper" && styleRef.current !== "atlas") {
        // Stars only twinkle while something is actually happening; a quiet brain holds still.
        const busy = [...liveRef.current.values()].some((st) => st === "working" || st === "waiting") || nodesRef.current.some((n) => n.active);
        const tw = RM || !optsRef.current.motion || !busy ? 0 : now / 1800;
        x.fillStyle = "#ffffff";
        for (const st of STARS) {
          x.globalAlpha = 0.12 + 0.22 * (0.5 + 0.5 * Math.sin(tw + st.p));
          x.beginPath(); x.arc(st.x * w + view.current.x * 0.03, st.y * h + view.current.y * 0.03, st.r, 0, 7); x.fill();
        }
        x.globalAlpha = 1;
      }
      const nodes = nodesRef.current, links = linksRef.current, hid = hiddenRef.current;
      const focus = hoverRef.current ?? selRef.current;
      const near = focus ? neigh.current.get(focus) ?? new Set<string>() : null;
      const m = matchRef.current, lv = liveRef.current;
      const isLive = (n: P) => n.active || (n.chatId ? lv.get(n.chatId) === "working" || lv.get(n.chatId) === "waiting" : false);
      const o = optsRef.current, still = RM || !o.motion;
      const liveNear = new Set<string>();
      if (o.liveOnly) for (const n of nodes) if (isLive(n)) { liveNear.add(n.id); for (const k of neigh.current.get(n.id) ?? []) liveNear.add(k); }
      const dim = (n: P) => (m ? !m.has(n.id) : near ? n.id !== focus && !near.has(n.id) : o.liveOnly ? !liveNear.has(n.id) : false);
      const grow = (n: P) => (RM ? 1 : Math.min(1, Math.max(0, (now - n.born) / 520)));

      x.save();
      x.translate(v.x, v.y); x.scale(v.k, v.k);
      // edges
      x.lineWidth = 1 / v.k;
      x.strokeStyle = T.edge;
      x.beginPath();
      if (o.links) for (const l of links) {
        const a = l.source, b = l.target;
        if (hid.has(a.kind) || hid.has(b.kind) || grow(a) < 1 || grow(b) < 1) continue;
        if (focus && (a.id === focus || b.id === focus)) continue;
        x.moveTo(a.x, a.y);
        if (o.curved) { const mx = (a.x + b.x) / 2, my = (a.y + b.y) / 2; x.quadraticCurveTo(mx - (b.y - a.y) * 0.12, my + (b.x - a.x) * 0.12, b.x, b.y); } else x.lineTo(b.x, b.y);
      }
      x.stroke();
      if (focus) {
        x.strokeStyle = T.edgeHi; x.lineWidth = 1.4 / v.k; x.beginPath();
        for (const l of links) if ((l.source.id === focus || l.target.id === focus) && !hid.has(l.source.kind) && !hid.has(l.target.kind)) { x.moveTo(l.source.x, l.source.y); x.lineTo(l.target.x, l.target.y); }
        x.stroke();
      }
      // work flowing along the links of anything live
      if (!still) {
        x.globalCompositeOperation = T.blend;
        x.fillStyle = T.flow;
        for (const l of links) {
          const a = l.source, b = l.target;
          if (!(isLive(a) || isLive(b)) || hid.has(a.kind) || hid.has(b.kind)) continue;
          const t = (now / 1600 + a.seed + b.seed) % 1;
          x.globalAlpha = 0.85 * Math.sin(t * Math.PI);
          x.beginPath(); x.arc(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, 1.9 / Math.sqrt(v.k), 0, 7); x.fill();
        }
        x.globalAlpha = 1;
      }
      // nodes
      x.globalCompositeOperation = T.blend;
      for (const n of nodes) {
        if (hid.has(n.kind)) continue;
        const g = grow(n); if (g <= 0) continue;
        const nn = n as P & { fa?: number; hs?: number };
        const k = still ? 1 : 0.14;
        nn.fa = (nn.fa ?? 1) + ((dim(n) ? 0.12 : 1) - (nn.fa ?? 1)) * k;
        nn.hs = (nn.hs ?? 1) + ((n.id === hoverRef.current ? 1.35 : 1) - (nn.hs ?? 1)) * (still ? 1 : 0.2);
        const r = n.r * SIZE[o.size] * nn.hs * (0.3 + 0.7 * ease(g));
        const faded = nn.fa < 0.5;
        x.globalAlpha = nn.fa * g;
        const col = T.node(n);
        if (T.glow && o.glow && !faded) { x.shadowColor = col; x.shadowBlur = T.glow * (HUB.has(n.kind) ? 2 : 1); }
        x.fillStyle = col;
        if (T.cards && n.id === hubRef.current) {
          crystal(x, n.x, n.y, r * 2.4, col, now, RM);
        } else if (T.cards && !HUB.has(n.kind) && n.kind !== "chat" && v.k > 0.9) {
          const cw = r * 4.2, ch = r * 2.2;
          x.fillRect(n.x - cw / 2, n.y - ch / 2, cw, ch * 0.32);
          x.strokeStyle = col; x.lineWidth = 0.8 / v.k; x.strokeRect(n.x - cw / 2, n.y - ch / 2, cw, ch);
        } else if (styleRef.current === "aurora") {
          // soft, warm bubbles: a radial falloff instead of a hard disc, so overlaps glow instead of whiting out
          x.shadowBlur = 0;
          const rr = r * (HUB.has(n.kind) ? 1.7 : 1.5);
          const gr = x.createRadialGradient(n.x - rr * 0.25, n.y - rr * 0.25, 0, n.x, n.y, rr);
          gr.addColorStop(0, col); gr.addColorStop(0.55, col + "aa"); gr.addColorStop(1, col + "00");
          x.globalAlpha *= n.active || HUB.has(n.kind) ? 0.9 : 0.55;
          x.fillStyle = gr; x.beginPath(); x.arc(n.x, n.y, rr, 0, 7); x.fill();
        } else {
          x.beginPath(); x.arc(n.x, n.y, r, 0, 7); x.fill();
        }
        x.shadowBlur = 0;
      }
      x.globalCompositeOperation = "source-over";
      // live rings: working pulses, waiting-for-you pulses in the warning colour
      for (const n of nodes) {
        if (hid.has(n.kind) || !isLive(n)) continue;
        const st = n.chatId ? lv.get(n.chatId) : "working";
        const ph = still ? 0.5 : (now / 1400 + n.seed) % 1;
        x.globalAlpha = 1 - ph;
        x.strokeStyle = st === "waiting" ? T.wait : T.work;
        x.lineWidth = 1.6 / v.k;
        x.beginPath(); x.arc(n.x, n.y, n.r + 3 + ph * 14, 0, 7); x.stroke();
      }
      x.globalAlpha = 1;
      const sn = selRef.current ? byId.current.get(selRef.current) : null;
      if (sn) {
        x.strokeStyle = T.ring; x.lineWidth = 1.5 / v.k; x.setLineDash([4 / v.k, 4 / v.k]);
        x.lineDashOffset = RM ? 0 : -now / 60;
        x.beginPath(); x.arc(sn.x, sn.y, sn.r + 7, 0, 7); x.stroke();
        x.setLineDash([]);
      }
      x.restore();

      // labels, in screen space so they stay crisp at any zoom
      x.font = "500 11px Geist, -apple-system, system-ui, sans-serif";
      x.textBaseline = "middle";
      // draw the most important labels first and skip any that would overlap one already drawn
      const placed: [number, number, number, number][] = [];
      const rank = (n: P) => (n.id === focus ? 0 : isLive(n) ? 1 : HUB.has(n.kind) ? 2 : 3);
      for (const n of [...nodes].sort((a, b) => rank(a) - rank(b))) {
        if (hid.has(n.kind) || grow(n) < 1) continue;
        const show = o.labels === "none" ? n.id === focus || isLive(n)
          : o.labels === "all" ? true
          : HUB.has(n.kind) || n.id === focus || near?.has(n.id) || m?.has(n.id) || isLive(n) || v.k > 1.7;
        if (!show || (dim(n) && n.id !== focus)) continue;
        const sx = n.x * v.k + v.x, sy = n.y * v.k + v.y;
        if (sx < -80 || sy < -20 || sx > w + 80 || sy > h + 20) continue;
        const text = n.label.length > 28 ? n.label.slice(0, 27) + "…" : n.label;
        const tw = x.measureText(text).width;
        const pill = HUB.has(n.kind) || n.id === focus || isLive(n);
        const ly = sy + n.r * v.k + 12;
        const bx = sx - tw / 2 - 8, by = ly - 10, bw = tw + 16, bh = 20;
        if (n.id !== focus && placed.some(([px, py, pw, ph]) => bx < px + pw && px < bx + bw && by < py + ph && py < by + bh)) continue;
        placed.push([bx, by, bw, bh]);
        if (pill) {
          x.fillStyle = T.pill; roundRect(x, sx - tw / 2 - 7, ly - 9, tw + 14, 18, 9); x.fill();
          x.strokeStyle = styleRef.current === "atlas" ? ATLAS[n.kind] + "aa" : isLive(n) ? T.work + "99" : "rgba(255,255,255,.14)"; x.lineWidth = 1; x.stroke();
          x.fillStyle = T.pillText;
        } else x.fillStyle = T.label;
        x.globalAlpha = pill ? 1 : 0.78;
        x.fillText(text, sx - tw / 2, ly);
        x.globalAlpha = 1;
      }
      raf = requestAnimationFrame(draw);
    };
    raf = requestAnimationFrame(draw);

    let drag: { n: P | null; sx: number; sy: number; vx: number; vy: number; moved: boolean } | null = null;
    const toWorld = (e: MouseEvent) => { const b = cv.getBoundingClientRect(); return { wx: (e.clientX - b.left - view.current.x) / view.current.k, wy: (e.clientY - b.top - view.current.y) / view.current.k }; };
    const hit = (e: MouseEvent) => {
      const { wx, wy } = toWorld(e);
      let best: P | null = null, bd = Infinity;
      for (const n of nodesRef.current) {
        if (hiddenRef.current.has(n.kind)) continue;
        const d = (n.x - wx) ** 2 + (n.y - wy) ** 2, r = n.r + 5 / view.current.k;
        if (d < r * r && d < bd) { best = n; bd = d; }
      }
      return best;
    };
    const down = (e: MouseEvent) => { if (e.button !== 0) return; const n = hit(e); drag = { n, sx: e.clientX, sy: e.clientY, vx: view.current.x, vy: view.current.y, moved: false }; if (n) { n.fx = n.x; n.fy = n.y; } cv.style.cursor = n ? "grabbing" : "grabbing"; };
    const move = (e: MouseEvent) => {
      if (drag) {
        const dx = e.clientX - drag.sx, dy = e.clientY - drag.sy;
        if (Math.abs(dx) + Math.abs(dy) > 3) drag.moved = true;
        if (drag.n) { if (drag.moved) { const { wx, wy } = toWorld(e); drag.n.fx = wx; drag.n.fy = wy; sim.current?.alphaTarget(0.2).restart(); } }
        else { view.current.x = drag.vx + dx; view.current.y = drag.vy + dy; }
        return;
      }
      if (e.target !== cv) return;
      const n = hit(e);
      hoverRef.current = n?.id ?? null;
      cv.style.cursor = n ? "pointer" : "grab";
    };
    const up = () => {
      if (!drag) return;
      if (drag.n) { drag.n.fx = null; drag.n.fy = null; sim.current?.alphaTarget(0); }
      if (!drag.moved) setSel(drag.n?.id ?? null);
      drag = null;
      cv.style.cursor = "grab";
    };
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const b = cv.getBoundingClientRect(), mx = e.clientX - b.left, my = e.clientY - b.top;
      const v = view.current, k = Math.max(0.1, Math.min(6, v.k * Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.0022))));
      v.x = mx - ((mx - v.x) / v.k) * k; v.y = my - ((my - v.y) / v.k) * k; v.k = k;
    };
    const leave = () => { hoverRef.current = null; };
    cv.addEventListener("mousedown", down); window.addEventListener("mousemove", move); window.addEventListener("mouseup", up);
    cv.addEventListener("wheel", wheel, { passive: false }); cv.addEventListener("mouseleave", leave);
    return () => {
      cancelAnimationFrame(raf); ro.disconnect();
      cv.removeEventListener("mousedown", down); window.removeEventListener("mousemove", move); window.removeEventListener("mouseup", up);
      cv.removeEventListener("wheel", wheel); cv.removeEventListener("mouseleave", leave);
    };
  }, [RM]);

  const refit = () => fitRef.current(true);
  // re-frame when filters change, so hiding kinds doesn't leave the brain off to one side
  useEffect(() => { if (view.current.fitted) fitRef.current(true); }, [hidden]);

  const focusNode = useCallback((id: string) => {
    setSel(id);
    const n = byId.current.get(id), v = view.current, box = wrap.current;
    if (!n || !box) return;
    const k = Math.max(v.k, 1.4);
    (box as any).__tween?.({ k, x: (box.clientWidth - 340) / 2 - n.x * k, y: box.clientHeight / 2 + 30 - n.y * k }, 550);
  }, []);

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement)?.tagName === "INPUT";
      if (e.key === "Escape") {
        e.stopPropagation(); e.preventDefault();
        if (typing && q) setQ(""); else if (typing) (e.target as HTMLElement).blur(); else if (sel) setSel(null); else props.onClose();
        return;
      }
      if (typing || e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.key === "/") { e.preventDefault(); searchRef.current?.focus(); }
      else if (e.key === "f") refit();
      else if (e.key === "o") setShowOpts((v) => !v);
      else if (e.key === "l") setOpt("liveOnly", !optsRef.current.liveOnly);
      else if (/^[1-5]$/.test(e.key)) setStyle(STYLES[Number(e.key) - 1][0]);
    };
    window.addEventListener("keydown", k, true);
    return () => window.removeEventListener("keydown", k, true);
  }, [props, q, sel]);

  const selNode = sel ? graph?.nodes.find((n) => n.id === sel) ?? null : null;
  useEffect(() => {
    setPreview(null);
    if (!selNode?.path || !selNode.id.startsWith("file:")) return;
    let off = false;
    brainApi.file(selNode.path).then((t) => !off && setPreview(t)).catch(() => !off && setPreview(""));
    return () => { off = true; };
  }, [selNode?.id, selNode?.path]);

  const counts = useMemo(() => {
    const c = new Map<Kind, number>();
    for (const n of graph?.nodes ?? []) c.set(n.kind, (c.get(n.kind) ?? 0) + 1);
    return c;
  }, [graph]);
  const working = useMemo(() => {
    if (!graph) return [];
    const proj = new Map<string, string>();
    for (const e of graph.edges) if (e.kind === "in") proj.set(e.a, e.b);
    const byNode = new Map(graph.nodes.map((n) => [n.id, n]));
    return graph.nodes
      .filter((n) => n.kind === "chat" && n.chatId && (live.get(n.chatId) === "working" || live.get(n.chatId) === "waiting"))
      .map((n) => ({ n, st: live.get(n.chatId!)!, proj: byNode.get(proj.get(n.id) ?? "") }));
  }, [graph, live]);
  const linked = useMemo(() => {
    if (!sel || !graph) return [];
    const ids = neigh.current.get(sel) ?? new Set();
    return graph.nodes.filter((n) => ids.has(n.id)).sort((a, b) => ORDER.indexOf(a.kind) - ORDER.indexOf(b.kind));
  }, [sel, graph]);
  const home = props.snap.home ?? "";

  return (
    <div className={"brain st-" + style} ref={page} role="region" aria-label="Brain">
      <div className="br-canvas" ref={wrap}><canvas ref={canvas} aria-label="Graph of accounts, projects, chats and agent files" /></div>

      <div className="br-top">
        <div className="br-title">
          <span className="br-mark" aria-hidden />
          <b>Brain</b>
          <span className="dim">{graph ? `${graph.nodes.length.toLocaleString()} nodes${graph.truncated ? " · capped" : ""}` : "Linking everything up…"}</span>
        </div>
        <span className="grow" />
        <input ref={searchRef} className="br-search" placeholder="Search the brain" aria-label="Search the brain" value={q} onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter" && match?.size) focusNode([...match][0]); }} />
        <div className="br-styles" role="radiogroup" aria-label="Look">
          {STYLES.map(([v, l], i) => (
            <button key={v} role="radio" aria-checked={style === v} className={style === v ? "on" : ""} title={`${l} · ${i + 1}`} onClick={() => setStyle(v)}>
              <i className={"sw sw-" + v} />{l}
            </button>
          ))}
        </div>
        <button className={"br-icon" + (showOpts ? " on" : "")} title="View options · O" aria-label="View options" aria-expanded={showOpts} onClick={() => setShowOpts((v) => !v)}>⚙</button>
        <button className="br-icon" title="Fit to screen · F" aria-label="Fit to screen" onClick={refit}>⤢</button>
        <button className="br-icon" title="Rescan folders" aria-label="Rescan folders" onClick={() => { load(); props.onToast("Rescanning folders"); }}>↻</button>
        <button className="br-icon" title="Close · esc" aria-label="Close Brain" onClick={props.onClose}>×</button>
      </div>

      {showOpts && (
        <div className="br-opts" role="dialog" aria-label="View options">
          <div className="br-orow"><span>Labels</span>
            <div className="seg">{(["none", "few", "all"] as const).map((v) => <button key={v} className={opts.labels === v ? "on" : ""} onClick={() => setOpt("labels", v)}>{v === "few" ? "Key" : v === "all" ? "All" : "None"}</button>)}</div>
          </div>
          <label className="br-orow"><span>Only what's live</span><input type="checkbox" checked={opts.liveOnly} onChange={(e) => setOpt("liveOnly", e.target.checked)} /></label>
          <div className="br-orow"><span>Node size</span>
            <div className="seg">{(["s", "m", "l"] as const).map((v) => <button key={v} className={opts.size === v ? "on" : ""} onClick={() => setOpt("size", v)}>{v.toUpperCase()}</button>)}</div>
          </div>
          <label className="br-orow"><span>Curved links</span><input type="checkbox" checked={opts.curved} onChange={(e) => setOpt("curved", e.target.checked)} /></label>
          <label className="br-orow"><span>Glow</span><input type="checkbox" checked={opts.glow} onChange={(e) => setOpt("glow", e.target.checked)} /></label>
          <label className="br-orow"><span>Star field</span><input type="checkbox" checked={opts.stars} onChange={(e) => setOpt("stars", e.target.checked)} /></label>
          <label className="br-orow"><span>Show links</span><input type="checkbox" checked={opts.links} onChange={(e) => setOpt("links", e.target.checked)} /></label>
          <label className="br-orow"><span>Motion</span><input type="checkbox" checked={opts.motion} onChange={(e) => setOpt("motion", e.target.checked)} /></label>
          <button className="btn br-oreset" onClick={() => { setOpts(DEF_OPTS); try { localStorage.removeItem(OPTS_KEY); } catch { /* fine */ } }}>Reset</button>
        </div>
      )}

      <div className="br-filters">
        {ORDER.filter((k) => counts.get(k)).map((k) => (
          <button key={k} className={"br-chip" + (hidden.has(k) ? " off" : "")} aria-pressed={!hidden.has(k)}
            onClick={() => { const n = new Set(hidden); if (n.has(k)) n.delete(k); else n.add(k); setHidden(n); }}>
            <i style={{ background: ATLAS[k] }} />{KIND_LABEL[k]}<span>{counts.get(k)}</span>
          </button>
        ))}
        {match && <span className="br-found">{match.size} found{match.size ? " · ↵ to go" : ""}</span>}
      </div>

      <div className="br-working" aria-live="polite">
        <div className="br-wh"><span className={"br-pulse" + (acts.length ? " on" : "")} />{acts.length ? `${acts.filter((a) => a.state !== "idle").length || acts.length} agent${acts.length > 1 ? "s" : ""} ${acts.some((a) => a.state !== "idle") ? "working" : "open"}` : working.length ? `${working.length} working now` : "Nothing running"}</div>
        {acts.slice(0, 8).map((a) => {
          const node = graph?.nodes.find((n) => n.chatId === a.chatId);
          const open = openAct === a.chatId;
          const add = a.changed.reduce((t, f) => t + f.added, 0), del = a.changed.reduce((t, f) => t + f.deleted, 0);
          return (
            <div key={a.chatId} className={"br-act" + (open ? " open" : "")}>
              <button className="br-wrow" onClick={() => { setOpenAct(open ? null : a.chatId); if (node) focusNode(node.id); }}>
                <i className={a.state === "waiting" ? "wait" : a.state === "working" ? "work" : "idle"} />
                <span className="br-wt">{a.title}</span>
                <span className="br-wp">{tilde(a.project, home).split("/").pop()}</span>
                <span className="br-wf">{a.state === "waiting" ? "needs you" : a.action ? `${a.tool} · ${a.file ? a.file.split("/").pop() : a.action}` : a.state}</span>
                {a.changed.length > 0 && <span className="br-wc">{a.changed.length} file{a.changed.length > 1 ? "s" : ""} <b className="add">+{add}</b> <b className="del">−{del}</b></span>}
              </button>
              {open && (
                <div className="br-files">
                  <div className="br-fdir" title={a.cwd}>{tilde(a.cwd, home)}</div>
                  {a.action && <div className="br-now"><em>now</em> {a.action}</div>}
                  {a.changed.length === 0 && <div className="br-more">No changed files yet.</div>}
                  {a.changed.map((f) => (
                    <div key={f.path} className="br-file" title={f.path}>
                      <span className={"st st-" + f.status.replace(/\?/g, "n")}>{f.status === "??" ? "new" : f.status}</span>
                      <span className="fp">{f.path}</span>
                      <span className="fn"><b className="add">+{f.added}</b> <b className="del">−{f.deleted}</b></span>
                    </div>
                  ))}
                  <button className="btn primary br-openchat" onClick={() => { props.onOpenChat(a.chatId); props.onClose(); }}>Open chat</button>
                </div>
              )}
            </div>
          );
        })}
        {!acts.length && working.slice(0, 8).map(({ n, st, proj }) => (
          <button key={n.id} className="br-wrow" onClick={() => focusNode(n.id)}>
            <i className={st === "waiting" ? "wait" : "work"} />
            <span className="br-wt">{n.label}</span>
            <span className="br-wf">{st === "waiting" ? "needs you" : "working"} in {proj ? tilde(proj.path ?? proj.label, home) : "no folder"}</span>
          </button>
        ))}
      </div>

      {err && <div className="br-empty">{err}</div>}
      {graph && graph.nodes.length === 0 && <div className="br-empty">Add an account and start a chat: the Brain fills in from your projects and their CLAUDE.md, memory, skills and commands.</div>}

      {selNode && (
        <aside className="br-panel" aria-label={selNode.label} key={selNode.id}>
          <div className="br-ph">
            <span className="br-kind"><i style={{ background: ATLAS[selNode.kind] }} />{SINGULAR[selNode.kind]}</span>
            <button className="br-icon" title="Close" aria-label="Close details" onClick={() => setSel(null)}>×</button>
          </div>
          <h3>{selNode.label}</h3>
          {selNode.path && <div className="br-path" title={selNode.path}>{tilde(selNode.path, home)}</div>}
          <div className="br-meta">
            {linked.length} linked{selNode.at ? ` · ${selNode.kind === "chat" ? "active" : selNode.kind === "account" ? "added" : "edited"} ${ago(selNode.at)}` : ""}
            {selNode.chatId && live.get(selNode.chatId) ? ` · ${live.get(selNode.chatId)}` : ""}
          </div>
          <div className="br-acts">
            {selNode.chatId && <button className="btn primary" onClick={() => { props.onOpenChat(selNode.chatId!); props.onClose(); }}>Open chat</button>}
            {selNode.kind === "project" && selNode.path && <button className="btn" onClick={() => openDash(selNode.path!)}>Dashboard</button>}
            {selNode.id.startsWith("file:") && selNode.path && <button className="btn" onClick={() => brainApi.reveal(selNode.path!).catch((e) => props.onToast(String(e)))}>Show in Finder</button>}
            {selNode.path && <button className="btn" onClick={() => navigator.clipboard.writeText(selNode.path!).then(() => props.onToast("Path copied")).catch(() => {})}>Copy path</button>}
          </div>
          {preview !== null && selNode.id.startsWith("file:") && <pre className="br-pre">{preview || "Empty file."}</pre>}
          {linked.length > 0 && (
            <div className="br-links">
              <div className="br-lh">Linked</div>
              {linked.slice(0, 60).map((n) => (
                <button key={n.id} className="br-link" onClick={() => focusNode(n.id)}>
                  <i style={{ background: ATLAS[n.kind] }} /><span>{n.label}</span><em>{SINGULAR[n.kind].toLowerCase()}</em>
                </button>
              ))}
              {linked.length > 60 && <div className="br-more">and {linked.length - 60} more</div>}
            </div>
          )}
        </aside>
      )}

      <div className="br-hint">Drag to move · scroll to zoom · click a node · / search · F fit · L live only · O options · 1–5 looks · esc close</div>
    </div>
  );
}

function roundRect(x: CanvasRenderingContext2D, a: number, b: number, w: number, h: number, r: number) {
  x.beginPath(); x.moveTo(a + r, b); x.arcTo(a + w, b, a + w, b + h, r); x.arcTo(a + w, b + h, a, b + h, r); x.arcTo(a, b + h, a, b, r); x.arcTo(a, b, a + w, b, r); x.closePath();
}

/** Neon's centrepiece: a slowly turning crystal on the most-linked node. */
function crystal(x: CanvasRenderingContext2D, cx: number, cy: number, r: number, col: string, now: number, still: boolean) {
  const t = still ? 0 : now / 4000;
  const pts = Array.from({ length: 6 }, (_, i) => { const a = t + (i / 6) * Math.PI * 2; return [cx + Math.cos(a) * r * 0.7, cy + Math.sin(a) * r * 0.35] as const; });
  x.save();
  x.shadowColor = col; x.shadowBlur = 30;
  const g = x.createLinearGradient(cx, cy - r, cx, cy + r); g.addColorStop(0, "#e9dcff"); g.addColorStop(1, col);
  x.fillStyle = g; x.globalAlpha *= 0.9;
  x.beginPath(); x.moveTo(cx, cy - r);
  for (const [px, py] of pts) x.lineTo(px, py);
  x.lineTo(cx, cy + r * 1.1); x.closePath(); x.fill();
  x.strokeStyle = "rgba(255,255,255,.55)"; x.lineWidth = 0.6;
  for (const [px, py] of pts) { x.beginPath(); x.moveTo(cx, cy - r); x.lineTo(px, py); x.lineTo(cx, cy + r * 1.1); x.stroke(); }
  x.globalAlpha = 0.25; x.beginPath(); x.arc(cx, cy, r * 1.9, 0, 7); x.strokeStyle = col; x.lineWidth = 1; x.stroke();
  x.restore();
}
