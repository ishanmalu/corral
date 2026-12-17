// Types and calls for PR comments, the weekly report and session replay.
// Kept out of api.ts so parallel branches don't collide there.
import { invoke } from "@tauri-apps/api/core";
import type { Tok } from "./api";

export interface PrComment {
  id: string;
  author: string;
  body: string;
  path: string | null;
  line: number | null;
  url: string | null;
  createdAt: string;
  /** "thread" (inline, unresolved), "review" or "comment". */
  kind: string;
  replies: string[];
}

export interface PrStatus {
  number: number;
  url: string;
  title: string;
  state: string;
  reviewDecision: string;
  comments: PrComment[];
}

export interface Count {
  key: string;
  n: number;
}

export interface WeeklyReport {
  from: number;
  to: number;
  turnsByAccount: Count[];
  turnsByAgent: Count[];
  turns: number;
  byDay: Count[];
  tokens: Tok;
  byModel: [string, Tok][];
  byProject: [string, Tok][];
  projectModels?: [string, [string, Tok][]][];
  activeMinutes?: number;
  minutesByProject?: { key: string; n: number }[];
  byAccount: [string, Tok][];
  commits: number;
  commitsByChat: { chat: string; title: string; commits: number }[];
  merges: number;
  limits: number;
  limitsByAccount: Count[];
  continues: number;
  hours: number[];
}

export interface FileEdit {
  path: string;
  old: string;
  new: string;
}

export interface Step {
  at: number;
  kind: "user" | "assistant" | "thinking" | "tool" | "result";
  text: string;
  tool: string | null;
  size: number | null;
  error: boolean;
  tokens: Tok | null;
  model: string | null;
  edits: FileEdit[];
}

export interface Replay {
  steps: Step[];
  truncated: boolean;
  skippedLines: number;
  total: Tok;
}

export const insightsApi = {
  prStatus: (id: string) => invoke<PrStatus | null>("pr_status", { id }),
  prSend: (id: string, number: number, comments: PrComment[], queue: boolean) => invoke<void>("pr_send", { id, number, comments, queue }),
  weeklyReport: () => invoke<WeeklyReport>("weekly_report"),
  replay: (id: string) => invoke<Replay>("chat_replay", { id }),
};
