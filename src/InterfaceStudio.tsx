import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { api, type Artifact, type Chat, type Kept, type Profile } from "./api";
import { artifactAgent } from "./links";
import { inStudio, keptAt, sameArtifact, STUDIO, studioFile, takeNext } from "./made";
import { Compare, useWidth } from "./Compare";
import { Board } from "./Board";
import { fitIn, tallFor, chatMessage, contextOf, frameDoc, cropBox, niceSkill, partName, spread, whereIs, type Issue, type Pick, type Picked, type Skill } from "./designUi";

const SIZES: [string, number][] = [["Desktop", 1280], ["Tablet", 768], ["Phone", 390]];
type Opt = { id: string; pick: Pick; n: number; html: string; error: string; busy: boolean; saved: string; part: Picked | null; width: number; height: number; before: string | null; round: string; ask: string; at: number };
/** How a page looked at one moment, to hold against how it looks later. */
type Old = { image: string; w: number; h: number; top: number };
type Box = { x: number; y: number; w: number; h: number };
/** A picture opened from a file or taken of an app's window. */
type Pic = { image: string; w: number; h: number; name: string; live: boolean };
/** Removed here, so the phone's copy doesn't bring it back. */
const gone = new Set<string>();
const uid = () => Math.random().toString(36).slice(2);
const short = (s: string) => s.split("/").filter(Boolean).pop() ?? s;

/** Finished options and the request, kept while Corral is open so closing the studio loses nothing. */
const kept: { chosen: Record<string, string[]>; opts: Opt[]; request: string; opened: string; old: Map<string, Old>; pic: Pic | null; sent: boolean; tell: ((id: string, p: Partial<Opt>) => void) | null } = { chosen: {}, opts: [], request: "", opened: "", old: new Map(), pic: null, sent: false, tell: null };

/** A design arrived. The studio may be closed by then: it's kept either way. */
const finish = (id: string, p: Partial<Opt>) => {
  kept.opts = kept.opts.map((o) => (o.id === id ? { ...o, ...p, busy: false } : o));
  kept.tell?.(id, p);
};
/** Pages opened lately, newest first. Kept on this Mac only. */
const RECENT = "corral-design-recent";
const recents = (): string[] => { try { const l = JSON.parse(localStorage.getItem(RECENT) ?? "[]"); return Array.isArray(l) ? l.filter((x) => typeof x === "string").slice(0, 5) : []; } catch { return []; } };
/** Corral's colours for the page of all screens, which is a page of its own. */
const colours = () => { const c = getComputedStyle(document.documentElement), v = (n: string) => c.getPropertyValue(n).trim(); return { bg: v("--side"), fg: v("--t1"), dim: v("--t2"), line: v("--line"), accent: v("--accent") }; };
const IDEAS = ["Calmer, with one clear action", "Bolder and more modern", "Easier to read", "Better on a phone", "Friendlier for a first visit"];

const load = (src: string) => new Promise<HTMLImageElement>((ok, no) => { const i = new Image(); i.onload = () => ok(i); i.onerror = () => no("That picture can't be shown."); i.src = src; });
/** The picture, or one box of it (0 to 1), no bigger than `max` on its long side. */
async function cut(src: string, box: Box | null, max: number) {
  const i = await load(src), b = box ?? { x: 0, y: 0, w: 1, h: 1 };
  const sw = Math.max(1, i.naturalWidth * b.w), sh = Math.max(1, i.naturalHeight * b.h), k = Math.min(1, max / Math.max(sw, sh));
  const c = document.createElement("canvas");
  c.width = Math.round(sw * k); c.height = Math.round(sh * k);
  c.getContext("2d")!.drawImage(i, i.naturalWidth * b.x, i.naturalHeight * b.y, sw, sh, 0, 0, c.width, c.height);
  return c.toDataURL("image/jpeg", 0.88);
}

/** A picture to work from: drag a box over the part you mean. */
function Picture({ pic, box, setBox }: { pic: Pic; box: Box | null; setBox: (b: Box | null) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const from = useRef<{ x: number; y: number } | null>(null);
  const at = (e: React.PointerEvent) => { const r = ref.current!.getBoundingClientRect(); return { x: (e.clientX - r.left) / r.width, y: (e.clientY - r.top) / r.height }; };
  return (
    <div className="cs-pic"><div ref={ref}
      onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); from.current = at(e); setBox(null); }}
      onPointerMove={(e) => { if (from.current) setBox(cropBox(from.current, at(e))); }}
      onPointerUp={() => { from.current = null; }} onPointerCancel={() => { from.current = null; }}>
      <img src={pic.image} alt={pic.name} draggable={false} />
      {box && <i style={{ left: `${box.x * 100}%`, top: `${box.y * 100}%`, width: `${box.w * 100}%`, height: `${box.h * 100}%` }} />}
    </div></div>
  );
}

/** An option at its real width, scaled to fit. Sandboxed with no permissions: it's a picture that scrolls. */
function Frame({ html, width, live }: { html: string; width: number; live?: boolean }) {
  const [ref, w] = useWidth();
  const k = w ? Math.min(1, w / width) : 0;
  return (
    <div className={"ds-frame" + (live ? " live" : "")} ref={ref}>
      {k > 0 && <iframe sandbox="" srcDoc={html} title="Design option" tabIndex={live ? 0 : -1} style={{ width, height: `${100 / k}%`, transform: `translateX(${(w - width * k) / 2}px) scale(${k})` }} />}
    </div>
  );
}

