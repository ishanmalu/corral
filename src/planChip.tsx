// The agent's own plan (Claude Code's todo list), live in the chat header.
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, type Todo } from "./api";

export function PlanChip({ chatId, live }: { chatId: string; live: boolean }) {
  const [todos, setTodos] = useState<Todo[]>([]);
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ top: number; right: number }>({ top: 0, right: 0 });
  const toggle = () => {
    const r = box.current?.getBoundingClientRect();
    if (r) setPos({ top: r.bottom + 6, right: Math.max(8, window.innerWidth - r.right) });
    setOpen((o) => !o);
  };
  const box = useRef<HTMLSpanElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let on = true;
    const tick = () => !document.hidden && api.chatTodos(chatId).then((t) => on && setTodos(t)).catch(() => {});
    tick();
    const iv = window.setInterval(tick, live ? 3000 : 20000);
    return () => { on = false; window.clearInterval(iv); };
  }, [chatId, live]);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node) && !pop.current?.contains(e.target as Node)) setOpen(false); };
    // Before the terminal, which keeps every key it sees.
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setOpen(false); } };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc, true);
    return () => { window.removeEventListener("mousedown", close); window.removeEventListener("keydown", esc, true); };
  }, [open]);
  if (!todos.length) return null;
  const done = todos.filter((t) => t.status === "completed").length;
  const now = todos.find((t) => t.status === "in_progress");
  const all = done === todos.length;
  return (
    <span className="plan" ref={box}>
      <button className={"plan-chip" + (all ? " done" : "")} onClick={toggle} title="The agent's plan">
        <i className="plan-bar"><b style={{ width: `${(100 * done) / todos.length}%` }} /></i>
        <span>{done}/{todos.length}</span>
        {now && !all && <span className="plan-now">{now.activeForm || now.content}</span>}
        {all && <span className="plan-now">Plan done</span>}
      </button>
      {/* On the page itself: the bar clips what hangs out of it. */}
      {open && createPortal(
        <div className="plan-pop" ref={pop} style={{ top: pos.top, right: pos.right }} role="dialog" aria-label="Plan">
          <div className="plan-h">Plan <span className="dim">{done} of {todos.length} done</span></div>
          <ol>
            {todos.map((t, i) => (
              <li key={i} className={t.status}>
                <span className="plan-ic">{t.status === "completed" ? "✓" : t.status === "in_progress" ? "" : ""}</span>
                <span>{t.status === "in_progress" ? t.activeForm || t.content : t.content}</span>
              </li>
            ))}
          </ol>
        </div>,
        document.body,
      )}
    </span>
  );
}
