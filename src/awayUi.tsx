// Safe unattended work: keep awake, safe-command lists, per-turn undo,
// task chains and the "While you were away" card.
// Core: crates/corral-core/src/{safety,checkpoints,unattended}.rs.
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import type { Profile } from "./api";
import { useKept } from "./useKept";
import type { Task } from "./boardApi";
import "./awayUi.css";

export interface Rules { allow: string[]; ask: string[] }
export interface SafetyPrefs { enabled: boolean; global: Rules; projects: Record<string, Rules> }
export interface Checkpoint { ref: string; at: number; label: string; changed: string[] }
export interface Chain { next: string; profileId: string | null }
export interface AwayItem { at: number; kind: "finished" | "failed" | "needs"; chatId: string; title: string; detail: string }
export interface AwaySummary { since: number; finished: AwayItem[]; failed: AwayItem[]; needs: AwayItem[] }
export interface AwakeStatus { on: boolean; held: boolean; reason: string | null }

export const awayApi = {
  awake: () => invoke<AwakeStatus>("keep_awake_get"),
  setAwake: (on: boolean) => invoke<AwakeStatus>("keep_awake_set", { on }),
  safety: () => invoke<SafetyPrefs>("safety_get"),
  setSafety: (prefs: SafetyPrefs) => invoke<SafetyPrefs>("safety_set", { prefs }),
  defaults: () => invoke<Rules>("safety_defaults"),
  checkpoints: (id: string) => invoke<Checkpoint[]>("chat_checkpoints", { id }),
  undo: (id: string, checkpoint: string) => invoke<number>("chat_undo", { id, checkpoint }),
  chains: () => invoke<Record<string, Chain>>("task_chains"),
  setChain: (task: string, next: string | null, profileId: string | null) => invoke<Record<string, Chain>>("task_chain_set", { task, next, profileId }),
  ping: () => invoke<AwaySummary | null>("away_ping"),
  summary: () => invoke<AwaySummary>("away_summary"),
};

/** Reopen the "While you were away" card (from ⌘K). */
export const openAway = () => window.dispatchEvent(new Event("corral:away"));

