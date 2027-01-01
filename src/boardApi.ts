// Calls for the task board, chat templates and the project view
// (core: crates/corral-core/src/tasks.rs, templates.rs).
import { invoke } from "@tauri-apps/api/core";
import type { Chat } from "./api";

export type TaskStatus = "todo" | "running" | "review" | "done";
export interface Task {
  id: string;
  title: string;
  prompt: string;
  folder: string;
  agent: "claude" | "codex";
  check: string | null;
  status: TaskStatus;
  chatId: string | null;
  checkResult: { ok: boolean; output: string; at: number } | null;
  note: string | null;
  order: number;
  createdAt: number;
  updatedAt: number;
  /** The chat that left this undone, and its name. Null: you added it. */
  from?: string | null;
  fromTitle?: string | null;
  /** Only you can do it (sign in, decide, test on a device). */
  yours?: boolean;
}
export interface Board {
  tasks: Task[];
  autoDispatch: boolean;
  maxRunning: number;
  /** Put what chats leave undone in To do. */
  collectLeft?: boolean;
}
export interface TaskInput {
  id?: string | null;
  title: string;
  prompt: string;
  folder: string;
  agent: string;
  check?: string | null;
}
export interface Template {
  id: string;
  name: string;
  agent: string;
  worktree: boolean;
  structured: boolean;
  mode: string | null;
  prompt: string;
  folder: string | null;
  /** Claude: opus | sonnet | haiku | opusplan. Null = the account's default. */
  model?: string | null;
  /** Cron ("0 9 * * 1-5"); runs on its own. Null = only when you start it. */
  schedule?: string | null;
  lastRun?: string | null;
  maxPerDay?: number | null;
  on?: "issue" | "ci" | null;
  account?: string | null;
  minRoom?: number | null;
}

export interface RunView {
  id: string; templateId: string; name: string; chatId: string; folder: string; startedAt: number;
  scheduled: boolean; outcome: string | null; running: boolean; title: string | null; branch: string | null; changes: string | null;
}
export const runs = {
  list: () => invoke<RunView[]>("agent_runs"),
  keep: (id: string) => invoke<string>("agent_run_keep", { id }),
  discard: (id: string) => invoke<void>("agent_run_discard", { id }),
};

/** The done check that tests a task's pages in Blood Browser (core: PAGE_CHECK in tasks.rs). */
export const PAGE_CHECK = "sh .corral/page-check.sh";

export const board = {
  get: () => invoke<Board>("tasks_board"),
  save: (input: TaskInput) => invoke<Task>("task_save", { input }),
  remove: (id: string) => invoke<void>("task_delete", { id }),
  /** Pictures of its last page check, as data addresses. */
  pictures: (id: string) => invoke<string[]>("task_pictures", { id }),
  start: (id: string) => invoke<Task>("task_start", { id }),
  move: (id: string, status: TaskStatus, before: string | null = null) => invoke<Task>("task_move", { id, status, before }),
  done: (id: string, merge: boolean) => invoke<string>("task_done", { id, merge }),
  setAuto: (enabled: boolean, max: number) => invoke<Board>("task_set_auto", { enabled, max }),
  setCollect: (on: boolean) => invoke<Board>("task_set_collect", { on }),
  /** The chat goes on with everything it left. How many. */
  continueLeft: (chat: string) => invoke<number>("left_continue", { chat }),
};

/** To do in the order it's shown: yours first, then what each chat left, chat by chat. */
export function todoOrder(todo: Task[]): Task[] {
  const chats = [...new Set(todo.map((t) => t.from ?? ""))].sort((a, b) => Number(!!a) - Number(!!b));
  return chats.flatMap((c) => todo.filter((t) => (t.from ?? "") === c));
}

export const templates = {
  list: () => invoke<Template[]>("templates_list"),
  save: (template: Template) => invoke<Template>("template_save", { template }),
  remove: (id: string) => invoke<void>("template_delete", { id }),
  fromChat: (id: string, name: string, prompt: string) => invoke<Template>("template_from_chat", { id, name, prompt }),
  use: (id: string, folder: string | null) => invoke<Chat>("template_use", { id, folder }),
};

/** Chat id → repository root (origin, or the git root of its folder). */
export const chatProjects = () => invoke<Record<string, string>>("chat_projects");
