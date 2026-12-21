import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { runs as runApi, templates, type RunView, type Template } from "./boardApi";
import { ago } from "./usage";
import { UndoTurns } from "./awayUi";
import { PixelLogo } from "./Logo";

/** Starter agents: a name, what it does, and when it runs. */
const STARTERS: Omit<Template, "id" | "folder">[] = [
  { name: "Code reviewer", agent: "claude", worktree: false, structured: true, mode: "plan", model: "opus", schedule: null,
    prompt: "Review the changes since the last commit on main. List real bugs, security issues and missing tests, most important first. Don't edit files." },
  { name: "Test writer", agent: "claude", worktree: true, structured: true, mode: "acceptEdits", model: "sonnet", schedule: null,
    prompt: "Find the most important untested code paths and add focused tests for them. Run the tests and make sure they pass." },
  { name: "Nightly fixer", agent: "claude", worktree: true, structured: true, mode: "acceptEdits", model: "sonnet", schedule: "0 2 * * *",
    prompt: "Run the test suite and linters. Fix what fails, one small commit per fix, on this worktree's branch. Stop if nothing fails." },
  { name: "Dependency checker", agent: "claude", worktree: true, structured: true, mode: "acceptEdits", model: "sonnet", schedule: "0 9 * * 1",
    prompt: "Check for outdated or vulnerable dependencies. Update the safe ones, run the tests, and summarise what changed and what you left." },
  { name: "Docs keeper", agent: "claude", worktree: true, structured: true, mode: "acceptEdits", model: "haiku", schedule: null,
    prompt: "Update the README and docs to match the code as it is now. Keep it short and plain." },
];

const SCHEDULES: [string, string][] = [
  ["", "Only when I start it"],
  ["0 * * * *", "Every hour"],
  ["0 9 * * 1-5", "Weekdays at 9"],
  ["0 2 * * *", "Every night at 2"],
  ["0 9 * * 1", "Mondays at 9"],
];
const MODELS: [string, string][] = [["", "Account default"], ["opus", "Opus"], ["sonnet", "Sonnet"], ["haiku", "Haiku"], ["opusplan", "Opus plan"]];
const MODES: [string, string][] = [["manual", "Ask first"], ["acceptEdits", "Accept edits"], ["plan", "Plan only"], ["auto", "Auto"]];

const when = (cron: string | null | undefined) => (cron ? SCHEDULES.find((x) => x[0] === cron)?.[1] ?? `cron ${cron}` : "On demand");

