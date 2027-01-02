// Dev-only: lets the UI run in a plain browser (`bun run dev`) with fake data, so
// every screen can be clicked through without the Tauri app. Never in a build.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { demoReviewApi } from "./ReviewMode";
import { togetherMock } from "./raceUi";
import { awayMock } from "./awayMock";
import { speedMock } from "./speedApi";
import { brainMock } from "./brainMock";
import { toClear, total, type StorageItem } from "./storage";
const reviewDemo = demoReviewApi();

const now = Date.now();
const H = 3600_000;
const id = () => Math.random().toString(16).slice(2, 14);

const profiles: any[] = [
  { id: "p1", name: "This Mac", group: "Personal", agent: "claude", color: "#7c9cff", configDir: null, allowedFolders: [], createdAt: 1, provider: null, url: null, host: null, remoteCommand: null, order: 0 },
  { id: "p2", name: "Max", group: "Personal", agent: "claude", color: "#d97757", configDir: "/x/p2", allowedFolders: [], createdAt: 2, provider: null, url: null, host: null, remoteCommand: null, order: 1 },
  { id: "p3", name: "Acme", group: "Work", agent: "claude", color: "#4f8df9", configDir: "/x/p3", allowedFolders: ["~/work"], createdAt: 3, provider: null, url: null, host: null, remoteCommand: null, order: 0 },
  { id: "p4", name: "Terminal", group: "Tools", agent: "shell", color: "#8a8a92", configDir: null, allowedFolders: [], createdAt: 4, provider: null, url: null, host: null, remoteCommand: null, order: 0 },
  { id: "p5", name: "OpenRouter", group: "Models", agent: "chat", color: "#b28cff", configDir: null, allowedFolders: [], createdAt: 5, provider: "openrouter", url: null, host: null, remoteCommand: null, order: 0 },
];
const chat = (cid: string, pid: string, title: string, cwd: string, extra: any = {}) => ({
  id: cid, profileId: pid, title, cwd, createdAt: now - 5 * H, lastActive: now - 0.2 * H, archived: false, startedOnce: true,
  origin: null, branch: null, agentSession: null, hasConversation: true, model: null, base: null, structured: false, mode: null, order: 0, ...extra,
});
const chats: any[] = [
  chat("c1", "p1", "ferry", "/Users/me/code/ferry", { auto: { queue: ["Run the tests"], resumeAt: null, run: { prompt: "make all tests pass", max: 10, done: 2 } } }),
  chat("c2", "p2", "meadow", "/Users/me/code/meadow", { structured: true }),
  chat("c3", "p3", "api", "/Users/me/work/api", { branch: "chat/api", origin: "/Users/me/work/api", auto: { queue: [], resumeAt: now + 1.4 * H, run: null } }),
  chat("c4", "p5", "ideas", "~", { model: "moonshotai/kimi-k2:free" }),
];
const json = (s: any, w: any) => JSON.stringify({ rate_limits: { five_hour: s, seven_day: w } });
const usage: Record<string, string> = {
  p1: json({ used_percentage: 42, resets_at: (now + 2.2 * H) / 1000 }, { used_percentage: 63, resets_at: (now + 3 * 24 * H) / 1000 }),
  p2: json({ used_percentage: 92, resets_at: (now + 0.6 * H) / 1000 }, { used_percentage: 78, resets_at: (now + 1.5 * 24 * H) / 1000 }),
  p3: JSON.stringify({ at: now - 2 * H, rate_limits: { five_hour: { used_percentage: 100, resets_at: (now + 1.4 * H) / 1000 }, seven_day: { used_percentage: 51 }, seven_day_opus: { used_percentage: 88 } } }),
};
const running = new Set(["c1", "c3"]);
let smartRouting = false;
const agents = [
  { id: "claude", label: "Claude Code", installed: true, install: "curl -fsSL https://claude.ai/install.sh | bash", resumable: true, separateLogin: true, exactStatus: true },
  { id: "shell", label: "Terminal", installed: true, install: "", resumable: false, separateLogin: false, exactStatus: false },
  { id: "chat", label: "Model chat", installed: true, install: "", resumable: false, separateLogin: false, exactStatus: false },
];
const tok = { input: 1200000, output: 340000, cacheWrite: 90000, cacheRead: 5400000 };
export const calls: string[] = [];
let pendingAsks: any[] = [
  { chatId: "c1", title: "ferry", account: "This Mac", color: "#7c9cff", folder: "ferry", tool: "Bash", detail: "rm -rf build && npm run build", message: "Claude needs your permission to use Bash", since: Date.now() - 40_000 },
  { chatId: "c3", title: "api", account: "Acme", color: "#4f8df9", folder: "api", tool: "Edit", detail: "src/server.ts\n- const port = 3000;\n+ const port = Number(process.env.PORT ?? 3000);", message: "Wants to use Edit", since: Date.now() - 5_000 },
];
// Task board + templates (dev mock of crates/corral-core/src/tasks.rs, templates.rs).
const tasks: any[] = [
  { id: "t1", title: "Add dark mode toggle", prompt: "Add a dark mode toggle to settings", folder: "/Users/me/code/ferry", agent: "claude", check: "bun test", status: "todo", chatId: null, checkResult: null, note: null, order: 1, createdAt: now, updatedAt: now },
  { id: "t2", title: "Fix flaky login test", prompt: "Find and fix the flaky login test", folder: "/Users/me/work/api", agent: "codex", check: null, status: "todo", chatId: null, checkResult: null, note: null, order: 2, createdAt: now, updatedAt: now },
  { id: "t3", title: "Rate-limit the API", prompt: "Add rate limiting", folder: "/Users/me/work/api", agent: "claude", check: "cargo test", status: "running", chatId: "c3", checkResult: null, note: "on Acme", order: 1, createdAt: now, updatedAt: now },
  { id: "t4", title: "Port config to TOML", prompt: "Port config to TOML", folder: "/Users/me/code/ferry", agent: "claude", check: "bun test", status: "review", chatId: "c1", checkResult: { ok: true, output: "12 pass", at: now }, note: null, order: 1, createdAt: now, updatedAt: now },
];
tasks.push(...[["Test the login page on a phone", false], ["Write the release notes", false], ["Sign in to the app store", true]].map(([title, yours], i) => ({ id: "l" + i, title, prompt: title, folder: "/Users/me/code/ferry", agent: "claude", check: null, status: "todo", chatId: null, checkResult: null, note: null, order: 10 + i, createdAt: now, updatedAt: now, from: "c1", fromTitle: "ferry", yours })));
const boardState: any = { tasks, autoDispatch: false, maxRunning: 2, collectLeft: true };
const templates: any[] = [{ id: "tp1", name: "Bug fix", agent: "claude", worktree: true, structured: true, mode: "acceptEdits", prompt: "Reproduce the bug first, then fix it", folder: null }];
function taskMove(tid: string, status: string) {
  const t = tasks.find((x) => x.id === tid);
  if (!t) throw "Task not found.";
  if (status === "running" && t.status !== "running") {
    const c = chat(id(), t.agent === "codex" ? "p1" : "p2", t.title, t.folder, { branch: "corral/" + t.title.toLowerCase().replace(/\W+/g, "-"), origin: t.folder });
    chats.push(c);
    running.add(c.id);
    t.chatId = c.id;
    t.note = "on Max";
    // The turn "ends" a few seconds later: Running → Review.
    setTimeout(() => { if (t.status === "running") { t.status = "review"; t.checkResult = t.check ? { ok: true, output: "ok", at: Date.now() } : null; } }, 4000);
  }
  if (status === "todo") { t.chatId = null; t.note = null; t.checkResult = null; }
  t.status = status;
  t.updatedAt = Date.now();
  return t;
}
const mcp: any[] = [];
const lean: Record<string, any> = { p1: { enabled: true, routineModels: true, onlyChosenMcp: true, noSkills: false, autoCompact: true, compactAt: 60, cacheAware: true, shortPrompts: true, budgets: true, claudeMdCheck: true, claudeMdWarn: 200, plugins: [] } };
const userCommands: any = { sync: false, list: [
  { id: "starter-tests", name: "tests", description: "Run the tests and fix what fails", prompt: "Run the tests and fix failures. $ARGUMENTS", action: null },
  { id: "starter-tidy", name: "tidy", description: "Lean review of the current diff", prompt: "Review git diff on {branch}. $ARGUMENTS", action: null },
  { id: "starter-explain", name: "explain", description: "Explain code in plain words", prompt: "Explain {selection} $ARGUMENTS", action: null },
  { id: "starter-commit", name: "commit", description: "Commit the current changes", prompt: "Commit the changes. $ARGUMENTS", action: null },
  { id: "starter-pr", name: "pr", description: "Open a pull request for this branch", prompt: "Open a PR for {branch}. $ARGUMENTS", action: null },
] };
let prefs: any = { trustFolders: true, permissionMode: "default", autoSwitch: false, ntfyTopic: null, ntfyServer: "https://ntfy.sh", notifyApprovals: true, notifyFinished: true, notifyAutopilot: true, quietFrom: null, quietTo: null, automation: { plans: { p1: 70, p2: 90 } }, lean };

