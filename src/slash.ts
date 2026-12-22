// "/" commands in the ⌘K palette: Corral's own, plus yours (Settings → Commands).
// Pure parsing + listing; App runs the chosen one (see `runSlash` there).
import type { PaletteItem } from "./Palette";
import type { UserCommand } from "./leanApi";

export interface SlashCmd {
  name: string;
  args?: string;
  desc: string;
  /** Works on the active chat. */
  chat: boolean;
}

export const BUILTIN: SlashCmd[] = [
  { name: "queue", args: "<prompt>", desc: "queue a prompt for when this turn ends", chat: true },
  { name: "keepgoing", args: "<task> [N turns]", desc: "keep going until done", chat: true },
  { name: "until", args: "<task> until: <command>", desc: "keep going until a command passes", chat: true },
  { name: "review", desc: "review this chat's changes", chat: true },
  { name: "reviewall", desc: "review every chat with changes", chat: false },
  { name: "continueall", desc: "continue every paused chat", chat: false },
  { name: "board", desc: "task board", chat: false },
  { name: "inbox", desc: "needs you, paused, running on its own", chat: false },
  { name: "report", desc: "weekly report", chat: false },
  { name: "replay", desc: "replay this session", chat: true },
  { name: "lean", args: "[on|off|auto]", desc: "lean mode for this chat", chat: true },
  { name: "compact", desc: "send /compact now", chat: true },
  { name: "move", args: "<account>", desc: "move this chat to another account", chat: true },
  { name: "schedule", args: "[cron … | commit … | files …]", desc: "schedule a prompt", chat: true },
  { name: "template", desc: "save this chat as a template", chat: true },
];

/** "/name the args" → { name, args }; null when it isn't a slash command. */
export function parseSlash(q: string): { name: string; args: string } | null {
  const m = q.trimStart().match(/^\/([a-z0-9_-]*)(?:\s+([\s\S]*))?$/i);
  if (!m) return null;
  return { name: m[1].toLowerCase(), args: (m[2] ?? "").trim() };
}

/** Palette rows for a "/…" query: exact match first, then by prefix. */
export function slashItems(
  q: string,
  user: UserCommand[],
  hasChat: boolean,
  run: (name: string, args: string, user?: UserCommand) => void,
): PaletteItem[] | null {
  const p = parseSlash(q);
  if (!p) return null;
  const typedArgs = /\s/.test(q.trimStart());
  const rows: { name: string; hint: string; disabled: boolean; user?: UserCommand }[] = [
    ...BUILTIN.map((b) => ({ name: b.name, hint: `${b.args ? b.args + " · " : ""}${b.desc}${b.chat && !hasChat ? " · open a chat first" : ""}`, disabled: b.chat && !hasChat })),
    ...user.map((u) => ({ name: u.name, hint: `${u.description || (u.action ? "action" : "prompt")}${!hasChat ? " · open a chat first" : ""}`, disabled: !hasChat, user: u })),
  ];
  const shown = typedArgs ? rows.filter((r) => r.name === p.name) : rows.filter((r) => r.name.startsWith(p.name)).sort((a, b) => Number(b.name === p.name) - Number(a.name === p.name));
  return shown.map((r) => ({
    id: "slash:" + r.name,
    label: "/" + r.name + (p.args && r.name === p.name ? " " + p.args : ""),
    hint: r.user ? "yours · " + r.hint : r.hint,
    disabled: r.disabled,
    run: () => run(r.name, r.name === p.name ? p.args : "", r.user),
  }));
}

/** "200k", "1.5m", "5%" or a plain number. null = not a budget. */
export function parseBudget(text: string): { tokens: number | null; pct: number | null } | null {
  const m = text.trim().replace(/[,_]/g, "").match(/^(\d+(?:\.\d+)?)\s*(k|m|%)?$/i);
  const n = m ? Number(m[1]) : 0;
  if (!m || !n) return null;
  const unit = m[2]?.toLowerCase();
  if (unit === "%") return n <= 100 ? { tokens: null, pct: n } : null;
  return { tokens: Math.round(n * (unit === "k" ? 1e3 : unit === "m" ? 1e6 : 1)), pct: null };
}
