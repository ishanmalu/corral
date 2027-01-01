// Task board (⌘⇧T): To do → Running → Review → Done. Starting a task opens a
// worktree chat on the roomiest account of its agent; the core moves it to
// Review when that chat's turn ends. Keyboard: ↑↓←→ to move focus, ⇧←/⇧→ to
// move a card, ↵ for its main action, N new, E edit, ⌫ delete, Esc to close.
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ChainLine } from "./awayUi";
import { drag } from "./drag";
import { useArm } from "./useArm";
import { useKept } from "./useKept";
import { useBeside, usePage } from "./usePage";
import { api as app, type Chat } from "./api";
import { PAGE_CHECK, board as api, todoOrder, type Board, type Task, type TaskStatus } from "./boardApi";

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
  /** Something is in front of this page: the keys belong to that. */
  covered?: boolean;
}

type Draft = { id?: string; title: string; prompt: string; folder: string; agent: string; check: string };

export default function TaskBoard(props: TaskBoardProps) {
  const { say } = props;
  const [b, setB] = useState<Board | null>(null);
  const [err, setErr] = useState("");
  const [draft, setDraft] = useKept<Draft | null>("task", null);
  /** Closed without saving or cancelling: it comes back the next time you open that task (or a new one). */
  const [parked, setParked] = useKept<Draft | null>("task:parked", null);
  const park = () => { setParked(draft); setDraft(null); };
  const [focus, setFocus] = useState<string | null>(null);
  const [armed, arm] = useArm();
  const [blood, setBlood] = useState(false);
  useEffect(() => { app.bloodBrowserInstalled().then(setBlood).catch(() => {}); }, []);
  const root = useRef<HTMLDivElement>(null);
  const beside = useBeside();
  usePage(root, !beside);

  const load = useCallback(() => api.get().then((x) => { setB(x); setErr(""); }).catch((e) => setErr(String(e))), []);
  useEffect(() => {
    load();
    const t = window.setInterval(() => !document.hidden && load(), 2500);
    return () => clearInterval(t);
  }, [load]);

  const cols = useMemo(() => {
    const by: Record<TaskStatus, Task[]> = { todo: [], running: [], review: [], done: [] };
    for (const t of b?.tasks ?? []) by[t.status]?.push(t);
    for (const k of Object.keys(by) as TaskStatus[]) by[k].sort((x, y) => (k === "done" ? y.updatedAt - x.updatedAt : x.order - y.order));
    by.todo = todoOrder(by.todo);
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
      window.dispatchEvent(new Event("corral-tasks")); // Home shows them too
    },
    [load, say],
  );

  const move = (t: Task, to: TaskStatus, before: string | null = null) => {
    if (t.status === to && !before) return;
    act(api.move(t.id, to, before), to === "running" ? `Started · ${t.title}` : undefined);
  };
  const primary = (t: Task) => {
    if (t.status === "todo" && t.yours) act(api.done(t.id, false), `Done · ${t.title}`);
    else if (t.status === "todo") move(t, "running");
    else if (t.status === "review" && t.chatId) props.onReview(t.chatId);
    else if (t.chatId) props.onOpenChat(t.chatId);
  };
  const edit = (t?: Task) =>
    setDraft(parked && parked.id === t?.id ? parked : t ? { id: t.id, title: t.title, prompt: t.prompt, folder: t.folder, agent: t.agent, check: t.check ?? "" } : { title: "", prompt: "", folder: props.folders[0] ?? "", agent: "claude", check: "" });
  const remove = (t: Task) => {
    if (arm(t.id)) act(api.remove(t.id), "Task deleted");
  };

  const merge = (t: Task) => {
    if (arm("m:" + t.id)) act(api.done(t.id, true));
  };

  // Keep keyboard focus on the focused card. A reload only puts it back when it was lost: never out of a field you're in.
  const toCard = (lost: boolean) => {
    const at = document.activeElement;
    if (draft || !focus || (lost && at && at !== document.body && at !== root.current)) return;
    const el = root.current?.querySelector<HTMLElement>(`[data-task="${focus}"]`);
    if (el && !el.contains(at)) el.focus();
  };
  useEffect(() => toCard(false), [focus, draft]);
  useEffect(() => toCard(true), [b]);

  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if (draft || props.covered) return;
      if (e.target instanceof Element && e.target.closest("input, textarea, select")) return;
      const all = COLS.map((c) => cols[c.id]);
      const ci = all.findIndex((col) => col.some((t) => t.id === focus));
      const ri = ci >= 0 ? all[ci].findIndex((t) => t.id === focus) : -1;
      const cur = ci >= 0 ? all[ci][ri] : undefined;
      const k = e.key;
      const stop = () => { e.preventDefault(); e.stopPropagation(); };
      if (k === "Escape") { stop(); props.onClose(); return; }
      // Keys pressed in the sidebar are the sidebar's, never "delete this card".
      if (e.target instanceof Element && e.target.closest(".side")) return;
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if ((k === "Enter" || k === " ") && e.target instanceof Element && e.target.closest("button")) return;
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
      else if ((k === "m" || k === "M") && cur.status === "review") { stop(); merge(cur); }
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
      setParked(null);
      setFocus(t.id);
      await load();
    } catch (e) {
      say(String(e));
    }
  };

  return (
    <div className="tkb" role={beside ? "region" : "dialog"} aria-modal={beside ? undefined : true} aria-label="Task board" ref={root}>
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
        <label className="tkb-auto" title="When a chat's turn ends, open steps of its plan and its “Still to do” list go to To do. They never start on their own.">
          <input type="checkbox" checked={b?.collectLeft !== false} onChange={(e) => act(api.setCollect(e.target.checked))} />
          Collect what's left
        </label>
        <button className="tkb-btn tkb-primary" onClick={() => edit()}>New task<kbd>N</kbd></button>
        <button className="tkb-btn" onClick={props.onClose} aria-label="Close task board">Close<kbd>esc</kbd></button>
      </header>
      <div className="tkb-cols">
        {COLS.map((col) => (
          <section
            key={col.id}
            className="tkb-col"
            data-col={col.id}
            aria-label={col.label}
          >
            <h2 className="tkb-col-h">{col.label}<span className="tkb-dim">{cols[col.id].length}</span></h2>
            <div className="tkb-list">
              {cols[col.id].map((t, i, list) => {
                const c = chatOf(t);
                const left = col.id === "todo" && t.from && list[i - 1]?.from !== t.from ? list.filter((x) => x.from === t.from) : null;
                const src = left && props.chats.find((x) => x.id === t.from && !x.archived);
                return (
                  <Fragment key={t.id}>
                  {left && (
                    <div className="tkb-left">
                      {src
                        ? <button className="tkb-left-t" title={`Open ${src.title}`} onClick={() => props.onOpenChat(src.id)}>Left in <b>{src.title}</b></button>
                        : <span className="tkb-left-t" title={t.fromTitle ?? ""}>Left in {t.fromTitle ?? "a chat"}</span>}
                      {src && left.filter((x) => !x.yours).length > 1 && (
                        <button className="tkb-btn" title="The same chat goes on with all of them" onClick={() => act(api.continueLeft(src.id).then((n) => `${src.title} goes on with ${n} things`))}>Continue all</button>
                      )}
                    </div>
                  )}
                  <article
                    data-task={t.id}
                    tabIndex={0}
                    className={"tkb-card s-" + t.status + (focus === t.id ? " on" : "")}
                    onFocus={() => setFocus(t.id)}
                    onPointerDown={(e) => drag(e, (el) => el.closest<HTMLElement>("[data-col]"), (c, el) => {
                      const card = el.closest<HTMLElement>("[data-task]")?.dataset.task;
                      move(t, c.dataset.col as TaskStatus, card && card !== t.id ? card : null);
                    })}
                    onDoubleClick={() => primary(t)}
                  >
                    <div className="tkb-card-t">{t.title}</div>
                    <div className="tkb-card-m">
                      <span className="tkb-tag">{t.yours ? "For you" : t.agent === "codex" ? "Codex" : "Claude"}</span>
                      <span className="tkb-dim tkb-path" title={t.folder}>{t.folder.split("/").filter(Boolean).pop() ?? t.folder}</span>
                      {c?.branch && <span className="tkb-dim" title={c.branch}>⎇ {c.branch.split("/").pop()}</span>}
                    </div>
                    {t.checkResult && (
                      <div className={"tkb-check " + (t.checkResult.ok ? "ok" : "bad")} title={t.checkResult.output}>
                        {t.checkResult.ok ? "✓ check passed" : "✕ check failed"} · <code>{t.check === PAGE_CHECK ? "pages in Blood Browser" : t.check}</code>
                      </div>
                    )}
                    {t.checkResult && t.check === PAGE_CHECK && <Pictures key={t.checkResult.at} id={t.id} />}
                    {armed === t.id && t.status !== "todo" && t.status !== "done" && <div className="tkb-note bad">Press ⌫ again to delete it</div>}
                    {t.note && <div className={"tkb-note" + (t.status === "todo" ? " bad" : "")}>{t.note}</div>}
                    <ChainLine task={t} tasks={b?.tasks ?? []} say={say} />
                    <div className="tkb-acts">
                      {t.status === "todo" && (
                        <>
                          {t.yours
                            ? <button className="tkb-btn tkb-primary" onClick={() => primary(t)}>Done</button>
                            : <button className="tkb-btn tkb-primary" onClick={() => move(t, "running")}>{t.from && props.chats.some((x) => x.id === t.from && !x.archived) ? "Continue" : "Start"}</button>}
                          <button className="tkb-btn" onClick={() => edit(t)}>Edit</button>
                          <button className={"tkb-btn" + (armed === t.id ? " bad" : "")} onClick={() => remove(t)} aria-label={`Delete ${t.title}`}>{armed === t.id ? "Delete?" : "×"}</button>
                        </>
                      )}
                      {t.status === "running" && t.chatId && <button className="tkb-btn" onClick={() => props.onOpenChat(t.chatId!)}>Open chat</button>}
                      {t.status === "review" && (
                        <>
                          {t.chatId && <button className="tkb-btn tkb-primary" onClick={() => props.onReview(t.chatId!)}>Open review</button>}
                          {t.chatId && (!c || c.branch) && <button className="tkb-btn" title="Merge its branch, then Done" onClick={() => merge(t)}>{armed === "m:" + t.id ? `Merge ${c?.branch ?? "its branch"}?` : <>Merge &amp; done</>}</button>}
                          <button className="tkb-btn" onClick={() => act(api.done(t.id, false))}>Done</button>
                          <button className="tkb-btn" onClick={() => move(t, "todo")}>Back to To do</button>
                        </>
                      )}
                      {t.status === "done" && (
                        <>
                          {c && <button className="tkb-btn" onClick={() => props.onOpenChat(c.id)}>Open chat</button>}
                          <button className={"tkb-btn" + (armed === t.id ? " bad" : "")} onClick={() => remove(t)} aria-label={`Delete ${t.title}`}>{armed === t.id ? "Delete?" : "×"}</button>
                        </>
                      )}
                    </div>
                  </article>
                  </Fragment>
                );
              })}
              {col.id === "todo" && err && (
                <div className="tkb-note bad" role="alert">Couldn't load the board: {err} <button className="tkb-btn" onClick={load}>Try again</button></div>
              )}
              {col.id === "todo" && !b && !err && <div className="tkb-note">Loading…</div>}
              {col.id === "todo" && b && !cols.todo.length && (
                <button className="tkb-empty" onClick={() => edit()}>Nothing left to do. What chats leave undone lands here, or press N to add a task.</button>
              )}
            </div>
          </section>
        ))}
      </div>
      <footer className="tkb-foot tkb-dim">
        ↑↓←→ move focus · ⇧← ⇧→ move card · ↵ start / open · E edit · ⌫ delete · D done · M merge &amp; done · drag cards between columns
      </footer>
      {draft && (
        <div className="tkb-scrim" onMouseDown={(e) => e.target === e.currentTarget && park()}>
          <form
            className="tkb-form"
            aria-label={draft.id ? "Edit task" : "New task"}
            onSubmit={(e) => { e.preventDefault(); save(); }}
            onKeyDown={(e) => {
              if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); park(); }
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
            {(blood || draft.check === PAGE_CHECK) && (
              <label className="tkb-pages">
                <input type="checkbox" checked={draft.check === PAGE_CHECK} onChange={(e) => setDraft({ ...draft, check: e.target.checked ? PAGE_CHECK : "" })} />
                <span>Check the pages in Blood Browser <span className="tkb-dim">The agent writes a script that tests the pages it changed. Corral runs it when the turn ends and puts its pictures on the card.</span></span>
              </label>
            )}
            <p className="tkb-dim">Runs in its own git worktree on the {draft.agent === "codex" ? "Codex" : "Claude"} account with the most room.</p>
            <div className="tkb-acts end">
              <button type="button" className="tkb-btn" onClick={() => { setDraft(null); setParked(null); }}>Cancel</button>
              <button type="submit" className="tkb-btn tkb-primary">Save<kbd>⌘↵</kbd></button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}

/** What the last page check saw. A click makes them large. */
function Pictures({ id }: { id: string }) {
  const [pics, setPics] = useState<string[]>([]);
  const [large, setLarge] = useState(false);
  useEffect(() => { api.pictures(id).then(setPics).catch(() => {}); }, [id]);
  if (!pics.length) return null;
  return (
    <button type="button" className={"tkb-pics" + (large ? " large" : "")} aria-expanded={large} aria-label={large ? "Make the pictures small" : "Make the pictures large"}
      onClick={() => setLarge(!large)} onDoubleClick={(e) => e.stopPropagation()} onKeyDown={(e) => e.key === "Enter" && e.stopPropagation()}>
      {pics.map((p, i) => <img key={i} src={p} alt={`Picture ${i + 1} of the page check`} />)}
    </button>
  );
}

const CSS = `
.tkb { position: fixed; inset: 0; z-index: var(--z-page, 40); display: flex; flex-direction: column; background: linear-gradient(var(--bg, #0b0b0c), var(--bg, #0b0b0c)), var(--side, #0e0e10); background-color: #0b0b0c; color: var(--t1, #e7e7ea);
  font: 12.5px/1.5 var(--font, ui-monospace, Menlo, monospace); animation: tkb-in .18s cubic-bezier(.2,.8,.2,1); }
@keyframes tkb-in { from { opacity: 0; transform: scale(.985); } to { opacity: 1; transform: none; } }
.tkb kbd { font: inherit; font-size: var(--fs-xs); color: var(--t3, #85858f); border: 1px solid var(--line, #1c1c20); border-radius: 4px; padding: 0 4px; margin-left: 6px; }
.tkb-dim { color: var(--t3, #85858f); }
.tkb-top { display: flex; align-items: center; gap: 10px; min-height: 52px; box-sizing: border-box; padding: 10px 16px 10px 86px; border-bottom: 1px solid var(--line, #1c1c20); flex-wrap: wrap; }
.tkb-title { font-weight: 600; font-size: var(--fs-m); flex: 1; min-width: 160px; }
.tkb-title .tkb-dim { font-weight: 400; font-size: var(--fs-s); }
.tkb-auto { display: inline-flex; align-items: center; gap: 6px; height: 28px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--line, #1c1c20); color: var(--t2, #a0a0a8); }
.tkb-auto input[type=checkbox] { margin: 0; accent-color: var(--t1, #e7e7ea); }
.tkb-auto input[type=number] { width: 44px; background: var(--side, #0e0e10); color: inherit; border: 0; border-radius: 5px; padding: 1px 4px; font: inherit; text-align: center; }
.tkb-btn { font: inherit; display: inline-flex; align-items: center; height: 28px; color: var(--t2, #a0a0a8); background: var(--side, #0e0e10); border: 1px solid var(--line, #1c1c20); border-radius: 8px; padding: 0 11px; cursor: pointer; white-space: nowrap; transition: background .15s, color .15s, border-color .15s, transform .1s; }
.tkb-btn:hover { background: var(--hover, #151518); color: var(--t1, #e7e7ea); border-color: #2c2c34; }
.tkb-btn.bad { color: var(--red, #e0707a); border-color: currentColor; }
.tkb-btn:active { transform: scale(.97); }
.tkb-primary { color: var(--bg, #0b0b0c); background: var(--t1, #e7e7ea); border-color: transparent; font-weight: 600; }
.tkb-primary:hover { color: var(--bg, #0b0b0c); background: #fff; border-color: transparent; }
.tkb-primary kbd { color: inherit; border-color: currentColor; opacity: .55; }
.tkb-acts .tkb-btn { height: 24px; padding: 0 9px; font-size: var(--fs-s); }
.tkb-cols { flex: 1; min-height: 0; display: grid; grid-template-columns: repeat(4, minmax(220px, 1fr)); gap: 12px; padding: 14px 16px; overflow-x: auto; }
.tkb-col { display: flex; flex-direction: column; min-height: 0; background: var(--side, #0e0e10); border: 1px solid var(--line, #1c1c20); border-radius: 14px; transition: border-color .15s, background .15s; }
.tkb-col[data-drop] { border-color: var(--green, #6fcf97); background: var(--hover, #151518); }
.tkb-col-h { margin: 0; padding: 12px 14px 6px; font-size: var(--fs-s); font-weight: 600; display: flex; align-items: center; gap: 8px; }
.tkb-col-h::before { content: ''; width: 7px; height: 7px; border-radius: 50%; background: var(--t3, #85858f); }
.tkb-col:nth-child(2) .tkb-col-h::before { background: var(--amber, #e6b450); box-shadow: 0 0 8px var(--amber, #e6b450); }
.tkb-col:nth-child(3) .tkb-col-h::before { background: #7c9cff; }
.tkb-col:nth-child(4) .tkb-col-h::before { background: var(--green, #6fcf97); }
.tkb-col-h .tkb-dim { margin-left: auto; font-weight: 400; font-size: var(--fs-s); padding: 0 7px; border-radius: 999px; background: var(--hover, #151518); font-variant-numeric: tabular-nums; }
.tkb-list { flex: 1; overflow: auto; padding: 6px 10px 10px; display: flex; flex-direction: column; gap: 8px; }
.tkb-card { background: var(--bg, #0b0b0c); border: 1px solid var(--line, #1c1c20); border-radius: 10px; padding: 10px 12px; cursor: grab; outline: none; animation: tkb-card .22s ease both; transition: border-color .15s, transform .15s, box-shadow .15s; }
@keyframes tkb-card { from { opacity: 0; transform: translateY(4px); } }
.tkb-card:hover { border-color: #2c2c34; transform: translateY(-1px); box-shadow: 0 8px 20px #0007; }
.tkb-card.on, .tkb-card:focus-visible { border-color: #5a5a66; box-shadow: 0 0 0 1px #5a5a66; }
.tkb-card.s-running { border-left: 2px solid var(--amber, #e6b450); }
.tkb-card.s-review { border-left: 2px solid #7c9cff; }
.tkb-card.s-done { opacity: .7; }
.tkb-card-t { font-weight: 600; overflow-wrap: anywhere; }
.tkb-card-m { display: flex; gap: 8px; align-items: center; margin-top: 2px; font-size: var(--fs-s); min-width: 0; }
.tkb-path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tkb-tag { font-size: var(--fs-xs); padding: 0 5px; border-radius: 999px; background: var(--hover, #151518); color: var(--t2, #a0a0a8); }
.tkb-check { margin-top: 4px; font-size: var(--fs-s); }
.tkb-check.ok { color: var(--green, #6fcf97); } .tkb-check.bad { color: var(--red, #e0707a); }
.tkb-pics { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 4px; width: 100%; margin-top: 6px; padding: 0; border: 0; background: none; cursor: zoom-in; }
.tkb-pics.large { grid-template-columns: minmax(0, 1fr); cursor: zoom-out; }
.tkb-pics img { width: 100%; display: block; border: 1px solid var(--line, #1c1c20); border-radius: 5px; }
.tkb-form label.tkb-pages { display: flex; flex-direction: row; align-items: flex-start; gap: 8px; }
.tkb-form .tkb-pages input { width: auto; margin: 3px 0 0; accent-color: var(--t1, #e7e7ea); }
.tkb-pages .tkb-dim { display: block; }
.tkb-check code { font: inherit; color: var(--t3, #85858f); }
.tkb-note { margin-top: 4px; font-size: var(--fs-s); color: var(--t3, #85858f); }
.tkb-note.bad { color: var(--red, #e0707a); }
.tkb-acts { display: flex; gap: 6px; flex-wrap: wrap; margin-top: 8px; }
.tkb-acts.end { justify-content: flex-end; }
.tkb-left { display: flex; align-items: center; gap: 6px; margin: 6px 2px 0; color: var(--t2, #a0a0a8); font-size: var(--fs-s); }
.tkb-left:first-child { margin-top: 0; }
.tkb-left { flex-wrap: wrap; }
@media (max-width: 900px) { .tkb-top kbd { display: none; } .tkb-title { min-width: 0; } .tkb-auto { padding: 0 7px; } }
.tkb-left-t { flex: 1 1 110px; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tkb-left-t b { font-weight: 600; color: var(--t1, #e7e7ea); }
button.tkb-left-t:hover b { text-decoration: underline; text-underline-offset: 3px; }
.tkb-left .tkb-btn { height: 22px; padding: 0 8px; font-size: var(--fs-s); }
.tkb-empty { font: inherit; color: var(--t3, #85858f); background: none; border: 1px dashed var(--line, #1c1c20); border-radius: 10px; padding: 22px 14px; cursor: pointer; transition: color .15s, border-color .15s; }
.tkb-empty:hover { color: var(--t1, #e7e7ea); border-color: var(--t3, #85858f); }
.tkb-foot { padding: 6px 16px 10px; font-size: var(--fs-s); text-align: center; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.tkb-scrim { position: absolute; inset: 0; background: rgba(0,0,0,.55); backdrop-filter: blur(6px); -webkit-backdrop-filter: blur(6px); display: grid; grid-template-rows: minmax(0, 1fr); place-items: center; padding: 16px; animation: tkb-fade .18s ease both; }
@keyframes tkb-fade { from { opacity: 0; } }
.tkb-form { width: min(560px, 100%); max-height: 100%; box-sizing: border-box; overflow-y: auto; background: var(--side, #0e0e10); border: 1px solid var(--line, #1c1c20); border-radius: 16px; padding: 20px; display: flex; flex-direction: column; gap: 12px; box-shadow: 0 30px 80px #000a; animation: tkb-pop .22s cubic-bezier(.2,.8,.2,1) both; }
@keyframes tkb-pop { from { opacity: 0; transform: scale(.97) translateY(6px); } }
.tkb-form h3 { margin: 0; font-size: var(--fs-m); }
.tkb-form label { display: flex; flex-direction: column; gap: 4px; color: var(--t2, #a0a0a8); }
.tkb-form input, .tkb-form textarea, .tkb-form select { font: inherit; color: var(--t1, #e7e7ea); background: var(--bg, #0b0b0c); border: 1px solid var(--line, #1c1c20); border-radius: 8px; padding: 7px 10px; outline: none; transition: border-color .15s; }
.tkb-form input:focus, .tkb-form textarea:focus, .tkb-form select:focus { border-color: #5a5a66; }
.tkb-form > * { flex: none; }
.tkb-form textarea { min-height: 110px; resize: vertical; }
.tkb-form p { margin: 0; font-size: var(--fs-s); }
.tkb-row { display: flex; gap: 10px; flex-wrap: wrap; } .tkb-row .grow { flex: 1; }
@media (prefers-reduced-motion: reduce) { .tkb, .tkb-card, .tkb-scrim, .tkb-form { animation: none; } .tkb-card:hover { transform: none; } }
`;
