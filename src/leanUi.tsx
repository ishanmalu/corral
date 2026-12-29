// Lean mode and custom / commands in the UI: Settings cards, the "lean" chip,
// the CLAUDE.md check, and running a "/" command from the ⌘K palette.
// The engine is in corral-core (lean.rs, commands.rs).
import { useCallback, useEffect, useState } from "react";
import { useArm } from "./useArm";
import { useKept } from "./useKept";
import { api, type Chat, type Profile, type Snapshot } from "./api";
import { BUILTIN, parseBudget } from "./slash";
import { chatLean, LEAN_DEFAULTS, leanApi, leanOf, modelLabel, type Commands, type LeanPlugin, type LeanSettings, type MdCheck, type UserCommand } from "./leanApi";
import { parseRun } from "./autopilot";
import { withKey } from "./keys";

// ---- chips ----

export function LeanChip({ c, snap, model }: { c: Chat; snap: Snapshot | null; model?: string }) {
  const lean = leanOf(c, snap);
  const m = modelLabel(model);
  if (!lean && !m) return null;
  return (
    <>
      {lean && <span className="chip lean" title={`Lean mode${lean.autoCompact ? ` · /compact at ${lean.compactAt}%` : ""}${lean.routineModels ? " · routine prompts on cheaper models" : ""}`}>lean</span>}
      {m && <span className="chip model" title={`Model: ${model}`}>{m}</span>}
    </>
  );
}

/** CLAUDE.md size for a chat's folder; shows only when lean checks it or it's over the line. */
export function ClaudeMdBadge({ c, snap }: { c: Chat; snap: Snapshot | null }) {
  const [md, setMd] = useState<MdCheck | null>(null);
  const lean = leanOf(c, snap);
  useEffect(() => {
    let alive = true;
    leanApi.claudeMd(c.id).then((r) => alive && setMd(r)).catch(() => alive && setMd(null));
    return () => { alive = false; };
  }, [c.id, c.cwd]);
  if (!md || !md.files.length || (lean && !lean.claudeMdCheck) || (!lean && !md.warn)) return null;
  return (
    <span className={"chip md" + (md.warn ? " hot" : "")} title={`CLAUDE.md loaded into every turn:\n${md.files.map((f) => `${f.lines} lines · ${f.path}`).join("\n")}${md.warn ? `\nOver ${md.warnAt} lines: trimming it saves tokens on every turn.` : ""}`}>
      md {md.total}
    </span>
  );
}

// ---- settings ----

const Toggle = ({ on, set, label, note }: { on: boolean; set: (v: boolean) => void; label: string; note?: string }) => (
  <label className="lean-row" style={{ cursor: "pointer" }}>
    <span>
      {label}
      {note && <span className="dim small"> · {note}</span>}
    </span>
    <input type="checkbox" checked={on} onChange={(e) => set(e.target.checked)} />
  </label>
);

