// Types and calls for lean mode and custom / commands (corral-core lean.rs, commands.rs).
// Kept out of api.ts so parallel branches don't collide there.
import { invoke } from "@tauri-apps/api/core";
import type { Auto, Chat, Snapshot } from "./api";

export interface LeanPlugin {
  id: string;
  name: string;
  enabled: boolean;
  env: Record<string, string>;
  pathPrepend: string | null;
}
export interface LeanSettings {
  enabled: boolean;
  routineModels: boolean;
  onlyChosenMcp: boolean;
  noUserExtras?: boolean;
  noSkills: boolean;
  autoCompact: boolean;
  compactAt: number;
  cacheAware: boolean;
  shortPrompts: boolean;
  budgets: boolean;
  claudeMdCheck: boolean;
  claudeMdWarn: number;
  plugins: LeanPlugin[];
}
export const LEAN_DEFAULTS: LeanSettings = {
  enabled: false, routineModels: true, onlyChosenMcp: true, noSkills: false, autoCompact: true, compactAt: 60,
  cacheAware: true, shortPrompts: true, budgets: true, claudeMdCheck: true, claudeMdWarn: 200, plugins: [],
};
export interface Budget { tokens?: number | null; pct?: number | null }
export interface ChatLean { on?: boolean | null; mcp?: string[] | null; budget?: Budget | null }
export interface MdCheck { files: { path: string; lines: number }[]; total: number; warnAt: number; warn: boolean }
export interface UserCommand { id: string; name: string; description: string; prompt: string | null; action: string | null }
export interface Commands { list: UserCommand[]; sync: boolean }
export interface SyncReport { written: string[]; removed: string[]; skipped: string[] }

export const leanApi = {
  get: (profile: string) => invoke<LeanSettings>("lean_get", { profile }),
  set: (profile: string, settings: LeanSettings) => invoke<void>("lean_set", { profile, settings }),
  chatSet: (id: string, on: boolean | null, mcp: string[] | null) => invoke<Auto>("chat_lean_set", { id, on, mcp }),
  budget: (id: string, budget: Budget | null) => invoke<Auto>("lean_budget", { id, budget }),
  compact: (id: string) => invoke<void>("compact_chat", { id }),
  claudeMd: (id: string) => invoke<MdCheck>("claude_md_check", { id }),
  commands: () => invoke<Commands>("commands_list"),
  saveCommand: (command: UserCommand) => invoke<Commands>("command_save", { command }),
  deleteCommand: (id: string) => invoke<Commands>("command_delete", { id }),
  expand: (id: string, name: string, args: string, selection: string) => invoke<string>("command_expand", { id, name, args, selection }),
  sync: (on: boolean) => invoke<[string, SyncReport][]>("command_sync", { on }),
};

/** Lean settings in force for a chat (null = not lean), from the snapshot. */
export function leanOf(c: Chat, snap: Snapshot | null): LeanSettings | null {
  const all = (snap?.claude as unknown as { lean?: Record<string, LeanSettings> } | undefined)?.lean ?? {};
  const s = { ...LEAN_DEFAULTS, ...(all[c.profileId] ?? {}) };
  const on = (c.auto as unknown as { lean?: ChatLean } | undefined)?.lean?.on;
  return (on ?? s.enabled) ? s : null;
}

export function chatLean(c: Chat): ChatLean {
  return (c.auto as unknown as { lean?: ChatLean } | undefined)?.lean ?? {};
}

/** "claude-opus-5-5" → "opus 5.5", "claude-haiku-4-5-2025…" → "haiku 4.5". */
export function modelLabel(m: string | undefined | null): string {
  if (!m) return "";
  const x = m.replace(/^claude-/, "").match(/^([a-z]+)-(\d+)(?:-(\d))?/);
  return x ? `${x[1]} ${x[2]}${x[3] ? "." + x[3] : ""}` : m;
}
