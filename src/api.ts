import { invoke } from "@tauri-apps/api/core";
import type { ApplyResult, Review, ReviewDecision } from "./ReviewMode";
import { listen } from "@tauri-apps/api/event";
import type { Cleared, StorageItem } from "./storage";

/** Agent id from the registry, or "shell" / "chat". */
export type Agent = string;

export interface AgentInfo {
  id: string;
  label: string;
  installed: boolean;
  install: string;
  resumable: boolean;
  separateLogin: boolean;
  exactStatus: boolean;
}

export interface ModelInfo {
  id: string;
  name: string;
  free: boolean;
  context: number | null;
}

export interface Msg {
  role: "user" | "assistant" | "system";
  content: string;
  images?: string[];
}

export interface Profile {
  id: string;
  name: string;
  group: string;
  agent: Agent;
  color: string;
  configDir: string | null;
  allowedFolders: string[];
  createdAt: number;
  provider: string | null;
  url: string | null;
  host: string | null;
  remoteCommand: string | null;
  order: number;
}

export interface Tok {
  input: number;
  output: number;
  cacheWrite: number;
  cacheRead: number;
}
export interface TokenStats {
  total: Tok;
  messages: number;
  byDay: [string, number][];
  byModel: [string, Tok][];
  byProject: [string, Tok][];
  byAccount: [string, Tok][];
  firstDay: string | null;
  files: number;
}

export interface FileChange {
  path: string;
  status: string;
  added: number;
  deleted: number;
}

export interface Changes {
  isRepo: boolean;
  branch: string | null;
  base: string | null;
  files: FileChange[];
  diff: string;
  truncated: boolean;
  dirty: boolean;
  ahead: number;
}

export interface McpServer {
  id: string;
  name: string;
  command: string;
  args: string[];
  url: string | null;
  envKeys: string[];
  profiles: string[];
}

export interface SiteInfo {
  id: string;
  label: string;
  url: string;
}

export interface Chat {
  id: string;
  profileId: string;
  title: string;
  cwd: string;
  createdAt: number;
  lastActive: number;
  archived: boolean;
  startedOnce: boolean;
  origin: string | null;
  branch: string | null;
  agentSession: string | null;
  hasConversation: boolean;
  model: string | null;
  base: string | null;
  structured: boolean;
  agentModel?: string | null;
  mode: string | null;
  order: number;
  /** What Corral does on its own between turns. */
  auto?: Auto;
}

export interface Auto {
  queue: string[];
  resumeAt: number | null;
  run: { prompt: string; max: number; done: number; check?: string | null } | null;
  daily?: { at: string; prompt: string; lastDay: string | null } | null;
  /** Cron / new commit / changed files → a prompt. */
  schedules?: Schedule[];
  /** Worktree chats: agent commits wait for a review. */
  reviewGate?: boolean;
}

export type Trigger = { kind: "cron"; expr: string } | { kind: "commit" } | { kind: "files"; glob: string };
export interface Schedule {
  id: string;
  trigger: Trigger;
  prompt: string;
  state?: Record<string, unknown>;
}
export interface AutomationPrefs {
  reviewGate?: boolean;
  secondOpinion?: string | null;
  secondOpinionAccount?: string | null;
  models?: { queued?: string | null; scheduled?: string | null; check?: string | null; commit?: string | null; planning?: string | null };
  /** Account id → keep under this % of the weekly limit. */
  plans?: Record<string, number>;
}
export interface PlanStatus { target: number; used: number; pace: number; projected: number; over: boolean }
export interface ReviewNote { file: string; line?: number | null; severity?: string | null; note: string }
export interface ReviewNotes { at: number; model: string; findings: ReviewNote[] }

/** One usage reading: % used of the 5-hour (s) and weekly (w) limits. */
export interface Sample {
  at: number;
  s?: number;
  w?: number;
}

/** A permission request waiting on you. */
export interface Approval {
  chatId: string;
  title: string;
  account: string;
  color: string;
  folder: string;
  tool: string;
  /** The command, file and edit, URL… */
  detail: string;
  message: string;
  since: number;
}

/** Where a running chat stands, and what its chat view is asking. */
export interface LiveState {
  id: string;
  state: "waiting" | "working" | "idle";
  message: string;
  since: number;
  asks: { requestId: string; input: Record<string, unknown>; message: string; detail: string }[];
}

export interface Snapshot {
  profiles: Profile[];
  chats: Chat[];
  running: string[];
  home: string;
  agentsFound: Record<Agent, boolean>;
  usage: Record<string, string>;
  agents: AgentInfo[];
  sites: SiteInfo[];
  streaming: string[];
  turns: { day: number; agent: string; n: number }[];
  mcp: McpServer[];
  claude: ClaudePrefs;
  restorable: string[];
  identities: Record<string, { email: string | null; organization: string | null; plan: string | null; account: string | null }>;
  today: number;
}

