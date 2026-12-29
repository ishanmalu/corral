import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ReviewNote } from "./api";
import { notesFor } from "./automationUi";
import { usePage } from "./usePage";
import type { LineComment } from "./prUi";

// ---- types (mirror crates/corral-core/src/review.rs) ------------------------

export type ReviewLine = { kind: " " | "+" | "-"; text: string; oldNo: number | null; newNo: number | null };
export type ReviewItem = {
  id: string;
  path: string;
  /** M, A, D, ?? (untracked), B (binary) */
  status: string;
  header: string;
  lines: ReviewLine[];
  added: number;
  removed: number;
  summary: string;
};
export type Review = { isRepo: boolean; base: string | null; items: ReviewItem[]; fingerprint: string };
export type ReviewDecision = { id: string; accept: boolean };
export type ApplyResult = { kept: number; reverted: number; untouched: number };

/** The two calls ReviewMode needs; pass `api` from ./api or a fake. */
export type ReviewApi = {
  review: (chatId: string) => Promise<Review>;
  applyReview: (chatId: string, fingerprint: string, decisions: ReviewDecision[]) => Promise<ApplyResult>;
};

type Props = {
  chatId: string;
  title?: string;
  api: ReviewApi;
  onClose: () => void;
  /** Called after a successful apply with what happened. */
  onApplied?: (r: ApplyResult) => void;
  /** Changes marked "redo": a prompt for the agent describing them, with your notes. */
  onRedo?: (prompt: string) => Promise<unknown>;
  /** Reviewing several chats in a row: "2 of 3". */
  queue?: { at: number; of: number };
  /** Second-opinion findings (file + optional new line number). */
  notes?: ReviewNote[];
  /** Line and hunk comments, sent back to the agent as one prompt on apply. */
  onComments?: (comments: LineComment[]) => Promise<unknown>;
};

/** Decisions not applied yet, by chat, so closing the review loses nothing. Dropped when the changes themselves change. */
type Unsent = { r: ApplyResult; redo: string | null; comments: LineComment[] | null };
type Kept = { fingerprint: string; dec: Record<string, boolean>; redo: Record<string, string>; comments: Record<string, LineComment> };
const kept = new Map<string, Kept>();

const STATUS: Record<string, string> = { M: "modified", A: "new", "??": "new", D: "deleted", B: "binary" };