type Acct = { id: string; name: string; agent: string };
export function AgentsPage(props: {
  agents: string[];
  accounts: Acct[];
  folders: string[];
  say: (m: string) => void;
  onClose: () => void;
  onOpenChat: (id: string) => void;
}) {
  const [list, setList] = useState<Template[] | null>(null);
  const [edit, setEdit] = useState<Template | null>(null);
  const [atLogin, setAtLogin] = useState(false);
  useEffect(() => { invoke<boolean>("login_item_get").then(setAtLogin).catch(() => {}); }, []);
  const [feed, setFeed] = useState<RunView[]>([]);
  const [steps, setSteps] = useState<string | null>(null);
  const load = () => templates.list().then(setList).catch((e) => props.say(String(e)));
  const loadFeed = () => runApi.list().then((r) => setFeed(r ?? [])).catch(() => {});
  useEffect(() => { load(); loadFeed(); const t = window.setInterval(loadFeed, 5000); return () => window.clearInterval(t); }, []);
  const act = async (f: () => Promise<unknown>, done: string) => { try { const m = await f(); props.say(typeof m === "string" && m ? m : done); } catch (e) { props.say(String(e)); } loadFeed(); };
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); edit ? setEdit(null) : props.onClose(); } };
    window.addEventListener("keydown", k, true);
    return () => window.removeEventListener("keydown", k, true);
  }, [edit, props]);

  const save = async (t: Template) => {
    try { await templates.save(t); setEdit(null); await load(); props.say(`Saved ${t.name}`); } catch (e) { props.say(String(e)); }
  };
  const run = async (t: Template) => {
    try { const c = await templates.use(t.id, t.folder ?? props.folders[0] ?? null); props.onOpenChat(c.id); } catch (e) { props.say(String(e)); }
  };
  const blank = (): Template => ({ id: "", name: "", agent: "claude", worktree: false, structured: true, mode: "acceptEdits", prompt: "", folder: props.folders[0] ?? null, model: null, schedule: null });
  const scheduled = (list ?? []).filter((t) => t.schedule).length;

  return (
    <div className="ag-page">
      <header className="ag-top" data-tauri-drag-region>
        <div><b>Agents</b><span className="dim"> · {list?.length ?? 0} saved{scheduled ? ` · ${scheduled} on a schedule (your Mac stays awake for them)` : ""}</span></div>
        <div className="grow" data-tauri-drag-region />
        <label className="ag-login" title="So scheduled agents keep running after a restart">
          <input type="checkbox" checked={atLogin} onChange={async (e) => { const on = e.target.checked; try { await invoke("login_item_set", { on }); setAtLogin(on); } catch (x) { props.say(String(x)); } }} /> Open Corral at login
        </label>
        <button className="btn" title="Save your agents, commands and team conventions to a file teammates can import" onClick={async () => {
          try { const { save } = await import("@tauri-apps/plugin-dialog"); const path = await save({ defaultPath: "corral-team.json", filters: [{ name: "JSON", extensions: ["json"] }] }); if (path) { await invoke("team_export", { path, leanFrom: null }); props.say("Team file saved: share it with your team"); } } catch (e) { props.say(String(e)); }
        }}>Share with team</button>
        <button className="btn" title="Add agents from a teammate's file (you see what changes first)" onClick={async () => {
          try {
            const { open } = await import("@tauri-apps/plugin-dialog"); const path = await open({ multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] });
            if (!path || Array.isArray(path)) return;
            const pv = await invoke<{ addTemplates: string[]; changeTemplates: string[]; addCommands: string[] }>("team_import", { path, preview: true });
            const what = [pv.addTemplates.length && `add ${pv.addTemplates.length} agents (${pv.addTemplates.join(", ")})`, pv.changeTemplates.length && `update ${pv.changeTemplates.join(", ")}`, pv.addCommands.length && `add ${pv.addCommands.length} commands`].filter(Boolean).join("; ");
            if (!what) return props.say("Nothing new in that file.");
            if (confirm(`Import will ${what}. Go ahead?`)) { await invoke("team_import", { path, preview: false }); load(); props.say("Imported"); }
          } catch (e) { props.say(String(e)); }
        }}>Import</button>
        <button className="btn primary" onClick={() => setEdit(blank())}>New agent</button>
        <button className="btn" onClick={props.onClose}>Close <kbd>esc</kbd></button>
      </header>
      <div className="ag-body">
        {feed.length > 0 && (
          <>
            <h3 className="ag-sub" style={{ marginTop: 0 }}>Results</h3>
            <div className="rf-list">
              {feed.slice(0, 12).map((r) => (<div key={r.id}>
                <div className={"rf-row" + (r.outcome ? " done" : "")} key={r.id}>
                  <span className={"rf-dot" + (r.running ? " live" : r.outcome?.startsWith("skipped") ? " skip" : "")} />
                  <b>{r.name}</b>
                  <span className="dim small">{r.scheduled ? "scheduled" : "manual"} · {ago(r.startedAt)} · {r.folder.split("/").pop()}</span>
                  <span className="rf-ch">{r.outcome?.startsWith("skipped") ? r.outcome : r.running ? "working…" : r.changes ?? "no changes"}</span>
                  <div className="grow" />
                  {!r.outcome && !r.running && r.chatId && <>
                    <button className="btn" onClick={() => props.onOpenChat(r.chatId)}>Open</button>
                    <button className="btn" onClick={() => setSteps(steps === r.chatId ? null : r.chatId)}>{steps === r.chatId ? "Hide steps" : "Steps"}</button>
                    {r.changes && <button className="btn primary" onClick={() => act(() => runApi.keep(r.id), "Kept")}>{r.branch ? "Merge" : "Keep"}</button>}
                    <button className="btn" onClick={() => { if (confirm(`Discard ${r.name}'s run? Its chat${r.branch ? " and branch" : ""} will be deleted.`)) act(() => runApi.discard(r.id), "Discarded"); }}>Discard</button>
                  </>}
                  {r.outcome && !r.outcome.startsWith("skipped") && <span className="dim small">{r.outcome}</span>}
                </div>
                {steps === r.chatId && <div className="rf-steps"><UndoTurns chatId={r.chatId} say={props.say} /></div>}
              </div>))}
            </div>
            <h3 className="ag-sub">Saved agents</h3>
          </>
        )}
        {list && list.length === 0 && <p className="dim">No agents yet. Start from one below, or make your own.</p>}
        <div className="ag-grid">
          {(list ?? []).map((t) => (
            <div className="ag-card" key={t.id}>
              <div className="ag-h"><PixelLogo id={t.agent} size={16} /><b>{t.name}</b>{t.schedule && <span className="ag-live">● scheduled</span>}</div>
              <p className="ag-p">{t.prompt || <span className="dim">No standing instructions</span>}</p>
              <div className="ag-meta">
                <span>{t.model ?? "default model"}</span><span>{t.folder?.split("/").pop() ?? "asks for a folder"}</span>
                <span>{when(t.schedule)}</span>{t.on && <span>on {t.on === "ci" ? "CI failure" : "new issue"}</span>}{t.worktree && <span>own worktree</span>}
              </div>
              <div className="ag-acts">
                <button className="btn primary" onClick={() => run(t)}>Run now</button>
                <button className="btn" onClick={() => setEdit(t)}>Edit</button>
                <button className="btn" onClick={async () => { await templates.remove(t.id).catch((e) => props.say(String(e))); load(); }}>Delete</button>
              </div>
            </div>
          ))}
        </div>
        <Notes folders={props.folders} say={props.say} />
        <h3 className="ag-sub">Start from</h3>
        <div className="ag-grid">
          {STARTERS.map((s) => (
            <button className="ag-card ag-starter" key={s.name} onClick={() => setEdit({ ...s, id: "", folder: props.folders[0] ?? null })}>
              <div className="ag-h"><PixelLogo id={s.agent} size={16} /><b>{s.name}</b></div>
              <p className="ag-p">{s.prompt}</p>
              <div className="ag-meta"><span>{s.model}</span><span>{when(s.schedule)}</span></div>
            </button>
          ))}
        </div>
      </div>
      {edit && <Editor t={edit} agents={props.agents} accounts={props.accounts} folders={props.folders} onSave={save} onCancel={() => setEdit(null)} />}
    </div>
  );
}

