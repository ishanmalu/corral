import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type Changes, type Chat } from "./api";
import { PrPanel } from "./PrPanel";
import { openPrFlow, PrFlow } from "./prUi";
import { withKey } from "./keys";

const STATUS: Record<string, string> = { M: "modified", A: "added", D: "deleted", R: "renamed", "??": "new" };

/** Splits a unified diff into per-file sections. */
function splitDiff(diff: string): { path: string; lines: string[] }[] {
  const out: { path: string; lines: string[] }[] = [];
  for (const line of diff.split("\n")) {
    if (line.startsWith("diff --git ")) {
      const m = line.match(/ b\/(.+)$/);
      out.push({ path: m ? m[1] : line, lines: [] });
    } else if (out.length && !/^(index |--- |\+\+\+ |new file mode|deleted file mode|similarity|rename )/.test(line)) {
      out[out.length - 1].lines.push(line);
    }
  }
  return out;
}

function lineClass(l: string) {
  if (l.startsWith("@@")) return "d-hunk";
  if (l.startsWith("+")) return "d-add";
  if (l.startsWith("-")) return "d-del";
  return "";
}

/** New-file line number for each diff line (null for hunks and deletions). */
function lineNumbers(lines: string[]): (number | null)[] {
  let n = 0;
  return lines.map((l) => {
    const h = l.match(/^@@ -\d+(?:,\d+)? \+(\d+)/);
    if (h) {
      n = Number(h[1]);
      return null;
    }
    if (l.startsWith("-") || l.startsWith("\\")) return null;
    return n++;
  });
}

/** The prompt sent for a comment on diff lines. */
export function commentPrompt(path: string, lines: string[], nums: (number | null)[], note: string) {
  const at = nums.find((x) => x != null);
  const where = at != null ? ` around line ${at}` : "";
  const code = lines.join("\n");
  return lines.length === 1
    ? `In \`${path}\`${where}: \`${code.trim()}\`: ${note.trim()}`
    : `In \`${path}\`${where}:\n\`\`\`diff\n${code}\n\`\`\`\n${note.trim()}`;
}

/** One file's diff: click a line (⇧-click or ⇧↑/↓ for a range), write a comment, ↵ sends it to the chat. */
function DiffLines(props: { path: string; lines: string[]; onSend: (text: string) => Promise<void> }) {
  // The diff reloads while you write: the picked lines stay the ones you clicked.
  const [sel, setSel] = useState<{ a: number; b: number; lines: string[] } | null>(null);
  const { path } = props;
  const lines = sel?.lines ?? props.lines;
  const nums = useMemo(() => lineNumbers(lines), [lines]);
  const [editing, setEditing] = useState(false);
  const [note, setNote] = useState("");
  const [sending, setSending] = useState(false);
  const refs = useRef<(HTMLDivElement | null)[]>([]);
  const lo = sel ? Math.min(sel.a, sel.b) : -1;
  const hi = sel ? Math.max(sel.a, sel.b) : -1;
  const pick = (i: number, extend: boolean) => {
    setSel((s) => (extend && s ? { ...s, b: i } : { a: i, b: i, lines }));
    setEditing(true);
  };
  const cancel = () => {
    setEditing(false);
    setNote("");
    if (sel) refs.current[sel.b]?.focus();
    setSel(null);
  };
  const submit = async () => {
    if (!sel || !note.trim() || sending) return;
    setSending(true);
    try {
      await props.onSend(commentPrompt(path, lines.slice(lo, hi + 1), nums.slice(lo, hi + 1), note));
      setNote("");
      setEditing(false);
      setSel(null);
    } catch {
      /* already shown; the comment stays here */
    } finally {
      setSending(false);
    }
  };
  const key = (i: number) => (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const j = Math.max(0, Math.min(lines.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)));
      refs.current[j]?.focus();
      if (e.shiftKey) setSel((s) => ({ a: s?.a ?? i, b: j, lines }));
    } else if (e.key === "Enter" || e.key === " " || e.key === "c") {
      e.preventDefault();
      if (sel && e.shiftKey === false && i >= lo && i <= hi) setEditing(true);
      else pick(i, e.shiftKey);
    } else if (e.key === "Escape" && sel) {
      e.preventDefault();
      e.stopPropagation();
      cancel();
    }
  };
  return (
    <pre className="c-diff">
      {lines.map((l, i) => (
        <div key={i}>
          <div
            ref={(el) => {
              refs.current[i] = el;
            }}
            className={"d-line " + lineClass(l) + (i >= lo && i <= hi ? " d-sel" : "")}
            tabIndex={0}
            title="Click to comment · ⇧-click for a range"
            onMouseDown={(e) => e.shiftKey && e.preventDefault()}
            onClick={(e) => {
              if (window.getSelection()?.toString()) return; // copying text, not commenting
              pick(i, e.shiftKey);
            }}
            onKeyDown={key(i)}
          >
            <span className="d-num" aria-hidden>{nums[i] ?? ""}</span>
            {l || " "}
          </div>
          {editing && sel && i === hi && (
            <div className="d-comment">
              <textarea
                autoFocus
                rows={2}
                value={note}
                placeholder={`Comment on ${hi > lo ? `${hi - lo + 1} lines` : nums[i] != null ? `line ${nums[i]}` : "this line"} · ↵ send to chat · ⇧↵ newline · esc cancel`}
                spellCheck={false}
                onChange={(e) => setNote(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !e.shiftKey) {
                    e.preventDefault();
                    submit();
                  } else if (e.key === "Escape") {
                    e.preventDefault();
                    e.stopPropagation();
                    cancel();
                  }
                }}
              />
              <div className="d-cbar">
                <button className="btn" onClick={cancel}>Cancel</button>
                <button className="btn primary" disabled={!note.trim() || sending} onClick={submit}>
                  {sending ? "…" : "Send"}
                </button>
              </div>
            </div>
          )}
        </div>
      ))}
    </pre>
  );
}