const ago = (t: number) => {
  const m = Math.round((Date.now() - t) / 60000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  return h < 24 ? `${h} h ago` : new Date(t).toLocaleDateString();
};
const clock = (t: number) => new Date(t).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

// ---------------- Settings: keep awake + safe-command lists ----------------

function RulesEditor({ r, set }: { r: Rules; set: (r: Rules) => void }) {
  return (
    <div className="aw-rules">
      <label>
        <span className="aw-lab ok">Always allow</span>
        <textarea rows={5} value={r.allow.join("\n")} onChange={(e) => set({ ...r, allow: e.target.value.split("\n") })} spellCheck={false} />
      </label>
      <label>
        <span className="aw-lab bad">Always ask</span>
        <textarea rows={5} value={r.ask.join("\n")} onChange={(e) => set({ ...r, ask: e.target.value.split("\n") })} spellCheck={false} />
      </label>
    </div>
  );
}

export function UnattendedSettings({ say }: { say: (m: string) => void }) {
  const [awake, setAwake] = useState<AwakeStatus | null>(null);
  const [saved, setP] = useState<SafetyPrefs | null>(null);
  // Edits not saved yet stay while Settings is closed or on another page.
  const [mine, setMine] = useKept<SafetyPrefs | null>("settings:safety", null);
  const p = mine ?? saved;
  const dirty = !!mine;
  const [newProj, setNewProj] = useState("");
  useEffect(() => {
    awayApi.awake().then(setAwake).catch(() => {});
    awayApi.safety().then(setP).catch((e) => say(String(e)));
  }, [say]);
  const edit = (next: SafetyPrefs) => setMine(next);
  const clean = (r: Rules): Rules => ({ allow: r.allow.map((s) => s.trim()).filter(Boolean), ask: r.ask.map((s) => s.trim()).filter(Boolean) });
  const save = async (next = p) => {
    if (!next) return;
    try {
      const projects = Object.fromEntries(Object.entries(next.projects).map(([k, r]) => [k, clean(r)]));
      setP(await awayApi.setSafety({ ...next, global: clean(next.global), projects }));
      setMine(null);
      say("Safe-command lists saved");
    } catch (e) {
      say(String(e));
    }
  };

  return (
    <div className="s-sec aw-settings">
      <h2>Unattended</h2>
      <div className="card">
        <div className="card-h"><span>Keep awake while working</span></div>
        <label className="lean-row" style={{ cursor: "pointer" }}>
          <span>
            Stop the Mac from sleeping while a chat works, autopilot has queued work, a task runs, or an approval waits
            <span className="dim small"> · lets go once everything is idle (the screen can still turn off)</span>
          </span>
          <input type="checkbox" checked={!!awake?.on} onChange={(e) => awayApi.setAwake(e.target.checked).then(setAwake).catch((x) => say(String(x)))} />
        </label>
        {awake?.on && (
          <p className="dim small aw-status">
            <i className={"aw-dot" + (awake.held ? " on" : "")} />
            {awake.held ? `Keeping awake: ${awake.reason ?? "work in progress"}` : "Idle: the Mac may sleep as usual"}
          </p>
        )}
      </div>

      {p && (
        <div className="card">
          <div className="card-h">
            <span>Safe-command lists</span>
            <span className="dim small">checked before every tool call</span>
          </div>
          <label className="lean-row" style={{ cursor: "pointer" }}>
            <span>
              Use these lists
              <span className="dim small"> · anything not listed still asks, as it does now</span>
            </span>
            <input type="checkbox" checked={p.enabled} onChange={(e) => save({ ...p, enabled: e.target.checked })} />
          </label>
          <p className="dim small aw-help">
            One rule per line: <code>Read</code>, <code>Bash(git status*)</code>, <code>WebFetch</code>. <code>*</code> is any text.
            Commands joined with <code>&&</code>, <code>;</code> or <code>|</code> are checked part by part: one part on the ask list asks, and
            a command is allowed only if every part is on the allow list and it has no <code>$(…)</code>, backticks or redirects. Ask wins over allow.
          </p>
          <div className="card-sub">Everywhere</div>
          <RulesEditor r={p.global} set={(global) => edit({ ...p, global })} />
          {Object.entries(p.projects).map(([path, r]) => (
            <div key={path}>
              <div className="card-sub aw-proj">
                <span title={path}>{path}</span>
                <button className="aw-x" aria-label={`Remove rules for ${path}`} onClick={() => { const projects = { ...p.projects }; delete projects[path]; edit({ ...p, projects }); }}>Remove</button>
              </div>
              <RulesEditor r={r} set={(nr) => edit({ ...p, projects: { ...p.projects, [path]: nr } })} />
            </div>
          ))}
          <div className="aw-row">
            <input placeholder="/full/path/to/project" value={newProj} onChange={(e) => setNewProj(e.target.value)} />
            <button
              className="btn"
              disabled={!newProj.trim().startsWith("/")}
              onClick={() => { edit({ ...p, projects: { ...p.projects, [newProj.trim().replace(/\/+$/, "")]: { allow: [], ask: [] } } }); setNewProj(""); }}
            >
              Add project rules
            </button>
          </div>
          <div className="aw-row aw-end">
            <button className="btn" onClick={() => awayApi.defaults().then((global) => edit({ ...p, global })).catch(() => {})}>Reset “Everywhere” to defaults</button>
            <button className="btn aw-primary" disabled={!dirty} onClick={() => save()}>Save</button>
          </div>
        </div>
      )}
    </div>
  );
}

// ---------------- Chat header: per-turn undo ----------------

export function UndoTurns({ chatId, say, hidden }: { chatId: string; say?: (m: string) => void; hidden?: boolean }) {
  const [open, setOpen] = useState(false);
  const [list, setList] = useState<Checkpoint[] | null>(null);
  const [failed, setFailed] = useState("");
  const pop = useRef<HTMLDivElement>(null);
  const [arm, setArm] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [at, setAt] = useState<{ top: number; right: number }>({ top: 40, right: 12 });
  const box = useRef<HTMLSpanElement>(null);
  const tell = say ?? ((m: string) => console.log(m));
  const load = useCallback(() => awayApi.checkpoints(chatId).then((l) => { setList(l); setFailed(""); }).catch((e) => setFailed(String(e))), [chatId]);
  useEffect(() => {
    if (!open) return;
    load();
    const close = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node) && !pop.current?.contains(e.target as Node)) setOpen(false); };
    const was = document.activeElement;
    pop.current?.focus();
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setOpen(false); if (was instanceof HTMLElement) was.focus(); } };
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", esc, true);
    return () => { document.removeEventListener("mousedown", close); document.removeEventListener("keydown", esc, true); };
  }, [open, load]);
  useEffect(() => { setOpen(false); setArm(null); }, [chatId]);
  // The header's "…" menu opens it when the button itself doesn't fit.
  useEffect(() => {
    const h = (e: Event) => { if ((e as CustomEvent<string>).detail !== chatId) return; setAt({ top: (box.current?.parentElement?.getBoundingClientRect().bottom ?? 36) + 10, right: 12 }); setOpen(true); };
    window.addEventListener("corral-undo", h);
    return () => window.removeEventListener("corral-undo", h);
  }, [chatId]);

  const undo = async (c: Checkpoint) => {
    setBusy(true);
    try {
      const n = await awayApi.undo(chatId, c.ref);
      tell(n ? `Undone: ${n} file${n === 1 ? "" : "s"} put back. “Before undo” can redo it.` : "Nothing to undo: the files already match.");
      setArm(null);
      await load();
    } catch (e) {
      tell(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <span className="aw-undo" ref={box}>
      {!hidden && <button title="Checkpoints: put the files back as they were before a turn" onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setAt({ top: r.bottom + 6, right: Math.max(8, window.innerWidth - r.right) });
          setOpen((o) => !o);
        }} aria-expanded={open}>
        ↶ Undo
      </button>}
      {/* On the page itself: the bar clips what hangs out of it. */}
      {open && createPortal(
        <div className="aw-pop" style={at} role="dialog" aria-label="Undo a turn" ref={pop} tabIndex={-1}>
          <div className="aw-pop-h">Before each turn <span className="dim small">· your branch and commits aren't touched</span></div>
          {failed ? (
            <div className="small aw-pad" role="alert">Couldn't read the checkpoints: {failed}</div>
          ) : list === null ? (
            <div className="dim small aw-pad">Loading…</div>
          ) : list.length === 0 ? (
            <div className="dim small aw-pad">No checkpoints yet. One is taken at the start of each turn when the chat's folder is a git repo.</div>
          ) : (
            list.map((c, i) => (
              <div key={c.ref} className="aw-ck">
                <div className="aw-ck-t">
                  <b>{c.label === "Before undo" ? "Before undo" : `Turn at ${clock(c.at)}`}</b>
                  <span className="dim small"> · {ago(c.at)}</span>
                  <div className="dim small" title={c.changed.join("\n")}>
                    {c.changed.length ? `${c.changed.length} file${c.changed.length === 1 ? "" : "s"} changed after: ${c.changed.slice(0, 3).join(", ")}${c.changed.length > 3 ? "…" : ""}` : "no file changes after it"}
                  </div>
                </div>
                {arm === c.ref ? (
                  <span className="aw-confirm">
                    <span className="small">{i > 0 ? "Later turns are undone too. " : ""}Put files back?</span>
                    <button className="aw-danger" disabled={busy} onClick={() => undo(c)}>Undo</button>
                    <button onClick={() => setArm(null)}>Cancel</button>
                  </span>
                ) : (
                  <button className="aw-btn" disabled={!c.changed.length} onClick={() => setArm(c.ref)}>
                    {c.label === "Before undo" ? "Redo" : "Undo this turn"}
                  </button>
                )}
              </div>
            ))
          )}
        </div>,
        document.body,
      )}
    </span>
  );
}