export default function ReviewMode({ chatId, title, api, onClose, onApplied, onRedo, queue, notes, onComments }: Props) {
  const [review, setReview] = useState<Review | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [cur, setCur] = useState(0);
  const [dec, setDec] = useState<Record<string, boolean>>({});
  /** Changes sent back to the agent: id → your note. Their code is left as is. */
  const [redo, setRedo] = useState<Record<string, string>>({});
  /** Writing a redo note for the current change. */
  const [noting, setNoting] = useState(false);
  const [note, setNote] = useState("");
  const listRef = useRef<HTMLDivElement>(null);
  const page = useRef<HTMLDivElement>(null);
  usePage(page);
  const asked = useRef(0);
  /** Comments by "<item id>#<line index>" or "<item id>#h" for the whole hunk. */
  const [comments, setComments] = useState<Record<string, LineComment>>({});
  const [editing, setEditing] = useState<{ key: string; li: number | null } | null>(null);
  const [cmt, setCmt] = useState("");

  /** Applied, but its notes haven't reached the agent yet: applying again only sends those. */
  const unsent = useRef<Unsent | null>(null);
  /** Notes from before a reload, to go along with the next ones. */
  const carry = useRef<Unsent | null>(null);
  const [owed, setOwed] = useState(false);
  const load = useCallback(() => {
    // Loading again after the notes failed to go: keep those, the choices you make now are new.
    if (unsent.current) { carry.current = unsent.current; unsent.current = null; setOwed(true); }
    setError(null);
    setReview(null);
    setDec({});
    setRedo({});
    setNoting(false);
    setComments({});
    setEditing(null);
    setCur(0);
    const n = ++asked.current; // a slow answer for another chat must not land here
    api.review(chatId).then((r) => {
      if (n !== asked.current) return;
      setReview(r);
      const k = kept.get(chatId);
      if (k?.fingerprint !== r.fingerprint) return void kept.delete(chatId);
      setDec(k.dec);
      setRedo(k.redo);
      setComments(k.comments);
    }, (e) => n === asked.current && setError(String(e)));
  }, [api, chatId]);
  useEffect(load, [load]);
  useEffect(() => {
    if (review) kept.set(chatId, { fingerprint: review.fingerprint, dec, redo, comments });
  }, [review, dec, redo, comments]);
  // A half-written note belongs to the change it was started on.
  useEffect(() => {
    setNoting(false);
    setNote("");
    setEditing(null);
    setCmt("");
  }, [cur]);
  const close = useCallback(() => { if (!busy) onClose(); }, [busy, onClose]);

  const items = review?.items ?? [];
  const files = useMemo(() => {
    const out: { path: string; status: string; idx: number[] }[] = [];
    items.forEach((it, i) => {
      const last = out[out.length - 1];
      if (last && last.path === it.path) last.idx.push(i);
      else out.push({ path: it.path, status: it.status, idx: [i] });
    });
    return out;
  }, [items]);

  const decided = items.filter((it) => it.id in dec || it.id in redo).length;
  const redoCount = Object.keys(redo).length;
  const commentList = Object.values(comments);
  const rejected = items.filter((it) => dec[it.id] === false).length;
  const item = items[cur];

  const decide = useCallback(
    (accept: boolean | "toggle", advance = true) => {
      if (!item) return;
      setDec((d) => {
        const v = accept === "toggle" ? !(d[item.id] ?? false) : accept;
        return { ...d, [item.id]: v };
      });
      setRedo((r) => {
        if (!(item.id in r)) return r;
        const n = { ...r };
        delete n[item.id];
        return n;
      });
      if (advance) setCur((c) => Math.min(c + 1, items.length - 1));
    },
    [item, items.length],
  );

  const apply = useCallback(async () => {
    if (!review || busy || (decided === 0 && !commentList.length && !carry.current)) return;
    setBusy(true);
    setError(null);
    try {
      if (!unsent.current) {
        const decisions = Object.entries(dec).map(([id, accept]) => ({ id, accept }));
        const r = decisions.length ? await api.applyReview(chatId, review.fingerprint, decisions) : { kept: 0, reverted: 0, untouched: items.length };
        const old = carry.current;
        const notes = [old?.redo, redoCount ? redoPrompt(items.filter((it) => it.id in redo), redo) : null].filter(Boolean).join("\n\n");
        const said = [...(old?.comments ?? []), ...commentList];
        unsent.current = { r: old ? { kept: old.r.kept + r.kept, reverted: old.r.reverted + r.reverted, untouched: r.untouched } : r, redo: notes || null, comments: said.length ? said : null };
        carry.current = null;
        setOwed(false);
      }
      const u = unsent.current;
      if (u.redo) { await onRedo?.(u.redo); u.redo = null; }
      if (u.comments) { await onComments?.(u.comments); u.comments = null; }
      unsent.current = null;
      kept.delete(chatId);
      setReview(null);
      onApplied?.(u.r);
      onClose();
    } catch (e) {
      setError(unsent.current ? `Your choices are applied, but the notes didn't reach the agent: ${e}. Apply again to resend them.` : String(e));
    } finally {
      setBusy(false);
    }
  }, [review, busy, decided, dec, redo, redoCount, items, api, chatId, onApplied, onRedo, onClose, commentList, onComments]);

  const startComment = useCallback(
    (li: number | null) => {
      if (!item || !onComments) return;
      const key = `${item.id}#${li ?? "h"}`;
      setCmt(comments[key]?.body ?? "");
      setEditing({ key, li });
    },
    [item, onComments, comments],
  );
  const saveComment = useCallback(() => {
    if (!item || !editing) return;
    const body = cmt.trim();
    setComments((c) => {
      const n = { ...c };
      if (!body) delete n[editing.key];
      else if (editing.li == null) {
        const nos = item.lines.map((l) => l.newNo ?? l.oldNo).filter((x): x is number => x != null);
        const code = item.lines.filter((l) => l.kind !== " ").map((l) => (l.kind === "-" ? "-" : "+") + l.text).join("\n");
        n[editing.key] = { path: item.path, line: nos[0] ?? null, endLine: nos[nos.length - 1] ?? null, code, body };
      } else {
        const l = item.lines[editing.li];
        if (!l) return c;
        n[editing.key] = { path: item.path, line: l.newNo ?? l.oldNo, endLine: null, code: l.text, body };
      }
      return n;
    });
    setEditing(null);
    setCmt("");
  }, [item, editing, cmt]);

  const saveNote = useCallback(() => {
    if (!item) return;
    const text = note.trim() || "Please redo this change.";
    setRedo((r) => ({ ...r, [item.id]: text }));
    setDec((d) => {
      const n = { ...d };
      delete n[item.id];
      return n;
    });
    setNoting(false);
    setNote("");
    setCur((c) => Math.min(c + 1, items.length - 1));
  }, [item, note, items.length]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey && e.key === "Enter" && !editing && !noting) {
        e.preventDefault();
        e.stopPropagation();
        return void apply();
      }
      if (e.metaKey || e.ctrlKey || e.altKey || busy) return;
      // Typing a comment: only Enter (save) and Esc (cancel) are ours.
      if (editing) {
        if (e.key === "Escape") {
          setEditing(null);
          e.preventDefault();
          e.stopPropagation();
        } else if (e.key === "Enter" && !e.shiftKey) {
          saveComment();
          e.preventDefault();
          e.stopPropagation();
        }
        return;
      }
      // Typing a redo note: only Enter (save) and Esc (cancel) are ours.
      if (noting) {
        if (e.key === "Escape") {
          setNoting(false);
          e.preventDefault();
          e.stopPropagation();
        } else if (e.key === "Enter" && !e.shiftKey) {
          saveNote();
          e.preventDefault();
          e.stopPropagation();
        }
        return;
      }
      const k = e.key;
      const at = e.target as HTMLElement | null;
      // A field elsewhere (the palette in front of this) keeps its keys; a focused button takes Enter and Space itself.
      if (at?.closest?.("input, select, textarea")) return;
      if ((k === "Enter" || k === " ") && at?.closest?.("button, a")) return;
      let handled = true;
      if (k === "Escape") close();
      else if (k === "ArrowDown" || k === "j") setCur((c) => Math.min(c + 1, Math.max(items.length - 1, 0)));
      else if (k === "ArrowUp" || k === "k") setCur((c) => Math.max(c - 1, 0));
      else if (k === "ArrowRight" || k === "y" || k === "A") decide(true);
      else if (k === "ArrowLeft" || k === "n" || k === "r" || k === "R") decide(false);
      else if (k === " ") decide("toggle", false);
      else if ((k === "e" || k === "c") && item && onRedo) {
        setNote(redo[item.id] ?? "");
        setNoting(true);
      }
      else if (k === "m" && onComments) startComment(null);
      else if (k === "a")
        setDec((d) => {
          const n = { ...d };
          for (const it of items) if (!(it.id in n)) n[it.id] = true;
          return n;
        });
      else if (k === "u" && item)
        setDec((d) => {
          const n = { ...d };
          delete n[item.id];
          return n;
        });
      else if (k === "]" || k === "PageDown") {
        const f = files.findIndex((f) => f.idx.includes(cur));
        if (files[f + 1]) setCur(files[f + 1].idx[0]);
      } else if (k === "[" || k === "PageUp") {
        const f = files.findIndex((f) => f.idx.includes(cur));
        if (f > 0) setCur(files[f - 1].idx[0]);
      } else handled = false;
      if (handled) {
        e.preventDefault();
        e.stopPropagation();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [items, item, cur, files, decide, apply, busy, close, noting, saveNote, redo, onRedo, editing, saveComment, startComment, onComments]);

  useEffect(() => {
    listRef.current?.querySelector(`[data-i="${cur}"]`)?.scrollIntoView({ block: "nearest" });
  }, [cur]);

  const mark = (id: string) => (id in redo ? "redo" : id in dec ? (dec[id] ? "acc" : "rej") : "");

  return (
    <div className="rv" ref={page} role="dialog" aria-modal="true" aria-label="Review changes">
      <style>{CSS}</style>
      <header className="rv-top">
        <div className="rv-title">
          Review changes{title ? <span className="rv-dim"> · {title}</span> : null}
          {queue && queue.of > 1 ? <span className="rv-dim"> · chat {queue.at} of {queue.of}</span> : null}
          {review?.base ? <span className="rv-dim"> vs {review.base}</span> : null}
        </div>
        <div className="rv-progress" aria-live="polite">
          <div className="rv-bar">
            <i style={{ width: items.length ? `${(decided / items.length) * 100}%` : "0%" }} />
          </div>
          {decided} of {items.length} decided
          {rejected ? <span className="rv-red"> · {rejected} to revert</span> : null}
          {redoCount ? <span className="rv-amber"> · {redoCount} to redo</span> : null}
          {commentList.length ? <span> · {commentList.length} comment{commentList.length > 1 ? "s" : ""}</span> : null}
        </div>
        <button className="rv-btn" disabled={busy} onClick={close}>
          Close <kbd>esc</kbd>
        </button>
        <button className="rv-btn rv-primary" disabled={busy || (decided === 0 && !commentList.length && !owed)} onClick={() => void apply()}>
          {busy ? "Applying…" : rejected || redoCount || commentList.length ? `Apply · ${[rejected ? `revert ${rejected}` : "", redoCount ? `redo ${redoCount}` : "", commentList.length ? `send ${commentList.length} comment${commentList.length > 1 ? "s" : ""}` : ""].filter(Boolean).join(" · ")}` : "Apply"} <kbd>⌘↵</kbd>
        </button>
      </header>

      {error ? (
        <div className="rv-error">
          {error}
          <button className="rv-btn" onClick={load}>
            Reload
          </button>
        </div>
      ) : null}

      {!review && !error ? <div className="rv-empty">Loading changes…</div> : null}
      {review && !review.isRepo ? <div className="rv-empty">This folder isn't a git repo, so there's nothing to review.</div> : null}
      {review && review.isRepo && items.length === 0 ? <div className="rv-empty">No changes to review.</div> : null}

      {items.length > 0 ? (
        <div className="rv-body">
          <nav className="rv-list" ref={listRef}>
            {files.map((f) => (
              <div key={f.path + f.idx[0]} className="rv-file">
                <div className="rv-fname" title={f.path}>
                  <span className={`rv-st rv-st-${f.status === "??" ? "A" : f.status}`}>{STATUS[f.status] ?? f.status}</span>
                  {f.path}
                </div>
                {f.idx.map((i) => {
                  const it = items[i];
                  return (
                    <button key={it.id} data-i={i} className={`rv-hunk ${i === cur ? "on" : ""} ${mark(it.id)}`} onClick={() => setCur(i)}>
                      <span className="rv-mark">{it.id in redo ? "↺" : it.id in dec ? (dec[it.id] ? "✓" : "✕") : "·"}</span>
                      <span className="rv-hsum">{hunkLabel(it)}</span>
                      <span className="rv-counts">
                        {it.added ? <span className="rv-green">+{it.added}</span> : null}
                        {it.removed ? <span className="rv-red">−{it.removed}</span> : null}
                      </span>
                    </button>
                  );
                })}
              </div>
            ))}
          </nav>

          {item ? (
            <main className={`rv-main ${mark(item.id)}`}>
              <div className="rv-head">
                <div className="rv-sum">{item.summary.replace(/`/g, "")}</div>
                <div className="rv-actions">
                  {onComments ? (
                    <button className={`rv-btn ${`${item.id}#h` in comments ? "on" : ""}`} title="Comment on this whole change" onClick={() => startComment(null)}>
                      ✎ Comment <kbd>m</kbd>
                    </button>
                  ) : null}
                  {onRedo ? (
                    <button className={`rv-btn rv-redo ${item.id in redo ? "on" : ""}`} title="Leave the code, ask the agent to redo it with your note" onClick={() => { setNote(redo[item.id] ?? ""); setNoting(true); }}>
                      ↺ Redo <kbd>e</kbd>
                    </button>
                  ) : null}
                  <button className={`rv-btn rv-rej ${dec[item.id] === false ? "on" : ""}`} onClick={() => decide(false)}>
                    ✕ Reject <kbd>←</kbd>
                  </button>
                  <button className={`rv-btn rv-acc ${dec[item.id] === true ? "on" : ""}`} onClick={() => decide(true)}>
                    ✓ Accept <kbd>→</kbd>
                  </button>
                </div>
              </div>
              {noting ? (
                <div className="rv-note">
                  <textarea
                    autoFocus
                    value={note}
                    placeholder="What should the agent do differently here? (↵ save · esc cancel)"
                    onChange={(e) => setNote(e.target.value)}
                  />
                </div>
              ) : item.id in redo ? (
                <div className="rv-note-shown">↺ Redo: {redo[item.id]}</div>
              ) : null}
              {notesFor(notes, item.path, item.lines.map((l) => l.newNo)).map((n, i) => (
                <div key={i} className={`rv-ai rv-ai-${n.severity ?? "low"}`} title="Second opinion">
                  ◆ {n.line != null ? `line ${n.line}: ` : ""}{n.note}
                </div>
              ))}
              {editing?.li === null ? (
                <div className="rv-cmt-edit">
                  <textarea autoFocus aria-label="Comment on this change" value={cmt} placeholder="Comment on this change (↵ save · esc cancel · empty removes)" onChange={(e) => setCmt(e.target.value)} />
                </div>
              ) : comments[`${item.id}#h`] ? (
                <div className="rv-cmt">✎ {comments[`${item.id}#h`].body}</div>
              ) : null}
              <div className="rv-hh">
                {cur + 1}/{items.length} · {item.header}
              </div>
              <div className="rv-diff">
                {item.lines.length === 0 ? (
                  <div className="rv-dim rv-pad">{item.status === "B" ? "Binary file — no text diff." : "No text lines (empty file or mode change)."}</div>
                ) : (
                  item.lines.map((l, i) => {
                    const key = `${item.id}#${i}`;
                    const n = l.newNo ?? l.oldNo;
                    return (
                      <div key={i}>
                        <div className={`rv-ln ${l.kind === "+" ? "add" : l.kind === "-" ? "del" : ""} ${key in comments ? "commented" : ""}`}>
                          <span className="rv-no">{l.oldNo ?? ""}</span>
                          {onComments ? (
                            <button className="rv-no rv-cbtn" aria-label={`Comment on line ${n ?? ""}`} title="Comment on this line" onClick={() => startComment(i)}>
                              {l.newNo ?? ""}
                            </button>
                          ) : (
                            <span className="rv-no">{l.newNo ?? ""}</span>
                          )}
                          <span className="rv-sign">{l.kind === " " ? "" : l.kind === "-" ? "−" : "+"}</span>
                          <span className="rv-txt">{l.text || " "}</span>
                        </div>
                        {editing?.key === key ? (
                          <div className="rv-cmt-edit">
                            <textarea autoFocus aria-label={`Comment on line ${n ?? ""}`} value={cmt} placeholder="Comment on this line (↵ save · esc cancel · empty removes)" onChange={(e) => setCmt(e.target.value)} />
                          </div>
                        ) : comments[key] ? (
                          <div className="rv-cmt">✎ {comments[key].body}</div>
                        ) : null}
                      </div>
                    );
                  })
                )}
              </div>
            </main>
          ) : null}
        </div>
      ) : null}

      <footer className="rv-keys">
        <span><kbd>↑↓</kbd> move</span>
        <span><kbd>→</kbd>/<kbd>A</kbd> accept</span>
        <span><kbd>←</kbd>/<kbd>R</kbd> reject</span>
        <span><kbd>space</kbd> toggle</span>
        {onRedo ? <span><kbd>e</kbd> redo with a note</span> : null}
        {onComments ? <span><kbd>m</kbd>/click a line number: comment</span> : null}
        <span title="Undecided changes are left as they are."><kbd>u</kbd> undecide</span>
        <span><kbd>a</kbd> accept rest</span>
        <span><kbd>[ ]</kbd> file</span>
        <span><kbd>⌘↵</kbd> apply</span>
        <span><kbd>esc</kbd> close</span>
      </footer>
    </div>
  );
}

