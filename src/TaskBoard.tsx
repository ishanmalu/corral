// Task board (⌘⇧T): To do → Running → Review → Done. Starting a task opens a
// worktree chat on the roomiest account of its agent; the core moves it to
// Review when that chat's turn ends. Keyboard: ↑↓←→ to move focus, ⇧←/⇧→ to
// move a card, ↵ for its main action, N new, E edit, ⌫ delete, Esc to close.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ChainLine } from "./awayUi";
import type { Chat } from "./api";
import { board as api, type Board, type Task, type TaskStatus } from "./boardApi";

const COLS: { id: TaskStatus; label: string }[] = [
  { id: "todo", label: "To do" },
  { id: "running", label: "Running" },
  { id: "review", label: "Review" },
  { id: "done", label: "Done" },
];

export interface TaskBoardProps {
  chats: Chat[];
  /** Folders to suggest (recent chat folders). */
  folders: string[];
  onClose: () => void;
  onReview: (chatId: string) => void;
  onOpenChat: (chatId: string) => void;
  say: (m: string) => void;
}

type Draft = { id?: string; title: string; prompt: string; folder: string; agent: string; check: string };

export default function TaskBoard(props: TaskBoardProps) {
  const { say } = props;
  const [b, setB] = useState<Board | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [focus, setFocus] = useState<string | null>(null);
  const [dragOver, setDragOver] = useState<TaskStatus | null>(null);
  const [armDelete, setArmDelete] = useState<string | null>(null);
  const root = useRef<HTMLDivElement>(null);

  const load = useCallback(() => api.get().then(setB).catch((e) => say(String(e))), [say]);
  useEffect(() => {
    load();
    const t = window.setInterval(() => !document.hidden && load(), 2500);
    return () => clearInterval(t);
  }, [load]);

  const cols = useMemo(() => {
    const by: Record<TaskStatus, Task[]> = { todo: [], running: [], review: [], done: [] };
    for (const t of b?.tasks ?? []) by[t.status]?.push(t);
    for (const k of Object.keys(by) as TaskStatus[]) by[k].sort((x, y) => (k === "done" ? y.updatedAt - x.updatedAt : x.order - y.order));
    return by;
  }, [b]);

  const act = useCallback(
    async (p: Promise<unknown>, ok?: string) => {
      try {
        const r = await p;
        if (ok) say(ok);
        else if (typeof r === "string") say(r);
      } catch (e) {
        say(String(e));
      }
      await load();
    },
    [load, say],
  );

  const move = (t: Task, to: TaskStatus, before: string | null = null) => {
    if (t.status === to && !before) return;
    act(api.move(t.id, to, before), to === "running" ? `Started · ${t.title}` : undefined);
  };
  const primary = (t: Task) => {
    if (t.status === "todo") move(t, "running");
    else if (t.status === "review" && t.chatId) props.onReview(t.chatId);
    else if (t.chatId) props.onOpenChat(t.chatId);
  };
  const edit = (t?: Task) =>
    setDraft(t ? { id: t.id, title: t.title, prompt: t.prompt, folder: t.folder, agent: t.agent, check: t.check ?? "" } : { title: "", prompt: "", folder: props.folders[0] ?? "", agent: "claude", check: "" });
  const remove = (t: Task) => {
    if (armDelete !== t.id) {
      setArmDelete(t.id);
      say(`Press ⌫ again to delete “${t.title}”`);
      return;
    }
    setArmDelete(null);
    act(api.remove(t.id), "Task deleted");
  };

  // Keep keyboard focus on the focused card.
  useEffect(() => {
    if (draft) return;
    const el = focus ? root.current?.querySelector<HTMLElement>(`[data-task="${focus}"]`) : null;
    if (el && document.activeElement !== el) el.focus();
  }, [focus, b, draft]);

  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if (draft) return;
      if (e.target instanceof Element && e.target.closest("input, textarea, select")) return;
      const all = COLS.map((c) => cols[c.id]);
      const ci = all.findIndex((col) => col.some((t) => t.id === focus));
      const ri = ci >= 0 ? all[ci].findIndex((t) => t.id === focus) : -1;
      const cur = ci >= 0 ? all[ci][ri] : undefined;
      const k = e.key;
      const stop = () => { e.preventDefault(); e.stopPropagation(); };
      if (k === "Escape") { stop(); props.onClose(); return; }
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (k === "n" || k === "N") { stop(); edit(); return; }
      if (!cur) {
        if (k.startsWith("Arrow")) {
          stop();
          const first = all.find((c) => c.length)?.[0];
          if (first) setFocus(first.id);
        }
        return;
      }
      if (k === "ArrowDown" || k === "ArrowUp") {
        stop();
        const n = all[ci][Math.max(0, Math.min(all[ci].length - 1, ri + (k === "ArrowDown" ? 1 : -1)))];
        if (n) setFocus(n.id);
      } else if ((k === "ArrowLeft" || k === "ArrowRight") && e.shiftKey) {
        stop();
        const to = COLS[ci + (k === "ArrowRight" ? 1 : -1)];
        if (to) move(cur, to.id);
      } else if (k === "ArrowLeft" || k === "ArrowRight") {
        stop();
        const dir = k === "ArrowRight" ? 1 : -1;
        for (let c = ci + dir; c >= 0 && c < all.length; c += dir) {
          const n = all[c][Math.min(ri, all[c].length - 1)];
          if (n) { setFocus(n.id); break; }
        }
      } else if (k === "Enter") { stop(); primary(cur); }
      else if (k === "e" || k === "E") { stop(); edit(cur); }
      else if (k === "Backspace" || k === "Delete") { stop(); remove(cur); }
      else if ((k === "d" || k === "D") && cur.status === "review") { stop(); act(api.done(cur.id, false)); }
      else if ((k === "m" || k === "M") && cur.status === "review") { stop(); act(api.done(cur.id, true)); }
    };
    window.addEventListener("keydown", h, true);
    return () => window.removeEventListener("keydown", h, true);
  });

  const chatOf = (t: Task) => props.chats.find((c) => c.id === t.chatId);
  const save = async () => {
    if (!draft) return;
    try {
      const t = await api.save({ ...draft, check: draft.check || null });
      setDraft(null);
      setFocus(t.id);
      await load();
    } catch (e) {
      say(String(e));
    }
  };

  return (
    <div className="tkb" role="dialog" aria-modal="true" aria-label="Task board" ref={root}>
      <style>{CSS}</style>
      <header className="tkb-top">
        <div className="tkb-title">Task board <span className="tkb-dim">· {b?.tasks.filter((t) => t.status !== "done").length ?? 0} open</span></div>
        <label className="tkb-auto" title="Start To do tasks on their own, top first">
          <input type="checkbox" checked={!!b?.autoDispatch} onChange={(e) => act(api.setAuto(e.target.checked, b?.maxRunning ?? 2))} />
          Auto-start
        </label>
        <label className="tkb-auto" title="At most this many running at once">
          max
          <input
            type="number"
            min={1}
            max={10}
            value={b?.maxRunning ?? 2}
            onChange={(e) => act(api.setAuto(!!b?.autoDispatch, Math.max(1, Math.min(10, Number(e.target.value) || 1))))}
          />
        </label>
        <button className="tkb-btn tkb-primary" onClick={() => edit()}>New task<kbd>N</kbd></button>
        <button className="tkb-btn" onClick={props.onClose} aria-label="Close task board">Close<kbd>esc</kbd></button>
      </header>
      <div className="tkb-cols">
        {COLS.map((col) => (
          <section
            key={col.id}
            className={"tkb-col" + (dragOver === col.id ? " over" : "")}
            aria-label={col.label}
            onDragOver={(e) => { if (e.dataTransfer.types.includes("text/corral-task")) { e.preventDefault(); setDragOver(col.id); } }}
            onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node)) setDragOver(null); }}
            onDrop={(e) => {
              setDragOver(null);
              const id = e.dataTransfer.getData("text/corral-task");
              const t = b?.tasks.find((x) => x.id === id);
              if (!t) return;
              const card = (e.target as HTMLElement).closest<HTMLElement>("[data-task]");
              const before = card && card.dataset.task !== id ? card.dataset.task! : null;
              move(t, col.id, before);
            }}
          >
            <h2 className="tkb-col-h">{col.label}<span className="tkb-dim">{cols[col.id].length}</span></h2>
            <div className="tkb-list">
              {cols[col.id].map((t) => {
                const c = chatOf(t);
                return (
                  <article
                    key={t.id}
                    data-task={t.id}
                    tabIndex={0}
                    draggable
                    className={"tkb-card s-" + t.status + (focus === t.id ? " on" : "")}
                    onFocus={() => setFocus(t.id)}
                    onDragStart={(e) => { e.dataTransfer.setData("text/corral-task", t.id); e.dataTransfer.effectAllowed = "move"; }}
                    onDoubleClick={() => primary(t)}
                  >
                    <div className="tkb-card-t">{t.title}</div>
                    <div className="tkb-card-m">
                      <span className="tkb-tag">{t.agent === "codex" ? "Codex" : "Claude"}</span>
                      <span className="tkb-dim tkb-path" title={t.folder}>{t.folder.split("/").filter(Boolean).pop() ?? t.folder}</span>
                      {c?.branch && <span className="tkb-dim" title={c.branch}>⎇ {c.branch.split("/").pop()}</span>}
                    </div>
                    {t.checkResult && (
                      <div className={"tkb-check " + (t.checkResult.ok ? "ok" : "bad")} title={t.checkResult.output}>
                        {t.checkResult.ok ? "✓ check passed" : "✕ check failed"} · <code>{t.check}</code>
                      </div>
                    )}
                    {t.note && <div className={"tkb-note" + (t.status === "todo" ? " bad" : "")}>{t.note}</div>}
                    <ChainLine task={t} tasks={b?.tasks ?? []} say={say} />
                    <div className="tkb-acts">
                      {t.status === "todo" && (
                        <>
                          <button className="tkb-btn tkb-primary" onClick={() => move(t, "running")}>Start</button>
                          <button className="tkb-btn" onClick={() => edit(t)}>Edit</button>
                          <button className="tkb-btn" onClick={() => remove(t)} aria-label={`Delete ${t.title}`}>×</button>
                        </>
                      )}
                      {t.status === "running" && t.chatId && <button className="tkb-btn" onClick={() => props.onOpenChat(t.chatId!)}>Open chat</button>}
                      {t.status === "review" && (
                        <>
                          {t.chatId && <button className="tkb-btn tkb-primary" onClick={() => props.onReview(t.chatId!)}>Open review</button>}
                          {t.chatId && (!c || c.branch) && <button className="tkb-btn" title="Merge its branch, then Done" onClick={() => act(api.done(t.id, true))}>Merge &amp; done</button>}
                          <button className="tkb-btn" onClick={() => act(api.done(t.id, false))}>Done</button>
                          <button className="tkb-btn" onClick={() => move(t, "todo")}>Back to To do</button>
                        </>
                      )}
                      {t.status === "done" && (
                        <>
                          {c && <button className="tkb-btn" onClick={() => props.onOpenChat(c.id)}>Open chat</button>}
                          <button className="tkb-btn" onClick={() => remove(t)} aria-label={`Delete ${t.title}`}>×</button>
                        </>
                      )}
                    </div>
                  </article>
                );
              })}
              {col.id === "todo" && !cols.todo.length && (
                <button className="tkb-empty" onClick={() => edit()}>No tasks yet · press N to add one</button>
              )}
            </div>
          </section>
        ))}
      </div>
      <footer className="tkb-foot tkb-dim">
        ↑↓←→ move focus · ⇧← ⇧→ move card · ↵ start / open · E edit · ⌫ delete · D done · M merge &amp; done · drag cards between columns
      </footer>
      {draft && (
        <div className="tkb-scrim" onMouseDown={(e) => e.target === e.currentTarget && setDraft(null)}>
          <form
            className="tkb-form"
            aria-label={draft.id ? "Edit task" : "New task"}
            onSubmit={(e) => { e.preventDefault(); save(); }}
            onKeyDown={(e) => {
              if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setDraft(null); }
              if (e.key === "Enter" && e.metaKey) { e.preventDefault(); save(); }
            }}
          >
            <h3>{draft.id ? "Edit task" : "New task"}</h3>
            <label>Title<input autoFocus value={draft.title} placeholder="Short name (optional)" onChange={(e) => setDraft({ ...draft, title: e.target.value })} /></label>
            <label>Prompt<textarea value={draft.prompt} placeholder="What should the agent do?" onChange={(e) => setDraft({ ...draft, prompt: e.target.value })} /></label>
            <label>Folder
              <input list="tkb-folders" value={draft.folder} placeholder="~/code/project" onChange={(e) => setDraft({ ...draft, folder: e.target.value })} />
              <datalist id="tkb-folders">{props.folders.map((f) => <option key={f} value={f} />)}</datalist>
            </label>
            <div className="tkb-row">
              <label>Agent
                <select value={draft.agent} onChange={(e) => setDraft({ ...draft, agent: e.target.value })}>
                  <option value="claude">Claude Code</option>
                  <option value="codex">Codex</option>
                </select>
              </label>
              <label className="grow">Done check (optional)<input value={draft.check} placeholder="e.g. cargo test" onChange={(e) => setDraft({ ...draft, check: e.target.value })} /></label>
            </div>
            <p className="tkb-dim">Runs in its own git worktree on the {draft.agent === "codex" ? "Codex" : "Claude"} account with the most room.</p>
            <div className="tkb-acts end">
              <button type="button" className="tkb-btn" onClick={() => setDraft(null)}>Cancel</button>
              <button type="submit" className="tkb-btn tkb-primary">Save<kbd>⌘↵</kbd></button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}