function Editor({ t: t0, agents, accounts, folders, onSave, onCancel }: { t: Template; agents: string[]; accounts: Acct[]; folders: string[]; onSave: (t: Template) => void; onCancel: () => void }) {
  const [t, setT] = useState<Template>(t0);
  const custom = !!t.schedule && !SCHEDULES.some((x) => x[0] === t.schedule);
  const seg = (opts: [string, string][], v: string, set: (v: string) => void) => (
    <div className="seg">{opts.map(([k, l]) => <button key={k} className={v === k ? "on" : ""} onClick={() => set(k)}>{l}</button>)}</div>
  );
  return (
    <div className="scrim" onMouseDown={onCancel}>
      <div className="ag-edit" onMouseDown={(e) => e.stopPropagation()}>
        <h3>{t.id ? "Edit agent" : "New agent"}</h3>
        <label>Name<input autoFocus value={t.name} onChange={(e) => setT({ ...t, name: e.target.value })} placeholder="Code reviewer" /></label>
        <label>Agent{seg(agents.map((a) => [a, a]), t.agent, (a) => setT({ ...t, agent: a, structured: a === "claude" && t.structured }))}</label>
        <label>Account
          <select value={t.account ?? ""} onChange={(e) => { const a = accounts.find((x) => x.id === e.target.value); setT({ ...t, account: a?.id ?? null, agent: a?.agent ?? t.agent, structured: (a?.agent ?? t.agent) === "claude" && t.structured }); }}>
            <option value="">Any {t.agent} account (the one with the most room)</option>
            {accounts.filter((a) => a.agent === t.agent || a.agent === "ssh").map((a) => <option key={a.id} value={a.id}>{a.name}{a.agent === "ssh" ? " · another machine (SSH)" : ""}</option>)}
          </select>
        </label>
        <label>Folder
          <select value={t.folder ?? ""} onChange={(e) => setT({ ...t, folder: e.target.value || null })}>
            <option value="">Ask each time</option>
            {folders.map((f) => <option key={f} value={f}>{f}</option>)}
          </select>
        </label>
        {t.agent === "claude" && <label>Model{seg(MODELS, t.model ?? "", (m) => setT({ ...t, model: m || null }))}</label>}
        {t.agent === "claude" && <label>Permissions{seg(MODES, t.mode ?? "manual", (m) => setT({ ...t, mode: m, structured: true }))}</label>}
        <label>Instructions<textarea rows={5} value={t.prompt} onChange={(e) => setT({ ...t, prompt: e.target.value })} placeholder="What this agent does every time it starts" /></label>
        <label>Runs
          {seg(custom ? [...SCHEDULES, [t.schedule!, "Custom"]] : SCHEDULES, t.schedule ?? "", (s) => setT({ ...t, schedule: s || null }))}
          <input className="ag-cron" value={t.schedule ?? ""} placeholder="or a cron: min hour day month weekday" onChange={(e) => setT({ ...t, schedule: e.target.value || null })} />
        </label>
        <label>Also runs when
          <div className="seg">{([["", "Never"], ["issue", "A new GitHub issue (from you or collaborators)"], ["ci", "CI fails"]] as [string, string][]).map(([k, l]) => (
            <button key={k} className={(t.on ?? "") === k ? "on" : ""} onClick={() => setT({ ...t, on: (k || null) as Template["on"] })}>{l}</button>
          ))}</div>
          {t.on && <span className="dim small">Checks every 3 minutes with the GitHub CLI (gh) in the agent's folder. The issue or failed run is added to its instructions.</span>}
        </label>
        <div className="ag-caps">
          <label>Max runs a day<input type="number" min={0} value={t.maxPerDay ?? ""} placeholder="no cap" onChange={(e) => setT({ ...t, maxPerDay: e.target.value ? Math.max(0, +e.target.value) : null })} /></label>
          <label>Skip when account has under<input type="number" min={0} max={100} value={t.minRoom ?? ""} placeholder="—" onChange={(e) => setT({ ...t, minRoom: e.target.value ? Math.min(100, Math.max(0, +e.target.value)) : null })} /> % left</label>
        </div>
        <label className="ag-check"><input type="checkbox" checked={t.worktree} onChange={(e) => setT({ ...t, worktree: e.target.checked })} /> Work in its own git worktree, so it never touches your checkout</label>
        {(t.schedule || t.on) && !t.folder && <p className="warn-t">An agent that runs on its own needs a folder.</p>}
        <div className="ag-acts">
          <button className="btn primary" disabled={!t.name.trim() || ((!!t.schedule || !!t.on) && !t.folder)} onClick={() => onSave(t)}>Save</button>
          <button className="btn" onClick={onCancel}>Cancel</button>
        </div>
      </div>
    </div>
  );
}

/** Shared notes per project, given to every agent that runs there. */
function Notes({ folders, say }: { folders: string[]; say: (m: string) => void }) {
  const [folder, setFolder] = useState(folders[0] ?? "");
  const [text, setText] = useState("");
  const [saved, setSaved] = useState("");
  useEffect(() => { if (folder) invoke<string>("project_notes_get", { folder }).then((t) => { setText(t); setSaved(t); }).catch(() => {}); }, [folder]);
  if (!folders.length) return null;
  return (
    <>
      <h3 className="ag-sub">Project notes</h3>
      <div className="ag-card ag-notes">
        <div className="ds-row">
          <select value={folder} onChange={(e) => setFolder(e.target.value)}>{folders.map((f) => <option key={f} value={f}>{f}</option>)}</select>
          <span className="dim small">Every agent that runs here reads these first: decisions, conventions, what not to touch.</span>
          <div className="grow" />
          <button className="btn primary" disabled={text === saved} onClick={async () => { try { await invoke("project_notes_set", { folder, text }); setSaved(text); say("Notes saved"); } catch (e) { say(String(e)); } }}>Save</button>
        </div>
        <textarea rows={5} value={text} onChange={(e) => setText(e.target.value)} placeholder={"- We use bun, not npm\n- Don't touch the payments folder\n- Keep components under 300 lines"} />
      </div>
    </>
  );
}