// ---------------- Task board: chains ----------------

let chains: Record<string, Chain> = {};
let profiles: Profile[] = [];
const subs = new Set<() => void>();
let loaded = 0;
const emit = () => subs.forEach((f) => f());
function refreshChains() {
  if (Date.now() - loaded < 2000) return;
  loaded = Date.now();
  Promise.all([awayApi.chains(), invoke<{ profiles: Profile[] }>("get_state")])
    .then(([c, s]) => { chains = c ?? {}; profiles = s?.profiles ?? []; emit(); })
    .catch(() => {});
}
function useChains() {
  return useSyncExternalStore(
    (f) => { subs.add(f); refreshChains(); return () => { subs.delete(f); }; },
    () => chains,
  );
}

export function ChainLine({ task, tasks, say }: { task: Task; tasks: Task[]; say?: (m: string) => void }) {
  const all = useChains();
  const [editing, setEditing] = useState(false);
  const c = all[task.id];
  const next = c && tasks.find((t) => t.id === c.next);
  const acct = c?.profileId ? profiles.find((p) => p.id === c.profileId) : null;
  const set = (n: string | null, p: string | null) =>
    awayApi.setChain(task.id, n, p).then((x) => { chains = x; emit(); }).catch((e) => (say ?? console.error)(String(e)));
  const candidates = tasks.filter((t) => t.id !== task.id && (t.status === "todo" || t.id === c?.next));
  const accounts = profiles.filter((p) => p.agent === (next?.agent ?? "claude"));

  if (editing) {
    return (
      <div className="aw-chain edit" onClick={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}>
        <span>Then start</span>
        <select aria-label="Next task" value={c?.next ?? ""} onChange={(e) => set(e.target.value || null, c?.profileId ?? null)}>
          <option value="">nothing</option>
          {candidates.map((t) => <option key={t.id} value={t.id}>{t.title}</option>)}
        </select>
        {c && (
          <select aria-label="On account" value={c.profileId ?? ""} onChange={(e) => set(c.next, e.target.value || null)}>
            <option value="">on the roomiest account</option>
            {accounts.map((p) => <option key={p.id} value={p.id}>on {p.name}</option>)}
          </select>
        )}
        <button className="tkb-btn" onClick={() => setEditing(false)}>Done</button>
      </div>
    );
  }
  if (!next) {
    return task.status === "done" ? null : (
      <button className="aw-chain-add" title="When this finishes, start another task" onClick={(e) => { e.stopPropagation(); setEditing(true); }}>
        + then…
      </button>
    );
  }
  return (
    <button className="aw-chain" title="When this task finishes (and its check passes), the next one starts. Click to change." onClick={(e) => { e.stopPropagation(); setEditing(true); }}>
      then → <b>{next.title}</b>{acct ? <span className="dim"> on {acct.name}</span> : null}
    </button>
  );
}

