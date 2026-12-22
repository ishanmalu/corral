// "Agents together": race mode sheet, team file card, cross-agent second opinion.
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { api, type Chat, type Profile, type Snapshot } from "./api";
import type { MenuItem } from "./autopilotUi";
import { useArm } from "./useArm";
import { useKept } from "./useKept";
import { usePage } from "./usePage";
import "./raceUi.css";

export interface LaneView {
  chatId: string; title: string; account: string; agent: string; color: string; branch: string | null;
  files: number; added: number; deleted: number; check: [boolean, string] | null; tokens: number | null; running: boolean;
}
export interface RaceView { id: string; task: string; check: string; createdAt: number; kept: number | null; lanes: LaneView[] }
export interface TeamPreview {
  addCommands: string[]; changeCommands: string[]; addTemplates: string[]; changeTemplates: string[];
  leanAccounts: string[]; conventions: boolean; skipped: string[]; applied: boolean;
  /** What each added or changed command does, in full. */
  details?: string[];
}

export const teamEmpty = (pv: TeamPreview) => ![pv.addCommands, pv.changeCommands, pv.addTemplates, pv.changeTemplates, pv.leanAccounts].some((l) => l.length) && !pv.conventions;

/** What a team file would change, before you import it. */
export function TeamChanges({ pv }: { pv: TeamPreview }) {
  const line = (label: string, l: string[]) => l.length > 0 && <li><b>{label}</b> {l.join(", ")}</li>;
  return (
    <div className="share-pv small">
      {teamEmpty(pv) ? <p className="dim">Nothing to change: you already match that file.</p> : (
        <ul>
          {line("Add commands:", pv.addCommands.map((c) => "/" + c))}
          {line("Update commands:", pv.changeCommands.map((c) => "/" + c))}
          {line("Add templates:", pv.addTemplates)}
          {line("Update templates:", pv.changeTemplates)}
          {line("Lean settings for:", pv.leanAccounts)}
          {pv.conventions && <li><b>Replace project conventions</b></li>}
        </ul>
      )}
      {!!pv.details?.length && <div className="share-cmds"><b>What the commands do. Import only if you trust them:</b>{pv.details.map((d, i) => <pre key={i} className="share-full">{d}</pre>)}</div>}
      {!pv.details?.length && pv.addCommands.length + pv.changeCommands.length > 0 && <div className="share-cmds"><b>Open the file and read its commands first:</b> Corral couldn't show what they do.</div>}
      {pv.skipped.length > 0 && (
        <div className="share-cmds"><b>Left out, for safety:</b><ul>{pv.skipped.map((s) => <li key={s}>{s}</li>)}</ul></div>
      )}
    </div>
  );
}

export const togetherApi = {
  crossReview: (id: string) => invoke<string>("cross_review_get", { id }),
  setCrossReview: (id: string, who: "same" | "other") => invoke<string>("cross_review_set", { id, who }),
  races: () => invoke<RaceView[]>("races_list"),
  start: (profiles: string[], cwd: string, task: string, check: string) => invoke<RaceView>("race_start", { profiles, cwd, task, check }),
  check: (id: string) => invoke<RaceView>("race_check", { id }),
  keep: (id: string, lane: number) => invoke<string>("race_keep", { id, lane }),
  forget: (id: string) => invoke<void>("race_forget", { id }),
  exportTeam: (path: string, leanFrom: string | null) => invoke<void>("team_export", { path, leanFrom }),
  importTeam: (path: string, preview: boolean) => invoke<TeamPreview>("team_import", { path, preview }),
  conventions: () => invoke<string>("team_conventions"),
  setConventions: (text: string) => invoke<void>("team_conventions_set", { text }),
};

const OTHER: Record<string, string> = { claude: "Codex", codex: "Claude" };

/** Chat menu item: the other agent reviews this chat's turns (or back to the usual second opinion). */
export function crossReviewMenu(c: Chat, agent: string, say: (m: string) => void): MenuItem[] {
  const other = OTHER[agent];
  if (!other) return [];
  return [{
    label: `Second opinion from ${other}…`,
    run: async () => {
      try {
        const now = await togetherApi.crossReview(c.id);
        const next = now === "other" ? "same" : "other";
        await togetherApi.setCrossReview(c.id, next);
        say(next === "other" ? `${other} now reviews each turn of “${c.title}”` : `“${c.title}” is back to the usual second opinion`);
      } catch (e) {
        say(String(e));
      }
    },
  }];
}

const short = (n: number) => (n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${Math.round(n / 1e3)}k` : String(n));

/** Race the same task on two agents or accounts, each in its own worktree, then keep one. */
export function RacePanel(props: { snap: Snapshot; folder?: string; onClose: () => void; onToast: (m: string) => void; onOpen: (id: string) => void }) {
  const accts = props.snap.profiles.filter((p: Profile) => !["web", "chat", "shell", "ssh"].includes(p.agent));
  const pick = (agent: string, not?: string) => accts.find((p) => p.agent === agent && p.id !== not)?.id ?? accts.find((p) => p.id !== not)?.id ?? "";
  const [lanes, setLanes] = useState<string[]>(() => { const a = pick("claude"); return [a, pick("codex", a)]; });
  // What you typed waits here when you close this with Esc.
  const [cwd, setCwd] = useKept("race:cwd:" + (props.folder ?? ""), props.folder ?? "");
  const [task, setTask] = useKept("race:task", "");
  const [check, setCheck] = useKept("race:check", "");
  const [armed, arm] = useArm(4000);
  const page = useRef<HTMLDivElement>(null);
  usePage(page);
  const [races, setRaces] = useState<RaceView[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const load = () => togetherApi.races().then(setRaces).catch((e) => props.onToast(String(e)));
  useEffect(() => {
    load();
    const t = setInterval(() => !document.hidden && load(), 5000);
    const k = (e: KeyboardEvent) => e.key === "Escape" && props.onClose();
    window.addEventListener("keydown", k, true);
    return () => { clearInterval(t); window.removeEventListener("keydown", k, true); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const act = async (key: string, f: () => Promise<unknown>, ok?: string) => {
    setBusy(key);
    try {
      const r = await f();
      if (ok || typeof r === "string") props.onToast(ok ?? String(r));
      await load();
    } catch (e) {
      props.onToast(String(e));
    } finally {
      setBusy(null);
    }
  };
  const start = () => act("start", async () => { await togetherApi.start(lanes, cwd, task, check); setTask(""); }, `Compare started: ${lanes.length} agents got the task`);
  const acctSel = (v: string, set: (s: string) => void, label: string) => (
    <label className="rc-f">
      <span className="dim small">{label}</span>
      <select value={v} onChange={(e) => set(e.target.value)}>
        {accts.map((p) => <option key={p.id} value={p.id}>{p.name} · {p.agent}</option>)}
      </select>
    </label>
  );
  return (
    <div className="ins-scrim" onMouseDown={props.onClose}>
      <div className="ins-sheet rc" onMouseDown={(e) => e.stopPropagation()} ref={page} role="dialog" aria-modal="true" aria-label="Compare agents">
        <div className="c-head">
          <span>Compare</span>
          <span className="dim small">same task on 2–4 agents, each in its own worktree · keep the best result</span>
          <span className="grow" />
          <button className="c-x" title="Close (esc)" onClick={props.onClose}>×</button>
        </div>
        <div className="rc-body">
          <div className="rc-new card">
            <div className="rc-row">
              {lanes.map((v, i) => (
                <span key={i} className="rc-pick">
                  {acctSel(v, (s) => setLanes(lanes.map((x, j) => (j === i ? s : x))), `Agent ${"ABCD"[i]}`)}
                  {lanes.length > 2 && <button className="c-x" title="Remove" aria-label={`Remove agent ${"ABCD"[i]}`} onClick={() => setLanes(lanes.filter((_, j) => j !== i))}>×</button>}
                </span>
              ))}
              {lanes.length < 4 && <button className="btn" onClick={() => setLanes([...lanes, accts.find((p) => !lanes.includes(p.id))?.id ?? accts[0]?.id ?? ""])}>+ agent</button>}
              <label className="rc-f grow"><span className="dim small">Repo folder</span><input value={cwd} onChange={(e) => setCwd(e.target.value)} placeholder="~/code/app" /></label>
            </div>
            <textarea rows={3} value={task} onChange={(e) => setTask(e.target.value)} placeholder="The task every agent gets…" aria-label="Task" />
            <div className="rc-row">
              <label className="rc-f grow"><span className="dim small">Check (optional) · decides “tests passed”</span><input value={check} onChange={(e) => setCheck(e.target.value)} placeholder="bun test" /></label>
              <button className="btn primary" disabled={lanes.some((l) => !l) || !task.trim() || !cwd.trim() || busy === "start"} onClick={start}>{busy === "start" ? "Starting…" : `Compare ${lanes.length}`}</button>
            </div>
            {accts.length < 2 && <p className="dim small">Add a second coding account (Claude, Codex, Gemini…) to compare.</p>}
          </div>
          {races.length === 0 && <p className="dim small rc-empty">Nothing compared yet.</p>}
          {races.map((r) => {
            const sizes = r.lanes.map((l) => l.added + l.deleted);
            const smaller = sizes.indexOf(Math.min(...sizes));
            return (
              <div key={r.id} className={"rc-race card" + (r.kept != null ? " done" : "")}>
                <div className="card-h">
                  <span className="rc-task">{r.task}</span>
                  <span className="dim small">{new Date(r.createdAt).toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" })}</span>
                </div>
                <div className="rc-lanes">
                  {r.lanes.map((l, i) => (
                    <div key={l.chatId} className={"rc-lane" + (r.kept === i ? " kept" : r.kept != null ? " lost" : "")}>
                      <div className="rc-who"><i style={{ background: l.color }} />{l.account}<span className="dim small">{l.agent === "codex" ? "Codex" : "Claude"}</span>{l.running && <span className="rc-live">running</span>}</div>
                      <dl>
                        <dt>Diff</dt><dd>{l.files} file{l.files === 1 ? "" : "s"} · <span className="add">+{l.added}</span> <span className="del">−{l.deleted}</span>{i === smaller && sizes[i] > 0 && new Set(sizes).size > 1 && <span className="rc-tag">smaller</span>}</dd>
                        <dt>Check</dt><dd title={l.check?.[1]}>{!r.check ? <span className="dim">none set</span> : l.check == null ? <span className="dim">not run</span> : l.check[0] ? <span className="add">passed</span> : <span className="del">failed</span>}</dd>
                        <dt>Tokens</dt><dd>{l.tokens == null ? <span className="dim">n/a</span> : short(l.tokens)}</dd>
                      </dl>
                      <div className="rc-acts">
                        {r.kept == null ? (
                          <>
                            <button className="btn" onClick={() => { props.onOpen(l.chatId); props.onClose(); }}>Open chat</button>
                            <button className="btn primary" disabled={!!busy} title="Merges this one, then deletes the other worktrees and branches" onClick={() => { if (arm(`${r.id}:${i}`)) act(`keep${r.id}`, () => togetherApi.keep(r.id, i)); }}>{armed === `${r.id}:${i}` ? `Merge ${l.branch ?? l.account} and delete ${r.lanes.filter((_, j) => j !== i).map((x) => x.branch ?? x.account).join(", ")}?` : "Keep this"}</button>
                          </>
                        ) : r.kept === i ? <span className="add small">kept · merged</span> : <span className="dim small">discarded</span>}
                      </div>
                    </div>
                  ))}
                </div>
                <div className="rc-foot">
                  {r.kept == null && r.check && <button className="btn" disabled={!!busy} onClick={() => act(`check${r.id}`, () => togetherApi.check(r.id), "Check finished")}>{busy === `check${r.id}` ? "Running check…" : `Run check · ${r.check}`}</button>}
                  {r.kept == null && <span className="dim small">Keep this merges it into the branch you started from, then deletes the other worktrees and branches.</span>}
                  <span className="grow" />
                  <button className="btn" onClick={() => act(`f${r.id}`, () => togetherApi.forget(r.id))}>Remove from list</button>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

/** Settings → Data: one team file with commands, templates, lean settings and conventions. */
export function TeamCard({ onChange, onError }: { onChange: () => Promise<unknown>; onError: (m: string) => void }) {
  const [claude, setClaude] = useState<Profile[]>([]);
  const [leanFrom, setLeanFrom] = useState<string>("");
  useEffect(() => {
    api.state().then((s) => { const c = s.profiles.filter((p) => p.agent === "claude"); setClaude(c); setLeanFrom(c[0]?.id ?? ""); }).catch(() => {});
  }, []);
  const [pending, setPending] = useState<{ path: string; pv: TeamPreview } | null>(null);
  const [conv, setConv] = useState<string | null>(null);
  const [saved, setSaved] = useState("");
  useEffect(() => { togetherApi.conventions().then((c) => { setConv(c); setSaved(c); }).catch(() => setConv("")); }, []);
  const run = async (f: () => Promise<unknown>) => { try { await f(); } catch (e) { onError(String(e)); } };
  const doExport = () => run(async () => {
    const { save } = await import("@tauri-apps/plugin-dialog");
    const path = await save({ defaultPath: "corral-team.json", filters: [{ name: "JSON", extensions: ["json"] }] });
    if (!path) return;
    await togetherApi.exportTeam(path, leanFrom || null);
    onError("Team file exported");
  });
  const doPreview = () => run(async () => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const path = await open({ multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] });
    if (!path || Array.isArray(path)) return;
    setPending({ path, pv: await togetherApi.importTeam(path, true) });
  });
  const doImport = () => run(async () => {
    if (!pending) return;
    await togetherApi.importTeam(pending.path, false);
    setPending(null);
    onError("Team setup imported");
    const c = await togetherApi.conventions();
    setConv(c);
    setSaved(c);
    await onChange();
  });
  const pv = pending?.pv;
  const empty = pv && teamEmpty(pv);
  return (
    <div className="card">
      <div className="card-h"><span>Team setup</span></div>
      <p className="dim small">
        One file for the team: custom / commands, chat templates, lean settings and project conventions. Never keys, folders, accounts,
        MCP servers or permission settings. Importing shows what changes first, adds and updates, and never removes anything.
      </p>
      {pv && <TeamChanges pv={pv} />}
      <div className="rc-row">
        {pending ? (
          <>
            {!empty && <button className="btn primary" onClick={doImport}>Import</button>}
            <button className="btn" onClick={() => setPending(null)}>Cancel</button>
          </>
        ) : (
          <>
            <label className="rc-f"><span className="dim small">Lean settings from</span>
              <select value={leanFrom} onChange={(e) => setLeanFrom(e.target.value)}>
                <option value="">don’t include</option>
                {claude.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
              </select>
            </label>
            <button className="btn" onClick={doExport}>Export team file…</button>
            <button className="btn" onClick={doPreview}>Import…</button>
          </>
        )}
      </div>
      <label className="rc-f" style={{ marginTop: 10 }}>
        <span className="dim small">Project conventions (shared in the team file)</span>
        <textarea rows={4} value={conv ?? ""} onChange={(e) => setConv(e.target.value)} placeholder="Use bun. Small commits. Ask before adding dependencies." />
      </label>
      {conv !== null && conv !== saved && (
        <button className="btn" style={{ marginTop: 6 }} onClick={() => run(async () => { await togetherApi.setConventions(conv); setSaved(conv); onError("Conventions saved"); })}>Save conventions</button>
      )}
    </div>
  );
}

/** Dev mock (bun run dev in a browser). Returns undefined for commands it doesn't own. */
export function togetherMock(cmd: string, a: any): unknown {
  const lane = (chatId: string, account: string, agent: string, color: string, files: number, added: number, deleted: number, check: [boolean, string] | null, tokens: number | null): LaneView =>
    ({ chatId, title: "api", account, agent, color, branch: `corral/api-${chatId}`, files, added, deleted, check, tokens, running: false });
  const m = togetherMock as any;
  m.races ??= [{ id: "r1", task: "Add rate limiting to the login endpoint", check: "bun test", createdAt: Date.now() - 1800_000, kept: null,
    lanes: [lane("c1", "This Mac", "claude", "#7c9cff", 3, 84, 12, [true, "12 pass"], 182_000), lane("c3", "Acme", "codex", "#4f8df9", 5, 201, 40, [false, "1 fail"], null)] }];
  m.cross ??= {};
  switch (cmd) {
    case "cross_review_get": return m.cross[a.id] ?? "same";
    case "cross_review_set": m.cross[a.id] = a.who; return a.who;
    case "races_list": return m.races;
    case "race_start": { const r = { id: Math.random().toString(16).slice(2), task: a.task, check: a.check, createdAt: Date.now(), kept: null, lanes: [lane("x1", "This Mac", "claude", "#7c9cff", 0, 0, 0, null, 0), lane("x2", "Acme", "codex", "#4f8df9", 0, 0, 0, null, null)] }; m.races.unshift(r); return r; }
    case "race_check": return m.races.find((r: RaceView) => r.id === a.id);
    case "race_keep": { const r = m.races.find((r: RaceView) => r.id === a.id); r.kept = a.lane; return `Merged ${r.lanes[a.lane].branch} into main`; }
    case "race_forget": m.races = m.races.filter((r: RaceView) => r.id !== a.id); return null;
    case "team_conventions": return m.conv ?? "Use bun. Small commits.";
    case "team_conventions_set": m.conv = a.text; return null;
    case "team_export": return null;
    case "team_import": return { addCommands: ["ship"], changeCommands: [], addTemplates: ["Bugfix"], changeTemplates: [], leanAccounts: ["This Mac"], conventions: true, details: ["/ship does: /until release the app until: bun test && ./scripts/release.sh --publish"], skipped: ["template Yolo: permission mode \"bypassPermissions\" not imported (uses your default)"], applied: !a.preview };
  }
  return undefined;
}