export function LeanSettingsCard({ snap, onChange, say }: { snap: Snapshot; onChange: () => void; say?: (m: string) => void }) {
  const claude = snap.profiles.filter((p) => p.agent === "claude");
  const [pid, setPid] = useState(claude[0]?.id ?? "");
  const [s, setS] = useState<LeanSettings>(LEAN_DEFAULTS);
  /** The account `s` belongs to: nothing can be saved until its own settings are in. */
  const [got, setGot] = useState("");
  useEffect(() => {
    let live = true;
    if (pid) leanApi.get(pid).then((x) => { if (live) { setS({ ...LEAN_DEFAULTS, ...x }); setGot(pid); } }).catch((e) => live && say?.(`Couldn't read lean mode: ${e}`));
    return () => { live = false; };
  }, [pid]);
  if (!claude.length) return null;
  const save = (patch: Partial<LeanSettings>) => {
    if (got !== pid) return;
    const next = { ...s, ...patch };
    setS(next);
    leanApi.set(pid, next).then(onChange).catch((e) => say?.(`Couldn't save: ${e}`));
  };
  const setPlugin = (i: number, patch: Partial<LeanPlugin>) => save({ plugins: s.plugins.map((p, j) => (j === i ? { ...p, ...patch } : p)) });
  return (
    <div className="card lean-card">
      <div className="card-h">
        <span>Lean mode</span>
        <select value={pid} onChange={(e) => setPid(e.target.value)}>
          {claude.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
        </select>
      </div>
      <fieldset className="form" disabled={got !== pid} style={{ border: 0, padding: 0, margin: 0, minWidth: 0 }}>
        <Toggle on={s.enabled} set={(v) => save({ enabled: v })} label="Lean mode for this account's chats" note="a chat can override it (/lean)" />
        <div style={{ opacity: s.enabled ? 1 : 0.55 }}>
          <Toggle on={s.routineModels} set={(v) => save({ routineModels: v })} label="Cheaper model per job" note="queued, check, commit → Sonnet · schedules → Haiku · planning → Opus (unless set in Automation)" />
          <Toggle on={s.noUserExtras ?? true} set={(v) => save({ noUserExtras: v })} label="Skip your personal plugins, skills and hooks" note="biggest saving: −73% in testing" />
          <Toggle on={s.onlyChosenMcp} set={(v) => save({ onlyChosenMcp: v })} label="Only the MCP servers picked for each chat" note="--strict-mcp-config" />
          <Toggle on={s.noSkills} set={(v) => save({ noSkills: v })} label="No skills" note="--disable-slash-commands · also hides custom / commands inside Claude Code" />
          <div className="lean-row">
            <span>Auto-compact when idle and context passes</span>
            <span>
              <input type="number" min={10} max={95} value={s.compactAt} style={{ width: 56 }} onChange={(e) => save({ compactAt: Number(e.target.value) || 60 })} /> %{" "}
              <input type="checkbox" checked={s.autoCompact} onChange={(e) => save({ autoCompact: e.target.checked })} />
            </span>
          </div>
          <Toggle on={s.cacheAware} set={(v) => save({ cacheAware: v })} label="Cache-aware sending" note="warn before an idle chat with queued work goes cold (~5 min)" />
          <Toggle on={s.shortPrompts} set={(v) => save({ shortPrompts: v })} label="Short autopilot prompts" note="full task once, then “continue” + failing lines (≤60)" />
          <Toggle on={s.budgets} set={(v) => save({ budgets: v })} label="Stop runs and schedules at their budget" note="set one per chat with /lean budget 200k or /lean budget 5%" />
          <div className="lean-row">
            <span>Warn when CLAUDE.md files pass</span>
            <span>
              <input type="number" min={20} value={s.claudeMdWarn} style={{ width: 64 }} onChange={(e) => save({ claudeMdWarn: Number(e.target.value) || 200 })} /> lines{" "}
              <input type="checkbox" checked={s.claudeMdCheck} onChange={(e) => save({ claudeMdCheck: e.target.checked })} />
            </span>
          </div>
          <div className="lean-row"><span>Plug-ins</span><span className="dim small">third-party compressors and routers · off by default · docs/lean-mode.md</span></div>
          {s.plugins.map((p, i) => (
            <div key={p.id || i} className="lean-row">
              <input placeholder="Name (e.g. RTK)" value={p.name} onChange={(e) => setPlugin(i, { name: e.target.value })} />
              <input placeholder="PATH folder first (optional)" value={p.pathPrepend ?? ""} onChange={(e) => setPlugin(i, { pathPrepend: e.target.value || null })} />
              <input
                placeholder="KEY=value, KEY2=value"
                defaultValue={Object.entries(p.env).map(([k, v]) => `${k}=${v}`).join(", ")}
                onBlur={(e) => setPlugin(i, { env: Object.fromEntries(e.target.value.split(",").map((kv) => kv.trim().split("=")).filter((x) => x[0] && x.length > 1).map(([k, ...v]) => [k.trim(), v.join("=").trim()])) })}
              />
              <input type="checkbox" title="On" checked={p.enabled} onChange={(e) => setPlugin(i, { enabled: e.target.checked })} />
              <button aria-label="Remove plug-in" title="Remove" onClick={() => save({ plugins: s.plugins.filter((_, j) => j !== i) })}>✕</button>
            </div>
          ))}
          <button className="btn" onClick={() => save({ plugins: [...s.plugins, { id: crypto.randomUUID(), name: "", enabled: false, env: {}, pathPrepend: null }] })}>+ Add plug-in</button>
        </div>
      </fieldset>
    </div>
  );
}

export function useCommands(): [Commands, (c: Commands) => void] {
  const [cmds, setCmds] = useState<Commands>({ list: [], sync: false });
  useEffect(() => {
    leanApi.commands().then(setCmds).catch(() => {});
  }, []);
  return [cmds, setCmds];
}

const blank: UserCommand = { id: "", name: "", description: "", prompt: "", action: null };

export function CommandsSettings({ say }: { say: (m: string) => void }) {
  const [cmds, setCmds] = useCommands();
  const [draft, setDraft] = useKept<UserCommand | null>("settings:command", null);
  const [kind, setKind] = useKept<"prompt" | "action">("settings:commandKind", "prompt");
  const [armed, arm] = useArm();
  const save = () => {
    if (!draft) return;
    const c = kind === "prompt" ? { ...draft, action: null } : { ...draft, prompt: null };
    leanApi.saveCommand(c).then((x) => { setCmds(x); setDraft(null); say(`Saved /${c.name}`); }).catch((e) => say(String(e)));
  };
  const sync = (on: boolean) =>
    leanApi
      .sync(on)
      .then((r) => {
        setCmds({ ...cmds, sync: on });
        const w = r.reduce((n, [, x]) => n + x.written.length, 0);
        const sk = r.flatMap(([, x]) => x.skipped);
        say(on ? `Synced to Claude Code · ${w} written${sk.length ? ` · left your own: ${[...new Set(sk)].join(", ")}` : ""}` : "Sync off · Corral's command files removed");
      })
      .catch((e) => say(String(e)));
  return (
    <div className="card cmds-card">
      <div className="card-h"><span>Commands</span><span className="dim small">type / in {withKey("search", "jump")}</span></div>
      {cmds.list.map((c) => (
        <div key={c.id} className="lean-row">
          <span>
            <b>/{c.name}</b> <span className="dim small">{c.description || (c.action ? `runs /${c.action}` : "")}</span>
          </span>
          <span>
            <button onClick={() => { setKind(c.action ? "action" : "prompt"); setDraft(c); }}>Edit</button>{" "}
            <button className={armed === c.id ? "danger" : ""} onClick={() => { if (arm(c.id)) leanApi.deleteCommand(c.id).then(setCmds).catch((e) => say(String(e))); }}>{armed === c.id ? "Confirm delete" : "Delete"}</button>
          </span>
        </div>
      ))}
      {draft ? (
        <div className="form">
          <div className="lean-row"><span>Name</span><input value={draft.name} placeholder="tests" onChange={(e) => setDraft({ ...draft, name: e.target.value })} /></div>
          <div className="lean-row"><span>Description</span><input value={draft.description} onChange={(e) => setDraft({ ...draft, description: e.target.value })} /></div>
          <div className="lean-row">
            <span>Does</span>
            <div className="seg">
              <button className={kind === "prompt" ? "on" : ""} aria-pressed={!!(kind === "prompt")} onClick={() => setKind("prompt")}>Sends a prompt</button>
              <button className={kind === "action" ? "on" : ""} aria-pressed={!!(kind === "action")} onClick={() => setKind("action")}>Runs a Corral action</button>
            </div>
          </div>
          {kind === "prompt" ? (
            <>
              <textarea rows={4} value={draft.prompt ?? ""} placeholder="Fix $ARGUMENTS on {branch}" onChange={(e) => setDraft({ ...draft, prompt: e.target.value })} />
              <p className="dim small">{"{selection}"} terminal selection · {"{branch}"} · {"{folder}"} · $ARGUMENTS what you type after the name</p>
            </>
          ) : (
            <div className="lean-row">
              <span>Action</span>
              <select value={(draft.action ?? "").split(" ")[0]} onChange={(e) => setDraft({ ...draft, action: e.target.value })}>
                <option value="">Pick one…</option>
                {BUILTIN.map((b) => <option key={b.name} value={b.name}>/{b.name} · {b.desc}</option>)}
              </select>
            </div>
          )}
          <div className="lean-row"><span /><span><button onClick={() => setDraft(null)}>Cancel</button> <button className="primary" onClick={save}>Save</button></span></div>
        </div>
      ) : (
        <button className="btn" onClick={() => { setKind("prompt"); setDraft({ ...blank }); }}>+ New command</button>
      )}
      <label className="lean-row" style={{ cursor: "pointer", marginTop: 10 }}>
        <span>Also add them to Claude Code<span className="dim small"> · writes &lt;config&gt;/commands/&lt;name&gt;.md for each Claude account; never overwrites your own files</span></span>
        <input type="checkbox" checked={cmds.sync} onChange={(e) => sync(e.target.checked)} />
      </label>
    </div>
  );
}

// ---- running a "/" command ----

export interface SlashDeps {
  chat?: Chat;
  profiles: Profile[];
  snap: Snapshot | null;
  isIdle: (id: string) => boolean;
  say: (m: string) => void;
  refresh: () => Promise<unknown>;
  close: () => void;
  openAuto: (id: string, mode: "queue" | "run" | "schedule") => void;
  openReview: (id: string) => void;
  reviewAll: () => void;
  continueAll: () => void;
  openBoard: () => void;
  openInbox: () => void;
  openReport: () => void;
  openReplay: (c: Chat) => void;
  saveTemplate: (c: Chat) => void;
  selection: (id: string) => string;
}

/** Runs a Corral command or a user command on the active chat. */
export function runSlash(d: SlashDeps, name: string, args: string, user?: UserCommand) {
  const c = d.chat;
  const done = (p: Promise<unknown>, msg?: string) => p.then(() => { d.refresh(); if (msg) d.say(msg); }).catch((e) => d.say(String(e)));
  if (user) {
    if (!c) return d.say("Open a chat first");
    if (user.action) {
      const [a, ...rest] = user.action.split(" ");
      return builtin(a, [rest.join(" "), args].filter(Boolean).join(" "));
    }
    d.close();
    return done(
      leanApi.expand(c.id, user.name, args, d.selection(c.id)).then((text): Promise<unknown> => (d.isIdle(c.id) ? api.sendPrompt(c.id, text) : api.queuePrompt(c.id, text))),
      `Sent /${user.name}`,
    );
  }
  return builtin(name, args);

  function builtin(name: string, args: string) {
    const needs = BUILTIN.find((b) => b.name === name)?.chat;
    if (needs && !c) return d.say("Open a chat first");
    const ch = c as Chat;
    switch (name) {
      case "queue":
        if (!args) return d.openAuto(ch.id, "queue");
        d.close();
        return done(d.isIdle(ch.id) ? api.sendPrompt(ch.id, args) : api.queuePrompt(ch.id, args), "Queued");
      case "keepgoing":
      case "until": {
        if (!args) return d.openAuto(ch.id, "run");
        const r = parseRun(args);
        if (name === "until" && !r.check) return d.say("Use: /until <task> until: <command>");
        d.close();
        return done(r.check ? api.startRunUntil(ch.id, r.text, r.max, r.check) : api.startRun(ch.id, r.text, r.max), "Task run started");
      }
      case "review": d.close(); return d.openReview(ch.id);
      case "reviewall": d.close(); return d.reviewAll();
      case "continueall": d.close(); return d.continueAll();
      case "board": d.close(); return d.openBoard();
      case "inbox": return d.openInbox();
      case "report": d.close(); return d.openReport();
      case "replay": d.close(); return d.openReplay(ch);
      case "template": d.close(); return d.saveTemplate(ch);
      case "schedule":
        if (!args) return d.openAuto(ch.id, "schedule");
        d.close();
        return done(api.addSchedule(ch.id, args), "Scheduled");
      case "compact": d.close(); return done(leanApi.compact(ch.id), "Sent /compact");
      case "lean": {
        d.close();
        const [w, ...rest] = args.split(/\s+/);
        if (w === "budget") {
          const v = rest.join(" ").trim();
          const b = parseBudget(v);
          if (v && !b) return d.say(`“${v}” isn't a budget. Try 200k, 1.5m or 5%`);
          return done(leanApi.budget(ch.id, b), v ? `Budget: ${v}` : "Budget cleared");
        }
        const cur = leanOf(ch, d.snap) != null;
        const on = w === "on" ? true : w === "off" ? false : w === "auto" ? null : !cur;
        return done(leanApi.chatSet(ch.id, on, chatLean(ch).mcp ?? null), on == null ? "Lean: follows the account" : on ? "Lean mode on for this chat" : "Lean mode off for this chat");
      }
      case "move": {
        const agent = d.profiles.find((x) => x.id === ch.profileId)?.agent;
        const to = d.profiles.find((p) => p.agent === agent && p.id !== ch.profileId && p.name.toLowerCase().startsWith(args.toLowerCase()));
        if (!args || !to) return d.say(args ? `No account “${args}”` : "Use: /move <account>");
        d.close();
        return done(api.moveChat(ch.id, to.id), `Moved to ${to.name}`);
      }
      default:
        return d.say(`Unknown /${name}`);
    }
  }
}

/** The user's commands, reloaded when the palette opens. */
export function useUserCommands(open: boolean): UserCommand[] {
  const [list, setList] = useState<UserCommand[]>([]);
  const load = useCallback(() => leanApi.commands().then((c) => setList(c.list)).catch(() => {}), []);
  useEffect(() => {
    if (open) load();
  }, [open, load]);
  return list;
}