export interface ClaudePrefs {
  trustFolders: boolean;
  permissionMode: string;
  /** On a limit, move the chat to the account with the most room. */
  autoSwitch?: boolean;
  /** ntfy.sh topic for phone notifications. */
  ntfyTopic?: string | null;
  /** ntfy server, default https://ntfy.sh. */
  ntfyServer?: string | null;
  notifyApprovals?: boolean;
  notifyFinished?: boolean;
  notifyAutopilot?: boolean;
  /** Quiet hours, "HH:MM" local time. */
  quietFrom?: string | null;
  quietTo?: string | null;
  automation?: AutomationPrefs;
}

export interface NewProfile {
  name: string;
  group: string;
  agent: Agent;
  color: string;
  isolated: boolean;
  allowedFolders: string[];
  provider?: string | null;
  url?: string | null;
  host?: string | null;
  remoteCommand?: string | null;
}

export type Todo = { content: string; status: "pending" | "in_progress" | "completed"; activeForm: string };
/** What each model provider is called. */
export const PROVIDER_NAMES: Record<string, string> = { openrouter: "OpenRouter", openai: "OpenAI", anthropic: "Anthropic", google: "Google", groq: "Groq", custom: "Your endpoint", ollama: "Ollama" };
export const providerName = (id?: string | null) => PROVIDER_NAMES[id ?? "openrouter"] ?? id ?? "OpenRouter";

let saving: Promise<void> = Promise.resolve();