const CSS = `
.tkb { position: fixed; inset: 0; z-index: 900; display: flex; flex-direction: column; background: linear-gradient(var(--bg, #0b0b0c), var(--bg, #0b0b0c)), var(--side, #0e0e10); background-color: #0b0b0c; color: var(--t1, #e7e7ea);
  font: 12.5px/1.5 var(--font, ui-monospace, Menlo, monospace); animation: tkb-in .18s cubic-bezier(.2,.8,.2,1); }
@keyframes tkb-in { from { opacity: 0; transform: scale(.985); } to { opacity: 1; transform: none; } }
.tkb kbd { font: inherit; font-size: 10.5px; color: var(--t3, #85858f); border: 1px solid var(--line, #1c1c20); border-radius: 4px; padding: 0 4px; margin-left: 6px; }
.tkb-dim { color: var(--t3, #85858f); }
.tkb-top { display: flex; align-items: center; gap: 10px; min-height: 52px; box-sizing: border-box; padding: 10px 16px 10px 86px; border-bottom: 1px solid var(--line, #1c1c20); flex-wrap: wrap; }
.tkb-title { font-weight: 600; font-size: 13.5px; flex: 1; min-width: 160px; }
.tkb-title .tkb-dim { font-weight: 400; font-size: 12px; }
.tkb-auto { display: inline-flex; align-items: center; gap: 6px; height: 28px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--line, #1c1c20); color: var(--t2, #a0a0a8); }
.tkb-auto input[type=checkbox] { margin: 0; accent-color: var(--t1, #e7e7ea); }
.tkb-auto input[type=number] { width: 44px; background: var(--side, #0e0e10); color: inherit; border: 0; border-radius: 5px; padding: 1px 4px; font: inherit; text-align: center; }
.tkb-btn { font: inherit; display: inline-flex; align-items: center; height: 28px; color: var(--t2, #a0a0a8); background: var(--side, #0e0e10); border: 1px solid var(--line, #1c1c20); border-radius: 8px; padding: 0 11px; cursor: pointer; white-space: nowrap; transition: background .15s, color .15s, border-color .15s, transform .1s; }
.tkb-btn:hover { background: var(--hover, #151518); color: var(--t1, #e7e7ea); border-color: #2c2c34; }
.tkb-btn:active { transform: scale(.97); }
.tkb-primary { color: var(--bg, #0b0b0c); background: var(--t1, #e7e7ea); border-color: transparent; font-weight: 600; }
.tkb-primary:hover { color: var(--bg, #0b0b0c); background: #fff; border-color: transparent; }
.tkb-primary kbd { color: inherit; border-color: currentColor; opacity: .55; }
.tkb-acts .tkb-btn { height: 24px; padding: 0 9px; font-size: 11.5px; }
.tkb-cols { flex: 1; min-height: 0; display: grid; grid-template-columns: repeat(4, minmax(220px, 1fr)); gap: 12px; padding: 14px 16px; overflow-x: auto; }
.tkb-col { display: flex; flex-direction: column; min-height: 0; background: var(--side, #0e0e10); border: 1px solid var(--line, #1c1c20); border-radius: 14px; transition: border-color .15s, background .15s; }
.tkb-col.over { border-color: var(--green, #6fcf97); background: var(--hover, #151518); }
.tkb-col-h { margin: 0; padding: 12px 14px 6px; font-size: 12px; font-weight: 600; display: flex; align-items: center; gap: 8px; }
.tkb-col-h::before { content: ''; width: 7px; height: 7px; border-radius: 50%; background: var(--t3, #85858f); }
.tkb-col:nth-child(2) .tkb-col-h::before { background: var(--amber, #e6b450); box-shadow: 0 0 8px var(--amber, #e6b450); }
.tkb-col:nth-child(3) .tkb-col-h::before { background: #7c9cff; }
.tkb-col:nth-child(4) .tkb-col-h::before { background: var(--green, #6fcf97); }
.tkb-col-h .tkb-dim { margin-left: auto; font-weight: 400; font-size: 11px; padding: 0 7px; border-radius: 999px; background: var(--hover, #151518); font-variant-numeric: tabular-nums; }
.tkb-list { flex: 1; overflow: auto; padding: 6px 10px 10px; display: flex; flex-direction: column; gap: 8px; }
.tkb-card { background: var(--bg, #0b0b0c); border: 1px solid var(--line, #1c1c20); border-radius: 10px; padding: 10px 12px; cursor: grab; outline: none; animation: tkb-card .22s ease both; transition: border-color .15s, transform .15s, box-shadow .15s; }
@keyframes tkb-card { from { opacity: 0; transform: translateY(4px); } }
.tkb-card:hover { border-color: #2c2c34; transform: translateY(-1px); box-shadow: 0 8px 20px #0007; }
.tkb-card.on, .tkb-card:focus-visible { border-color: #5a5a66; box-shadow: 0 0 0 1px #5a5a66; }
.tkb-card.s-running { border-left: 2px solid var(--amber, #e6b450); }
.tkb-card.s-review { border-left: 2px solid #7c9cff; }
.tkb-card.s-done { opacity: .7; }
.tkb-card-t { font-weight: 600; overflow-wrap: anywhere; }
.tkb-card-m { display: flex; gap: 8px; align-items: center; margin-top: 2px; font-size: 11.5px; min-width: 0; }
.tkb-path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tkb-tag { font-size: 10.5px; padding: 0 5px; border-radius: 999px; background: var(--hover, #151518); color: var(--t2, #a0a0a8); }
.tkb-check { margin-top: 4px; font-size: 11.5px; }
.tkb-check.ok { color: var(--green, #6fcf97); } .tkb-check.bad { color: var(--red, #e0707a); }
.tkb-check code { font: inherit; color: var(--t3, #85858f); }
.tkb-note { margin-top: 4px; font-size: 11.5px; color: var(--t3, #85858f); }
.tkb-note.bad { color: var(--red, #e0707a); }
.tkb-acts { display: flex; gap: 6px; flex-wrap: wrap; margin-top: 8px; }
.tkb-acts.end { justify-content: flex-end; }
.tkb-empty { font: inherit; color: var(--t3, #85858f); background: none; border: 1px dashed var(--line, #1c1c20); border-radius: 10px; padding: 22px 14px; cursor: pointer; transition: color .15s, border-color .15s; }
.tkb-empty:hover { color: var(--t1, #e7e7ea); border-color: var(--t3, #85858f); }
.tkb-foot { padding: 6px 16px 10px; font-size: 11px; text-align: center; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.tkb-scrim { position: absolute; inset: 0; background: rgba(0,0,0,.55); backdrop-filter: blur(6px); -webkit-backdrop-filter: blur(6px); display: grid; place-items: center; padding: 16px; animation: tkb-fade .18s ease both; }
@keyframes tkb-fade { from { opacity: 0; } }
.tkb-form { width: min(560px, 100%); background: var(--side, #0e0e10); border: 1px solid var(--line, #1c1c20); border-radius: 16px; padding: 20px; display: flex; flex-direction: column; gap: 12px; box-shadow: 0 30px 80px #000a; animation: tkb-pop .22s cubic-bezier(.2,.8,.2,1) both; }
@keyframes tkb-pop { from { opacity: 0; transform: scale(.97) translateY(6px); } }
.tkb-form h3 { margin: 0; font-size: 13px; }
.tkb-form label { display: flex; flex-direction: column; gap: 4px; color: var(--t2, #a0a0a8); }
.tkb-form input, .tkb-form textarea, .tkb-form select { font: inherit; color: var(--t1, #e7e7ea); background: var(--bg, #0b0b0c); border: 1px solid var(--line, #1c1c20); border-radius: 8px; padding: 7px 10px; outline: none; transition: border-color .15s; }
.tkb-form input:focus, .tkb-form textarea:focus, .tkb-form select:focus { border-color: #5a5a66; }
.tkb-form textarea { min-height: 110px; resize: vertical; }
.tkb-form p { margin: 0; font-size: 11.5px; }
.tkb-row { display: flex; gap: 10px; flex-wrap: wrap; } .tkb-row .grow { flex: 1; }
@media (prefers-reduced-motion: reduce) { .tkb, .tkb-card, .tkb-scrim, .tkb-form { animation: none; } .tkb-card:hover { transform: none; } }
`;