// What a chat changed, and the three ways to finish: commit, merge back, open a PR.
export function ChangesPanel(props: { chat: Chat; revision: number; busy: boolean; onToast: (m: string) => void; onClose: () => void }) {
  const { chat } = props;
  const [ch, setCh] = useState<Changes | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [msg, setMsg] = useState("");
  const [busy, setBusy] = useState<string | null>(null);

  const [err, setErr] = useState("");
  const load = useCallback(async () => {
    try {
      setCh(await api.changes(chat.id));
      setErr("");
    } catch (e) {
      setErr(String(e));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [chat.id]);

  // Refresh when opened, when the agent finishes a turn, and every few seconds.
  useEffect(() => {
    load();
    const t = window.setInterval(() => !document.hidden && load(), 4000);
    return () => clearInterval(t);
  }, [load, props.revision]);

  const sections = useMemo(() => (ch ? splitDiff(ch.diff) : []), [ch]);
  const totals = useMemo(
    () => (ch ? ch.files.reduce((a, f) => ({ add: a.add + f.added, del: a.del + f.deleted }), { add: 0, del: 0 }) : { add: 0, del: 0 }),
    [ch],
  );

  const act = async (what: "commit" | "merge") => {
    if (busy) return;
    setBusy(what);
    try {
      const r = what === "commit" ? await api.commit(chat.id, msg) : await api.merge(chat.id);
      if (what === "commit") setMsg("");
      props.onToast(r);
      await load();
    } catch (e) {
      props.onToast(String(e));
    } finally {
      setBusy(null);
    }
  };

  // A diff comment goes to the chat now if it's idle, otherwise into its queue.
  const sendComment = async (text: string) => {
    try {
      if (props.busy) {
        await api.queuePrompt(chat.id, text);
        props.onToast("Comment queued · it's sent when the chat is free");
      } else {
        await api.sendPrompt(chat.id, text);
        props.onToast("Comment sent to the chat");
      }
    } catch (e) {
      props.onToast(String(e));
      throw e;
    }
  };

  const worktree = !!chat.branch;

  return (
    <aside className="changes">
      <div className="c-head">
        <span>Changes</span>
        {ch?.isRepo && (
          <span className="dim small">
            {ch.files.length} file{ch.files.length === 1 ? "" : "s"} · <span className="d-addt">+{totals.add}</span> <span className="d-delt">−{totals.del}</span>
            {chat.base ? ` vs ${chat.base}` : " uncommitted"}
          </span>
        )}
        <span className="grow" />
        <button className="c-x" title="Refresh" aria-label="Refresh changes" onClick={load}>↻</button>
        <button className="c-x" title={withKey("Close", "review")} aria-label="Close changes" onClick={props.onClose}>×</button>
      </div>

      <div className="c-mid">
      {err && <div className="c-empty dim" role="alert">Couldn't read the changes: {err} <button className="btn" onClick={load}>Try again</button></div>}
      {worktree && <PrPanel chat={chat} busy={props.busy} onToast={props.onToast} />}
      {ch?.isRepo && <PrFlow chat={chat} busy={props.busy} onToast={props.onToast} onChanged={load} />}
      {!ch ? (
        !err && <div className="c-empty dim">Loading…</div>
      ) : !ch.isRepo ? (
        <div className="c-empty dim">This folder isn't a git repo, so there's nothing to review.</div>
      ) : ch.files.length === 0 ? (
        <div className="c-empty dim">
          No changes yet{ch.ahead ? ` · ${ch.ahead} commit${ch.ahead > 1 ? "s" : ""} ahead of ${ch.base}` : ""}.
        </div>
      ) : (
        <div className="c-files">
          {ch.files.map((f) => {
            const sec = sections.find((s) => s.path === f.path);
            const isOpen = open === f.path;
            return (
              <div key={f.path} className="c-file">
                <button className={"c-row" + (isOpen ? " on" : "")} onClick={() => setOpen(isOpen ? null : f.path)}>
                  <span className={"c-st st-" + (f.status === "??" ? "new" : f.status)}>{f.status === "??" ? "N" : f.status}</span>
                  <span className="c-path" title={`${f.path} · ${STATUS[f.status] ?? f.status}`}>{f.path}</span>
                  {(f.added > 0 || f.deleted > 0) && (
                    <span className="small">
                      <span className="d-addt">+{f.added}</span> <span className="d-delt">−{f.deleted}</span>
                    </span>
                  )}
                </button>
                {isOpen &&
                  (sec ? (
                    <DiffLines path={f.path} lines={sec.lines} onSend={sendComment} />
                  ) : (
                    <pre className="c-diff">
                      <div className="dim">New file — not tracked yet. Commit to include it.</div>
                    </pre>
                  ))}
              </div>
            );
          })}
          {ch.truncated && <div className="dim small c-note">Diff is large; showing the first part.</div>}
        </div>
      )}
      </div>

      {ch?.isRepo && (
        <div className="c-actions">
          {ch.dirty && (
            <div className="c-commit">
              <input
                value={msg}
                placeholder="Commit message"
                aria-label="Commit message"
                spellCheck={false}
                onChange={(e) => setMsg(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && msg.trim() && act("commit")}
              />
              <button className="btn primary" disabled={!msg.trim() || !!busy} onClick={() => act("commit")}>
                {busy === "commit" ? "…" : "Commit"}
              </button>
            </div>
          )}
          {worktree ? (
            <div className="c-finish">
              <button className="btn" disabled={!!busy || ch.dirty || ch.ahead === 0} title={ch.dirty ? "Commit first" : ""} onClick={() => act("merge")}>
                {busy === "merge" ? "Merging…" : `Merge into ${chat.base ?? "base"}`}
              </button>
              <button className="btn" disabled={!!busy || ch.dirty || ch.ahead === 0} title={ch.dirty ? "Commit first" : ""} onClick={() => openPrFlow(chat.id)}>
                Open PR…
              </button>
            </div>
          ) : (
            <div className="dim small">Tip: open a chat with ⌥↵ to give it its own branch, then merge or PR from here.</div>
          )}
        </div>
      )}
    </aside>
  );
}
