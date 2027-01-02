import { invoke } from "@tauri-apps/api/core";
import { BrainPage, type BrainTab } from "./BrainPage";
import { templates, type Template } from "./boardApi";
import { DesignStudio } from "./DesignStudio";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AwayCard, openAway } from "./awayUi";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { NewsView, useNewsCount } from "./News";
import { SpeakingPill, speakReply } from "./voiceReply";
import { askText, blank } from "./approval";
import { api, shortPath, providerName, onAgent, onDelta, onExit, onMenu, onOpenChat, onOutput, onUsage, type Artifact, type Chat, type ModelInfo, type Profile, type Snapshot } from "./api";
import { ChatView } from "./ChatView";
import { ChangesPanel } from "./ChangesPanel";
import { StructuredView } from "./StructuredView";
import { Home } from "./Home";
import { WeeklyReport, useMondayNudge } from "./WeeklyReport";
import { Replay } from "./Replay";
import { PrWatch } from "./PrPanel";
import { TopBar } from "./TopBar";
import ReviewMode from "./ReviewMode";
import TaskBoard from "./TaskBoard";
import { templateItems, useTemplates, wsPalette, type WsDeps, type WsMode } from "./workspaceUi";
import { createPortal } from "react-dom";
import { Intro } from "./Intro";
import { ErrorReport, openTour, prflowApi, Tour } from "./prUi";
import { logoFor, PixelLogo } from "./Logo";
import { Sidebar, type Hooked, type Status } from "./Sidebar";
import { ChatHeader } from "./ChatHeader";
import { SmartsBar, forecastTray, soonestRunOut, routeNewChat, useCacheClock, useForecasts, useTurnCosts } from "./usageSmarts";
import { Backdrop } from "./Backdrop";
import { loadPrefs, savePrefs, topSet, TOP_SETS, type Prefs } from "./prefs";
import * as T from "./terms";
import { Palette, type PaletteItem } from "./Palette";
import { searchItems } from "./sessionSearch";
import { dashItems } from "./projectDash";
import { reportCurrentChat } from "./speedApi";
import { runSlash, useUserCommands, type SlashDeps } from "./leanUi";
import { slashItems } from "./slash";
import { Settings } from "./Settings";
import { InputLayer, typeAt } from "./Input";
import { markWelcomed, shouldWelcome, Welcome } from "./Welcome";
import { clampTray, loadTray, onTrayChange, trayTitle } from "./trayPrefs";
import { ago, cost, dollars, parseUsage, type Usage } from "./usage";
import { limitAlerts, NEXT_STEPS } from "./autopilot";
import type { ReviewNotes } from "./api";
import { RacePanel, crossReviewMenu } from "./raceUi";
import { Customize, type CustomizeTab } from "./Customize";
import { Guard } from "./Guard";
import { inStudio, openInStudio, openLink, openPageFile, studioFile, STUDIO } from "./made";
import { artifactAgent, isPage } from "./links";
import { Snake } from "./Snake";
import { AUTO_AGENTS, autoMenu, autoPalette, roomHint, roomiest, type AutoDeps, type AutoMode } from "./autopilotUi";
import { ACTIONS, applyMenuKeys, commandOf, keyLabel, recording, useKeys } from "./keys";

const AGENT_MARK: Record<string, string> = {
  claude: "✳", codex: "◎", gemini: "✦", cursor: "⌖", grok: "𝕏", opencode: "◫", qwen: "◈", kimi: "◐",
  amp: "⚡", copilot: "◉", droid: "◆", goose: "◇", crush: "◍", aider: "▲", chat: "❖", shell: "›",
};
const mark = (agent: string) => AGENT_MARK[agent] ?? "•";

// Sidebar and home order: Claude first (every account), then Codex, OpenRouter, Gemini…
const ORDER = ["claude", "codex", "chat:openrouter", "chat:anthropic", "chat:openai", "chat:google", "chat:groq", "chat:custom", "gemini", "chat:ollama", "kimi", "copilot", "cursor", "grok",
  "opencode", "qwen", "amp", "droid", "goose", "crush", "aider", "web", "shell"];
const SECTION: Record<string, string> = {
  claude: "Claude", codex: "Codex", "chat:openrouter": "OpenRouter", "chat:ollama": "Ollama", "chat:anthropic": "Anthropic API", "chat:openai": "OpenAI API", "chat:google": "Gemini API", "chat:groq": "Groq", "chat:custom": "Your endpoint", gemini: "Gemini",
  kimi: "Kimi", copilot: "Copilot", cursor: "Cursor", grok: "Grok", opencode: "OpenCode", qwen: "Qwen", amp: "Amp",
  droid: "Droid", goose: "Goose", crush: "Crush", aider: "Aider", web: "Web", shell: "Terminal",
};
// Web chats follow the same order: Claude, ChatGPT, Gemini, Kimi…
const WEB_ORDER = ["claude", "chatgpt", "gemini", "kimi", "grok", "deepseek", "perplexity", "mistral", "qwen", "custom"];
const kindOf = (p: Profile) => (p.agent === "chat" ? `chat:${p.provider ?? "openrouter"}` : p.agent);
const rankOf = (list: string[], k: string) => (list.indexOf(k) < 0 ? list.length : list.indexOf(k));

function sortProfiles(ps: Profile[]) {
  return [...ps].sort(
    (a, b) =>
      rankOf(ORDER, kindOf(a)) - rankOf(ORDER, kindOf(b)) ||
      (a.agent === "web" ? rankOf(WEB_ORDER, a.provider ?? "") - rankOf(WEB_ORDER, b.provider ?? "") : 0) ||
      (a.order ?? 0) - (b.order ?? 0) ||
      a.createdAt - b.createdAt,
  );
}

const isApproval = (m: string) => /permission|approv|allow|confirm|^wants to use/i.test(m);
/** A chat waiting for its name. For a new project, `folder` is where its own folder will go. */
type Naming = { p: Profile; folder: string; worktree: boolean; structured: boolean };
/** A structured chat's permission request; Claude can have several open at once. */
type Ask = { requestId: string; input: unknown; message: string; detail: string };
const latin1 = new TextDecoder("latin1");

export { sortProfiles };