export const api = {
  chatOptions: (id: string, opts: { model?: string; mode?: string }) => invoke<void>("chat_options", { id, model: opts.model ?? null, mode: opts.mode ?? null }),
  artifacts: () => invoke<Artifact[]>("artifacts_list"),
  /** An artifact Corral keeps a copy of, up to date with its chat. */
  keptGet: (key: string) => invoke<Kept>("kept_get", { key }),
  keptMessage: (key: string, files: string[], note: string) => invoke<string>("kept_message", { key, files, note }),
  artifactOpen: (url: string, profileId: string, chatId?: string) => invoke<void>("artifact_open", { url, profileId, chatId: chatId ?? null }),
  pageWhere: (chatId: string, path: string) => invoke<{ path: string; title: string }>("page_where", { chatId, path }),
  pageOpen: (chatId: string, path: string) => invoke<void>("page_open", { chatId, path }),
  chatTodos: (id: string) => invoke<Todo[]>("chat_todos", { id }),
  /** A web link, in your browser. */
  /** The licences of the open source parts Corral is built from. */
  openNotices: () => invoke<void>("open_notices"),
  openExternal: (url: string) => invoke<void>("open_external", { url }),
  /** Writes a .md file at a path you picked in the save dialog. */
  reportSave: (path: string, text: string) => invoke<void>("report_save", { path, text }),
  openFile: (cwd: string, path: string, line?: number, col?: number) => invoke<string>("open_file", { cwd, path, line: line ?? null, col: col ?? null }),
  state: () => invoke<Snapshot>("get_state"),
  addProfile: (input: NewProfile) => invoke<Profile>("add_profile", { input }),
  updateProfile: (profile: Profile) => invoke<void>("update_profile", { profile }),
  deleteProfile: (id: string) => invoke<void>("delete_profile", { id }),
  createChat: (profileId: string, cwd: string, worktree: boolean, model: string | null = null, name: string | null = null) =>
    invoke<Chat>("create_chat", { profileId, cwd, worktree, model, name }),
  /** Where a new project folder goes unless you pick another place. */
  newFolderPlace: (profileId: string) => invoke<string>("new_folder_place", { profileId }),
  newFolder: (profileId: string, parent: string, name: string) => invoke<string>("new_folder", { profileId, parent, name }),
  startChat: (id: string, cols: number, rows: number, resume: boolean) =>
    invoke<void>("start_chat", { id, cols, rows, resume }),
  write: (id: string, data: string) => invoke<void>("write_chat", { id, data }),
  resize: (id: string, cols: number, rows: number) => invoke<void>("resize_chat", { id, cols, rows }),
  stop: (id: string) => invoke<void>("stop_chat", { id }),
  archive: (id: string) => invoke<string | null>("archive_chat", { id }),
  deleteChat: (id: string) => invoke<string | null>("delete_chat", { id }),
  notify: (title: string, body: string, chat?: string) => invoke<void>("notify", { title, body, chat }),
  rename: (id: string, title: string) => invoke<void>("rename_chat", { id, title }),
  buffer: (id: string) => invoke<{ data: string; end: number; run: number }>("chat_buffer", { id }),
  models: (provider: string) => invoke<ModelInfo[]>("list_models", { provider }),
  providers: () => invoke<Record<string, boolean>>("provider_status"),
  setKey: (provider: string, key: string) => invoke<void>("set_key", { provider, key }),
  deleteKey: (provider: string) => invoke<void>("delete_key", { provider }),
  history: (id: string) => invoke<Msg[]>("chat_history", { id }),
  send: (id: string, text: string, images: string[] = []) => invoke<void>("chat_send", { id, text, images }),
  cancel: (id: string) => invoke<void>("chat_cancel", { id }),
  webShow: (profileId: string, r: { x: number; y: number; w: number; h: number }) =>
    invoke<void>("web_show", { profileId, x: r.x, y: r.y, w: r.w, h: r.h }),
  webHide: () => invoke<void>("web_hide"),
  webNav: (profileId: string, action: "back" | "forward" | "reload" | "home") => invoke<void>("web_nav", { profileId, action }),
  webClose: (profileId: string) => invoke<void>("web_close", { profileId }),
  changes: (id: string) => invoke<Changes>("chat_changes", { id }),
  commit: (id: string, message: string) => invoke<string>("chat_commit", { id, message }),
  merge: (id: string) => invoke<string>("chat_merge", { id }),
  mcpSave: (server: McpServer, secrets: Record<string, string>) => invoke<McpServer>("mcp_save", { server, secrets }),
  bloodBrowserInstalled: () => invoke<boolean>("blood_browser_installed"),
  mcpDelete: (id: string) => invoke<void>("mcp_delete", { id }),
  mcpToggle: (id: string, profileId: string, on: boolean) => invoke<void>("mcp_toggle", { id, profileId, on }),
  purgeArchived: () => invoke<number>("purge_archived"),
  clearStats: () => invoke<void>("clear_stats"),
  dataInfo: () => invoke<[string, number]>("data_info"),
  storageScan: () => invoke<StorageItem[]>("storage_scan"),
  storageFolders: () => invoke<string[]>("storage_folders"),
  storageAddFolder: (path: string) => invoke<void>("storage_add_folder", { path }),
  storageRemoveFolder: (path: string) => invoke<void>("storage_remove_folder", { path }),
  storageClear: (paths: string[]) => invoke<Cleared>("storage_clear", { paths }),
  tokenStats: () => invoke<TokenStats>("token_stats"),
  refreshUsage: () => invoke<void>("refresh_usage"),
  installCli: () => invoke<string>("install_cli"),
  rescanAgents: () => invoke<boolean>("rescan_agents"),
  archivedChats: () => invoke<Chat[]>("archived_chats"),
  restoreChat: (id: string) => invoke<void>("restore_chat", { id }),
  panelOpen: (chat: string | null = null) => invoke<void>("panel_open", { chat }),
  quitAll: () => invoke<void>("quit_all"),
  reorder: (ids: string[]) => invoke<void>("reorder", { ids }),
  clearRestorable: () => invoke<void>("clear_restorable"),
  setView: (id: string, structured: boolean) => invoke<void>("set_view", { id, structured }),
  makeStructured: (id: string) => invoke<void>("make_structured", { id }),
  structuredHistory: (id: string) => invoke<string[]>("structured_history", { id }),
  structuredSend: (id: string, text: string) => invoke<void>("structured_send", { id, text }),
  structuredAnswer: (id: string, requestId: string, allow: boolean, input: unknown, always: unknown = null) =>
    invoke<void>("structured_answer", { id, requestId, allow, input, always }),
  /** Changes only what `f` returns, on top of what's saved now, one change at a time: two quick clicks can't undo each other. */
  changeClaudePrefs: (f: (c: ClaudePrefs) => Partial<ClaudePrefs>): Promise<void> =>
    (saving = saving.catch(() => {}).then(async () => {
      const { claude } = await invoke<Snapshot>("get_state");
      await invoke<void>("set_claude_prefs", { prefs: { ...claude, ...f(claude) } });
    })),
  folderInfo: (profileId: string) =>
    invoke<{ path: string; name: string; parent: string; git: boolean; recent: boolean; lastUsed: number; chats: number }[]>("folder_info", { profileId }),
  structuredStop: (id: string) => invoke<void>("structured_stop", { id }),
  structuredMode: (id: string, mode: string) => invoke<void>("structured_mode", { id, mode }),
  /** Is the menu bar icon showing? */
  trayGet: () => invoke<boolean>("tray_get"),
  trayShow: (on: boolean) => invoke<void>("tray_show", { on }),
  tray: (title: string) => invoke<void>("update_tray", { title }),
  usageHistory: () => invoke<Record<string, Sample[]>>("usage_history"),
  queuePrompt: (id: string, text: string) => invoke<Auto>("queue_prompt", { id, text }),
  setQueue: (id: string, queue: string[]) => invoke<Auto>("set_queue", { id, queue }),
  /** null cancels; 0 = at the account's next reset. */
  setResume: (id: string, at: number | null) => invoke<Auto>("set_resume", { id, at }),
  startRun: (id: string, prompt: string, max: number) => invoke<Auto>("start_run", { id, prompt, max }),
  stopRun: (id: string) => invoke<Auto>("stop_run", { id }),
  sendPrompt: (id: string, text: string) => invoke<void>("send_prompt", { id, text }),
  moveChat: (id: string, to: string) => invoke<void>("move_chat", { id, to }),
  /** Per chat: tokens by model. */
  chatTokens: (ids: string[]) => invoke<Record<string, [string, Tok][]>>("chat_tokens", { ids }),
  /** at "HH:MM", or null to stop. */
  setDaily: (id: string, at: string | null, prompt: string) => invoke<Auto>("set_daily", { id, at, prompt }),
  continueAll: () => invoke<number>("continue_all"),
  approvals: () => invoke<Approval[]>("approvals"),
  liveStates: () => invoke<LiveState[]>("live_states"),
  review: (id: string) => invoke<Review>("chat_review", { id }),
  applyReview: (id: string, fingerprint: string, decisions: ReviewDecision[]) => invoke<ApplyResult>("chat_apply_review", { id, fingerprint, decisions }),
  reviewCount: (id: string) => invoke<number>("chat_review_count", { id }),
  // automation (corral-core/src/automation.rs)
  startRunUntil: (id: string, prompt: string, max: number, check: string) => invoke<Auto>("start_run_until", { id, prompt, max, check }),
  addSchedule: (id: string, text: string) => invoke<Auto>("add_schedule", { id, text }),
  setSchedules: (id: string, schedules: Schedule[]) => invoke<Auto>("set_schedules", { id, schedules }),
  setReviewGate: (id: string, on: boolean) => invoke<Auto>("set_review_gate", { id, on }),
  reviewNotes: (id: string) => invoke<ReviewNotes | null>("review_notes", { id }),
  planStatus: () => invoke<Record<string, PlanStatus>>("plan_status"),
  chatContext: (ids: string[]) => invoke<Record<string, { used: number; window: number; model: string }>>("chat_context", { ids }),
  /** `since`: the request you were shown, so a newer one isn't answered by mistake. */
  answerApproval: (id: string, allow: boolean, since: number | null = null) => invoke<void>("answer_approval", { id, allow, since }),
};