const stored = (project: string, kind: StorageItem["kind"], path: string, name: string, gb: number, days: number, more: Partial<StorageItem> = {}): StorageItem =>
  ({ project: `/Users/me/${project}`, kind, path: `/Users/me/${path}`, name, bytes: gb * 1e9, lastUsed: Math.floor(now / 1000 - days * 86400), locked: null, inside: null, ...more });
let storage: StorageItem[] = [
  stored("code/ferry", "build", "code/ferry/src-tauri/target", "src-tauri/target", 9.4, 0.1, { locked: "a chat is running in this project" }),
  stored("code/ferry", "build", "code/ferry/node_modules", "node_modules", 0.42, 2),
  stored("code/ferry", "worktree", "code/ferry-worktrees/toast", "chat/toast", 6.3, 12),
  stored("code/ferry", "build", "code/ferry-worktrees/toast/src-tauri/target", "src-tauri/target", 5.7, 12, { inside: "/Users/me/code/ferry-worktrees/toast" }),
  stored("code/ferry", "worktree", "code/ferry-worktrees/login", "chat/login", 1.1, 4, { locked: "it has changes that are not committed" }),
  stored("work/api", "build", "work/api/node_modules", "node_modules", 1.3, 31),
  stored("work/api", "build", "work/api/apps/web/.next", "apps/web/.next", 0.86, 31),
  stored("code/maps", "build", "code/maps/.build", ".build", 2.2, 95),
];
let storageFolders: string[] = [];
const ADDED = "/Users/me/code/atlas";

