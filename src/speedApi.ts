// Backend calls for the quick prompt, session search and project dashboards
// (src-tauri/src/speed.rs, crates/corral-core/src/search.rs and dash.rs).
import { invoke } from "@tauri-apps/api/core";
import type { Tok } from "./api";

export interface SessionHit {
  chatId: string | null;
  session: string | null;
  profileId: string | null;
  cwd: string;
  title: string;
  snippet: string;
  /** The matched message, used to scroll the chat to it. */
  at: string;
  role: string;
  ts: string;
  line: number;
  source: "claude" | "corral";
  more: number;
}

export interface Dash {
  repo: string;
  chatIds: string[];
  worktrees: { path: string; branch: string | null; chatId: string | null }[];
  test: { ok: boolean; summary: string; ts: string } | null;
  week: [string, Tok][];
  sessionsWeek: number;
}

export const speedApi = {
  quickHide: () => invoke<void>("quick_hide"),
  quickOpenMain: (chat: string | null) => invoke<void>("quick_open_main", { chat }),
  hotkeyGet: () => invoke<string>("hotkey_get"),
  hotkeySet: (key: string) => invoke<void>("hotkey_set", { key }),
  sessionSearch: (query: string) => invoke<SessionHit[]>("session_search", { query }),
  sessionOpen: (profileId: string, session: string, cwd: string, title: string) => invoke<string>("session_open", { profileId, session, cwd, title }),
  projectDash: (repo: string) => invoke<Dash>("project_dash", { repo }),
};

/** The chat open in the main window, shared with the quick prompt window. */
const CURRENT = "corral.currentChat";
export function reportCurrentChat(id: string | null) {
  try {
    if (id) localStorage.setItem(CURRENT, id);
  } catch { /* storage off */ }
}
export function currentChat(): string | null {
  try { return localStorage.getItem(CURRENT); } catch { return null; }
}

/** Dev mock (src/devmock.ts) answers for these commands; undefined = not ours. */
export function speedMock(cmd: string, a: any): unknown {
  const now = new Date();
  const ago = (h: number) => new Date(now.getTime() - h * 3600_000).toISOString();
  switch (cmd) {
    case "hotkey_get": return "Alt+Space";
    case "hotkey_set": case "quick_hide": case "quick_open_main": return null;
    case "session_search": {
      const q = String(a.query ?? "").toLowerCase();
      const all: SessionHit[] = [
        { chatId: "c1", session: "s1", profileId: "p1", cwd: "/Users/me/code/kulku", title: "kulku", snippet: "…make the server read its port from the environment and keep 3000 as the default…", at: "make the server read its port from the environment", role: "user", ts: ago(2), line: 4, source: "claude", more: 3 },
        { chatId: null, session: "0f2b1c9e-aaaa-4bbb-8ccc-1234567890ab", profileId: "p2", cwd: "/Users/me/code/seedscape", title: "Fix the flaky login test on CI", snippet: "…the login test waits for a port that isn't open yet; retry until the server…", at: "the login test waits for a port", role: "assistant", ts: ago(30), line: 88, source: "claude", more: 0 },
        { chatId: "c4", session: null, profileId: "p5", cwd: "~", title: "ideas", snippet: "…ports and adapters keep the core free of IO…", at: "ports and adapters", role: "assistant", ts: "", line: 0, source: "corral", more: 1 },
      ];
      return q.length < 2 ? [] : all.filter((h) => (h.snippet + h.title).toLowerCase().includes(q.split(" ")[0]));
    }
    case "session_open": return "c2";
    case "project_dash": {
      const repo = String(a.repo);
      return {
        repo,
        chatIds: repo.endsWith("kulku") ? ["c1"] : repo.endsWith("api") ? ["c3"] : ["c2"],
        worktrees: repo.endsWith("api") ? [{ path: "/Users/me/.corral/worktrees/api-1", branch: "chat/api", chatId: "c3" }, { path: "/Users/me/work/api-hotfix", branch: "hotfix/rate-limit", chatId: null }] : [],
        test: repo.endsWith("seedscape") ? null : { ok: !repo.endsWith("api"), summary: repo.endsWith("api") ? "Tests: 1 failed, 41 passed, 42 total" : "test result: ok. 82 passed; 0 failed", ts: ago(3) },
        week: [["claude-opus-5-5", { input: 220000, output: 64000, cacheWrite: 90000, cacheRead: 2400000 }], ["claude-haiku-5-5", { input: 40000, output: 9000, cacheWrite: 0, cacheRead: 120000 }]],
        sessionsWeek: 4,
      } satisfies Dash;
    }
  }
  return undefined;
}