export const onDelta = (cb: (id: string, text: string) => void) =>
  listen<{ id: string; text: string }>("chat-delta", (e) => cb(e.payload.id, e.payload.text));

export const onMenu = (cb: (id: string) => void) => listen<string>("menu", (e) => cb(e.payload));

export const onOpenChat = (cb: (id: string) => void) => listen<string>("open-chat", (e) => cb(e.payload));

export function b64(s: string): Uint8Array {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export const onOutput = (cb: (id: string, run: number, offset: number, data: Uint8Array) => void) =>
  listen<{ id: string; run: number; offset: number; data: string }>("chat-output", (e) =>
    cb(e.payload.id, e.payload.run, e.payload.offset, b64(e.payload.data)),
  );

export const onExit = (cb: (id: string, code: number | null) => void) =>
  listen<{ id: string; code: number | null }>("chat-exit", (e) => cb(e.payload.id, e.payload.code));

export const onAgent = (cb: (id: string, kind: string, message: string) => void) =>
  listen<{ id: string; kind: string; message: string }>("chat-agent", (e) =>
    cb(e.payload.id, e.payload.kind, e.payload.message),
  );

export const onUsage = (cb: (profileId: string, json: string) => void) =>
  listen<{ profileId: string; json: string }>("usage", (e) => cb(e.payload.profileId, e.payload.json));

export function shortPath(p: string, home: string): string {
  return home && p.startsWith(home) ? "~" + p.slice(home.length) : p;
}

/** An artifact one of your chats published, or a page file it made (`file`: `url` is its path). */
export interface Artifact { url: string; title: string; chatId: string; profileId: string; chat: string; model?: string | null; file?: boolean; /** The file it was published from, while that is still here. */ source?: string | null; /** Corral's own copy, and how many screens it has. */ kept?: string | null; screens?: number; /** Parts of it only work on claude.ai. */ live?: boolean }
/** One screen of a kept artifact. No size (0) means a page: as wide as you make it. */
export interface Screen { file: string; title: string; w: number; h: number; page: string; path: string }
export interface Kept { key: string; url: string; title: string; chatId: string; chat: string; profileId: string; account: string; model: string | null; at: number; canvas: boolean; live: boolean; missing: number; boards: Screen[] }