/** The prompt that sends "redo" changes back to the agent, with the diff for context. */
export function redoPrompt(items: ReviewItem[], notes: Record<string, string>): string {
  const parts = items.map((it, i) => {
    const lines = it.lines.slice(0, 40).map((l) => `${l.kind === " " ? " " : l.kind}${l.text}`);
    if (it.lines.length > 40) lines.push(`… ${it.lines.length - 40} more lines`);
    return `${i + 1}. \`${it.path}\` ${it.header}\n   ${notes[it.id]}\n\`\`\`diff\n${lines.join("\n")}\n\`\`\``;
  });
  return `I reviewed your changes. Please redo ${items.length === 1 ? "this one" : `these ${items.length}`} (I left the code as it is so you can see it):\n\n${parts.join("\n\n")}`;
}

function hunkLabel(it: ReviewItem) {
  const ctx = it.summary.match(/in `(.+)`$/);
  if (ctx) return ctx[1];
  if (it.status === "??" || it.status === "A") return "whole file (new)";
  if (it.status === "D") return "whole file (deleted)";
  if (it.status === "B") return "binary";
  const m = it.header.match(/\+(\d+)/);
  return m ? `line ${m[1]}` : it.header;
}

/** Fake api for the browser preview / devmock. */
export function demoReviewApi(): ReviewApi {
  const L = (kind: " " | "+" | "-", text: string, o: number | null, n: number | null): ReviewLine => ({ kind, text, oldNo: o, newNo: n });
  const items: ReviewItem[] = [
    {
      id: "0:0", path: "src/styles.css", status: "M", header: "@@ -210,6 +210,9 @@ .toast {", added: 3, removed: 0,
      summary: "src/styles.css: 3 lines added in `.toast`",
      lines: [L(" ", "  position: fixed;", 210, 210), L(" ", "  bottom: 16px;", 211, 211), L("+", "  backdrop-filter: blur(12px);", null, 212), L("+", "  border: 1px solid var(--line);", null, 213), L("+", "  transition: transform .2s var(--ease);", null, 214), L(" ", "}", 212, 215)],
    },
    {
      id: "0:1", path: "src/styles.css", status: "M", header: "@@ -402,4 +405,4 @@ .side {", added: 1, removed: 1,
      summary: "src/styles.css: 1 line changed in `.side`",
      lines: [L(" ", ".side {", 402, 405), L("-", "  width: 248px;", 403, null), L("+", "  width: 264px;", null, 406), L(" ", "  flex: none;", 404, 407)],
    },
    {
      id: "1:0", path: "src/Sidebar.tsx", status: "M", header: "@@ -40,7 +40,8 @@ export function Sidebar() {", added: 2, removed: 1,
      summary: "src/Sidebar.tsx: 2 lines changed in `export function Sidebar()`",
      lines: [L(" ", "  return (", 40, 40), L("-", '    <aside className="side">', 41, null), L("+", '    <aside className="side glass">', null, 41), L("+", "      <Logo small />", null, 42), L(" ", "      {chats.map(renderChat)}", 42, 43)],
    },
    {
      id: "10000:0", path: "src/Toast.tsx", status: "??", header: "@@ -0,0 +1,4 @@", added: 4, removed: 0,
      summary: "src/Toast.tsx: new file, 4 lines",
      lines: [L("+", "export function Toast({ text }: { text: string }) {", null, 1), L("+", '  return <div className="toast">{text}</div>;', null, 2), L("+", "}", null, 3), L("+", "", null, 4)],
    },
    {
      id: "2:0", path: "old/legacy.css", status: "D", header: "@@ -1,2 +0,0 @@", added: 0, removed: 2,
      summary: "old/legacy.css: deleted (2 lines)",
      lines: [L("-", ".legacy { color: red; }", 1, null), L("-", "", 2, null)],
    },
  ];
  return {
    review: async () => ({ isRepo: true, base: null, items, fingerprint: "demo" }),
    applyReview: async (_id, _fp, d) => {
      const reverted = d.filter((x) => !x.accept).length;
      return { kept: d.length - reverted, reverted, untouched: items.length - d.length };
    },
  };
}