function snapshot() {
  return {
    profiles, chats: chats.filter((c) => !c.archived), running: [...running], home: "/Users/me",
    agentsFound: Object.fromEntries(agents.map((a) => [a.id, a.installed])), usage, agents,
    sites: [{ id: "claude", label: "Claude", url: "https://claude.ai/new" }], streaming: [], turns: [], mcp: [...mcp],
    claude: prefs, restorable: [],
    identities: { p1: { email: "me@example.com", organization: null, plan: "max", account: "a1" } }, today: 0,
  };
}

export function installDevMock() {
  const panel = new URLSearchParams(location.search).has("panel");
  mockWindows(panel ? "panel" : new URLSearchParams(location.search).has("quick") ? "quick" : "main");
  mockIPC((cmd, a: any = {}) => {
    calls.push(cmd);
    (window as any).__calls = calls;
    // What the native canvas would report, from the console: __say("canvas", { type: "board", file: "Calm.dc.html" })
    if (cmd === "plugin:event|listen") { const w = window as any; (w.__on ??= {})[a.event] = a.handler; w.__say = (event: string, payload: unknown) => w[`_${w.__on[event]}`]({ event, id: 1, payload }); }
    if (cmd.startsWith("plugin:event|")) return 1;
    if (cmd.startsWith("plugin:window|") || cmd.startsWith("plugin:webview|")) return null;
    const together = togetherMock(cmd, a);
    if (together !== undefined) return together;
    const away = awayMock(cmd, a);
    if (away !== undefined) return away;
    if (cmd === "login_item_get") return false;
    if (cmd === "tray_get") return true;
    const br = brainMock(cmd, a);
    if (br !== undefined) return br;
    const sp = speedMock(cmd, a);
    if (sp !== undefined) return sp;
    switch (cmd) {
      case "get_state": return snapshot();
      case "x_key_set": return false;
      case "news_get": { const t = now / 1000; const p = (src: string, title: string, h: number, kind = "x", summary = "") => ({ title, url: `https://x.com/${src}/status/${h}`, source: src, at: t - h * 3600, kind, summary }); return { at: t, failed: [], live: false, items: [p("@OpenAI", "A new small model", 1, "x", "Half the price, same context."), p("anthropic", "Claude: Sonnet", 3, "model", "1000k context · $3.00/M in"), p("@GoogleDeepMind", "Robotics update", 5), p("Simon Willison", "Notes on tool use", 30, "post", "A long read.")] }; }
      case "design_skills": return ["taste", "ui-ux", "frontend-design", "find-skills"].map((n, i) => ({ name: n, description: "A skill", design: i < 3, path: `/x/${n}/SKILL.md` }));
      case "blood_browser_installed": return true;
      case "mcp_save": mcp.push({ ...a.server, id: "m" + (mcp.length + 1) }); return mcp[mcp.length - 1];
      case "mcp_toggle": { const s = mcp.find((x) => x.id === a.id); if (s) s.profiles = [...s.profiles.filter((p: string) => p !== a.profileId), ...(a.on ? [a.profileId] : [])]; return null; }
      case "page_where": return { path: "/Users/you/shop/" + a.path, title: a.path };
      case "canvas_servers": return ["http://localhost:3000", "http://localhost:5173"];
      case "canvas_open": return a.target;
      case "kept_get": return { key: a.key, url: `https://claude.ai/artifact/${a.key}`, title: "Checkout options", chatId: "c1", chat: "Demo chat", profileId: "", account: "Personal", model: "Opus 5.6", at: 1, canvas: true, live: false, missing: 0, boards: ["Main", "Calm", "Bold"].map((n, i) => ({ file: `${n}.dc.html`, title: `${"ABC"[i]} · ${n}`, w: i === 2 ? 390 : 1280, h: i === 2 ? 844 : 800, page: "", path: `/tmp/${n}.dc.html` })) };
      case "kept_message": return `I picked ${a.files.join(", ")} from the artifact “Checkout options”.${a.note ? " " + a.note + "." : ""} Build it in this project.`;
      case "designs_list": return [];
      case "canvas_snapshot": return { w: 900, h: 600, top: 0, image: "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="900" height="600"><rect width="900" height="600" fill="#faf6ee"/><text x="50" y="110" font-size="48" font-family="system-ui">Old page</text></svg>`) };
      case "canvas_window": return "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="900" height="600"><rect width="900" height="600" fill="#dde3ea"/><rect x="40" y="40" width="260" height="520" rx="12" fill="#fff"/><text x="340" y="110" font-size="40" font-family="system-ui">App window</text></svg>`);
      case "design_ui": return new Promise((res, rej) => setTimeout(() => a.ask.n === 3 ? rej("You've hit your limit until 18:00.") : res(`<!doctype html><style>body{margin:0;font-family:${["Georgia", "system-ui", "monospace"][a.ask.n % 3]};background:${["#faf6ef", "#0f1220", "#e8f0ea"][a.ask.n % 3]};color:${["#222", "#eee", "#123"][a.ask.n % 3]};padding:80px}button{padding:14px 26px;font-size:18px}</style><h1 style="font-size:64px">Three calm plans</h1><p style="font-size:22px">Start free, pay when it helps.</p><button>Start free</button>`), 600 + 500 * a.ask.n));
      case "design_svg": return new Promise((res) => setTimeout(() => res({ provider: a.provider, model: a.model, error: null, svg: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 400"><rect width="800" height="400" fill="#f4efe6"/><circle cx="250" cy="200" r="${60 + 15 * a.n}" fill="#d97757"/><text x="360" y="225" font-size="80" font-family="Georgia">Lumen</text></svg>` }), 400 + 300 * a.n));
      case "design_save_html": return `${a.folder}/design/${a.name}.html`;
      case "webhooks_status": return { slack: "hooks.slack.com/…/x9Qa", discord: null };
      case "webhooks_set": return { slack: a.kind === "slack" ? (a.url ? "hooks.slack.com/…/new" : null) : "hooks.slack.com/…/x9Qa", discord: a.kind === "discord" && a.url ? "discord.com/…/new" : null };
      case "webhooks_test": return null;
      case "remote_status": return { enabled: true, bind: "100.101.102.103", port: 7428, running: true, error: null, url: "http://100.101.102.103:7428/#pair=demo", qr: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#fff"/><rect x="1" y="1" width="3" height="3"/><rect x="6" y="1" width="3" height="3"/><rect x="1" y="6" width="3" height="3"/></svg>', devices: [{ id: "d1", name: "iPhone Safari", pairedAt: now - 30 * H, lastSeen: now - 0.1 * H }], tailscale: "100.101.102.103" };
      case "import_settings": return { addAccounts: ["Acme"], changeAccounts: [], addMcp: ["files"], changeMcp: [], changePrefs: ["autoSwitch"], applied: !a.preview };
      case "create_chat": { const c = chat(id(), a.profileId, a.name || (a.cwd || "~").split("/").pop() || "home", a.cwd, { hasConversation: false }); chats.push(c); return c; }
      case "new_folder_place": return "~/personal";
      case "new_folder": return `${a.parent}/${String(a.name).trim().toLowerCase().replace(/[^a-z0-9]+/g, "-")}`;
      case "start_chat": running.add(a.id); return null;
      case "stop_chat": running.delete(a.id); return null;
      case "archive_chat": { const c = chats.find((x) => x.id === a.id); if (c) c.archived = true; running.delete(a.id); return null; }
      case "delete_chat": { const i = chats.findIndex((x) => x.id === a.id); if (i >= 0) chats.splice(i, 1); return null; }
      case "rename_chat": { const c = chats.find((x) => x.id === a.id); if (c) c.title = a.title; return null; }
      case "chat_buffer": return { data: btoa("\x1b[32m> \x1b[0mready\r\n"), end: 10, run: 1 };
      case "folder_info": return [{ path: "/Users/me/code/ferry", name: "ferry", parent: "~/code", git: true, recent: true }];
      case "list_models": return [{ id: "moonshotai/kimi-k2:free", name: "Kimi K2", free: true, context: 128000 }];
      case "provider_status": return { openrouter: false, ollama: false };
      case "chat_history": return [{ role: "user", content: "Name three uses for a corral." }, { role: "assistant", content: "Holding horses, sorting cattle, and keeping coding agents in line." }];
      case "structured_history": return [];
      case "chat_changes": return { isRepo: true, branch: "chat/api", base: "main", files: [{ path: "src/a.rs", status: "M", added: 12, deleted: 3 }], diff: "--- a/src/a.rs\n+++ b/src/a.rs\n@@\n-old\n+new\n", truncated: false, dirty: true, ahead: 1 };
      case "token_stats": return { total: tok, messages: 812, byDay: [["2026-11-14", 40000], ["2026-11-15", 90000], ["2026-11-16", 60000]], byModel: [["claude-opus-5-5", tok]], byProject: [["ferry", tok]], byAccount: [["p1", tok]], firstDay: "2026-10-01", files: 120 };
      case "storage_scan": return new Promise((res) => setTimeout(() => res([...storage, ...(storageFolders.length ? [stored("code/atlas", "build", "code/atlas/target", "target", 3.1, 40)] : [])]), 600));
      case "storage_folders": return [...storageFolders];
      case "storage_add_folder": storageFolders = [a.path]; return null;
      case "storage_remove_folder": storageFolders = []; return null;
      // The first pick works, the second is a folder that Corral refuses.
      case "plugin:dialog|open": if (a.options?.title !== "Add a folder to Storage") return null; if (storageFolders.length) throw "There is no git project in this folder."; return ADDED;
      // .next is always refused, to show how a refusal looks.
      case "storage_clear": return new Promise((res) => setTimeout(() => {
        const gone = toClear(storage, new Set(a.paths)).filter((i) => !i.path.endsWith(".next"));
        const paths = gone.map((i) => i.path);
        storage = storage.filter((i) => !paths.includes(i.path) && !paths.includes(i.inside ?? ""));
        res({ freed: total(gone), failed: a.paths.filter((p: string) => !paths.includes(p)).map((path: string) => ({ path, reason: "a program has a file open in it" })) });
      }, 400));
      case "data_info": return ["/Users/me/Library/Application Support/dev.ishanmalu.corral", chats.filter((c) => c.archived).length];
      case "archived_chats": return chats.filter((c) => c.archived);
      case "restore_chat": { const c = chats.find((x) => x.id === a.id); if (c) c.archived = false; return null; }
      case "add_profile": { const p = { ...a.input, id: id(), createdAt: now, configDir: null, order: 9 }; profiles.push(p); return p; }
      case "update_profile": { const i = profiles.findIndex((p) => p.id === a.profile.id); if (i >= 0) profiles[i] = a.profile; return null; }
      case "delete_profile": { const i = profiles.findIndex((p) => p.id === a.id); if (i >= 0) profiles.splice(i, 1); return null; }
      case "rescan_agents": return false;
      case "install_cli": return "/Users/me/.local/bin/corral";
      case "usage_history": {
        // p1 burning fast over the last hour; a 24h line for the sparkline.
        const h = (pts: [number, number][]) => pts.map(([ago, v]) => ({ at: now - ago * H, s: v, w: 60 }));
        return { p1: h([[20, 5], [12, 30], [8, 10], [1, 20], [0.5, 31], [0, 42]]), p2: h([[6, 40], [3, 70], [0, 92]]) };
      }
      case "chat_tokens": return { c1: [["claude-opus-5-5", { input: 30000, output: 48000, cacheWrite: 120000, cacheRead: 2400000 }]] };
      case "set_daily": { const c = chats.find((x) => x.id === a.id); c.auto ??= { queue: [], resumeAt: null, run: null }; c.auto.daily = a.at ? { at: a.at, prompt: a.prompt, lastDay: null } : null; return c.auto; }
      case "continue_all": { let n = 0; for (const c of chats) if (c.auto?.resumeAt) { c.auto.resumeAt = null; n++; } return n; }
      case "set_claude_prefs": { prefs = a.prefs; return null; }
      case "queue_prompt": { const c = chats.find((x) => x.id === a.id); c.auto ??= { queue: [], resumeAt: null, run: null }; c.auto.queue.push(a.text); return c.auto; }
      case "set_queue": { const c = chats.find((x) => x.id === a.id); c.auto.queue = a.queue; return c.auto; }
      case "set_resume": { const c = chats.find((x) => x.id === a.id); c.auto ??= { queue: [], resumeAt: null, run: null }; c.auto.resumeAt = a.at === 0 ? now + 2 * H : a.at; return c.auto; }
      case "start_run": { const c = chats.find((x) => x.id === a.id); c.auto ??= { queue: [], resumeAt: null, run: null }; c.auto.run = { prompt: a.prompt, max: a.max, done: 0 }; return c.auto; }
      case "stop_run": { const c = chats.find((x) => x.id === a.id); c.auto.run = null; return c.auto; }
      case "move_chat": { const c = chats.find((x) => x.id === a.id); c.profileId = a.to; if (c.auto) c.auto.resumeAt = null; return null; }
      case "approvals": return pendingAsks;
      case "live_states": return [{ id: "c1", state: "working", message: "", since: Date.now() - 90_000, asks: [] }, { id: "c3", state: "waiting", message: "Claude needs your permission to use Bash", since: Date.now() - 40_000, asks: [] }];
      case "chat_todos": return a.id !== "c1" ? [] : [["Read the checkout code", "completed"], ["Fix the double charge", "completed"], ["Test the login page on a phone", "in_progress"], ["Write the release notes", "pending"]].map(([content, status]) => ({ content, status, activeForm: content }));
      case "chat_context": return { c1: { used: 142000, window: 200000, model: "claude-opus-5-5" } };
      case "chat_review_count": return a.id === "c1" || a.id === "c3" ? 3 : 0;
      case "plan_status": return { p1: { target: 70, used: 63, pace: 40, projected: 88, over: true }, p2: { target: 90, used: 78, pace: 70, projected: 85, over: false } };
      case "review_notes": return { at: now, model: "haiku", findings: [{ file: "src/Sidebar.tsx", line: null, severity: "medium", note: "The new badge isn't keyboard-focusable; add a title or aria-label." }] };
      case "start_run_until": { const c = chats.find((x) => x.id === a.id); c.auto ??= { queue: [], resumeAt: null, run: null }; c.auto.run = { prompt: a.prompt, max: a.max, done: 0, check: a.check }; return c.auto; }
      case "add_schedule": { const c = chats.find((x) => x.id === a.id); c.auto ??= { queue: [], resumeAt: null, run: null }; const [k, ...r] = a.text.split(" "); const trigger = k === "cron" ? { kind: "cron", expr: r.slice(0, 5).join(" ") } : k === "files" ? { kind: "files", glob: r[0] } : { kind: "commit" }; const prompt = (k === "cron" ? r.slice(5) : k === "files" ? r.slice(1) : r).join(" "); c.auto.schedules = [...(c.auto.schedules ?? []), { id: id(), trigger, prompt }]; return c.auto; }
      case "set_schedules": { const c = chats.find((x) => x.id === a.id); c.auto.schedules = a.schedules; return c.auto; }
      case "set_review_gate": { const c = chats.find((x) => x.id === a.id); c.auto ??= { queue: [], resumeAt: null, run: null }; c.auto.reviewGate = a.on; return c.auto; }
      case "chat_review": return reviewDemo.review(a.id);
      case "chat_apply_review": return reviewDemo.applyReview(a.id, a.fingerprint, a.decisions);
      case "answer_approval": { pendingAsks = pendingAsks.filter((x: any) => x.chatId !== a.id); return null; }
      case "tasks_board": return structuredClone(boardState);
      case "task_save": {
        const i = a.input;
        if (!i.prompt?.trim()) throw "Say what the task should do.";
        if (i.id) { const t = tasks.find((x) => x.id === i.id); Object.assign(t, i); return t; }
        const t = { ...i, id: id(), title: i.title || i.prompt.slice(0, 60), status: "todo", chatId: null, checkResult: null, note: null, order: tasks.length + 1, createdAt: Date.now(), updatedAt: Date.now() };
        tasks.push(t);
        return t;
      }
      case "task_pictures": return ["#dde3ea", "#c9d6c3"].map((c) => "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="800"><rect width="1280" height="800" fill="${c}"/></svg>`));
      case "task_delete": { const i = tasks.findIndex((x) => x.id === a.id); if (i >= 0) tasks.splice(i, 1); return null; }
      case "task_start": return taskMove(a.id, "running");
      case "task_move": return taskMove(a.id, a.status);
      case "task_done": { taskMove(a.id, "done"); return a.merge ? "Merged into main" : "Marked done"; }
      case "task_set_auto": boardState.autoDispatch = a.enabled; boardState.maxRunning = a.max; return structuredClone(boardState);
      case "task_set_collect": boardState.collectLeft = a.on; return structuredClone(boardState);
      case "left_continue": { const l = tasks.filter((t) => t.from === a.chat && t.status === "todo" && !t.yours); for (const t of l) { t.status = "running"; t.chatId = a.chat; } return l.length; }
      // lean mode + / commands (dev mock of corral-core lean.rs, commands.rs)
      case "lean_get": return lean[a.profile] ?? { enabled: false, routineModels: true, onlyChosenMcp: true, noSkills: false, autoCompact: true, compactAt: 60, cacheAware: true, shortPrompts: true, budgets: true, claudeMdCheck: true, claudeMdWarn: 200, plugins: [] };
      case "lean_set": lean[a.profile] = a.settings; prefs.lean = lean; return null;
      case "chat_lean_set": { const c = chats.find((x) => x.id === a.id); if (c) { c.auto = { ...(c.auto ?? {}), lean: { ...(c.auto?.lean ?? {}), on: a.on, mcp: a.mcp } }; return c.auto; } return null; }
      case "lean_budget": { const c = chats.find((x) => x.id === a.id); if (c) c.auto = { ...(c.auto ?? {}), lean: { ...(c.auto?.lean ?? {}), budget: a.budget } }; return c?.auto ?? null; }
      case "compact_chat": return null;
      case "claude_md_check": return { files: [{ path: "/Users/me/.claude/CLAUDE.md", lines: 40 }, { path: "/Users/me/code/ferry/CLAUDE.md", lines: 230 }], total: 270, warnAt: 200, warn: true };
      case "commands_list": return userCommands;
      case "command_save": { const c = { ...a.command, id: a.command.id || id() }; if (!/^[a-z0-9_-]+$/.test(c.name)) throw "Name: lowercase letters, digits, - and _ (up to 40)."; userCommands.list = [...userCommands.list.filter((x: any) => x.id !== c.id), c]; return userCommands; }
      case "command_delete": userCommands.list = userCommands.list.filter((x: any) => x.id !== a.id); return userCommands;
      case "command_expand": { const c = userCommands.list.find((x: any) => x.name === a.name); return (c?.prompt ?? "").replace("{branch}", "chat/api").replace("{folder}", "/Users/me/code/ferry").replace("{selection}", a.selection).replace("$ARGUMENTS", a.args).trim(); }
      case "command_sync": userCommands.sync = a.on; return [["Max", { written: a.on ? ["tidy.md", "explain.md"] : [], removed: [], skipped: a.on ? ["tests.md"] : [] }]];
      case "templates_list": return templates;
      case "artifacts_list": return [{ url: "https://claude.ai/artifact/DEMOboards12", title: "Checkout options", chatId: "c1", profileId: "", chat: "Demo chat", model: "Opus 5.6", kept: "DEMOboards12", screens: 3 }, { url: "https://claude.ai/artifact/DEMO1234abcd", title: "Launch plan", chatId: "c1", profileId: "", chat: "Demo chat", model: "Opus 5.6" }, { url: "https://claude.ai/artifact/demo67890", title: "Checkout redesign", chatId: "c1", profileId: "", chat: "Demo chat", model: "Opus 5.6", source: "/Users/you/shop/design/checkout.html" }, { url: "/Users/you/shop/docs/report.html", title: "Sales report", chatId: "c2", profileId: "", chat: "Codex demo", model: "gpt-5-codex", file: true }];
    case "agent_runs": return [];
      case "template_save": { const t = { ...a.template, id: a.template.id || id() }; templates.push(t); return t; }
      case "template_delete": { const i = templates.findIndex((x) => x.id === a.id); if (i >= 0) templates.splice(i, 1); return null; }
      case "template_from_chat": { const c = chats.find((x) => x.id === a.id); const t = { id: id(), name: a.name, agent: profiles.find((p) => p.id === c.profileId)?.agent, worktree: !!c.branch, structured: c.structured, mode: c.mode, prompt: a.prompt, folder: c.origin ?? c.cwd }; templates.push(t); return t; }
      case "template_use": { const t = templates.find((x) => x.id === a.id); const c = chat(id(), "p2", (a.folder ?? t.folder).split("/").pop(), a.folder ?? t.folder, { structured: t.structured, mode: t.mode, branch: t.worktree ? "corral/x" : null }); chats.push(c); return c; }
      case "chat_projects": return Object.fromEntries(chats.map((c) => [c.id, c.origin ?? c.cwd]));
      case "pr_status": return a.id === "c3" ? { number: 128, url: "https://github.com/acme/api/pull/128", title: "Read the port from the environment", state: "OPEN", reviewDecision: "CHANGES_REQUESTED", comments: [
        { id: "t1", author: "dana", body: "This falls back to 3000 silently if PORT is garbage. Validate it and fail loudly.", path: "src/server.ts", line: 14, url: null, createdAt: "2026-11-28T09:12:00Z", kind: "thread", replies: ["me: good catch"] },
        { id: "t2", author: "dana", body: "Add a test for PORT=abc.", path: "test/server.test.ts", line: null, url: null, createdAt: "2026-11-28T09:13:00Z", kind: "thread", replies: [] },
        { id: "r1", author: "lee", body: "Looks fine otherwise; please update the README env table.", path: null, line: null, url: null, createdAt: "2026-11-28T10:01:00Z", kind: "review", replies: [] }] } : null;
      case "pr_send": { const c = chats.find((x) => x.id === a.id); if (a.queue) { c.auto ??= { queue: [], resumeAt: null, run: null }; c.auto.queue.push("PR comments"); } return null; }
      case "weekly_report": {
        const T = (i: number, o: number, w: number, r: number) => ({ input: i, output: o, cacheWrite: w, cacheRead: r });
        const days = [...Array(7)].map((_, k) => new Date(now - (6 - k) * 24 * H).toISOString().slice(0, 10));
        return { from: now - 7 * 24 * H, to: now, turns: 214, turnsByAgent: [{ key: "claude", n: 188 }, { key: "codex", n: 26 }], turnsByAccount: [{ key: "Max", n: 120 }, { key: "This Mac", n: 61 }, { key: "Acme", n: 33 }],
          byDay: days.map((key, k) => ({ key, n: [18, 42, 25, 0, 37, 51, 41][k] })), tokens: T(2100000, 610000, 380000, 19000000),
          byModel: [["claude-opus-5-5", T(1500000, 450000, 300000, 15000000)], ["claude-sonnet-5-5", T(600000, 160000, 80000, 4000000)]],
          byProject: [["ferry", T(1200000, 300000, 200000, 11000000)], ["api", T(900000, 310000, 180000, 8000000)]], byAccount: [],
          commits: 17, commitsByChat: [{ chat: "c3", title: "api", commits: 11 }, { chat: "c1", title: "ferry", commits: 6 }], merges: 3, limits: 4, limitsByAccount: [{ key: "Acme", n: 3 }, { key: "Max", n: 1 }], continues: 4,
          hours: [0, 0, 0, 0, 0, 0, 0, 2, 6, 14, 22, 19, 8, 12, 25, 31, 27, 18, 9, 6, 8, 4, 2, 1] };
      }
      case "chat_replay": {
        const t0 = now - 2 * H; const s = (k: number, kind: string, text: string, x: any = {}) => ({ at: t0 + k * 9000, kind, text, tool: null, size: null, error: false, tokens: null, model: null, edits: [], ...x });
        return { truncated: false, skippedLines: 0, total: { input: 30000, output: 4800, cacheWrite: 12000, cacheRead: 240000 }, steps: [
          s(0, "user", "make the server read its port from the environment"),
          s(1, "thinking", "Need to find where the port is set."),
          s(2, "assistant", "I'll look at the server entry point.", { tokens: { input: 12000, output: 900, cacheWrite: 12000, cacheRead: 0 }, model: "claude-opus-5-5" }),
          s(3, "tool", "src/server.ts", { tool: "Read" }), s(4, "result", "import express from \"express\";\nconst port = 3000;", { tool: "Read", size: 1840 }),
          s(5, "tool", "src/server.ts", { tool: "Edit", tokens: { input: 9000, output: 2100, cacheWrite: 0, cacheRead: 120000 }, edits: [{ path: "src/server.ts", old: "const port = 3000;", new: "const port = Number(process.env.PORT ?? 3000);" }] }),
          s(6, "result", "The file src/server.ts has been updated.", { tool: "Edit", size: 41 }),
          s(7, "tool", "npm test", { tool: "Bash" }), s(8, "result", "1 failing: expected 3000", { tool: "Bash", size: 5120, error: true }),
          s(9, "assistant", "Fixed the test default too; all green now.", { tokens: { input: 9000, output: 1800, cacheWrite: 0, cacheRead: 120000 } })] };
      }
      case "route_accounts": return [{ id: "p1", name: "This Mac", score: 58, left: 58, runsOut: null, why: "58% left (5h)" }, { id: "p3", name: "Acme", score: 40, left: 12, runsOut: null, why: "12% left (model week)" }, { id: "p2", name: "Max", score: 30, left: 8, runsOut: now + 0.4 * H, why: "8% left (5h), runs out in ~24m" }];
      case "routed_profile": return a.profile;
      case "limit_forecasts": return { p1: { session: now + 1.3 * H, weekly: null, first: now + 1.3 * H, switchTo: ["p2", "Max"] } };
      case "smart_routing": return smartRouting;
      case "set_smart_routing": smartRouting = a.on; return null;
      case "handoff_chat": { const o = chats.find((x) => x.id === a.id); const c = chat(id(), a.to ?? o.profileId, o.title, o.cwd); chats.push(c); return c; }
      // PR flow (prflow.rs): c3 has a PR; c1 has uncommitted work.
      case "pr_draft": return a.id === "c3"
        ? { branch: "chat/api", base: "main", changes: [], commits: ["Read the port from the environment"], commitMessage: "", title: "Read the port from the environment", body: "## Summary\n\n- Read the port from the environment\n\n## Testing\n\n- ", pushed: true, unpushed: 0, gh: true }
        : { branch: "chat/ferry", base: "main", changes: [" M src/styles.css", "?? src/Toast.tsx"], commits: [], commitMessage: "Ferry\n\n- src/styles.css\n- src/Toast.tsx", title: "Ferry", body: "## Summary\n\n- Ferry\n\n## Testing\n\n- ", pushed: false, unpushed: 0, gh: true };
      case "pr_commit": return "abc1234";
      case "pr_push": return null;
      case "pr_create": return "https://github.com/acme/api/pull/129";
      case "pr_checks": return a.id === "c3" ? [{ name: "test", bucket: "fail", workflow: "CI", link: "https://github.com/acme/api/actions/runs/1" }, { name: "lint", bucket: "pass", workflow: "CI", link: "" }, { name: "build", bucket: "pending", workflow: "CI", link: "" }] : [];
      case "pr_send_checks": case "review_send_comments": return null;
      case "error_report": return `Corral error report\nversion: 0.1.0 (dev)\nos: macos\nerrors: ${a.events.length}\n\nNo prompts, chat text, tokens or paths outside the app are included.\n` + a.events.map((e: any) => `\n--- ${e.kind}\n${e.message}`).join("");
      case "error_report_save": return "~/Downloads/corral-error-report.txt";
      default: return null;
    }
  });
}