export default function App() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [active, setActive] = useState<string | null>(null);
  const [exited, setExited] = useState<Record<string, number | null>>({});
  const [attention, setAttention] = useState<Set<string>>(new Set());
  const [hooked, setHooked] = useState<Record<string, Hooked>>({});
  const [usage, setUsage] = useState<Record<string, Usage>>({});
  const [, setTick] = useState(0);
  const [palette, setPalette] = useState<null | "jump" | "new" | "artifacts" | "name" | "newfolder" | AutoMode | WsMode>(null);
  const [naming, setNaming] = useState<Naming | null>(null);
  const [artifacts, setArtifacts] = useState<Artifact[] | null>(null);
  useEffect(() => { if (palette === "artifacts") api.artifacts().then((a) => setArtifacts(a ?? [])).catch(() => setArtifacts([])); }, [palette]);
  const userCmds = useUserCommands(palette === "jump");
  const [wsArg, setWsArg] = useState<string | null>(null);
  const [boardOpen, setBoardOpen] = useState(false);
  const [designOpen, setDesignOpen] = useState(false);
  const [savedAgents, setSavedAgents] = useState<Template[]>([]);
  useEffect(() => { if (palette === "jump") templates.list().then(setSavedAgents).catch(() => {}); }, [palette]);
  const [tpls, reloadTpls] = useTemplates();
  const [weekly, setWeekly] = useState(false);
  const [racing, setRacing] = useState(false);
  const [replayOf, setReplayOf] = useState<Chat | null>(null);
  const [brainOpen, setBrainOpen] = useState(false);
  const [brainTab, setBrainTab] = useState<BrainTab>("live");
  const [newsOpen, setNewsOpen] = useState(false);
  const keys = useKeys();
  const brainTabs = useMemo(() => [...(keys.off.includes("brain") ? [] : ["live"]), ...(keys.off.includes("agents") ? [] : ["agents"]), ...(keys.off.includes("brain") ? [] : ["map"])] as BrainTab[], [keys]);
  const tabNow = brainTabs.includes(brainTab) ? brainTab : brainTabs[0] ?? "live";
  const keysRef = useRef(keys);
  keysRef.current = keys;
  useEffect(() => { applyMenuKeys().catch((e) => console.error("menu shortcuts", e)); }, [keys]);
  const newsCount = useNewsCount(!keys.off.includes("news"));
  // picking a chat anywhere (sidebar, ⌘1…9, palette) leaves the Brain for that chat
  useEffect(() => { setBrainOpen(false); }, [active]);
  useMondayNudge();
  /** The chat the queue / task-run palette is for. */
  const [autoFor, setAutoFor] = useState<string | null>(null);
  /** Tokens per Claude chat (from its own log), refreshed after turns. */
  const [tokens, setTokens] = useState<Record<string, [string, { input: number; output: number; cacheWrite: number; cacheRead: number }][]>>({});
  const [newFor, setNewFor] = useState<Profile | null>(null);
  const [folders, setFolders] = useState<string[]>([]);
  const [folderRows, setFolderRows] = useState<{ path: string; name: string; parent: string; git: boolean; recent: boolean; lastUsed: number; chats: number }[]>([]);
  const [models, setModels] = useState<ModelInfo[] | null>(null);
  const [live, setLive] = useState<Record<string, string>>({});
  const [revision, setRevision] = useState<Record<string, number>>({});
  const [settingsAt, setSettingsAt] = useState<string | undefined>(undefined);
  const [settings, setSettings] = useState(false);
  const [welcome, setWelcome] = useState(shouldWelcome);
  const [toast, setToast] = useState<string | null>(null);
  /** One full-window page at a time (null closes them all). */
  const showPage = useCallback((p: "design" | "board" | null) => { setDesignOpen(p === "design"); setBoardOpen(p === "board"); }, []);
  /** Brain holds what's live, your saved agents and the map. Without a tab it opens where you left it. */
  const openBrain = useCallback((tab?: BrainTab) => { showPage(null); setSettings(false); setNewsOpen(false); if (tab) setBrainTab(tab); setBrainOpen(true); }, [showPage]);
  /** Chats whose CLI said it updated itself and needs a restart. */
  const [updated, setUpdated] = useState<string[]>([]);
  // Right-click menu: items with an optional two-step confirm for destructive ones.
  type MenuItem = { label: string; run: () => void; danger?: boolean; confirm?: string; /** A line to read, not a button. */ note?: boolean } | "sep";
  const [ctx, setCtx] = useState<{ x: number; y: number; items: MenuItem[]; armed?: number } | null>(null);
  // The menu takes the keyboard while it's open, and gives it back.
  const menuRef = useRef<HTMLDivElement>(null);
  const menuOpen = !!ctx;
  useEffect(() => {
    if (!menuOpen) return;
    const before = document.activeElement as HTMLElement | null;
    menuRef.current?.focus();
    return () => { if (before?.isConnected && (document.activeElement === document.body || !document.activeElement)) before.focus(); };
  }, [menuOpen]);
  const menuKeys = (e: React.KeyboardEvent) => {
    const all = [...(menuRef.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
    const at = all.indexOf(document.activeElement as HTMLElement);
    const to = e.key === "ArrowDown" ? at + 1 : e.key === "ArrowUp" ? (at < 0 ? all.length - 1 : at - 1) : e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : null;
    if (e.key === "Tab") { e.preventDefault(); return setCtx(null); }
    if (to === null || !all.length) return;
    e.preventDefault();
    e.stopPropagation();
    all[(to + all.length) % all.length].focus();
  };
  useEffect(() => {
    // The browser's own menu (Reload / AutoFill) doesn't belong in an app; keep it for text fields.
    const h = (e: MouseEvent) => {
      const t = e.target as HTMLElement;
      if (!t.closest("input, textarea, .m-body, .st-out, .c-diff, .xterm")) e.preventDefault();
    };
    const close = () => setCtx(null);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setCtx(null);
    window.addEventListener("contextmenu", h);
    window.addEventListener("blur", close);
    window.addEventListener("keydown", esc, true);
    return () => {
      window.removeEventListener("contextmenu", h);
      window.removeEventListener("blur", close);
      window.removeEventListener("keydown", esc, true);
    };
  }, []);
  const [activeWeb, setActiveWeb] = useState<string | null>(null);
  const [prefs, setPrefs] = useState<Prefs>(loadPrefs());
  const [customize, setCustomize] = useState(false);
  /** Which page of the Customize window to open on. */
  const [customizeAt, setCustomizeAt] = useState<CustomizeTab>("looks");
  const [snake, setSnake] = useState(false);
  // Customize and Snake handle their own keys; the app's shortcuts stay out of the way.
  const customizeRef = useRef(false);
  const snakeRef = useRef(false);
  customizeRef.current = customize;
  snakeRef.current = snake;
  const closeCustomize = useCallback(() => { setCustomize(false); setCustomizeAt("looks"); }, []);
  const closeSnake = useCallback(() => setSnake(false), []);
  useEffect(() => {
    const h = (e: Event) => { setCustomizeAt((e as CustomEvent<CustomizeTab | undefined>).detail ?? "looks"); setCustomize(true); };
    const s = () => { setCustomize(false); setSnake(true); };
    // Any page can send you to one Settings section, closing the full-window pages on top.
    const ds = () => { setSettings(false); setBrainOpen(false); setNewsOpen(false); showPage("design"); };
    window.addEventListener(STUDIO, ds);
    const st = (e: Event) => { showPage(null); setSettingsAt((e as CustomEvent<string>).detail); setSettings(true); };
    window.addEventListener("corral-customize", h);
    window.addEventListener("corral-snake", s);
    window.addEventListener("corral-settings", st);
    return () => { window.removeEventListener("corral-customize", h); window.removeEventListener("corral-snake", s); window.removeEventListener("corral-settings", st); window.removeEventListener(STUDIO, ds); };
  }, []);
  const prefsRef = useRef(prefs);
  prefsRef.current = prefs;
  useEffect(() => {
    const h = (e: Event) => setPrefs((e as CustomEvent<Prefs>).detail);
    window.addEventListener("corral-prefs", h);
    return () => window.removeEventListener("corral-prefs", h);
  }, []);
  const [review, setReview] = useState(false);
  const [grid, setGrid] = useState<string[]>([]);
  const split = grid.length ? grid[0] : null;
  const splitRef = useRef(split);
  splitRef.current = split;
  const gridRef = useRef(grid);
  gridRef.current = grid;
  const wrapRef = useRef<HTMLDivElement>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const wasWorking = useRef(new Map<string, boolean>());
  const openRef = useRef<((id: string) => void) | null>(null);
  const commandRef = useRef<((id: string) => void) | null>(null);
  /** Pending structured-chat permission requests, per chat, oldest first. */
  const asks = useRef(new Map<string, Ask[]>());
  /** Its turn is over, however it ended. */
  const words = useRef(new Map<string, string>());
  const wordsTimer = useRef(0);
  const dropLive = useCallback((id: string) => {
    words.current.delete(id);
    setLive((l) => {
      if (!(id in l)) return l;
      const n = { ...l };
      delete n[id];
      return n;
    });
  }, []);
  /** One request was answered: show the next, or carry on. */
  const answered = useCallback((id: string, requestId: string) => {
    const had = asks.current.get(id) ?? [];
    const left = had.filter((a) => a.requestId !== requestId);
    if (left.length === had.length) return;
    if (left.length) asks.current.set(id, left);
    else asks.current.delete(id);
    setHooked((h) => ({ ...h, [id]: left.length ? { state: "waiting", message: left[0].message, since: Date.now() } : { state: "working", message: "", since: Date.now() } }));
  }, []);
  const activeRef = useRef(active);
  activeRef.current = active;
  /** The chat you asked for last: a slower one that finishes starting later must not take over the screen. */
  const wanted = useRef<string | null>(null);
  const starting = useRef(false);
  const snapRef = useRef(snap);
  snapRef.current = snap;
  const closeArm = useRef<{ id: string; at: number } | null>(null);
  // Type a prompt into a Claude chat and send it (the core starts it if it isn't running).
  const send = useCallback((id: string, text: string) => api.sendPrompt(id, text), []);

  /** Refreshes are answered side by side: an older answer that lands late must not win. */
  const asked = useRef({ n: 0, shown: 0 });
  const refresh = useCallback(async () => {
    const n = ++asked.current.n;
    const s = await api.state();
    if (n > asked.current.shown) { asked.current.shown = n; setSnap(s); }
    return s;
  }, []);
  /** For things agents do, which come in bursts: one refresh for all of them. */
  const soon = useRef(0);
  const refreshSoon = useCallback(() => { soon.current ||= window.setTimeout(() => { soon.current = 0; refresh().catch(() => {}); }, 300); }, [refresh]);

  /** Full-screen change review: chats to review, in order (first = on screen). */
  const [reviewQueue, setReviewQueue] = useState<string[]>([]);
  const [queueSize, setQueueSize] = useState(0);
  const reviewing = reviewQueue[0] ?? null;
  const [reviewNotes, setReviewNotes] = useState<ReviewNotes | null>(null);
  useEffect(() => {
    setReviewNotes(null);
    if (reviewing) api.reviewNotes(reviewing).then(setReviewNotes).catch(() => {});
  }, [reviewing]);
  const reviewingRef = useRef(reviewing);
  reviewingRef.current = reviewing;
  const setReviewing = useCallback((id: string | null) => {
    setReviewQueue(id ? [id] : []);
    setQueueSize(id ? 1 : 0);
  }, []);
  const nextReview = useCallback(() => setReviewQueue((q) => q.slice(1)), []);
  /** Context-window use per Claude chat. */
  const [context, setContext] = useState<Record<string, { used: number; window: number; model: string }>>({});
  const toastTimer = useRef(0);
  const say = useCallback((m: string) => {
    setToast(m);
    window.clearTimeout(toastTimer.current);
    // Long enough to read; problems stay longer.
    const ms = Math.min(14_000, Math.max(4500, m.length * 70)) + (/error|fail|couldn|can't|not found|denied/i.test(m) ? 4000 : 0);
    toastTimer.current = window.setTimeout(() => setToast(null), ms);
  }, []);
  /** Every chat with changes, one after another. */
  const reviewAll = useCallback(async () => {
    const chats = (snapRef.current?.chats ?? []).filter((c) => !c.archived && !c.model);
    const counts = await Promise.all(chats.map((c) => api.reviewCount(c.id).then((n) => [c.id, n] as const).catch(() => [c.id, 0] as const)));
    const ids = counts.filter(([, n]) => n > 0).map(([id]) => id);
    if (!ids.length) return say("No changes to review in any chat");
    setReviewQueue(ids);
    setQueueSize(ids.length);
  }, [say]);

  const markAttention = useCallback((id: string) => {
    setAttention((a) => (a.has(id) ? a : new Set(a).add(id)));
  }, []);

  // Notify only when you aren't already looking at that chat.
  const notifyIfAway = useCallback((id: string, body: string) => {
    if (activeRef.current === id && document.hasFocus()) return;
    const c = snapRef.current?.chats.find((x) => x.id === id);
    api.notify(c?.title ?? "Corral", body, id).catch(() => {});
  }, []);

  useEffect(() => {
    refresh().then((s) => {
      const u: Record<string, Usage> = {};
      for (const [pid, json] of Object.entries(s.usage ?? {})) {
        const p = parseUsage(json, 0);
        if (p) u[pid] = p;
      }
      setUsage(u);
    }).catch((e) => say(`Couldn't load Corral's state: ${e}. Try reopening the app.`));
    // This page may have loaded in the middle of things (macOS can end it when memory is low): the
    // chats ran on, so ask where they stand. What has been heard since then is newer.
    invoke("canvas_hide").catch(() => {});
    api.liveStates().then((all) => {
      const h: Record<string, Hooked> = {};
      for (const s of all ?? []) {
        if (s.asks.length && !asks.current.has(s.id)) {
          asks.current.set(s.id, s.asks.map((a) => { const what = askText(a.input, undefined); return { requestId: a.requestId, input: a.input, message: a.message + (what ? `: ${what}` : ""), detail: what }; }));
        }
        h[s.id] = { state: s.state, message: s.message, since: s.since };
      }
      setHooked((now) => ({ ...h, ...now }));
    }).catch(() => {});
    const subs = [
      onOutput((id, run, offset, data) => {
        T.onOutput(id, run, offset, data);
        const t = latin1.decode(data);
        if (/restart/i.test(t) && /restart to (apply|update)/i.test(t.replace(/\x1b\[[0-9;?]*[A-Za-z]/g, ""))) setUpdated((u) => (u.includes(id) ? u : [...u, id]));
      }),
      onExit((id, code) => {
        setExited((x) => ({ ...x, [id]: code }));
        setHooked((h) => {
          const n = { ...h };
          delete n[id];
          return n;
        });
        dropLive(id);
        T.onExit(id);
        refresh();
      }),
      // Words come in far faster than anyone reads: draw them a few times a second, not one by one.
      onDelta((id, text) => {
        words.current.set(id, (words.current.get(id) ?? "") + text);
        wordsTimer.current ||= window.setTimeout(() => {
          wordsTimer.current = 0;
          const all = [...words.current];
          words.current.clear();
          setLive((l) => all.reduce((n, [k, t]) => ({ ...n, [k]: (n[k] ?? "") + t }), l));
        }, 50);
      }),
      listen<{ id: string; text: string }>("chat-stream", (e) => {
        const { id, text } = e.payload;
        if (!text.includes('"can_use_tool"') && !text.includes('"corral_answer"')) return;
        try {
          const ev = JSON.parse(text);
          if (ev.type === "corral_answer") return answered(id, ev.request_id);
          if (ev.request?.subtype !== "can_use_tool") return;
          const name = ev.request?.display_name ?? ev.request?.tool_name ?? "a tool";
          const what = askText(ev.request?.input, ev.request?.description);
          const message = `Wants to use ${name}${what ? `: ${what}` : ""}`;
          const list = [...(asks.current.get(id) ?? []), { requestId: ev.request_id, input: ev.request?.input ?? {}, message, detail: what }];
          asks.current.set(id, list);
          setHooked((h) => ({ ...h, [id]: { state: "waiting", message: list[0].message, since: Date.now() } }));
          notifyIfAway(id, message);
        } catch {
          /* not JSON */
        }
      }),
      // The menu bar panel can also ask for a Settings page ("settings:<section>").
      onOpenChat((id) => {
        if (id.startsWith("settings:")) {
          setSettingsAt(id.slice(9));
          setSettings(true);
        } else openRef.current?.(id);
      }),
      onMenu((id) => commandRef.current?.(id)),
      onAgent((id, kind, message) => {
        const now = Date.now();
        if (kind === "idle") {
          asks.current.delete(id);
          dropLive(id);
          setHooked((h) => ({ ...h, [id]: { state: "idle", message: "", since: Date.now() } }));
          refreshSoon();
          return;
        }
        if (kind === "changed") {
          refreshSoon();
          return;
        }
        if (kind === "open") {
          say("Sign-in opened in a private window for this account");
          return;
        }
        // The core's autopilot did something (queued prompt sent, limit hit, continue…).
        if (kind === "auto") {
          say(message);
          refresh();
          return;
        }
        if (kind === "stop" || kind === "error") {
          asks.current.delete(id);
          // Model chats: the transcript on disk now has the full reply.
          setRevision((r) => ({ ...r, [id]: (r[id] ?? 0) + 1 }));
          dropLive(id);
          refresh();
        }
        if (kind === "error") {
          setHooked((h) => ({ ...h, [id]: { state: "idle", message: "", since: now } }));
          say(message || "The model returned an error");
          return;
        }
        if (kind === "working") {
          setLive((l) => (l[id] === undefined ? { ...l, [id]: "" } : l));
          refreshSoon();
          // A chat view's request is still open: this is the hook of that very call, a moment late.
          if (!asks.current.has(id)) setHooked((h) => ({ ...h, [id]: { state: "working", message: "", since: now } }));
        } else if (kind === "stop") {
          setHooked((h) => ({ ...h, [id]: { state: "idle", message: "", since: now } }));
          if ((activeRef.current !== id && !gridRef.current.includes(id)) || !document.hasFocus()) markAttention(id);
          notifyIfAway(id, "Finished · ready for you");
          speakReply(id, document.hasFocus() && (activeRef.current === id || gridRef.current.includes(id)));
          // Lots of changes this turn: offer the full-screen review.
          api
            .reviewCount(id)
            .then((n) => {
              const at = prefsRef.current.reviewAt;
              if (!at || n < at) return;
              if (prefsRef.current.reviewAuto && !reviewingRef.current) setReviewing(id);
              else {
                notifyIfAway(id, `${n} changes to review${keyLabel("fullreview") && ` · ${keyLabel("fullreview")}`}`);
                say(`${n} changes to review${keyLabel("fullreview") && ` · press ${keyLabel("fullreview")}`}`);
              }
            })
            .catch(() => {});
        } else if (kind === "notification") {
          if (isApproval(message)) {
            setHooked((h) => ({ ...h, [id]: { state: "waiting", message, since: now } }));
            notifyIfAway(id, message || "Needs your approval");
          } else {
            setHooked((h) => ({ ...h, [id]: { state: "idle", message: "", since: now } }));
          }
        }
      }),
      onUsage((pid, json) => {
        const p = parseUsage(json);
        // Every status line sends this; only a new number (or a minute gone by) is worth drawing.
        if (p) setUsage((u) => { const was = u[pid]; return was && p.at - was.at < 60_000 && JSON.stringify({ ...was, at: 0 }) === JSON.stringify({ ...p, at: 0 }) ? u : { ...u, [pid]: p }; });
      }),
    ];
    // Never fail silently: surface any uncaught error as a toast.
    const plain = (x: unknown) => `Something didn't work: ${String((x as Error)?.message ?? x).replace(/^(Uncaught )?(\w*Error: )?/, "")}`;
    // WebKit's note that a layout took two passes: not an error, and nothing to tell anyone.
    const onErr = (e: ErrorEvent) => { if (!/ResizeObserver loop/.test(e.message)) say(plain(e.message)); };
    const onRej = (e: PromiseRejectionEvent) => say(plain(e.reason));
    window.addEventListener("error", onErr);
    window.addEventListener("unhandledrejection", onRej);
    // Terminal activity (T.isWorking) is time-based, so status glyphs need a clock; once a second, and not while hidden.
    // Only while a chat process is running: an idle Corral shouldn't wake every second.
    // It draws only when a chat's glyph would change (or every 15 s, for times like "2m ago"), so pages stay smooth.
    let was = "", at = 0;
    const t = window.setInterval(() => {
      const ids = snapRef.current?.running ?? [];
      if (document.hidden || !ids.length) return;
      const is = ids.map((id) => `${id}${T.isWorking(id) ? 1 : 0}${T.lastTyped(id)}`).join();
      if (is === was && Date.now() - at < 15_000) return;
      was = is;
      at = Date.now();
      setTick((n) => n + 1);
    }, 1000);
    const onVis = () => !document.hidden && setTick((n) => n + 1);
    document.addEventListener("visibilitychange", onVis);
    const ro = new ResizeObserver(() => activeRef.current && T.fitNow(activeRef.current));
    if (stageRef.current) ro.observe(stageRef.current);
    return () => {
      subs.forEach((s) => s.then((f) => f()));
      window.removeEventListener("error", onErr);
      window.removeEventListener("unhandledrejection", onRej);
      clearInterval(t);
      document.removeEventListener("visibilitychange", onVis);
      ro.disconnect();
    };
  }, [refresh, refreshSoon, markAttention, notifyIfAway, say, answered, dropLive]);

  const running = useMemo(() => new Set(snap?.running ?? []), [snap]);
  const profiles = useMemo(() => sortProfiles(snap?.profiles ?? []), [snap]);
  const profileById = useMemo(() => new Map(profiles.map((p) => [p.id, p])), [profiles]);
  const ordered = useMemo(() => {
    const out: Chat[] = [];
    for (const p of profiles)
      out.push(...(snap?.chats ?? []).filter((c) => c.profileId === p.id).sort((a, b) => (a.order ?? 0) - (b.order ?? 0) || a.createdAt - b.createdAt));
    return out;
  }, [profiles, snap]);

  const streaming = useMemo(() => new Set([...(snap?.streaming ?? []), ...Object.keys(live)]), [snap, live]);
  /** Closing it would stop something. */
  const busy = (id: string) => running.has(id) || streaming.has(id) || (!!hooked[id] && hooked[id].state !== "idle");
  const isModel = (c: Chat) => profileById.get(c.profileId)?.agent === "chat";
  const isStructured = (c: Chat) => !!c.structured;
  /** Not a terminal: model chats and structured chats render as messages. */
  const isChatView = (c: Chat) => isModel(c) || isStructured(c);

  const statusOf = (c: Chat): Status => {
    if (isStructured(c)) {
      const h = hooked[c.id];
      if (h?.state === "waiting") return "waiting";
      if (h?.state === "working") return "working";
      return attention.has(c.id) ? "done" : "idle";
    }
    if (isModel(c)) {
      if (streaming.has(c.id)) return "working";
      return attention.has(c.id) ? "done" : "idle";
    }
    if (!running.has(c.id)) {
      const code = exited[c.id];
      return code != null && code !== 0 ? "error" : "stopped";
    }
    const h = hooked[c.id];
    if (h) {
      // Typing in the chat answers whatever it was waiting for.
      if (h.state === "waiting" && T.lastTyped(c.id) <= h.since) return "waiting";
      if (h.state === "working") return "working";
      return attention.has(c.id) ? "done" : "idle";
    }
    if (T.isWorking(c.id)) return "working";
    return attention.has(c.id) ? "done" : "idle";
  };

  // Chats without hooks (shell, gemini): output that stops while you're away earns a ✓.
  useEffect(() => {
    if (!snap) return;
    for (const id of snap.running) {
      if (hooked[id]) continue;
      const w = T.isWorking(id);
      if (wasWorking.current.get(id) && !w && id !== activeRef.current && !gridRef.current.includes(id)) markAttention(id);
      wasWorking.current.set(id, w);
    }
  });

  // Limit alerts: a notification at 80% and 95%, naming an account with room left.
  useEffect(() => {
    for (const a of limitAlerts(profiles, usage)) api.notify(a.title, a.body).catch(() => {});
  }, [profiles, usage]);

  // Tokens per Claude chat: refreshed when the list of chats or a turn changes.
  const turnKey = Object.entries(hooked).map(([id, h]) => `${id}:${h.state}`).join(",");
  useEffect(() => {
    const ids = (snap?.chats ?? []).filter((c) => !c.archived && c.hasConversation && profileById.get(c.profileId)?.agent === "claude").map((c) => c.id);
    if (!ids.length) return;
    const t = window.setTimeout(() => {
      api.chatTokens(ids).then(setTokens).catch(() => {});
      api.chatContext(ids).then(setContext).catch(() => {});
    }, 800);
    return () => window.clearTimeout(t);
  }, [snap, profileById, turnKey]);

  const waiting = ordered.filter((c) => statusOf(c) === "waiting");
  const toCheck = ordered.filter((c) => statusOf(c) === "done");
  useEffect(() => reportCurrentChat(active), [active]);
  const badge = waiting.length + toCheck.length;
  useEffect(() => {
    getCurrentWindow()
      .setBadgeCount(badge > 0 ? badge : undefined)
      .catch(() => {});
  }, [badge]);

  const openChat = useCallback(
    async (id: string, mode: "view" | "fresh" | "resume" = "view") => {
      wanted.current = id;
      setActiveWeb(null);
      setActive(id);
      setSettings(false);
      setBrainOpen(false);
      setNewsOpen(false);
      showPage(null);
      setPalette(null);
      setAttention((a) => {
        if (!a.has(id)) return a;
        const n = new Set(a);
        n.delete(id);
        return n;
      });
      const s0 = snapRef.current;
      const chat = s0?.chats.find((c) => c.id === id);
      if (chat && (chat.structured || s0?.profiles.find((p) => p.id === chat.profileId)?.agent === "chat")) {
        T.show(null); // model chats render in ChatView, not a terminal
        return;
      }
      const stage = stageRef.current;
      if (!stage) return;
      T.ensure(id, stage);
      await new Promise((r) => requestAnimationFrame(() => r(null)));
      if (wanted.current === id) T.show(id);
      const s = await api.state();
      if (s.running.includes(id)) {
        await T.hydrate(id);
      } else if (mode !== "view") {
        T.prepareStart(id);
        const { cols, rows } = T.fitNow(id);
        try {
          await api.startChat(id, cols, rows, mode === "resume");
          setExited((x) => {
            const n = { ...x };
            delete n[id];
            return n;
          });
        } catch (err) {
          say(String(err));
        }
      }
      await refresh();
      if (wanted.current === id) T.focus(id);
    },
    [refresh, say, showPage],
  );
  const midTurn = (id: string) => { const c = snap?.chats.find((x) => x.id === id); return !!c && ["working", "waiting"].includes(statusOf(c)); };
  /** Stop each updated chat that isn't in the middle of a turn and resume it, so the new CLI version loads with the conversation intact. */
  // Archived or deleted since: nothing to restart.
  useEffect(() => {
    if (!snap) return;
    const open = new Set(snap.chats.filter((c) => !c.archived).map((c) => c.id));
    setUpdated((u) => (u.every((id) => open.has(id)) ? u : u.filter((id) => open.has(id))));
  }, [snap]);
  const restartUpdated = useCallback(async () => {
    const ids = updated.filter((id) => !midTurn(id));
    if (!ids.length) return;
    setUpdated((u) => u.filter((id) => !ids.includes(id)));
    for (const id of ids) {
      const done = new Promise<void>((res) => {
        const un = listen<{ id: string }>("chat-exit", (e) => { if (e.payload.id === id) { un.then((f) => f()); res(); } });
        window.setTimeout(res, 4000);
      });
      try { await api.stop(id); } catch {}
      await done;
    }
    const last = ids.includes(active ?? "") ? active! : ids[ids.length - 1];
    for (const id of ids) if (id !== last) await openChat(id, "resume");
    await openChat(last, "resume");
    say(ids.length > 1 ? `Restarted ${ids.length} chats on the new version` : "Restarted on the new version");
  }, [updated, active, openChat, say, snap, hooked]);

  const openWeb = useCallback((profileId: string) => {
    wanted.current = null;
    setActive(null);
    setSettings(false);
    setBrainOpen(false);
    setNewsOpen(false);
    showPage(null);
    setPalette(null);
    T.show(null);
    setActiveWeb(profileId);
  }, [showPage]);

  // Something else has the screen: the chat behind it doesn't get its keys, and a native page doesn't cover it.
  const over = customize || snake || weekly || racing || !!replayOf || !!reviewing;
  const inFront = over || designOpen || boardOpen || brainOpen || newsOpen || welcome || !!ctx;
  // These open under the full-window pages, so those make way.
  useEffect(() => { if (settings || weekly || racing || replayOf || brainOpen || newsOpen) showPage(null); }, [settings, weekly, racing, replayOf, brainOpen, newsOpen, showPage]);

  // Its account was deleted (Settings can do that too).
  useEffect(() => { if (snap && activeWeb && !profileById.has(activeWeb)) setActiveWeb(null); }, [snap, activeWeb, profileById]);

  // The site is a native view on top of the page: keep it over the stage, and
  // out of the way whenever the palette or settings need the space.
  useEffect(() => {
    if (!activeWeb || palette || settings || inFront) {
      api.webHide().catch(() => {});
      return;
    }
    const place = () => {
      const r = wrapRef.current?.getBoundingClientRect();
      if (r) api.webShow(activeWeb, { x: r.left, y: r.top, w: r.width, h: r.height }).catch((e) => say(String(e)));
    };
    place();
    const ro = new ResizeObserver(place);
    if (wrapRef.current) ro.observe(wrapRef.current);
    window.addEventListener("resize", place);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [activeWeb, palette, settings, inFront, say]);

  const addWeb = useCallback(
    async (site: string) => {
      const label = snapRef.current?.sites.find((x) => x.id === site)?.label ?? site;
      try {
        const p = await api.addProfile({ name: label, group: "Web", agent: "web", color: "#6cc7d9", isolated: false, allowedFolders: [], provider: site });
        await refresh();
        openWeb(p.id);
        say(`${label} opened · sign in once and it stays signed in`);
      } catch (e) {
        say(String(e));
      }
    },
    [refresh, openWeb, say],
  );

  const archive = useCallback(
    async (id: string) => {
      try {
        const title = snapRef.current?.chats.find((c) => c.id === id)?.title ?? "Chat";
        const note = await api.archive(id);
        say(`${title} archived${note ? ` · ${note}` : ""} · restore it in Settings → Data`);
        T.dispose(id);
        if (wanted.current === id) wanted.current = null;
        if (activeRef.current === id) setActive(null);
      } catch (e) {
        say(String(e));
      }
      await refresh();
    },
    [refresh, say],
  );

  const startNew = useCallback(
    /** True once the chat is open. `route`: smart routing may pick another account. */
    async (p0: Profile, folder: string, worktree: boolean, model: string | null = null, structured = false, route = true, name: string | null = null): Promise<boolean> => {
      // A chat in a folder is named first. Sign-in, plain terminals and model chats aren't projects.
      if (!name && route && p0.agent !== "shell" && p0.agent !== "chat") {
        setNaming({ p: p0, folder, worktree, structured });
        setPalette("name");
        return false;
      }
      if (starting.current) return false;
      starting.current = true;
      try {
        const p = route ? await routeNewChat(p0, folder, model, profiles, say) : p0;
        const chat = await api.createChat(p.id, folder, worktree, model, name);
        if (structured) await api.makeStructured(chat.id);
        setNewFor(null);
        setPalette(null);
        await refresh();
        starting.current = false;
        await openChat(chat.id, structured ? "view" : "fresh");
        return true;
      } catch (err) {
        say(String(err));
        return false;
      } finally {
        starting.current = false;
      }
    },
    [openChat, refresh, say, profiles],
  );

  const pickNewFolder = useCallback(
    async (p: Profile, structured: boolean) => {
      try {
        setNaming({ p, folder: await api.newFolderPlace(p.id), worktree: false, structured });
        setPalette((now) => (now === "new" ? "newfolder" : now)); // closed while waiting: leave it closed
      } catch (e) {
        say(String(e));
      }
    },
    [say],
  );

  const picking = useRef(0);
  const pickProfile = useCallback(
    async (p: Profile) => {
      setNewFor(p);
      // An answer for an account you've since left must not fill this one's list.
      const mine = ++picking.current;
      setFolderRows([]);
      setFolders([]);
      setModels(null);
      if (p.agent === "ssh") return;
      try {
        if (p.agent === "chat") {
          const list = await api.models(p.provider ?? "openrouter");
          if (mine === picking.current) setModels(list);
        } else {
          const rows = await api.folderInfo(p.id);
          if (mine !== picking.current) return;
          // Already ordered: last used, then git projects, then by name.
          setFolderRows(rows);
          setFolders(rows.map((r) => r.path));
        }
      } catch (e) {
        if (mine !== picking.current) return;
        setModels([]);
        say(String(e));
      }
    },
    [say],
  );

  const signIn = useCallback(
    async (p: Profile) => {
      if (!(await startNew(p, p.allowedFolders[0] ?? "~", false, null, false, false))) return;
      // Claude and Codex ask on first start in a fresh login folder; others use /login.
      say(p.agent === "claude" || p.agent === "codex"
        ? "Follow the sign-in in this chat · it's saved for next time"
        : "Type /login in this chat to sign in · it's saved for next time");
    },
    [startNew, say],
  );
  // The same function for good, so Settings is only drawn again when something in it changed.
  const signInRef = useRef(signIn);
  signInRef.current = signIn;
  const onSignIn = useCallback((p: Profile) => void signInRef.current(p), []);
  /** The Terminal account, made the first time it's needed. */
  const terminalAccount = useCallback(
    async () => profiles.find((p) => p.agent === "shell") ?? (await api.addProfile({ name: "Terminal", group: "Terminal", agent: "shell", color: "#a1a1aa", isolated: false, allowedFolders: [] })),
    [profiles],
  );
  // Setup guide: run a command in a fresh Terminal chat once its shell is ready.
  const runInTerminal = useCallback(
    async (command: string) => {
      try {
        const sh = await terminalAccount();
        const chat = await api.createChat(sh.id, "~", false);
        await refresh();
        await openChat(chat.id, "fresh");
        for (let i = 0; i < 50 && (await api.buffer(chat.id)).end === 0; i++) await new Promise((r) => setTimeout(r, 200));
        await new Promise((r) => setTimeout(r, 400));
        await api.write(chat.id, command + "\r");
        say("Installing Claude Code · the setup guide comes back when it's done");
        for (let i = 0; i < 120; i++) {
          await new Promise((r) => setTimeout(r, 5000));
          await api.rescanAgents();
          if ((await refresh()).agentsFound?.claude) { setWelcome(true); return say("Claude Code is installed"); }
        }
      } catch (e) {
        say(String(e));
      }
    },
    [terminalAccount, refresh, openChat, say],
  );
  // ⌘T: a plain shell in the current chat's folder; adds the Terminal account the first time.
  const newTerminal = useCallback(async () => {
    try {
      const sh = await terminalAccount();
      const cwd = snap?.chats.find((c) => c.id === activeRef.current)?.cwd || "~";
      const chat = await api.createChat(sh.id, cwd, false);
      await refresh();
      await openChat(chat.id, "fresh");
    } catch (e) {
      say(String(e));
    }
  }, [terminalAccount, snap, refresh, openChat, say]);
  openRef.current = (id: string) => openChat(id);

  // Keep the visible terminals in sync with the active chat and the split partner.
  useEffect(() => {
    if (!active || activeWeb) return;
    requestAnimationFrame(() => T.show(active, grid));
  }, [active, grid, activeWeb, review]);
  useEffect(() => {
    const valid = grid.filter((g) => g !== active && snap?.chats.some((c) => c.id === g));
    if (valid.length !== grid.length) setGrid(valid);
  }, [grid, active, snap]);
  // Claude shows a clipboard hint when you come back with a screenshot; shells and other agents still need to know.
  T.onHidesFocus((id) => {
    const s = snapRef.current, c = s?.chats.find((x) => x.id === id);
    return s?.profiles.find((p) => p.id === c?.profileId)?.agent === "claude";
  });
  // ⌘-click a path in any chat to open it in your editor (a page or SVG opens here); click a web link to open it.
  T.onOpenLink((id, f) => {
    if (f.url) {
      const s = snapRef.current, c = s?.chats.find((x) => x.id === id);
      const p = s?.profiles.find((x) => x.id === c?.profileId);
      openLink(f.url, p, id).catch((e) => say(String(e)));
      return;
    }
    const cwd = snapRef.current?.chats.find((c) => c.id === id)?.cwd ?? "";
    if (f.path && isPage(f.path, f.line)) { openPageFile(id, f.path).catch((e) => say(String(e))); return; }
    if (f.path) api.openFile(cwd, f.path, f.line, f.col).then(say).catch((e) => say(String(e)));
  });
  // Click a pane in the grid to make it the active chat (it swaps places).
  T.onFocusChat((id) => {
    const prev = activeRef.current;
    if (prev && gridRef.current.includes(id)) {
      wanted.current = id;
      setActive(id);
      setGrid(gridRef.current.map((g) => (g === id ? prev : g)));
    }
  });

  const nextAttention = useCallback(() => {
    const pick = waiting.find((c) => c.id !== activeRef.current) ?? toCheck.find((c) => c.id !== activeRef.current);
    if (pick) openChat(pick.id);
    else say("Nothing needs you right now");
  }, [waiting, toCheck, openChat, say]);

  // Grid: the active chat plus up to 3 running terminal chats. Each ⌘⇧S adds
  // the next one; when none are left it closes the grid.
  const toggleSplit = () => {
    const cur = activeRef.current;
    if (!cur) return;
    const shown = new Set([cur, ...grid]);
    const next = [...ordered]
      .filter((c) => !isChatView(c) && !shown.has(c.id) && running.has(c.id))
      .sort((a, b) => b.lastActive - a.lastActive)[0];
    if (!next || grid.length >= 3) {
      if (grid.length) setGrid([]);
      else say("The grid adds running chats — start another chat first");
      return;
    }
    const stage = stageRef.current;
    if (stage) {
      T.ensure(next.id, stage);
      T.hydrate(next.id);
    }
    setGrid([...grid, next.id]);
    setAttention((at) => {
      if (!at.has(next.id)) return at;
      const n = new Set(at);
      n.delete(next.id);
      return n;
    });
  };

  const lastCmd = useRef({ id: "", at: 0 });
  commandRef.current = (id: string) => {
    if (recording.on) return;
    if (keys.off.includes(id)) return say(`${ACTIONS.find((a) => a.id === id)?.label} is off · Settings → Shortcuts`);
    const now = Date.now();
    if (lastCmd.current.id === id && now - lastCmd.current.at < 250) return;
    lastCmd.current = { id, at: now };
    if (id === "jump") { setNewFor(null); setPalette((p) => (p === "jump" ? null : "jump")); }
    else if (id === "new") { setNewFor(null); setPalette("new"); }
    else if (id === "settings") { setSettings((s) => !s); setPalette(null); }
    else if (id === "customize") { setPalette(null); setCustomize((c) => !c); }
    else if (id === "next") nextAttention();
    else if (id === "inbox") setPalette((p) => (p === "inbox" ? null : "inbox"));
    else if (id === "review") setReview((r) => !r);
    else if (id === "at") { if (!typeAt()) say("Open a chat first"); }
    else if (id === "fullreview") { if (activeRef.current) setReviewing(activeRef.current); }
    else if (id === "news") { setPalette(null); setSettings(false); setBrainOpen(false); showPage(null); setNewsOpen((n) => !n); }
    else if (id === "split") toggleSplit();
    else if (id === "board") { setPalette(null); showPage(boardOpen ? null : "board"); }
    else if (id === "agents" || id === "brain") {
      setPalette(null);
      const agents = id === "agents", there = brainOpen && !settings && !designOpen && !boardOpen && (tabNow === "agents") === agents;
      if (there) setBrainOpen(false); else openBrain(agents ? "agents" : tabNow === "agents" ? "live" : undefined);
    }
    else if (id === "design") { setPalette(null); showPage(designOpen ? null : "design"); }
    else if (id === "terminal") { setPalette(null); setSettings(false); newTerminal(); }
    else if (id === "home") { wanted.current = null; setActive(null); setActiveWeb(null); setSettings(false); setPalette(null); setBrainOpen(false); setNewsOpen(false); showPage(null); T.show(null); }
    else if (id === "archive") {
      // ⌘W closes what's in front first; the chat behind it stays.
      if (palette) { setPalette(null); setNewFor(null); return; }
      if (customize || snake) { closeCustomize(); closeSnake(); return; }
      if (reviewing) return say("Esc closes the review");
      if (designOpen || boardOpen) return showPage(null);
      if (weekly || racing || replayOf) { setWeekly(false); setRacing(false); setReplayOf(null); return; }
      if (settings || brainOpen || newsOpen) { setSettings(false); setBrainOpen(false); setNewsOpen(false); return; }
      const cur = activeRef.current;
      if (!cur) return;
      if (busy(cur)) {
        const arm = closeArm.current;
        if (arm && arm.id === cur && now - arm.at < 2500) { closeArm.current = null; archive(cur); }
        else { closeArm.current = { id: cur, at: now }; say("Still running · do that again to stop and archive"); }
      } else archive(cur);
    } else if (id.startsWith("go:")) {
      const c = ordered[Number(id.slice(3)) - 1];
      if (c) openChat(c.id);
    }
  };

  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if (recording.on || e.defaultPrevented || customizeRef.current || snakeRef.current) return;
      if (e.key === "Escape" && (palette || settings)) {
        e.preventDefault();
        setPalette(null);
        setNewFor(null);
        setSettings(false);
        if (activeRef.current) T.focus(activeRef.current);
        return;
      }
      const id = commandOf(e, keysRef.current);
      if (id === "close") return; // the app menu hides the window
      if (id) {
        e.preventDefault();
        commandRef.current?.(id);
      }
    };
    window.addEventListener("keydown", h, true);
    return () => window.removeEventListener("keydown", h, true);
  }, [palette, settings]);

  const activeChat = snap?.chats.find((c) => c.id === active) ?? null;
  const activeProfile = activeChat ? profileById.get(activeChat.profileId) : undefined;

  useEffect(() => {
    // Only stopped *terminal* chats resume on Enter; chat views own their Enter key.
    if (!activeChat || isChatView(activeChat) || running.has(activeChat.id) || palette || settings || inFront) return;
    const h = (e: KeyboardEvent) => {
      const at = e.target as HTMLElement;
      if (at.closest?.("input, textarea, select, button, a, [contenteditable]") && !at.closest(".term")) return;
      if (e.key === "Enter" && !e.metaKey && !renaming) {
        e.preventDefault();
        e.stopPropagation();
        openChat(activeChat.id, activeChat.hasConversation ? "resume" : "fresh");
      }
    };
    // Capture phase: the hidden terminal would otherwise swallow Enter.
    window.addEventListener("keydown", h, true);
    return () => window.removeEventListener("keydown", h, true);
  }, [activeChat, running, palette, settings, inFront, openChat, renaming]);

  // Menu bar text beside the icon: what it shows is set in Settings → Menu bar.
  const [tray, setTray] = useState(loadTray);
  useEffect(() => onTrayChange(setTray), []);
  const forecasts = useForecasts(usage);
  const turnCosts = useTurnCosts(tokens);
  useCacheClock(hooked);
  const trayText = clampTray(
    tray.title === "runsout" || tray.title === "timeleft"
      ? trayTitle(tray, profiles, usage, waiting.length, soonestRunOut(profiles, forecasts))
      : forecastTray(trayTitle(tray, profiles, usage, waiting.length), profiles, forecasts, tray.forecast),
  );
  useEffect(() => {
    api.tray(trayText).catch(() => {});
  }, [trayText]);

  const paletteProps = (): {
    title?: string;
    placeholder: string;
    items: PaletteItem[];
    extra?: (q: string) => PaletteItem | null;
    footer?: string;
    more?: (q: string) => Promise<PaletteItem[]>;
  } => {
    const found = snap?.agentsFound;
    const agentLabel = (id: string) => snap?.agents.find((a) => a.id === id)?.label ?? id;
    // One pick to start: your last few projects, on the account you last used there (routing may move it).
    function recentProjects(): PaletteItem[] {
      const last = new Map<string, Chat>();
      for (const c of snap?.chats ?? []) {
        const k = c.origin ?? c.cwd;
        const p = profileById.get(c.profileId);
        if (!k || !p || p.agent === "shell" || p.agent === "web" || p.agent === "chat") continue;
        const prev = last.get(k);
        if (!prev || c.lastActive > prev.lastActive) last.set(k, c);
      }
      return [...last.entries()]
        .sort((a, b) => b[1].lastActive - a[1].lastActive)
        .slice(0, 5)
        .map(([folder, c]) => {
          const p = profileById.get(c.profileId)!;
          return {
            id: "__proj:" + folder,
            label: folder.split("/").filter(Boolean).pop() ?? folder,
            hint: `${p.name} · used ${ago(c.lastActive)} · ⇧↵ chat view`,
            color: p.color,
            run: (alt: boolean, shift?: boolean) => startNew(p, folder, alt, null, !!shift && p.agent === "claude"),
          };
        });
    }
    if (palette === "name" && naming) {
      const { p, folder, worktree, structured } = naming;
      return {
        title: `New chat · ${p.name} · ${shortPath(folder, snap?.home ?? "")}`,
        placeholder: "What are you working on? A short title…",
        items: [],
        extra: (q) => (q.trim() ? { id: "__name", label: q.trim(), hint: worktree ? "open in a new git worktree" : "title of this session", run: () => startNew(p, folder, worktree, null, structured, true, q.trim()) } : null),
        footer: "↵ open   esc cancel   The folder keeps its name",
      };
    }
    if (palette === "newfolder" && naming) {
      const { p, folder: parent, structured } = naming;
      return {
        title: `New project · ${p.name} · in ${parent}`,
        placeholder: "Name this project or idea…",
        items: [],
        extra: (q) => (q.trim() ? {
          id: "__name", label: q.trim(), hint: `new folder in ${parent}`,
          run: async (alt: boolean) => {
            try {
              let at = parent;
              if (alt) {
                const { open } = await import("@tauri-apps/plugin-dialog");
                const picked = await open({ directory: true, multiple: false, title: `Where to put ${q.trim()}` }).catch(() => null);
                if (typeof picked !== "string") return;
                at = picked;
              }
              await startNew(p, await api.newFolder(p.id, at, q.trim()), false, null, structured, true, q.trim());
            } catch (e) {
              say(String(e));
            }
          },
        } : null),
        footer: "Type a name   ↵ make the folder and open   ⌥↵ put it somewhere else",
      };
    }
    if (palette === "new" && !newFor) {
      return {
        title: "New chat · project, template or account",
        placeholder: "A recent project, or which account?",
        items: [...(profiles.some((p) => p.agent !== "web" && p.agent !== "shell") ? [] : [{ id: "__addacct", label: "Add an account", hint: "Claude, Codex, a model key…", run: () => { setPalette(null); showPage(null); setSettingsAt("Accounts"); setSettings(true); } }]), ...recentProjects(), ...templateItems(wsDeps), ...profiles.map((p) => ({
          id: p.id,
          label: `${p.group} · ${p.name}`,
          hint:
            found?.[p.agent] === false
              ? `${agentLabel(p.agent)} not installed`
              : `${mark(p.agent)} ${agentLabel(p.agent)}${roomHint(p, profiles, usage)}`,
          color: p.color,
          disabled: found?.[p.agent] === false,
          run: () => (p.agent === "web" ? openWeb(p.id) : pickProfile(p)),
        }))],
      };
    }
    if (palette === "new" && newFor && newFor.agent === "chat") {
      const fav = /kimi|grok|deepseek|qwen|glm|gemini|gpt|claude|llama|gemma|mistral/i;
      return {
        title: `New chat · ${newFor.name} · model`,
        placeholder: models == null ? "Loading models…" : `Search ${models.length} models — try "kimi", "free"…`,
        items: (models ?? []).map((m) => ({
          id: m.id,
          label: m.name,
          hint: `${m.free ? "free · " : ""}${m.context ? `${Math.round(m.context / 1000)}k · ` : ""}${m.id}`,
          run: () => startNew(newFor, "", false, m.id),
        })).sort((a, b) => Number(fav.test(b.id)) - Number(fav.test(a.id))),
        extra: (q) =>
          q.includes("/") && !(models ?? []).some((m) => m.id === q.trim())
            ? { id: "__model", label: q.trim(), hint: "use this model id", run: () => startNew(newFor, "", false, q.trim()) }
            : null,
        footer: newFor.provider === "ollama" ? "Local models from Ollama" : `${providerName(newFor.provider)}${!newFor.provider || newFor.provider === "openrouter" ? " · free models are marked free" : ""}`,
      };
    }
    if (palette === "new" && newFor && newFor.agent === "ssh") {
      return {
        title: `New chat · ${newFor.name} · ${newFor.host} · remote folder`,
        placeholder: "Folder on the server, e.g. ~/app (empty = home)",
        items: [{ id: "__home", label: "~", hint: "home folder on the server", run: () => startNew(newFor, "~", false) }],
        extra: (q) => (q.trim() ? { id: "__remote", label: q.trim(), hint: "open on the server", run: () => startNew(newFor, q.trim(), false) } : null),
        footer: `Runs \`${newFor.remoteCommand ?? "claude"}\` over SSH`,
      };
    }
    if (palette === "new" && newFor) {
      return {
        title: `New chat · ${newFor.group} · ${newFor.name} · folder`,
        placeholder: "Project folder, or type a path…",
        items: [
          {
            id: "__browse",
            label: "Browse…",
            hint: "choose any folder",
            run: async (alt: boolean, shift?: boolean) => {
              const { open } = await import("@tauri-apps/plugin-dialog");
              const picked = await open({ directory: true, multiple: false, title: `Folder for ${newFor.name}` }).catch(() => null);
              if (typeof picked === "string") startNew(newFor, picked, alt, null, !!shift && newFor.agent === "claude");
            },
          },
          { id: "__newfolder", label: "New folder…", hint: "start a new project or idea", run: (_alt: boolean, shift?: boolean) => pickNewFolder(newFor, !!shift && newFor.agent === "claude") },
          ...folderRows.map((f) => ({
            id: f.path,
            label: f.name,
            hint: [
              f.lastUsed ? `used ${ago(f.lastUsed)}` : "",
              f.chats ? `${f.chats} chat${f.chats === 1 ? "" : "s"}` : "",
              f.git ? "git" : "",
              f.parent,
            ].filter(Boolean).join(" · "),
            run: (alt: boolean, shift?: boolean) => startNew(newFor, f.path, alt, null, !!shift && newFor.agent === "claude"),
          })),
        ],
        extra: (q) =>
          /^[~/]/.test(q.trim()) && !folders.includes(q.trim())
            ? { id: "__path", label: q.trim(), hint: "open path", run: (alt: boolean, shift?: boolean) => startNew(newFor, q.trim(), alt, null, !!shift && newFor.agent === "claude") }
            : null,
        footer: newFor.agent === "claude" ? "↵ terminal   ⇧↵ structured chat view   ⌥↵ new git worktree" : "↵ open here   ⌥↵ open in a new git worktree",
      };
    }
    // Artifacts and pages: what your chats made, or any link you paste.
    const claudes = profiles.filter((p) => p.agent === "claude");
    const fits = (url: string) => { const a = artifactAgent(url); return a ? profiles.filter((p) => p.agent === a) : []; };
    // Artifacts and designs go to the studio, the rest to a window; ⇧ swaps them.
    const toStudio = (a: Artifact, shift?: boolean) => {
      const f = studioFile(a);
      if (!f || inStudio(a) === !!shift) return false;
      setPalette(null);
      openInStudio(f);
      return true;
    };
    const openArtifact = (url: string, profileId: string, chatId?: string) => (alt: boolean) => {
      setPalette(null);
      (alt ? invoke("open_external", { url }) : api.artifactOpen(url, profileId, chatId)).catch((e) => say(String(e)));
    };
    const openPage = (a: Artifact) => (alt: boolean) => {
      setPalette(null);
      (alt ? api.openFile("", a.url).then(say) : api.pageOpen(a.chatId, a.url)).catch((e) => say(String(e)));
    };
    const pasted = (q: string): PaletteItem | null => {
      const url = q.trim();
      const p = fits(url).find((x) => x.id === activeChat?.profileId) ?? fits(url)[0];
      return p ? { id: "__artifact:" + p.id, label: "Open this artifact", hint: `as ${p.name}`, color: p.color, run: (alt: boolean) => { if (alt) return openArtifact(url, p.id)(alt); setPalette(null); openLink(url, p).catch((e) => say(String(e))); } } : null;
    };
    const pastedAs = (q: string): PaletteItem[] =>
      artifactAgent(q.trim()) ? fits(q.trim()).filter((p) => "__artifact:" + p.id !== pasted(q)?.id).map((p) => ({ id: "__artifact:" + p.id, label: `Open this artifact as ${p.name}`, color: p.color, run: openArtifact(q.trim(), p.id) })) : [];
    if (palette === "artifacts") {
      return {
        title: "Artifacts",
        placeholder: artifacts == null ? "Looking through your chats…" : artifacts.length ? "Search artifacts, or paste a link" : "None in your open chats yet · paste a link",
        items: [
          ...(artifacts ?? []).map((a) => ({ id: a.url, label: a.title, hint: [a.chat, profileById.get(a.profileId)?.name, a.model, a.file ? "file" : null, (a.screens ?? 0) > 1 ? `${a.screens} screens` : null, inStudio(a) ? "Design studio" : null].filter(Boolean).join(" · "), color: profileById.get(a.profileId)?.color, run: (alt: boolean, shift?: boolean) => { if (alt || !toStudio(a, shift)) (a.file ? openPage(a) : openArtifact(a.url, a.profileId, a.chatId))(alt); } })),
          ...claudes.map((p) => ({ id: "__gallery:" + p.id, label: `All of ${p.name}'s artifacts`, hint: "claude.ai/artifacts", color: p.color, run: openArtifact("https://claude.ai/artifacts", p.id) })),
        ],
        extra: pasted,
        more: async (q) => pastedAs(q),
        footer: "↵ open   ⇧↵ the other way: Design studio or a window   ⌥↵ browser or editor",
      };
    }
    const ws = wsPalette(wsDeps, palette, wsArg, autoFor ? snap?.chats.find((c) => c.id === autoFor) : undefined);
    if (ws) return ws;
    const auto = autoPalette(autoDeps, palette, autoFor ? snap?.chats.find((c) => c.id === autoFor) : undefined);
    if (auto) return auto;
    const hintKey = (id: string) => (keyLabel(id) ? keyLabel(id) + " · " : "");
    const items: PaletteItem[] = ([
      { id: "__new", label: "New chat", hint: keyLabel("new"), run: () => { setNewFor(null); setPalette("new"); } },
      { id: "__terminal", label: "New terminal", hint: hintKey("terminal") + "a shell in this chat's folder", run: () => { setPalette(null); newTerminal(); } },
      { id: "__settings", label: "Settings", hint: keyLabel("settings"), run: () => { setPalette(null); setSettings(true); } },
      { id: "__customize", label: "Customize look", hint: hintKey("customize") + "theme, font, sidebar, top bar", run: () => { setPalette(null); setSettings(false); setCustomize(true); } },
      { id: "__reviewall", label: "Review all changes", hint: "every chat with changes, one after another", run: () => { setPalette(null); reviewAll(); } },
      { id: "__news", label: "Model news", hint: "new models, posts on X from AI labs, Hugging Face and Hacker News", run: () => { setPalette(null); setSettings(false); setBrainOpen(false); setNewsOpen(true); } },
      { id: "__brain", label: "Brain", hint: hintKey("brain") + "which chat is on which file, saved agents, the map", run: () => { setPalette(null); openBrain("live"); } },
      { id: "__design", label: "Design studio", hint: "point at your page, get options to choose from · logos and icons", run: () => { setPalette(null); showPage("design"); } },
      ...(profiles.some((p) => !["shell", "ssh", "web", "chat"].includes(p.agent)) ? [{ id: "__artifacts", label: "Artifacts", hint: "pages your agents made, or paste a link", run: () => setPalette("artifacts") }] : []),
      { id: "__agents", label: "Agents", hint: hintKey("agents") + "saved agents, run now or on a schedule", run: () => { setPalette(null); openBrain("agents"); } },
      { id: "__board", label: "Task board", hint: hintKey("board") + "to do → running → review → done", run: () => { setPalette(null); showPage("board"); } },
      { id: "__race", label: "Compare agents", hint: "same task on 2–4 agents or models, keep the best result", run: () => { setPalette(null); setRacing(true); } },
      { id: "__weekly", label: "Your week", hint: "weekly report · your last 7 days", run: () => { setPalette(null); setWeekly(true); } },
      { id: "__inbox", label: "Inbox", hint: hintKey("inbox") + "needs you, paused, running on its own", run: () => setPalette("inbox") },
      { id: "__quick", label: "Quick start", hint: "pick a folder · Claude on the account with most room", run: () => { setPalette(null); quickStart(); } },
      ...(snap?.chats.some((c) => !c.archived && c.auto?.resumeAt)
        ? [{ id: "__contall", label: "Continue all paused chats", hint: "now, or on the account with most room", run: () => { setPalette(null); continueAll(); } }]
        : []),
      ...(activeChat?.hasConversation ? [{ id: "__replay", label: "Replay this chat", hint: activeChat.title, run: () => { setPalette(null); setReplayOf(activeChat); } }] : []),
      { id: "__away", label: "While you were away", hint: "what finished, failed or needs you", run: () => { setPalette(null); openAway(); } },
      { id: "__tour", label: "Corral tour", hint: "accounts, limits, autopilot", run: () => { setPalette(null); openTour(); } },
      { id: "__welcome", label: "Setup guide", hint: "install Claude Code, sign in", run: () => { setPalette(null); setSettings(false); setWelcome(true); } },
      { id: "__snake", label: "Snake", hint: "the Nokia classic · arrows to steer", run: () => { setPalette(null); setSettings(false); setSnake(true); } },
      { id: "__keys", label: "Change shortcuts", hint: "keys, menu bar icon, turn features off", run: () => { setPalette(null); showPage(null); setSettingsAt("Shortcuts"); setSettings(true); } },
    ] as PaletteItem[]).filter((i) => !keys.off.includes(i.id.slice(2)));
    if (activeChat) {
      items.push({ id: "__rename", label: `Rename “${activeChat.title}”`, run: () => { setPalette(null); setRenaming(activeChat.id); } });
      if (running.has(activeChat.id))
        items.push({ id: "__stop", label: `Stop “${activeChat.title}”`, run: () => { setPalette(null); api.stop(activeChat.id); } });
      items.push({ id: "__archive", label: `Archive “${activeChat.title}”`, hint: keyLabel("archive"), run: () => { setPalette(null); archive(activeChat.id); } });
    }
    // Saved agents: run in this chat's project (or the agent's own folder).
    for (const t of savedAgents) {
      const here = activeChat?.origin ?? activeChat?.cwd ?? null;
      const where = t.folder ?? here;
      items.push({
        id: "agent:" + t.id, label: `Run ${t.name}`, hint: `agent · ${where ? where.split("/").pop() : "pick a folder in Agents"}`,
        run: () => {
          setPalette(null);
          if (!where) { if (keys.off.includes("agents")) say("Open a chat in the project first, then run it"); else openBrain("agents"); return; }
          templates.use(t.id, t.folder ? null : where).then((c) => { say(`${t.name} started`); openChat(c.id); }).catch((e) => say(String(e)));
        },
      });
    }
    for (const w of profiles.filter((p) => p.agent === "web")) {
      items.push({ id: "web:" + w.id, label: w.name, hint: "web chat", color: w.color, run: () => openWeb(w.id) });
    }
    ordered.forEach((c, i) => {
      const p = profileById.get(c.profileId);
      items.push({
        id: c.id,
        label: c.title,
        hint: `${p?.group} · ${p?.name}${i < 9 && keyLabel("go") ? `  ${keyLabel("go").slice(0, -1)}${i + 1}` : ""}`,
        color: p?.color,
        run: () => openChat(c.id),
      });
    });
    items.push(...dashItems(snap?.chats ?? [], snap?.home ?? "").map((it) => ({ ...it, run: (alt: boolean, shift?: boolean) => { setPalette(null); it.run(alt, shift); } })));
    const more = async (q: string) => (artifactAgent(q.trim()) ? pastedAs(q) : searchItems(q, { snap, profileById, openChat, say }));
    return { placeholder: "Search chats and commands · / for slash commands", items, extra: pasted, more };
  };

  const groups = useMemo(() => {
    const m = new Map<string, Profile[]>();
    for (const p of profiles) {
      const k = SECTION[kindOf(p)] ?? p.agent;
      m.set(k, [...(m.get(k) ?? []), p]);
    }
    return [...m.entries()];
  }, [profiles]);

  const counts = { working: 0, waiting: waiting.length, done: toCheck.length, idle: 0 };
  for (const c of ordered) {
    const s = statusOf(c);
    if (s === "working") counts.working++;
    else if (s === "idle") counts.idle++;
  }
  /** The whole window is covered, so requests are drawn on top of it. */
  const pageOpen = over || designOpen || boardOpen || welcome;
  const barWaiting = waiting.filter((c) => c.id !== active || settings || pageOpen || brainOpen || newsOpen);
  /** What terminal chats are asking for, read from Corral's own list. */
  const [asking, setAsking] = useState<{ key: string; by: Record<string, string> }>({ key: "", by: {} });
  const askKey = waiting.map((c) => `${c.id}:${hooked[c.id]?.since ?? 0}`).join();
  useEffect(() => {
    if (!askKey) return;
    let live = true;
    const read = () => api.approvals().then((l) => { if (live) setAsking({ key: askKey, by: Object.fromEntries((l ?? []).map((a) => [a.chatId, blank(a.detail) ? "" : `${a.tool ? a.tool + ": " : ""}${a.detail}`])) }); }).catch(() => {});
    read();
    const again = window.setTimeout(read, 600); // the details can land just after the notice
    return () => { live = false; window.clearTimeout(again); };
  }, [askKey]);
  const askDetail = (c: Chat) => (c.structured ? asks.current.get(c.id)?.[0]?.detail : undefined) ?? (asking.key === askKey ? asking.by[c.id] : undefined) ?? ""; // never the words of an earlier request

  const webProfile = activeWeb ? profileById.get(activeWeb) : undefined;
  // Same Claude session, other view: terminal ⇄ chat.
  const switchView = async (c: Chat) => {
    try {
      await api.setView(c.id, !c.structured);
      T.dispose(c.id);
      await refresh();
      await openChat(c.id, c.structured ? (c.hasConversation ? "resume" : "fresh") : "view");
      say(c.structured ? "Switched to terminal" : "Switched to chat view");
    } catch (e) {
      say(String(e));
    }
  };

  // Same account, another folder: the folder picker, then a new chat there.
  const changeFolder = (c: Chat) => {
    const p = profileById.get(c.profileId);
    if (!p) return;
    setPalette("new");
    pickProfile(p);
  };
  const folderName = (path: string) => {
    const home = snap?.home ?? "";
    if (!path || path === "~" || path === home) return "home";
    return path.replace(/\/+$/, "").split("/").pop() || path;
  };

  // Answer a permission prompt: structured chats through the protocol, terminals by key ("1" yes, Esc no).
  const canAnswerAsk = (c: Chat) => profileById.get(c.profileId)?.agent === "claude" && (running.has(c.id) || (!!c.structured && asks.current.has(c.id)));
  const answerAsk = (c: Chat, yes: boolean) => {
    const ask = asks.current.get(c.id)?.[0];
    if (c.structured && ask) {
      api.structuredAnswer(c.id, ask.requestId, yes, ask.input).then(() => answered(c.id, ask.requestId)).catch((e) => say(String(e)));
      return;
    }
    api.write(c.id, yes ? "1" : "\x1b").catch((e) => say(String(e)));
    setHooked((h) => ({ ...h, [c.id]: { state: yes ? "working" : "idle", message: "", since: Date.now() } }));
  };

  // One click: pick a folder, start Claude there on the account with the most room.
  const quickStart = async () => {
    const p = roomiest(profiles, usage, "claude") ?? profiles.find((x) => x.agent === "claude");
    if (!p) return say("Add a Claude account first");
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ directory: true, multiple: false, title: `Folder · Claude on ${p.name}` }).catch(() => null);
    if (typeof picked === "string") startNew(p, picked, false);
  };

  const continueAll = () =>
    api
      .continueAll()
      .then((n) => {
        refresh();
        say(n ? `Continued ${n} chat${n > 1 ? "s" : ""}` : "None could continue yet: every account is still out");
      })
      .catch((e) => say(String(e)));

  const wsDeps: WsDeps = {
    templates: tpls,
    reloadTemplates: reloadTpls,
    profiles,
    folders: [...new Set((snap?.chats ?? []).filter((c) => !isModel(c)).sort((a, b) => b.lastActive - a.lastActive).map((c) => c.origin ?? c.cwd))],
    home: snap?.home ?? "",
    say,
    refresh,
    openChat,
    close: () => setPalette(null),
    open: (mode, arg) => { setWsArg(arg); setPalette(mode); },
    startNew: (p, folder, wt) => startNew(p, folder, wt),
  };
  const autoDeps: AutoDeps = {
    saveTemplate: (c) => { setAutoFor(c.id); setPalette("tplsave"); },
    snap,
    profiles,
    usage,
    running,
    isIdle: (id) => hooked[id]?.state === "idle",
    statusOf: (c) => statusOf(c),
    waitingMessage: (id) => hooked[id]?.message ?? "",
    refresh,
    say,
    openChat,
    openAuto: (id, mode) => {
      setAutoFor(id);
      setPalette(mode);
    },
    close: () => setPalette(null),
    answer: answerAsk,
    canAnswer: canAnswerAsk,
    asking: askDetail,
    openReview: (id) => setReviewing(id),
    showGrid: (ids) => {
      const stage = stageRef.current;
      for (const id of ids) if (stage) { T.ensure(id, stage); T.hydrate(id); }
      setGrid(ids);
    },
  };

  const slashDeps: SlashDeps = {
    chat: activeChat ?? undefined,
    profiles,
    snap,
    isIdle: (id) => hooked[id]?.state === "idle" || !running.has(id),
    say,
    refresh,
    close: () => setPalette(null),
    openAuto: (id, mode) => { setAutoFor(id); setPalette(mode); },
    openReview: (id) => setReviewing(id),
    reviewAll: () => reviewAll(),
    continueAll: () => continueAll(),
    openBoard: () => showPage("board"),
    openInbox: () => setPalette("inbox"),
    openReport: () => setWeekly(true),
    openReplay: (c) => setReplayOf(c),
    saveTemplate: (c) => { setAutoFor(c.id); setPalette("tplsave"); },
    selection: (id) => T.selection(id) || window.getSelection()?.toString() || "",
  };

  const openMenu = (e: React.MouseEvent, items: MenuItem[]) => {
    e.preventDefault();
    e.stopPropagation();
    // Open below a button (or at the pointer), kept on screen using the real row height.
    const el = e.currentTarget as HTMLElement | null;
    const r = el && e.type !== "contextmenu" ? el.getBoundingClientRect() : null;
    const h = items.reduce((t, it) => t + (it === "sep" ? 9 : 27), 12);
    const y0 = r ? r.bottom + 4 : e.clientY;
    const y = y0 + h > window.innerHeight - 8 ? Math.max(8, (r ? r.top - 4 : e.clientY) - h) : y0;
    setCtx({ x: Math.max(8, Math.min(r ? r.right - 240 : e.clientX, window.innerWidth - 260)), y, items });
  };
  /** Right-click on the top bar: how much it shows. */
  const barMenu = (): MenuItem[] => [
    ...TOP_SETS.map((s) => ({ label: `${topSet(prefs) === s.id ? "✓ " : ""}${s.label} top bar`, run: () => savePrefs({ ...loadPrefs(), ...s.p }) })),
    "sep",
    { label: "Choose what's in it…", run: () => window.dispatchEvent(new CustomEvent("corral-customize", { detail: "topbar" })) },
  ];
  /** The header's "…": everything about this chat, so a simple bar never takes a feature away. */
  const headMenu = (c: Chat, p: Profile): MenuItem[] => {
    const claude = p.agent === "claude";
    const x = context[c.id];
    const t = tokens[c.id];
    const facts = [
      x ? `Context ${Math.min(100, Math.round((100 * x.used) / x.window))}% full` : "",
      t ? `≈${dollars(cost(t))} at API prices` : "",
    ].filter(Boolean).join(" · ");
    const say1 = (text: string) => { send(c.id, text).catch((e) => say(String(e))); T.focus(c.id); };
    return [
      ...(facts ? [{ label: facts, run: () => {}, note: true }] : []),
      ...(claude ? [
        { label: "Model and permissions…", run: () => window.dispatchEvent(new CustomEvent("corral-model", { detail: c.id })) },
        { label: c.structured ? "Show as terminal" : "Show as chat", run: () => switchView(c) },
      ] : []),
      ...(isModel(c) ? [] : [
        { label: review ? "Hide changes" : "Show changes", run: () => commandRef.current?.("review") },
        { label: "Add a pane to the grid", run: () => commandRef.current?.("split") },
      ]),
      ...(claude || p.agent === "codex" ? [{ label: "Undo a turn…", run: () => window.dispatchEvent(new CustomEvent("corral-undo", { detail: c.id })) }] : []),
      ...(claude && !c.structured && running.has(c.id) && hooked[c.id]?.state === "idle"
        ? ["sep" as const, ...NEXT_STEPS.map((s) => ({ label: `Tell it: ${s.label}`, run: () => say1(s.text) }))]
        : []),
      ...(AUTO_AGENTS.has(p.agent) ? ["sep" as const, ...autoMenu(autoDeps, c, p.agent).filter((i) => i !== "sep")] : []),
      "sep",
      { label: "Simplify or change this bar…", run: () => window.dispatchEvent(new CustomEvent("corral-customize", { detail: "topbar" })) },
    ];
  };
  const chatMenu = (c: Chat): MenuItem[] => {
    const live = running.has(c.id) || streaming.has(c.id);
    return [
      { label: "Open", run: () => openChat(c.id) },
      { label: "Rename", run: () => setRenaming(c.id) },
      ...(isModel(c) ? [] : [{ label: "Change folder…", run: () => changeFolder(c) }]),
      ...(AUTO_AGENTS.has(profileById.get(c.profileId)?.agent ?? "") ? autoMenu(autoDeps, c, profileById.get(c.profileId)!.agent) : []),
      ...crossReviewMenu(c, profileById.get(c.profileId)?.agent ?? "", say),
      ...(profileById.get(c.profileId)?.agent === "claude"
        ? [{ label: c.structured ? "Show as terminal" : "Show as chat", run: () => switchView(c) }, ...(c.hasConversation ? [{ label: "Replay session", run: () => setReplayOf(c) }] : [])]
        : []),
      ...(live ? [{ label: "Stop", run: () => (c.structured ? api.structuredStop(c.id) : isModel(c) ? api.cancel(c.id) : api.stop(c.id)) }] : []),
      "sep",
      { label: "Archive", run: () => archive(c.id) },
      {
        label: "Delete chat",
        danger: true,
        confirm: "Delete chat and its history?",
        run: async () => {
          try {
            const note = await api.deleteChat(c.id);
            say(note ? `Chat deleted · ${note}` : "Chat deleted");
            T.dispose(c.id);
            if (wanted.current === c.id) wanted.current = null;
            if (activeRef.current === c.id) setActive(null);
          } catch (e) {
            say(String(e));
          }
          await refresh();
        },
      },
    ];
  };
  const accountMenu = (p: Profile): MenuItem[] => [
    ...(p.agent === "web" ? [{ label: "Open", run: () => openWeb(p.id) }] : [{ label: "New chat…", run: () => { setPalette("new"); pickProfile(p); } }]),
    ...(p.agent !== "web" && p.agent !== "chat" && p.agent !== "shell" ? [{ label: "Sign in", run: () => signIn(p) }] : []),
    { label: "Edit in Settings", run: () => { setSettingsAt("Accounts"); setSettings(true); } },
    ...(ordered.some((c) => c.profileId === p.id)
      ? [{
          label: "Close all chats",
          confirm: `Close all ${p.name} chats?`,
          run: async () => {
            for (const c of ordered.filter((c) => c.profileId === p.id)) await archive(c.id);
          },
        }]
      : []),
    "sep",
    {
      label: "Delete account",
      danger: true,
      confirm: `Delete ${p.name} and its chats?`,
      run: async () => {
        try {
          if (p.agent === "web") await api.webClose(p.id);
          await api.deleteProfile(p.id);
          if (activeWeb === p.id) setActiveWeb(null);
          say(`${p.name} deleted`);
          await refresh();
        } catch (e) {
          say(String(e));
        }
      },
    },
  ];

  // Sidebar ×: a running chat needs a second click, like ⌘W.
  const closeRow = (c: Chat) => {
    if (busy(c.id)) {
      const arm = closeArm.current;
      if (!arm || arm.id !== c.id || Date.now() - arm.at > 2500) {
        closeArm.current = { id: c.id, at: Date.now() };
        say("Still running · click × again to stop and archive");
        return;
      }
      closeArm.current = null;
    }
    archive(c.id);
  };

  return (
    <div className="app">
      <Guard name="Sidebar"><Sidebar
        snap={snap}
        groups={groups}
        ordered={ordered}
        active={active}
        activeWeb={activeWeb}
        settings={settings}
        renaming={renaming}
        hooked={hooked}
        running={running}
        profileById={profileById}
        statusOf={statusOf}
        folderName={folderName}
        accountMenu={(p) => (e) => openMenu(e, accountMenu(p))}
        chatMenu={(c) => (e) => openMenu(e, chatMenu(c))}
        onOpenWeb={openWeb}
        onOpenChat={(id) => openChat(id)}
        onNewFor={(p) => { setPalette("new"); pickProfile(p); }}
        onNew={() => { setNewFor(null); setPalette("new"); }}
        page={designOpen ? "design" : boardOpen ? "board" : null}
        onToggleSettings={() => { const covered = boardOpen; showPage(null); setNewsOpen(false); setBrainOpen(false); setSettings((s) => covered || !s); }}
        onRename={setRenaming}
        onRenamed={(c, v) => api.rename(c.id, v).then(refresh).catch((x) => say(String(x)))}
        onChangeFolder={changeFolder}
        onCloseChat={closeRow}
        closeTitle={(c) => (running.has(c.id) || streaming.has(c.id) ? "Still running · click again to stop and archive" : "Close chat (archive)")}
        onReordered={refresh}
        modelOf={(id) => context[id]?.model}
        onNewHere={(f) => { setWsArg(f); setPalette("newhere"); }}
        onOpenBoard={keys.off.includes("board") ? undefined : () => showPage(boardOpen ? null : "board")}
        onOpenDesign={keys.off.includes("design") ? undefined : () => showPage("design")}
        onOpenBrain={brainTabs.length ? () => (brainOpen && !boardOpen && !settings ? setBrainOpen(false) : openBrain()) : undefined}
        onOpenNews={keys.off.includes("news") ? undefined : () => { const covered = boardOpen; showPage(null); setSettings(false); setBrainOpen(false); setNewsOpen((b) => covered || !b); }}
        newsOpen={newsOpen}
        newsCount={newsCount}
        brainOpen={brainOpen}
      /></Guard>

      <main className="main">
        <Tour ready={!!snap && !welcome} />
        <ErrorReport />
        {snap && <Intro agents={snap.agents.filter((a) => a.installed && a.id !== "shell" && a.id !== "chat").map((a) => a.id)} enabled={prefs.motion} />}
        <header className="bar" data-tauri-drag-region onContextMenu={(e) => openMenu(e, barMenu())}>
          {settings ? (
            <><span className="t" data-tauri-drag-region>Settings</span><span className="grow" data-tauri-drag-region /></>
          ) : newsOpen || brainOpen ? (
            <><span className="t" data-tauri-drag-region>{newsOpen ? "Model news" : "Brain"}</span><span className="grow" data-tauri-drag-region /></>
          ) : webProfile ? (
            <>
              <PixelLogo id={logoFor(webProfile)} color={webProfile.color || undefined} size={13} />
              <span className="t" data-tauri-drag-region>{webProfile.name}</span>
              <span className="dim" data-tauri-drag-region>web · {webProfile.group}</span>
              <span className="grow" data-tauri-drag-region />
              <span className="webnav">
                <button title="Back" onClick={() => api.webNav(webProfile.id, "back")}>←</button>
                <button title="Forward" onClick={() => api.webNav(webProfile.id, "forward")}>→</button>
                <button title="Reload" onClick={() => api.webNav(webProfile.id, "reload")}>↻</button>
                <button title="Home" onClick={() => api.webNav(webProfile.id, "home")}>⌂</button>
              </span>
            </>
          ) : activeChat && activeProfile ? (
              <Guard key={"head:" + activeChat.id} name="Chat header"><ChatHeader
                say={say}
                onChanged={refresh}
                snap={snap}
                chat={activeChat}
                profile={activeProfile}
                home={snap?.home ?? ""}
                isRunning={running.has(activeChat.id)}
                isIdle={hooked[activeChat.id]?.state === "idle"}
                isModel={isModel(activeChat)}
                tokens={tokens[activeChat.id]}
                context={context[activeChat.id]}
                split={!!split}
                review={review}
                onSwitchView={() => switchView(activeChat)}
                onNextStep={(text) => { send(activeChat.id, text).catch((e) => say(String(e))); T.focus(activeChat.id); }}
                onStopRun={() => api.stopRun(activeChat.id).then(refresh).catch((e) => say(String(e)))}
                onAutoMenu={(e) => openMenu(e, autoMenu(autoDeps, activeChat, activeProfile.agent).filter((x) => x !== "sep"))}
                onMore={(e) => openMenu(e, headMenu(activeChat, activeProfile))}
                hide={prefs.topHide}
                quiet={prefs.topQuiet}
                onCommand={(id) => commandRef.current?.(id)}
              /></Guard>
          ) : (
            <><span className="t" data-tauri-drag-region>Home</span><span className="grow" data-tauri-drag-region /></>
          )}
          {snap && (
            <TopBar
              snap={snap}
              profiles={profiles}
              usage={usage}
              working={counts.working}
              needYou={waiting.length + toCheck.length}
              paused={snap.chats.filter((c) => !c.archived && c.auto?.resumeAt).length}
              onHome={() => commandRef.current?.("home")}
              onInbox={() => commandRef.current?.("inbox")}
              onSearch={() => commandRef.current?.("jump")}
              onNext={() => commandRef.current?.("next")}
              hide={prefs.topHide}
              quiet={prefs.topQuiet}
            />
          )}
        </header>

        {!settings && !newsOpen && !brainOpen && activeChat && activeProfile && !isModel(activeChat) && (
          <SmartsBar
            key={"SmartsBar:" + activeChat.id}
            chat={activeChat}
            profile={activeProfile}
            profiles={profiles}
            turn={turnCosts[activeChat.id]}
            context={context[activeChat.id]}
            forecast={forecasts[activeChat.profileId]}
            idle={hooked[activeChat.id]?.state === "idle"}
            send={(text) => { send(activeChat.id, text).catch((e) => say(String(e))); T.focus(activeChat.id); }}
            openChat={openChat}
            refresh={refresh}
            say={say}
            brief={prefs.topHide.includes("turn")}
          />
        )}
        <div className="stage-wrap" ref={wrapRef}>
          {/* Not under a page that covers it: it would go on drawing for nobody. */}
          {!settings && !activeWeb && !brainOpen && !newsOpen && !designOpen && !boardOpen && <Backdrop prefs={prefs} />}
          <div
            ref={stageRef}
            className={"stage" + (grid.length ? " split" : "")}
            style={{
              visibility: settings || !activeChat || (activeChat && isChatView(activeChat)) ? "hidden" : "visible",
              right: review && activeChat && !isChatView(activeChat) && !settings ? 380 : 0,
            }}
          />
          {designOpen && createPortal(
            <Guard name="Design studio" onClose={() => setDesignOpen(false)}><DesignStudio folders={wsDeps.folders} profiles={profiles} chats={snap?.chats ?? []} chat={activeChat} covered={!!palette || over || !!ctx} openChat={(id) => { setDesignOpen(false); openChat(id); }} say={say} onClose={() => setDesignOpen(false)} /></Guard>,
            document.body,
          )}
          {boardOpen && !reviewing && createPortal(
            <Guard name="Task board" onClose={() => setBoardOpen(false)}><TaskBoard
              chats={snap?.chats ?? []}
              folders={wsDeps.folders}
              say={say}
              covered={!!palette || over || !!ctx}
              onClose={() => setBoardOpen(false)}
              onReview={(id) => setReviewing(id)}
              onOpenChat={(id) => { setBoardOpen(false); openChat(id); }}
            /></Guard>,
            document.body,
          )}
          {reviewing && createPortal(
            <Guard key={reviewing} name="Review" onClose={nextReview}><ReviewMode
              chatId={reviewing}
              title={snap?.chats.find((c) => c.id === reviewing)?.title}
              api={api}
              queue={{ at: queueSize - reviewQueue.length + 1, of: queueSize }}
              notes={reviewNotes?.findings}
              onClose={nextReview}
              onRedo={(text) => {
                const id = reviewing;
                const idle = hooked[id]?.state === "idle" && running.has(id);
                return (idle ? api.sendPrompt(id, text) : api.queuePrompt(id, text))
                  .then(() => { say(idle ? "Sent your redo notes to the agent" : "Redo notes queued for when the agent is free"); refresh(); });
              }}
              onComments={(list) => {
                const id = reviewing;
                const idle = hooked[id]?.state === "idle" && running.has(id);
                return prflowApi.sendComments(id, list, !idle)
                  .then(() => { say(idle ? "Sent your review comments to the agent" : "Review comments queued for when the agent is free"); refresh(); });
              }}
              onApplied={(r) => {
                say(`Kept ${r.kept}, reverted ${r.reverted}${r.untouched ? `, ${r.untouched} left as is` : ""}`);
                refresh();
              }}
            /></Guard>,
            // At the top of the page, above the sidebar and header.
            document.body,
          )}
          {review && !settings && activeChat && !isModel(activeChat) && (
            <Guard key={"ChangesPanel:" + activeChat.id} name="Changes" onClose={() => setReview(false)}><ChangesPanel
              chat={activeChat}
              revision={revision[activeChat.id] ?? 0}
              busy={statusOf(activeChat) === "working" || statusOf(activeChat) === "waiting"}
              onToast={say}
              onClose={() => setReview(false)}
            /></Guard>
          )}
          {!settings && activeChat && activeProfile && isStructured(activeChat) && (
            <Guard key={"StructuredView:" + activeChat.id} name="This chat"><StructuredView
              chat={activeChat}
              profile={activeProfile}
              working={hooked[activeChat.id]?.state === "working"}
              onError={say}
              onChanged={refresh}
            /></Guard>
          )}
          {!settings && activeChat && activeProfile && isModel(activeChat) && (
            <Guard key={"ChatView:" + activeChat.id} name="This chat"><ChatView
              chat={activeChat}
              profile={activeProfile}
              streaming={streaming.has(activeChat.id)}
              live={live[activeChat.id] ?? ""}
              revision={revision[activeChat.id] ?? 0}
              onError={say}
            /></Guard>
          )}
          {!settings && !activeChat && !activeWeb && snap && (
            <Guard name="Home"><Home
              hide={prefs.homeHide}
              snap={snap}
              profiles={profiles}
              usage={usage}
              needYou={[...waiting, ...toCheck]}
              working={ordered.filter((c) => statusOf(c) === "working").length}
              recent={[...ordered].sort((a, b) => b.lastActive - a.lastActive).slice(0, 6)}
              statusOf={statusOf}
              onQuickStart={quickStart}
              paused={(snap?.chats ?? []).filter((c) => !c.archived && c.auto?.resumeAt).length}
              onContinueAll={continueAll}
              onTasks={() => showPage("board")}
              onNew={(p) => (p.agent === "web" ? openWeb(p.id) : (setPalette("new"), pickProfile(p)))}
              onOpen={(c) => openChat(c.id)}
              onWeekly={() => setWeekly(true)}
              onAddWeb={addWeb}
              onSettings={(sec) => { setSettingsAt(sec); setSettings(true); }}
            /></Guard>
          )}
          {!settings && activeChat && !isChatView(activeChat) && !running.has(activeChat.id) && (
            <div className="overlay">
              <div className="ov">
                <div className="ov-t">{statusOf(activeChat) === "error" ? "Exited with an error" : activeChat.startedOnce ? "Stopped" : "Ready"}</div>
                <div className="ov-b">
                  {activeChat.hasConversation && snap?.agents.find((a) => a.id === activeProfile?.agent)?.resumable ? (
                    <>
                      <button className="btn primary" onClick={() => openChat(activeChat.id, "resume")}>Resume <kbd>↵</kbd></button>
                      <button className="btn" onClick={() => openChat(activeChat.id, "fresh")}>New session</button>
                    </>
                  ) : (
                    <button className="btn primary" onClick={() => openChat(activeChat.id, "fresh")}>Start <kbd>↵</kbd></button>
                  )}
                </div>
              </div>
            </div>
          )}
          {newsOpen && !settings && <Guard name="Model news" onClose={() => setNewsOpen(false)}><NewsView onClose={() => setNewsOpen(false)} /></Guard>}
          {brainOpen && snap && !settings && (
            <Guard name="Brain" onClose={() => setBrainOpen(false)}><BrainPage
              tab={tabNow} tabs={brainTabs} onTab={setBrainTab}
              snap={snap} statusOf={statusOf}
              agents={[...new Set(profiles.map((p) => p.agent).filter((a) => a !== "web" && a !== "chat" && a !== "shell" && a !== "ssh"))]}
              accounts={profiles.filter((p) => !["web", "chat", "shell"].includes(p.agent)).map((p) => ({ id: p.id, name: p.name, agent: p.agent }))}
              folders={wsDeps.folders}
              covered={!!palette || over || !!ctx || designOpen || boardOpen}
              onOpenChat={(id) => { setBrainOpen(false); openChat(id); }}
              onNew={() => { setNewFor(null); setPalette("new"); }}
              onClose={() => setBrainOpen(false)}
              say={say}
            /></Guard>
          )}
          {settings && snap && (
            <Guard name="Settings" onClose={() => setSettings(false)}><Settings snap={snap} usage={usage} onChange={refresh} onSignIn={onSignIn} onError={say} initial={settingsAt} /></Guard>
          )}
          {welcome && snap && !settings && (
            <Guard name="Welcome" onClose={() => setWelcome(false)}><Welcome
              snap={snap}
              profiles={profiles}
              onInstall={(cmd) => { setWelcome(false); runInTerminal(cmd); }}
              onSignIn={(p) => { setWelcome(false); signIn(p); }}
              onAddAccount={() => { setSettingsAt("Accounts"); setSettings(true); }}
              onRefresh={refresh}
              onDone={() => { markWelcomed(); setWelcome(false); }}
            /></Guard>
          )}
        </div>

        {(snap?.restorable.length ?? 0) > 0 && (
          <div className="approve">
            <div className="ap">
              <span className="s-waiting">↻</span>
              <span className="ap-t">Corral closed unexpectedly</span>
              <span className="ap-m">{snap!.restorable.length} chat{snap!.restorable.length > 1 ? "s were" : " was"} running</span>
              <button
                className="ap-b yes"
                onClick={async () => {
                  const ids = [...snap!.restorable];
                  await api.clearRestorable();
                  for (const id of ids) {
                    const c = snap!.chats.find((x) => x.id === id);
                    if (c && !isChatView(c)) await openChat(id, c.hasConversation ? "resume" : "fresh");
                  }
                  refresh();
                }}
              >
                Restore
              </button>
              <button className="ap-b" onClick={() => api.clearRestorable().then(refresh)}>Dismiss</button>
            </div>
          </div>
        )}
        {barWaiting.length > 0 && ((bar: JSX.Element) => (pageOpen ? createPortal(bar, document.body) : bar))(
          <div className={"approve" + (pageOpen ? " over" : "")} role="alert">
            {barWaiting.slice(0, 3).map((c) => {
              const p = profileById.get(c.profileId);
              // Claude's permission prompt: "1" = Yes, Esc = No. Other agents: open the chat.
              const canAnswer = canAnswerAsk(c);
              const answer = (yes: boolean) => answerAsk(c, yes);
              const what = askDetail(c);
              return (
                <div key={c.id} className="ap">
                  {p && <PixelLogo id={logoFor(p)} color={p.color || undefined} size={12} />}
                  <button className="ap-t" onClick={() => openChat(c.id)}>{c.title}</button>
                  <span className="ap-m" title={what || undefined}>{what || hooked[c.id]?.message || "Needs your approval"}</span>
                  {canAnswer && (
                    <>
                      {what && <button className="ap-b yes" onClick={() => answer(true)}>Allow</button>}
                      {what && !c.structured && (
                        <button
                          className="ap-b"
                          title="Yes, and don't ask again (Claude's option 2)"
                          onClick={() => {
                            api.write(c.id, "2").catch((e) => say(String(e)));
                            setHooked((h) => ({ ...h, [c.id]: { state: "working", message: "", since: Date.now() } }));
                          }}
                        >
                          Always
                        </button>
                      )}
                      <button className="ap-b" onClick={() => answer(false)}>Deny</button>
                    </>
                  )}
                  <button className="ap-b" onClick={() => openChat(c.id)}>Open{keyLabel("next") && <> <kbd>{keyLabel("next")}</kbd></>}</button>
                </div>
              );
            })}
            {barWaiting.length > 3 && <button className="ap ap-more" onClick={() => setPalette("inbox")}>{barWaiting.length - 3} more in the Inbox</button>}
          </div>,
        )}

        {prefs.statusLine && <footer className="status">
          <span className={counts.working ? "s-working" : ""}>{counts.working} working</span>
          <span className={counts.waiting ? "s-waiting" : ""}>{counts.waiting} waiting</span>
          <span className={counts.done ? "s-done" : ""}>{counts.done} to check</span>
          <span>{counts.idle} idle</span>
          <span className="spacer" />
          <span className="dim">{[["jump", "jump"], ["new", "new"], ["next", "next"], ["archive", "archive"]].filter(([id]) => keyLabel(id)).map(([id, w]) => `${keyLabel(id)} ${w}`).join(" · ")}</span>
        </footer>}
      </main>

      <InputLayer onToast={say} />
      {customize && <Guard name="Customize" onClose={closeCustomize}><Customize start={customizeAt} onClose={closeCustomize} /></Guard>}
      {snake && <Guard name="Snake" onClose={closeSnake}><Snake onClose={closeSnake} /></Guard>}
      {palette && (
        <Palette
          key={palette + (newFor?.id ?? "")}
          {...paletteProps()}
          slash={palette === "jump" ? (q) => slashItems(q, userCmds, !!activeChat, (n, a, u) => runSlash(slashDeps, n, a, u)) : undefined}
          onClose={() => {
            setPalette(null);
            setNewFor(null);
            setNaming(null);
            if (activeRef.current) T.focus(activeRef.current);
          }}
        />
      )}
      {ctx && (
        <div className="ctx-scrim" onMouseDown={() => setCtx(null)} onContextMenu={(e) => { e.preventDefault(); setCtx(null); }}>
          <div className="ctx" role="menu" ref={menuRef} tabIndex={-1} onKeyDown={menuKeys} style={{ left: ctx.x, top: ctx.y }} onMouseDown={(e) => e.stopPropagation()}>
            {ctx.items.map((it, i) =>
              it === "sep" ? (
                <div key={i} className="ctx-sep" role="separator" />
              ) : it.note ? (
                <div key={i} className="ctx-note">{it.label}</div>
              ) : (
                <button
                  key={i}
                  role="menuitem"
                  tabIndex={-1}
                  className={"ctx-i" + (it.danger ? " danger" : "") + (ctx.armed === i ? " armed" : "")}
                  onClick={() => {
                    if (it.confirm && ctx.armed !== i) {
                      setCtx({ ...ctx, armed: i });
                      return;
                    }
                    setCtx(null);
                    it.run();
                  }}
                >
                  {ctx.armed === i ? it.confirm : it.label}
                </button>
              ),
            )}
          </div>
        </div>
      )}
      {weekly && <Guard name="Your week" onClose={() => setWeekly(false)}><WeeklyReport onClose={() => setWeekly(false)} onToast={say} /></Guard>}
      {racing && snap && <Guard name="Compare" onClose={() => setRacing(false)}><RacePanel snap={snap} folder={activeChat?.origin ?? activeChat?.cwd} onClose={() => setRacing(false)} onToast={say} onOpen={openChat} /></Guard>}
      {replayOf && <Guard name="Replay" onClose={() => setReplayOf(null)}><Replay chat={replayOf} onClose={() => setReplayOf(null)} /></Guard>}
      {snap && <PrWatch chats={snap.chats} />}
      <AwayCard hidden={welcome} onOpenChat={(id) => { openChat(id); }} />
      {updated.length > 0 && (
        <div className="upd-bar">
          <span>{updated.every(midTurn) ? "Agent update ready · restart when this turn ends" : `Agent update installed${updated.length > 1 ? ` in ${updated.length} chats` : ""}${updated.some(midTurn) ? " · working ones wait" : ""}`}</span>
          <button className="upd-go" disabled={updated.every(midTurn)} onClick={restartUpdated}>Restart to update</button>
          <button className="upd-x" title="Later" onClick={() => setUpdated([])}>×</button>
        </div>
      )}
      <SpeakingPill />
      <div className="toast-live" role="status" aria-live="polite">{toast && <div className="toast" onClick={() => setToast(null)}>{toast}</div>}</div>
    </div>
  );
}