const CSS = `
.rv { position: fixed; inset: 0; z-index: var(--z-sheet, 45); display: flex; flex-direction: column; background: var(--bg, #0b0b0c); color: var(--t1, #e7e7ea);
  font: 12.5px/1.5 var(--font, ui-monospace, Menlo, monospace); animation: rv-in .18s var(--ease, cubic-bezier(.2,.8,.2,1)); }
@keyframes rv-in { from { opacity: 0; transform: scale(.985); } to { opacity: 1; transform: none; } }
.rv kbd { font: inherit; font-size: var(--fs-xs); color: var(--t3, #85858f); border: 1px solid var(--line, #1c1c20); border-radius: 4px; padding: 0 4px; margin-left: 4px; }
.rv-dim { color: var(--t3, #85858f); }
.rv-green { color: var(--green, #6fcf97); }
.rv-red { color: var(--red, #e0707a); }
.rv-top { display: flex; align-items: center; gap: 12px; min-height: 52px; box-sizing: border-box; padding: 10px 16px 10px 86px; border-bottom: 1px solid var(--line, #1c1c20); }
.rv-title { font-weight: 600; flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.rv-progress { display: flex; align-items: center; gap: 10px; color: var(--t2, #a0a0a8); white-space: nowrap; }
.rv-bar { width: 120px; height: 4px; border-radius: 2px; background: var(--line, #1c1c20); overflow: hidden; }
.rv-bar i { display: block; height: 100%; background: var(--accent, var(--green, #6fcf97)); transition: width .2s var(--ease, ease); }
.rv-btn { font: inherit; color: var(--t2, #a0a0a8); background: transparent; border: 1px solid var(--line, #1c1c20); border-radius: 6px; padding: 4px 10px; cursor: pointer;
  transition: background .12s var(--ease, ease), color .12s, border-color .12s; }
.rv-amber { color: var(--amber, #e6b450); }
.rv-redo.on { color: var(--amber, #e6b450); border-color: color-mix(in srgb, var(--amber, #e6b450) 50%, transparent); }
.rv-hunk.redo .rv-mark { color: var(--amber, #e6b450); }
.rv-note { padding: 8px 16px 0; }
.rv-note textarea { width: 100%; min-height: 64px; resize: vertical; background: var(--side, #0e0e10); border: 1px solid color-mix(in srgb, var(--amber, #e6b450) 45%, transparent); border-radius: 8px; padding: 8px 10px; color: var(--t1, #e7e7ea); font: inherit; outline: none; }
.rv-ai { margin: 8px 16px 0; padding: 6px 10px; border-radius: 6px; font-size: var(--fs-s); background: color-mix(in srgb, var(--accent, #7c9cff) 12%, transparent); color: var(--t1, #e8e8ea); }
.rv-ai-high { background: color-mix(in srgb, var(--red, #e5534b) 16%, transparent); }
.rv-ai-medium { background: color-mix(in srgb, var(--amber, #e6b450) 14%, transparent); }
.rv-note-shown { margin: 8px 16px 0; padding: 6px 10px; border-radius: 6px; background: color-mix(in srgb, var(--amber, #e6b450) 10%, transparent); color: var(--amber, #e6b450); font-size: var(--fs-s); }
.rv-btn:hover { background: var(--hover, #151518); color: var(--t1, #e7e7ea); }
.rv-btn:disabled { opacity: .45; cursor: default; }
.rv-primary { color: var(--t1, #e7e7ea); border-color: var(--accent, #3a3a44); }
.rv-acc.on { color: var(--green, #6fcf97); border-color: var(--green, #6fcf97); }
.rv-rej.on { color: var(--red, #e0707a); border-color: var(--red, #e0707a); }
.rv-error { display: flex; gap: 12px; align-items: center; padding: 8px 16px; color: var(--red, #e0707a); border-bottom: 1px solid var(--line, #1c1c20); }
.rv-empty { flex: 1; display: grid; place-items: center; color: var(--t3, #85858f); }
.rv-body { flex: 1; display: flex; min-height: 0; }
.rv-list { width: 320px; flex: none; overflow: auto; border-right: 1px solid var(--line, #1c1c20); padding: 6px 0; background: var(--side, #0e0e10); }
.rv-file { margin-bottom: 6px; }
.rv-fname { padding: 6px 12px 2px; color: var(--t2, #a0a0a8); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.rv-st { font-size: var(--fs-xs); margin-right: 8px; color: var(--t3, #85858f); }
.rv-st-A { color: var(--green, #6fcf97); } .rv-st-D { color: var(--red, #e0707a); } .rv-st-M { color: var(--amber, #e6b450); }
.rv-hunk { display: flex; gap: 8px; align-items: center; width: 100%; text-align: left; font: inherit; color: var(--t2, #a0a0a8); background: none; border: 0;
  border-left: 2px solid transparent; padding: 3px 12px 3px 20px; cursor: pointer; }
.rv-hunk:hover { background: var(--hover, #151518); }
.rv-hunk.on { background: var(--sel, #1b1b20); color: var(--t1, #e7e7ea); border-left-color: var(--accent, var(--t2, #a0a0a8)); }
.rv-mark { width: 12px; color: var(--t3, #85858f); }
.rv-hunk.acc .rv-mark { color: var(--green, #6fcf97); }
.rv-hunk.rej .rv-mark { color: var(--red, #e0707a); }
.rv-hunk.rej .rv-hsum { text-decoration: line-through; color: var(--t3, #85858f); }
.rv-hsum { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.rv-counts { display: flex; gap: 6px; font-size: var(--fs-s); }
.rv-main { flex: 1; min-width: 0; display: flex; flex-direction: column; border-top: 2px solid transparent; transition: border-color .15s var(--ease, ease); }
.rv-main.acc { border-top-color: var(--green, #6fcf97); }
.rv-main.rej { border-top-color: var(--red, #e0707a); }
.rv-head { display: flex; align-items: center; gap: 12px; padding: 12px 16px 4px; }
.rv-sum { flex: 1; font-size: var(--fs-m); }
.rv-actions { display: flex; gap: 8px; }
.rv-hh { padding: 0 16px 8px; color: var(--t3, #85858f); }
.rv-diff { flex: 1; overflow: auto; margin: 0 16px 12px; border: 1px solid var(--line, #1c1c20); border-radius: 8px; padding: 6px 0; user-select: text; -webkit-user-select: text; }
.rv-pad { padding: 12px; }
.rv-ln { display: flex; white-space: pre; }
.rv-ln.add { background: color-mix(in srgb, var(--green, #6fcf97) 12%, transparent); }
.rv-ln.del { background: color-mix(in srgb, var(--red, #e0707a) 12%, transparent); }
.rv-no { width: 44px; flex: none; text-align: right; padding-right: 8px; color: var(--t3, #85858f); user-select: none; }
.rv-sign { width: 16px; flex: none; text-align: center; user-select: none; }
.rv-ln.add .rv-sign { color: var(--green, #6fcf97); } .rv-ln.del .rv-sign { color: var(--red, #e0707a); }
.rv-main.rej .rv-ln.add .rv-txt { text-decoration: line-through; opacity: .6; }
.rv-txt { padding-right: 16px; }
.rv-keys { display: flex; flex-wrap: wrap; gap: 14px; padding: 8px 16px; border-top: 1px solid var(--line, #1c1c20); color: var(--t2, #a0a0a8); font-size: var(--fs-s); }
.rv-keys .rv-dim { margin-left: auto; }
@media (prefers-reduced-motion: reduce) { .rv { animation: none; } }
`;