/** Someone is designing: who, for how long, over a faint picture of how it looks now. */
function Waiting({ o, stop }: { o: Opt; stop: () => void }) {
  const [, tick] = useState(0);
  useEffect(() => { const t = setInterval(() => tick((n) => n + 1), 1000); return () => clearInterval(t); }, []);
  const s = Math.max(0, Math.round((Date.now() - o.at) / 1000));
  return <div className="cs-wait">{o.before && <img src={o.before} alt="" />}<div className="ds-wait" /><div className="cs-wait-t"><span>{s < 90 ? "Designing" : "Still designing"} · {s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${s % 60}s`}</span><button className="btn" onClick={stop}>Stop</button></div></div>;
}

export function InterfaceStudio(props: {
  hidden: boolean; covered: boolean; picks: Pick[]; label: (p: Pick) => string; picker: React.ReactNode;
  chats: Chat[]; profiles: Profile[]; chat: Chat | null; folder: string; brand: boolean; say: (m: string) => void; openChat: (id: string) => void; signedIn: boolean; addAccount: () => void;
}) {
  const { say } = props;
  const [url, setUrl] = useState("");
  const [opened, setOpened] = useState("");
  const [servers, setServers] = useState<string[]>([]);
  /** Off: the page works as usual. You ask for selecting. */
  const [selecting, setSelecting] = useState(false);
  const [made, setMade] = useState<Artifact[]>([]);
  const [size, setSize] = useState(1280);
  /** An artifact from a chat, and which of its screens is open: "" shows them all. */
  const [art, setArt] = useState<Kept | null>(null);
  const [board, setBoard] = useState("");
  const [chosen, setChosen] = useState<string[]>([]);
  const one = art?.boards.find((b) => b.file === board);
  const all = !!art && !one;
  const paper = { w: one?.w || size, h: one?.h || tallFor(size) };
  const [items, setItems] = useState<Picked[]>([]);
  const [notes, setNotes] = useState<Record<string, string>>({});
  const [issues, setIssues] = useState<Issue[] | null>(null);
  const [page, setPage] = useState("");
  const [request, setRequest] = useState(kept.request);
  const [skills, setSkills] = useState<Skill[]>([]);
  const [used, setUsed] = useState<string[]>([]);
  const [skillQ, setSkillQ] = useState("");
  const [count, setCount] = useState(3);
  const [opts, setOpts] = useState<Opt[]>(kept.opts);
  const [view, setView] = useState<"page" | "options" | "compare">(kept.opts.length && !kept.sent ? "options" : "page");
  const [big, setBig] = useState<string | null>(null);
  const [bigNew, setBigNew] = useState(false);
  const [full, setFull] = useState(false);
  const [cmp, setCmp] = useState<{ old: Old; now: string } | null>(null);
  const [pic, setPic] = useState<Pic | null>(kept.pic);
  const [box, setBox] = useState<Box | null>(null);
  const [here0, setHere] = useState("");
  const [msg, setMsg] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [target, setTarget] = useState("");
  const [note, setNote] = useState("");
  const [recent, setRecent] = useState(recents);
  const [typing, setTyping] = useState(false);
  const address = useRef<HTMLInputElement>(null);
  const askBox = useRef<HTMLTextAreaElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const picked = useRef<string[]>([]);
  picked.current = items.map((i) => i.selector);
  // The page sits above toasts, so say it in the panel as well.
  const tell = useCallback((m: string) => { setNote(m); say(m); }, [say]);
  const act = (action: string, n?: number) => invoke("canvas_do", { action, n: n ?? null }).catch((e) => tell(String(e)));

  // ---- old and new ----
  const key = `${/^https?:/.test(opened) ? "" : opened}${here0}|${size}`;
  const shoot = (selector?: string, top?: number) => invoke<Old>("canvas_snapshot", { selector: selector ?? null, top: top ?? null });
  const remember = (k: string, o: Old) => { kept.old.delete(k); kept.old.set(k, o); if (kept.old.size > 12) kept.old.delete(kept.old.keys().next().value!); };
  const loaded = useRef<(() => void) | null>(null);
  const compare = async () => {
    setNote("");
    if (pic) {
      const old = kept.old.get("pic");
      if (!old) return tell("Take or open the new picture first.");
      setCmp({ old, now: pic.image }); setView("compare");
      return;
    }
    const old = kept.old.get(key);
    if (!old) return tell("Nothing to compare with yet. Corral keeps the old look from when you open a page.");
    try {
      if (view !== "page") { setView("page"); await new Promise((r) => setTimeout(r, 350)); }
      // A plain file doesn't refresh itself the way a dev server does.
      if (!/^https?:/.test(opened)) { const done = new Promise<void>((r) => { loaded.current = r; setTimeout(r, 4000); }); await act("reload"); await done; await new Promise((r) => setTimeout(r, 300)); }
      const now = await shoot(undefined, old.top);
      setCmp({ old, now: now.image }); setView("compare");
    } catch (e) { tell(String(e)); }
  };
  const restart = () => {
    if (!cmp) return;
    const o = { ...cmp.old, image: cmp.now };
    if (pic) { kept.old.delete("pic"); setView("page"); } else { remember(key, o); setView("page"); }
    setCmp(null); tell("Comparing from here on.");
  };

  // ---- the page, a native view laid over the stage ----
  const showing = !!opened && !pic && view === "page" && !props.hidden && !props.covered && (msg == null || sending);
  const placeRef = useRef<(() => void) | null>(null);
  const room = useCallback((p: { w: number; h: number } | null) => {
    const r = stage.current!.getBoundingClientRect();
    if (!p) return { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height), zoom: 1 };
    const f = fitIn(r.width, r.height, p.w, p.h);
    return { x: Math.round(r.left + f.x), y: Math.round(r.top + f.y), w: Math.round(f.w), h: Math.round(f.h), zoom: f.k };
  }, []);
  const rect = useCallback(() => room(all ? null : { w: paper.w, h: paper.h }), [room, all, paper.w, paper.h]);
  useEffect(() => {
    if (!showing) { invoke("canvas_hide").catch(() => {}); return; }
    const place = () => { invoke("canvas_place", rect()).catch(() => {}); };
    placeRef.current = place;
    place();
    const ro = new ResizeObserver(place);
    if (stage.current) ro.observe(stage.current);
    window.addEventListener("resize", place);
    return () => { placeRef.current = null; ro.disconnect(); window.removeEventListener("resize", place); };
  }, [showing, rect]);
  useEffect(() => () => { invoke("canvas_close").catch(() => {}); }, []);
  const open = async (t: string) => {
    let to = t.trim();
    if (!to) return;
    // A link to an artifact: Corral's own copy when there is one, else the live page in its window.
    if (artifactAgent(to)) {
      const a = (await api.artifacts().catch(() => [])).find((x) => sameArtifact(x.url, to)), f = a && studioFile(a);
      if (f) return open(f);
      const by = props.profiles.find((p) => p.id === a?.profileId) ?? props.profiles.find((p) => p.agent === artifactAgent(to));
      if (by) return api.artifactOpen(to, by.id, a?.chatId).then(() => tell("Corral has no copy of that one, so it opened live in its own window."), (e) => tell(String(e)));
    }
    if (to.startsWith("artifact:")) return openKept(to);
    if (/^\d{2,5}$/.test(to)) to = `http://localhost:${to}`;
    else if (!/^https?:\/\//.test(to) && !to.startsWith("/")) to = (/^(localhost|127\.|\[)/.test(to) ? "http://" : "https://") + to;
    try {
      setItems([]); setIssues(null); setPage(""); setView("page"); setNote(""); setPic(null); setBig(null); setCmp(null);
      setArt(null); setBoard("");
      await invoke("canvas_open", { target: to, ...room({ w: size, h: tallFor(size) }) });
      setUrl(to); setOpened(to); kept.opened = to; kept.pic = null;
      const l = [to, ...recents().filter((x) => x !== to)].slice(0, 5);
      setRecent(l); try { localStorage.setItem(RECENT, JSON.stringify(l)); } catch { /* full or blocked: only the list is lost */ }
    } catch (e) { tell(String(e)); }
  };
  /** One screen of an artifact, or all of them side by side to choose from. */
  const openKept = async (t: string) => {
    const at = keptAt(t);
    try {
      const k = art?.key === at.key ? art : await api.keptGet(at.key);
      const b = k.boards.find((x) => x.file === at.file) ?? (k.boards.length === 1 ? k.boards[0] : undefined);
      const mine = (kept.chosen[k.key] ?? []).filter((f) => k.boards.some((x) => x.file === f));
      setItems([]); setIssues(null); setPage(""); setView("page"); setNote(""); setPic(null); setBig(null); setCmp(null);
      setArt(k); setBoard(b?.file ?? ""); setChosen(mine);
      if (!b) setSelecting(false);
      const base = `artifact:${k.key}/${k.canvas ? "project/" : ""}`, to = base + (b?.file ?? "__all");
      await invoke("canvas_open", { target: b ? to : `${to}#${encodeURIComponent(JSON.stringify({ chosen: mine, ...colours() }))}`, ...room(b ? { w: b.w || size, h: b.h || tallFor(size) } : null) });
      setUrl(k.url); setOpened(to); kept.opened = to; kept.pic = null;
    } catch (e) { if (kept.opened.startsWith("artifact:")) kept.opened = ""; tell(String(e)); }
  };
  const choose = (files: string[]) => { if (art) kept.chosen[art.key] = files; setChosen(files); };
  const artRef = useRef({ art, choose });
  artRef.current = { art, choose };
  // Follows the chat: what it publishes next shows by itself.
  useEffect(() => {
    if (!art || !showing) return;
    const t = setInterval(async () => {
      if (document.hidden) return;
      const k = await api.keptGet(art.key).catch(() => null);
      if (k && k.at !== art.at) { setArt(k); act("reload"); }
    }, 8000);
    return () => clearInterval(t);
  }, [art, showing]);
  const openFile = async () => {
    const { open: pick } = await import("@tauri-apps/plugin-dialog");
    const f = await pick({ multiple: false, defaultPath: props.folder || undefined, filters: [{ name: "Pages and pictures", extensions: ["html", "htm", "svg", "png", "jpg", "jpeg", "webp", "gif", "heic", "avif", "tiff", "psd", "pdf"] }] });
    if (typeof f !== "string") return;
    if (/\.(html?|svg)$/i.test(f)) return open(f);
    try { await show(await invoke<string>("canvas_picture", { path: f }), short(f), false); } catch (e) { tell(String(e)); }
  };
  /** Shows a picture. The one before it becomes the old side of the bar. */
  const show = async (image: string, name: string, live: boolean) => {
    const i = await load(image), k = live ? Math.min(1, 1400 / i.naturalWidth) : 1;
    const next: Pic = { image, name, live, w: Math.round(i.naturalWidth * k), h: Math.round(i.naturalHeight * k) };
    if (pic) kept.old.set("pic", { image: pic.image, w: pic.w, h: pic.h, top: 0 }); else kept.old.delete("pic");
    kept.pic = next; kept.opened = "";
    setPic(next); setOpened(""); setArt(null); setItems([]); setIssues(null); setPage(""); setBox(null); setView("page"); setCmp(null); setNote("");
  };
  const takeWindow = async () => {
    tell("Click the window you want. Esc cancels.");
    try { const p = await invoke<string | null>("canvas_window"); setNote(""); if (p) await show(p, "App window", true); }
    catch (e) { tell(String(e)); }
  };
  const closePic = () => { kept.pic = null; kept.old.delete("pic"); setPic(null); setBox(null); setCmp(null); setView("page"); };
  const openRef = useRef(open);
  openRef.current = open;
  const modeRef = useRef(selecting);
  modeRef.current = selecting;
  /** The page as it is this moment: you may have signed in or opened a menu since it loaded. */
  const looked = useRef<((page: string) => void) | null>(null);
  const look = () => new Promise<string>((ok) => { const t = setTimeout(() => ok(page), 1500); looked.current = (p) => { clearTimeout(t); ok(p || page); }; act("look"); });
  useEffect(() => {
    // Where you are on the site: shown in the address, and where the studio opens next time.
    const at = (u: string) => {
      setHere(u.split("#")[0]);
      // A link in one screen of an artifact opened another.
      const k = artRef.current.art;
      if (k && u.startsWith("corral-page:")) {
        let file = ""; try { file = decodeURIComponent(new URL(u).pathname).replace(/^\/(project\/)?/, ""); } catch { /* not an address */ }
        if (k.boards.some((b) => b.file === file)) { setBoard(file); kept.opened = `artifact:${k.key}/${k.canvas ? "project/" : ""}${file}`; setOpened(kept.opened); }
        return;
      }
      if (!/^https?:\/\//.test(u) || !/^https?:\/\//.test(kept.opened)) return;
      setUrl(u);
      try { if (new URL(u).origin === new URL(kept.opened).origin) { kept.opened = u; setOpened(u); } } catch { /* not an address */ }
    };
    // Everything here comes from the page itself: shown as text, used only when you press a button.
    const un = listen<any>("canvas", ({ payload: m }) => {
      if (m?.type === "selection" && Array.isArray(m.items)) { setItems(m.items); setNote(""); }
      else if (m?.type === "mode") setSelecting(!!m.on);
      else if (m?.type === "board" || m?.type === "chosen") {
        const { art: k, choose } = artRef.current, has = (f: unknown) => k?.boards.some((b) => b.file === f);
        if (m.type === "board" && k && has(m.file)) openRef.current(`artifact:${k.key}/${m.file}`);
        else if (m.type === "chosen" && Array.isArray(m.files)) choose(m.files.filter(has));
      }
      else if (m?.type === "page") { setPage(String(m.page ?? "")); at(String(m.url ?? "")); looked.current?.(String(m.page ?? "")); looked.current = null; }
      else if (m?.type === "audit" && Array.isArray(m.issues)) setIssues(m.issues);
      else if (m?.type === "ready") {
        setPage(String(m.page ?? "")); at(String(m.url ?? ""));
        loaded.current?.(); loaded.current = null;
        placeRef.current?.();
        const keep = picked.current;
        if (keep.length) invoke("canvas_restore", { selectors: keep }).catch(() => {});
        if (modeRef.current) invoke("canvas_do", { action: "select", n: null }).catch(() => {});
      }
    });
    return () => { un.then((f) => f()); };
  }, []);
  // The first look at each page is the old side of the bar, until you send a change.
  useEffect(() => {
    if (!here0 || !showing || all || kept.old.has(key)) return;
    const t = setTimeout(() => { shoot().then((o) => { if (!kept.old.has(key)) remember(key, o); }).catch(() => {}); }, 900);
    return () => clearTimeout(t);
  }, [here0, key, showing, all]);
  // Back from the chat: the same page, ready to compare.
  useEffect(() => {
    const asked = takeNext();
    if (asked) { open(asked); return; }
    if (!kept.opened) return;
    open(kept.opened).then(() => { if (kept.sent) setNote("This is how it looks now. Compare shows it next to the old one."); else if (kept.opts.length) setView("options"); kept.sent = false; });
  }, []);
  useEffect(() => { const f = () => { const n = takeNext(); if (n) openRef.current(n); }; window.addEventListener(STUDIO, f); return () => window.removeEventListener(STUDIO, f); }, []);
  // What your chats made: artifacts first, then designs. Those only on claude.ai open in a window.
  useEffect(() => { api.artifacts().then((l) => { const d = (a: Artifact) => (a.file ? 0 : 2) + Number(inStudio(a)); setMade((l ?? []).sort((a, b) => d(b) - d(a)).slice(0, 8)); }).catch(() => {}); }, []);
  useEffect(() => { invoke<string[]>("canvas_servers").then(setServers).catch(() => {}); }, []);
  useEffect(() => {
    invoke<Skill[]>("design_skills", { folder: props.folder || null }).then((s) => { setSkills(s); setUsed((u) => u.filter((n) => s.some((x) => x.name === n))); }).catch(() => setSkills([]));
  }, [props.folder]);

  // ---- options ----
  const running = opts.some((o) => o.busy);
  const stopAll = () => { for (const o of opts) if (o.busy) invoke("design_stop", { job: o.id }).catch(() => {}); };
  const live = useRef(opts);
  live.current = opts;
  useEffect(() => { kept.opts = opts.slice(0, 24); kept.request = request; }, [opts, request]);
  // Closing the studio doesn't stop designs being made: they're here when it opens again.
  useEffect(() => {
    kept.tell = (id, p) => setOpts((l) => l.map((o) => (o.id === id ? { ...o, ...p, busy: false } : o)));
    return () => { kept.tell = null; };
  }, []);
  const making = useRef(false);
  const make = async (like?: Opt) => {
    // ⌘↵ again while designs are being made isn't another order.
    if (making.current || (!like && kept.opts.some((o) => o.busy))) return;
    making.current = true;
    try { await order(like); } finally { making.current = false; }
  };
  const order = async (like?: Opt) => {
    if (!request.trim()) return tell("Say what you'd like first.");
    if (!props.picks.length) return tell("Pick who designs it first.");
    if (all && !like) return tell("Open the screen you want changed first.");
    const from = like ? spread([like.pick], count) : spread(props.picks, count);
    const part = like ? like.part : items[0] ?? null;
    // A picture of what's there now: the designer sees it, and it's the old side of the bar.
    let before: string | null = like?.before ?? null;
    if (!like && pic) before = await cut(pic.image, box, 1500).catch(() => null);
    else if (!like && opened) before = showing ? await shoot(part?.selector).then((o) => o.image).catch(() => null) : part ? null : kept.old.get(key)?.image ?? null;
    const image = before && !like ? await cut(before, null, 1500).catch(() => null) : null;
    const width = like ? like.width : pic ? Math.max(240, Math.round(pic.w * (box?.w ?? 1))) : part ? Math.max(240, Math.min(paper.w, part.width + 48)) : paper.w;
    const height = like ? like.height : pic ? Math.round(Math.max(120, pic.h * (box?.h ?? 1))) : part ? Math.min(1200, Math.max(120, part.height + 48)) : paper.h;
    const context = like ? `The option they liked. Stay close to it and push it further:\n${like.html}` : items.length ? contextOf(items, notes) : showing ? await look() : page;
    const round = uid(), at = Date.now();
    const made: Opt[] = from.map((pick, n) => ({ id: uid(), pick, n, html: "", error: "", busy: true, saved: "", part, width, height, before, round, ask: like ? `More like ${like.n + 1}: ${request.trim()}` : request.trim(), at }));
    kept.opts = [...made, ...live.current].slice(0, 24);
    setOpts((o) => [...made, ...o]);
    setView("options");
    for (const o of made) {
      const ask = { provider: o.pick.provider, model: o.pick.model, request, context, scope: part ? "part" : "page", width, n: o.n, skills: used, folder: props.folder || null, useBrand: props.brand, image };
      const meta = { label: props.label(o.pick), group: made[0].id, before, backdrop: part?.backdrop ?? "", font: part?.font ?? "", phone: false };
      const ready = () => { if (!kept.tell && !kept.opts.some((x) => x.round === o.round && x.busy)) say("Your designs are ready in the Design studio."); };
      invoke<string>("design_ui", { job: o.id, ask, meta }).then((html) => finish(o.id, { html }), (e) => finish(o.id, { error: String(e) })).then(ready);
    }
  };
  // Options asked for from the phone appear here too.
  useEffect(() => {
    if (props.hidden) return;
    const look = async () => {
      const all = await invoke<{ id: string; phone: boolean; busy: boolean; ready: boolean; error: string }[]>("designs_list").catch(() => []);
      for (const d of all.filter((x) => x.phone && !x.busy && (x.ready || x.error) && !live.current.some((o) => o.id === x.id) && !gone.has(x.id))) {
        const m = await invoke<any>("design_get", { id: d.id }).catch(() => null);
        if (m) setOpts((l) => l.some((o) => o.id === m.id) ? l : [{ id: m.id, pick: { provider: m.ask.provider, model: m.ask.model }, n: 0, html: m.html, error: m.error, busy: false, saved: "", part: m.backdrop || m.font ? ({ backdrop: m.backdrop, font: m.font } as Picked) : null, width: m.ask.width, height: tallFor(m.ask.width), before: m.before, round: "phone", ask: "From your phone", at: 0 }, ...l]);
      }
    };
    look();
    const t = setInterval(() => !document.hidden && look(), 5000);
    return () => clearInterval(t);
  }, [props.hidden]);
  const drop = (id: string) => { gone.add(id); invoke("design_remove", { id }).catch(() => {}); setOpts((l) => l.filter((x) => x.id !== id)); };
  const clearRound = (round: string) => { for (const o of live.current) if (o.round === round) { if (o.busy) invoke("design_stop", { job: o.id }).catch(() => {}); drop(o.id); } };
  const save = async (o: Opt): Promise<string | null> => {
    if (o.saved) return o.saved;
    if (!props.folder) { tell("Pick a project folder first."); return null; }
    try {
      const p = await invoke<string>("design_save_html", { folder: props.folder, name: request.split(/\s+/).slice(0, 4).join("-").slice(0, 40), html: frameDoc(o.html, o.part ?? undefined) });
      setOpts((l) => l.map((x) => (x.id === o.id ? { ...x, saved: p } : x)));
      tell(`Saved ${short(p)} in design/`);
      return p;
    } catch (e) { tell(String(e)); return null; }
  };

  // ---- handing it to a chat ----
  const agentOf = (c?: Chat) => props.profiles.find((p) => p.id === c?.profileId)?.agent;
  const here = props.chats.filter((c) => !c.archived && !["web", "shell", "ssh", "chat"].includes(agentOf(c) ?? "chat")).sort((a, b) => Number((b.origin ?? b.cwd) === props.folder) - Number((a.origin ?? a.cwd) === props.folder) || b.lastActive - a.lastActive);
  const accounts = props.profiles.filter((p) => !["web", "shell", "ssh", "chat"].includes(p.agent));
  /** The message about the screens you chose, written by Corral's engine so the phone says the same. */
  const about = useRef("");
  const compose = (to: string, design: string | null) => {
    if (about.current) return about.current;
    const agent = to.startsWith("new:") ? props.profiles.find((p) => p.id === to.slice(4))?.agent : agentOf(here.find((c) => c.id === to));
    return chatMessage({ request, items, notes, skills: skills.filter((s) => used.includes(s.name)), claude: agent === "claude", url: one ? `“${one.title}” in ${one.path}` : opened, design });
  };
  const design = useRef<string | null>(null);
  const useScreens = async (files: string[]) => {
    if (!art) return;
    try { const m = await api.keptMessage(art.key, files, request); review(null, m); } catch (e) { tell(String(e)); }
  };
  const review = (d: string | null, m = "") => {
    design.current = d; about.current = m;
    const to = art && here.some((c) => c.id === art.chatId) ? art.chatId : here.some((c) => c.id === props.chat?.id) ? props.chat!.id : here[0]?.id ?? (accounts[0] ? `new:${accounts[0].id}` : "");
    if (!to) return tell("Add an account in Corral first.");
    setBig(null); setTarget(to); setMsg(compose(to, d));
  };
  /** The chat made for this message, so trying again doesn't make another. */
  const fresh = useRef<{ target: string; folder: string; id: string } | null>(null);
  const send = async () => {
    if (sending) return;
    const text = msg!;
    let id = target;
    if (id.startsWith("new:") && !props.folder) return tell("Pick a project folder first.");
    setSending(true); // hides the message meanwhile; it comes back if this fails
    tell("Sending…");
    try {
      // The look right before the change, so Compare shows exactly what the chat did.
      if (opened && !all) { await new Promise((r) => setTimeout(r, 350)); await shoot().then((o) => remember(key, o)).catch(() => {}); }
      if (id.startsWith("new:")) {
        const f = fresh.current;
        id = f?.target === target && f.folder === props.folder ? f.id : (await api.createChat(id.slice(4), props.folder, false)).id;
        fresh.current = { target, folder: props.folder, id };
      }
      await api.sendPrompt(id, text);
      fresh.current = null;
      kept.sent = !!opened && !about.current;
      if (about.current) choose([]);
      setMsg(null);
      tell("Sent. The chat is working on it.");
      props.openChat(id);
    } catch (e) { tell(String(e)); }
    finally { setSending(false); }
  };

  useEffect(() => {
    if (props.hidden) return;
    const k = (e: KeyboardEvent) => {
      if (e.key === "Escape" && sending) { e.preventDefault(); e.stopImmediatePropagation(); }
      else if (e.key === "Escape" && !props.covered && (big || msg != null)) { e.preventDefault(); e.stopImmediatePropagation(); if (msg != null) setMsg(null); else setBig(null); }
      else if (props.covered) return;
      else if (big && msg == null && (e.key === "[" || e.key === "]")) { e.preventDefault(); flip(e.key === "]" ? 1 : -1); }
      else if (e.metaKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "l" && !big && msg == null) { e.preventDefault(); e.stopImmediatePropagation(); address.current?.focus(); address.current?.select(); }
    };
    window.addEventListener("keydown", k, true);
    return () => window.removeEventListener("keydown", k, true);
  }, [big, msg, sending, props.hidden, props.covered]);

  const step = (by: number) => { if (art && one) { const l = art.boards; open(`artifact:${art.key}/${l[(l.indexOf(one) + by + l.length) % l.length].file}`); } };
  const done = opts.filter((o) => o.html && !o.busy);
  const at = done.findIndex((o) => o.id === big);
  const flip = (by: number) => { const l = live.current.filter((o) => o.html && !o.busy); setBig((id) => { const i = l.findIndex((o) => o.id === id); return l.length ? l[(i + by + l.length) % l.length].id : id; }); };
  const strip = done.filter((o) => o.round === opts.find((x) => x.id === big)?.round);
  const rounds = [...new Set(opts.map((o) => o.round))].map((id) => ({ id, opts: opts.filter((o) => o.round === id) }));
  const canCompare = (!!opened && !all) || !!(pic && kept.old.has("pic"));
  const bigOpt = view === "options" ? opts.find((o) => o.id === big && o.html) : undefined;
  const sizeName = SIZES.find(([, w]) => w === size)![0];
  const shown = skills.filter((s) => (skillQ ? (s.name + s.description).toLowerCase().includes(skillQ.toLowerCase()) : s.design || used.includes(s.name))).slice(0, 24);
  const buttons = (o: Opt) => <>
    <button className="strong" title="Hand this design to a chat, which builds it in your project" onClick={async () => { const p = await save(o); if (p) review(p); }}>Use this</button>
    <button title="More options close to this one" onClick={() => { setBig(null); make(o); }}>More like this</button>
    <button title="Save it and open it here, to change parts of it" onClick={async () => { const p = await save(o); if (p) { setBig(null); open(p); } }}>Edit parts</button>
  </>;
  return (
    <div className="cs" hidden={props.hidden}>
      <section className="cs-main">
        <div className="cs-bar">
          <form onSubmit={(e) => { e.preventDefault(); address.current?.blur(); open(url); }}>
            <input ref={address} aria-label="Page address" title={url} value={typing ? url : pic ? pic.name : art ? art.title : whereIs(url)} list="cs-servers" placeholder="localhost:3000 or a web address" onFocus={() => setTyping(true)} onBlur={() => setTyping(false)} onChange={(e) => setUrl(e.target.value)} />
            <datalist id="cs-servers">{servers.map((s) => <option key={s} value={s} />)}</datalist>
            {opened && <button type="button" aria-label="Reload the page" title="Reload the page" onClick={() => { setView("page"); act("reload"); }}><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M13 8a5 5 0 1 1-1.6-3.7M13 2.5v2.6h-2.6" /></svg></button>}
          </form>
          <button className="btn" onClick={openFile}>Open file…</button>
          <button className="btn" title="Click any app's window to redesign it, an iPhone simulator too" onClick={takeWindow}>{pic?.live ? "Take again" : "Picture an app"}</button>
          <div className="grow" />
          {(opened || pic || opts.length > 0) && <div className="seg" role="group" aria-label="View">
            <button aria-pressed={view === "page"} className={view === "page" ? "on" : ""} onClick={() => setView("page")}>{pic ? "Picture" : "Page"}</button>
            <button aria-pressed={view === "compare"} className={view === "compare" ? "on" : ""} disabled={!canCompare} title={canCompare ? "Slide between how it looked and how it looks now" : "Open a page, or take a second picture, to compare"} onClick={() => view !== "compare" && compare()}>Old and new</button>
            <button aria-pressed={view === "options"} className={view === "options" ? "on" : ""} disabled={!opts.length} onClick={() => { setView("options"); setBig(null); }}>Options{opts.length ? ` ${opts.length}` : ""}</button>
          </div>}
        </div>
        {(opened || pic) && view !== "options" && <div className="cs-bar cs-tools">
          {art && view === "page" && art.boards.length > 1 && (one ? <>
            <button className="btn" onClick={() => open(`artifact:${art.key}/`)}>‹ All screens</button>
            <span className="cs-flip"><button aria-label="Screen before" onClick={() => step(-1)}>‹</button><span className="small">{art.boards.indexOf(one) + 1} of {art.boards.length}</span><button aria-label="Next screen" onClick={() => step(1)}>›</button></span>
            <button className="btn" aria-pressed={chosen.includes(one.file)} title="Choose several, then send them together" onClick={() => choose(chosen.includes(one.file) ? chosen.filter((f) => f !== one.file) : [...chosen, one.file])}>{chosen.includes(one.file) ? "✓ Chosen" : "Choose"}</button>
          </> : <span className="dim small">{art.boards.length} screens. Click one to open it, or press Choose on the ones you like.</span>)}
          {opened && !all && view === "page" && <>
            <div className="seg" role="group" aria-label="What clicking does">
              <button aria-pressed={!selecting} className={selecting ? "" : "on"} title="Click, type and sign in as normal" onClick={() => { setSelecting(false); act("browse"); }}>Use page</button>
              <button aria-pressed={selecting} className={selecting ? "on" : ""} title="Click parts of the page to pick them. Esc goes back to using the page" onClick={() => { setSelecting(true); act("select"); }}>Select parts</button>
            </div>
            <button className="btn" title="Look for contrast, label, size and layout problems" onClick={() => act("audit")}>Find problems</button>
          </>}
          {pic && view === "page" && <span className="dim small">{box ? "Only the part in the box is redesigned." : "Drag a box to redesign just one part."}</span>}
          {pic && view === "page" && box && <button className="btn" onClick={() => setBox(null)}>Clear box</button>}
          {view === "compare" && <><span className="dim small">Drag the bar, or use the arrow keys.</span><button className="btn" title="Use how it looks now as the old side from here on" onClick={restart}>Compare from here on</button></>}
          <div className="grow" />
          {art && view === "page" && <button className="btn" title={art.missing ? `${art.missing} more on claude.ai: their files were gone before Corral could keep them` : "The page on claude.ai, in a window of its own"} onClick={() => api.artifactOpen(art.url, art.profileId, art.chatId).catch((e) => tell(String(e)))}>Open live</button>}
          {pic ? <button className="btn" onClick={closePic}>Close picture</button>
            : art && (all || one?.w) ? null : <div className="seg" role="group" aria-label="Screen size">{SIZES.map(([l, w]) => <button key={w} aria-pressed={size === w} className={size === w ? "on" : ""} onClick={() => { setSize(w); if (view === "compare") setView("page"); }}>{l}</button>)}</div>}
        </div>}
        {bigOpt && <div className="cs-bar cs-tools">
          <button className="btn" onClick={() => setBig(null)}>‹ All options</button>
          {bigOpt.before && <div className="seg" role="group" aria-label="What to show"><button aria-pressed={!bigNew} className={bigNew ? "" : "on"} onClick={() => setBigNew(false)}>Old and new</button><button aria-pressed={bigNew} className={bigNew ? "on" : ""} onClick={() => setBigNew(true)}>New only</button></div>}
          <div className="seg" role="group" aria-label="Zoom"><button aria-pressed={!full} className={full ? "" : "on"} onClick={() => setFull(false)}>Fit</button><button aria-pressed={full} className={full ? "on" : ""} onClick={() => setFull(true)}>100%</button></div>
          {done.length > 1 && <span className="cs-flip"><button aria-label="Option before" title="Option before  [" onClick={() => flip(-1)}>‹</button><span className="small">{at + 1} of {done.length}</span><button aria-label="Next option" title="Next option  ]" onClick={() => flip(1)}>›</button></span>}
          <div className="grow" />
          <div className="ds-foot">{buttons(bigOpt)}</div>
        </div>}
        <div className="cs-stage" ref={stage}>
          {/* The page itself is a native view laid exactly over this board. */}
          {view === "page" && opened && !pic && !all && <Board name={one?.w ? one.title : sizeName} w={paper.w} h={paper.h}>{() => null}</Board>}
          {view === "page" && pic && <Board name={pic.name} w={pic.w} h={pic.h}>{() => <Picture pic={pic} box={box} setBox={setBox} />}</Board>}
          {view === "compare" && cmp && <Board name="Old and new" w={cmp.old.w} h={cmp.old.h}>{() => <div className="cs-cmp"><Compare old={cmp.old.image} width={cmp.old.w}>{() => <img src={cmp.now} alt="How it looks now" draggable={false} />}</Compare></div>}</Board>}
          {bigOpt && <div className="cs-look">
            <Board key={`${bigOpt.id}${full}`} name={`Option ${bigOpt.n + 1} · ${props.label(bigOpt.pick)}`} w={bigOpt.width} h={bigOpt.height} full={full}>{() => bigOpt.before && !bigNew
              ? <div className="cs-cmp"><Compare old={bigOpt.before} width={bigOpt.width} height={bigOpt.height} pad={!!bigOpt.part && bigOpt.width > 48 && frameDoc(bigOpt.html, bigOpt.part) !== bigOpt.html} backdrop={bigOpt.part?.backdrop}>{(k, h) => <iframe sandbox="" srcDoc={frameDoc(bigOpt.html, bigOpt.part ?? undefined)} title="Design option" tabIndex={-1} style={{ width: bigOpt.width, height: h, transform: `scale(${k})` }} />}</Compare></div>
              : <Frame live html={frameDoc(bigOpt.html, bigOpt.part ?? undefined)} width={bigOpt.width} />}</Board>
            {strip.length > 1 && <div className="cs-strip" role="group" aria-label="Options in this request">{strip.map((o) => <button key={o.id} aria-pressed={o.id === big} aria-label={`Option ${o.n + 1}`} style={{ "--ar": `${o.width} / ${o.height}` } as React.CSSProperties} onClick={() => setBig(o.id)}><Frame html={frameDoc(o.html, o.part ?? undefined)} width={o.width} /><i>{o.n + 1}</i></button>)}</div>}
          </div>}
          {view === "page" && !opened && !pic && (
            <div className="cs-start">
              <b>What are you designing?</b>
              <p className="dim">Open what you have and see new versions next to it, or describe something new on the right.</p>
              <div className="cs-ways">
                <button onClick={() => { address.current?.focus(); address.current?.select(); }}><b>A website</b><span>Type its address, or pick one below</span></button>
                <button onClick={openFile}><b>A file</b><span>A page, screenshot, PDF or SVG</span></button>
                <button onClick={takeWindow}><b>Any app</b><span>Click its window to picture it</span></button>
                <button onClick={() => askBox.current?.focus()}><b>Something new</b><span>Say what it is, start from nothing</span></button>
              </div>
              {servers.length > 0 && <><span className="cs-l">Running on this Mac</span><div className="cs-chips">{servers.map((s) => <button key={s} className="btn" onClick={() => open(s)}>{s.replace("http://", "")}</button>)}</div></>}
              {made.length > 0 && <><span className="cs-l">Made by your chats</span><div className="cs-recent">{made.map((a) => <button key={a.url} title={a.url} onClick={() => open(studioFile(a) ?? a.url)}>{a.title}<span className="dim small"> {[(a.screens ?? 0) > 1 ? `${a.screens} screens` : "", studioFile(a) ? "" : "on claude.ai", a.chat, a.model].filter(Boolean).join(" · ")}</span></button>)}</div></>}
              {recent.length > 0 && <><span className="cs-l">Opened lately</span><div className="cs-recent">{recent.map((s) => <button key={s} title={s} onClick={() => open(s)}>{whereIs(s)}</button>)}</div></>}
            </div>
          )}
          {view === "options" && !bigOpt && (
            <div className="cs-rounds">
              {rounds.map((g) => (
                <section key={g.id} aria-label={g.opts[0].ask}>
                  <header><b title={g.opts[0].ask}>{g.opts[0].ask}</b><button onClick={() => clearRound(g.id)}>{g.opts.some((o) => o.busy) ? "Stop and clear" : "Clear"}</button></header>
                  <div className="cs-options" style={{ gridTemplateColumns: `repeat(auto-fill, minmax(${g.opts[0].width <= 480 ? 180 : 300}px, 1fr))` }}>
                    {g.opts.map((o) => (
                      <div className="cs-opt" key={o.id} style={{ "--ar": `${o.width} / ${o.height}` } as React.CSSProperties}>
                        {o.busy ? <Waiting o={o} stop={() => invoke("design_stop", { job: o.id }).catch(() => {})} />
                          : o.error ? <div className="ds-err"><span>{o.error}</span></div>
                          : <button className="cs-thumb" aria-label={`Look closer at option ${o.n + 1}`} onClick={() => { setBigNew(false); setBig(o.id); }}><Frame html={frameDoc(o.html, o.part ?? undefined)} width={o.width} /></button>}
                        <div className="cs-cap"><b>{o.n + 1}</b><span className="dim small">{props.label(o.pick)}</span>{o.saved && <span className="cs-saved">Saved</span>}{!o.busy && <button aria-label={`Remove option ${o.n + 1}`} onClick={() => drop(o.id)}>×</button>}</div>
                        {o.html && <div className="ds-foot">{buttons(o)}</div>}
                      </div>
                    ))}
                  </div>
                </section>
              ))}
              {!opts.length && <div className="cs-start"><b>No options yet</b><p className="dim">Say what you'd like on the right, then press Make.</p></div>}
            </div>
          )}
        </div>
      </section>

      <aside className="cs-side"><div className="cs-scroll">
        <label className="cs-h" htmlFor="cs-ask">What would you like?</label>
        <textarea ref={askBox} id="cs-ask" rows={3} value={request} placeholder={items.length || pic ? "e.g. calmer, with one clear action" : "e.g. a pricing page with three plans"} onChange={(e) => setRequest(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) make(); }} />
        {!request.trim() && (opened || pic) && <div className="cs-chips cs-ideas">{IDEAS.map((t) => <button key={t} className="cs-chip" onClick={() => { setRequest(t); askBox.current?.focus(); }}>{t}</button>)}</div>}
        {art && (
          <div className="cs-sec">
            <div className="cs-h">{chosen.length ? `${chosen.length} chosen` : one && art.boards.length > 1 ? one.title : art.title}{chosen.length > 0 && <button onClick={() => { choose([]); if (all) open(`artifact:${art.key}/`); }}>Clear</button>}</div>
            <p className="dim small">Made by {[art.chat, art.account, art.model].filter(Boolean).join(" · ")}</p>
            {chosen.length > 0 && <div className="cs-chips">{art.boards.filter((b) => chosen.includes(b.file)).map((b) => <button key={b.file} className="cs-chip on" title="Open it" onClick={() => open(`artifact:${art.key}/${b.file}`)}>{b.title}</button>)}</div>}
            <button className="btn primary cs-use" disabled={!chosen.length && !one} onClick={() => useScreens(chosen.length ? chosen : [one!.file])}>{chosen.length > 1 ? `Use these ${chosen.length}` : chosen.length || one ? "Use this design" : "Choose a screen first"}</button>
          </div>
        )}
        {opened && !all && (
          <div className="cs-sec">
            <div className="cs-h">{items.length ? `${items.length} part${items.length > 1 ? "s" : ""} selected` : "The whole page"}{items.length > 0 && <button onClick={() => act("clear")}>Clear</button>}</div>
            {items.length === 0 && <p className="dim small">{selecting ? "Click a part to change only that, or drag a box around several. ↑ picks the part around it, Esc goes back to using the page." : "To change only a part of it, press Select parts, or hold ⌥ and click the part."}</p>}
            {items.map((p, i) => (
              <div className="cs-item" key={p.selector}>
                <div><button className="cs-n" title="Show it on the page" aria-label={`Show part ${p.n} on the page`} onClick={() => act("show", i)}>{p.n}</button>
                  <span className="cs-what" title={p.selector}>{partName(p).kind}{(p.text || partName(p).from) && <span className="dim"> {p.text || `in ${partName(p).from}`}</span>}</span>
                  <button aria-label="Unselect" onClick={() => act("remove", i)}>×</button></div>
                {p.source && <span className="dim small cs-src">{p.source.split("/").slice(-2).join("/")}</span>}
                {p.issues.map((x) => <span className="cs-bad" key={x}>{x}</span>)}
                <input aria-label={`Note for part ${p.n}`} value={notes[p.selector] ?? ""} placeholder="Note for this part" onChange={(e) => setNotes({ ...notes, [p.selector]: e.target.value })} />
              </div>
            ))}
          </div>
        )}
        {issues && (
          <div className="cs-sec">
            <div className="cs-h">{issues.length ? `${issues.length} thing${issues.length > 1 ? "s" : ""} to fix` : "No problems found"}<button onClick={() => setIssues(null)}>Hide</button></div>
            {issues.length > 0 && <button className="btn" onClick={() => { const t = `Fix these problems: ${[...new Set(issues.map((x) => x.what))].slice(0, 6).join("; ")}`; setRequest((q) => (q.trim() ? `${q.trim()}. ${t}` : t)); setIssues(null); askBox.current?.focus(); }}>Ask for these to be fixed</button>}
            <div className="cs-issues">{issues.map((x, i) => <button key={i} onClick={() => invoke("canvas_restore", { selectors: [x.selector] }).catch(() => {})}><span className="cs-bad">{x.what}</span>{x.text && <span className="dim small"> {x.text}</span>}</button>)}</div>
          </div>
        )}
        <div className="cs-sec"><div className="cs-h">Designed by</div>
          {props.signedIn ? props.picker : <div className="cs-none"><p className="small">Sign in to Claude, Codex or Copilot in Corral, or add a model key. Designs run on your own account.</p><button className="btn" onClick={props.addAccount}>Add an account</button></div>}
        </div>
        {skills.length > 0 && <details className="cs-sec cs-skills" open={used.length > 0 || undefined}>
          <summary className="cs-h">Design skills<span className="dim small">{used.length ? `${used.length} on` : "optional"}</span></summary>
          <p className="dim small">Extra guidance from your own skills. Up to four.</p>
          <input aria-label="Find a skill" value={skillQ} placeholder={`Find in ${skills.length}`} onChange={(e) => setSkillQ(e.target.value)} />
          <div className="cs-chips">{shown.map((s) => <button key={s.name} title={`${s.name}\n${s.description}`} aria-pressed={used.includes(s.name)} disabled={used.length >= 4 && !used.includes(s.name)} className={"cs-chip" + (used.includes(s.name) ? " on" : "")} onClick={() => setUsed(used.includes(s.name) ? used.filter((n) => n !== s.name) : [...used, s.name])}>{niceSkill(s.name)}</button>)}</div>
          {!shown.length && <p className="dim small">No skill by that name.</p>}
        </details>}
        </div>
        {note && <p className="cs-note" role="status">{note}</p>}
        <div className="cs-many"><span id="cs-many">Options</span>
          <div className="seg" role="group" aria-labelledby="cs-many">{[1, 2, 3, 4, 6].map((n) => <button key={n} aria-pressed={count === n} className={count === n ? "on" : ""} onClick={() => setCount(n)}>{n}</button>)}</div>
        </div>
        <div className="cs-go">
          {running ? <button className="btn primary" onClick={stopAll}>Stop</button> : <button className="btn primary" disabled={!request.trim() || !props.picks.length} onClick={() => make()} title={!props.picks.length ? "Pick who designs it first" : !request.trim() ? "Say what you'd like first" : undefined}>Make {count} option{count > 1 ? "s" : ""} <kbd>⌘↵</kbd></button>}
        </div>
        <button className="btn cs-direct" disabled={!request.trim() && !items.length || !!pic || all || sending} title={pic ? "Make options first, then hand one to a chat" : undefined} onClick={() => review(null)}>Send straight to a chat</button>
      </aside>

      {msg != null && !sending && (
        <div className="scrim cs-over" onMouseDown={(e) => { if (e.target === e.currentTarget) setMsg(null); }}>
          <div className="ag-edit" role="dialog" aria-label="Send to a chat">
            <h3>Send to a chat</h3>
            <label>Chat<select value={target} onChange={(e) => { setTarget(e.target.value); if (msg === compose(target, design.current)) setMsg(compose(e.target.value, design.current)); /* yours stays */ }}>
              {here.map((c) => <option key={c.id} value={c.id}>{c.title} · {props.profiles.find((p) => p.id === c.profileId)?.name}</option>)}
              {accounts.map((p) => <option key={p.id} value={`new:${p.id}`}>New chat · {p.name}{props.folder ? ` in ${short(props.folder)}` : ""}</option>)}
            </select></label>
            <label>Message<textarea rows={9} value={msg} onChange={(e) => setMsg(e.target.value)} /></label>
            <div className="ag-acts"><button className="btn primary" disabled={!msg.trim()} onClick={send}>Send</button><button className="btn" onClick={() => setMsg(null)}>Cancel</button></div>
          </div>
        </div>
      )}
    </div>
  );
}
