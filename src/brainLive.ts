// What each running chat is doing, in words: which project, and which file. Everything here comes
// from the agent's own tool calls and log, and from git. Nothing is made up for show.
export type Activity = {
  chatId: string; title: string; project: string; cwd: string; state: string; since: number;
  /** Empty once the tool is done. */
  tool: string; action: string; file: string | null; toolAt: number;
  /** This agent says which tools it uses. */
  reports: boolean;
  recent: { path: string; edited: boolean; at: number; /** In this turn. */ now: boolean }[];
  changed: { path: string; status: string; added: number; deleted: number; at: number }[];
};
export type Doing = { verb: string; what: string; /** Full path, when it's a file. */ file: string | null; /** When it began (ms), 0 = unknown. */ at: number; on: boolean };

const VERBS: Record<string, string> = {
  Edit: "Editing", MultiEdit: "Editing", NotebookEdit: "Editing", Write: "Writing", Read: "Reading",
  Grep: "Searching for", Glob: "Looking for", Bash: "Running", WebFetch: "Reading", WebSearch: "Searching the web for", Task: "Helper:", Agent: "Helper:",
};

/** A path as you'd say it: from the project's folder when it's in there. */
export function short(path: string, a: Pick<Activity, "cwd" | "project">, home = ""): string {
  for (const root of [a.cwd, a.project]) if (root.length > 1 && path.startsWith(root.replace(/\/+$/, "") + "/")) return path.slice(root.replace(/\/+$/, "").length + 1);
  return home && path.startsWith(home + "/") ? "~" + path.slice(home.length) : path;
}

export function doing(a: Activity, now: number, home = ""): Doing {
  const file = a.tool ? a.file : null;
  const verb = VERBS[a.tool] ?? "Using";
  const what = file ? short(file, a, home) : VERBS[a.tool] ? a.action : a.tool.replace(/^mcp__/, "").replace(/__/g, " · ");
  if (a.state === "waiting") return { verb: what ? "Needs you:" : "Needs you", what, file, at: a.since, on: true };
  if (a.state !== "working") return { verb: "Idle", what: "", file: null, at: a.since, on: false };
  if (a.tool) return { verb, what, file, at: a.toolAt, on: true };
  // Codex, Gemini… don't say what they do. A file saved just now is a good hint, but git only knows the folder.
  const saved = a.reports ? undefined : a.changed.find((f) => f.at && now - f.at < 20_000);
  if (saved) return { verb: "Working · last saved in this folder:", what: saved.path, file: null, at: saved.at, on: true };
  return { verb: a.reports ? "Thinking" : "Working", what: "", file: null, at: 0, on: true };
}

/** One entry per project: the ones that need you first, then working, then quiet. */
export function byProject(acts: Activity[]): { path: string; name: string; acts: Activity[] }[] {
  const rank = (a: Activity) => (a.state === "waiting" ? 0 : a.state === "working" ? 1 : 2);
  const m = new Map<string, Activity[]>();
  for (const a of acts) { const k = a.project.replace(/(.)\/+$/, "$1"); m.set(k, [...(m.get(k) ?? []), a]); }
  return [...m].map(([path, list]) => ({ path, name: path.split("/").pop() || path, acts: [...list].sort((a, b) => rank(a) - rank(b) || a.title.localeCompare(b.title)) }))
    .sort((a, b) => rank(a.acts[0]) - rank(b.acts[0]) || a.name.localeCompare(b.name));
}

/** "8s", "3m", "2h". */
export function since(at: number, now: number): string {
  const s = Math.max(0, Math.round((now - at) / 1000));
  return !at ? "" : s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m` : s < 86400 ? `${Math.floor(s / 3600)}h` : `${Math.floor(s / 86400)}d`;
}