// ---------------- While you were away ----------------

export function AwayCard({ onOpenChat, hidden }: { onOpenChat?: (id: string) => void; hidden?: boolean }) {
  const [s, setS] = useState<AwaySummary | null>(null);
  const last = useRef(0);
  useEffect(() => {
    const ping = (force = false) => {
      if (!force && Date.now() - last.current < 30_000) return;
      last.current = Date.now();
      awayApi.ping().then((x) => { if (x) setS(x); }).catch(() => {});
    };
    ping(true);
    const reopen = () => awayApi.summary().then(setS).catch(() => {});
    window.addEventListener("corral:away", reopen);
    const onAct = () => ping();
    const onFocus = () => ping(true);
    window.addEventListener("focus", onFocus);
    for (const ev of ["keydown", "mousedown", "mousemove"]) window.addEventListener(ev, onAct);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("corral:away", reopen);
      for (const ev of ["keydown", "mousedown", "mousemove"]) window.removeEventListener(ev, onAct);
    };
  }, []);
  // a click anywhere else puts it away; ⌘K → "While you were away" brings it back
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!s) return;
    const off = (e: MouseEvent) => { if (card.current && !card.current.contains(e.target as Node)) setS(null); };
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") setS(null); };
    window.addEventListener("mousedown", off, true);
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("mousedown", off, true); window.removeEventListener("keydown", esc); };
  }, [s]);
  if (!s || hidden) return null;
  const empty = !s.needs.length && !s.failed.length && !s.finished.length;
  const group = (title: string, cls: string, items: AwayItem[]) =>
    items.length > 0 && (
      <div className={"aw-g " + cls}>
        <div className="aw-g-h">{title} <span className="dim">{items.length}</span></div>
        {items.slice(0, 6).map((it, i) => (
          <button key={i} className="aw-item" disabled={!it.chatId || !onOpenChat} onClick={() => { if (it.chatId && onOpenChat) { onOpenChat(it.chatId); setS(null); } }}>
            <span className="aw-item-t">{it.title}</span>
            {it.detail && <span className="dim small aw-item-d">{it.detail}</span>}
            <span className="dim small">{clock(it.at)}</span>
          </button>
        ))}
        {items.length > 6 && <div className="dim small aw-pad">and {items.length - 6} more</div>}
      </div>
    );
  return (
    <div className="aw-card" ref={card} role="status" aria-label="While you were away">
      <div className="aw-card-h">
        <span>While you were away</span>
        <span className="dim small">since {clock(s.since)}</span>
        <button className="aw-x" aria-label="Dismiss" onClick={() => setS(null)}>×</button>
      </div>
      {group("Needs you", "needs", s.needs)}
      {group("Failed", "failed", s.failed)}
      {group("Finished", "finished", s.finished)}
      {empty && <div className="dim small aw-pad">Nothing new since then.</div>}
    </div>
  );
}
