import { useCallback, useEffect, useRef, useState } from "react";
import { api, type Chat } from "./api";
import { insightsApi, type PrComment, type PrStatus } from "./insightsApi";
import "./insights.css";

const DECISION: Record<string, string> = { APPROVED: "approved", CHANGES_REQUESTED: "changes requested", REVIEW_REQUIRED: "review required" };

/** The chat's pull request in the Changes panel: status, open review comments, "Send to agent". */
export function PrPanel(props: { chat: Chat; busy: boolean; onToast: (s: string) => void }) {
  const { chat } = props;
  const [pr, setPr] = useState<PrStatus | null | undefined>(undefined);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [open, setOpen] = useState(true);
  const [sending, setSending] = useState(false);

  const load = useCallback(() => {
    insightsApi
      .prStatus(chat.id)
      .then((p) => {
        setPr(p);
        if (p) markSeen(chat.id, p.comments);
        // Inline threads are what usually needs doing; pick them by default.
        setPicked(new Set((p?.comments ?? []).filter((c) => c.kind === "thread").map((c) => c.id)));
      })
      .catch(() => setPr(null));
  }, [chat.id]);
  useEffect(load, [load]);

  if (!pr) return null;
  const chosen = pr.comments.filter((c) => picked.has(c.id));
  const toggle = (id: string) =>
    setPicked((s) => {
      const n = new Set(s);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  const send = async () => {
    if (!chosen.length || sending) return;
    setSending(true);
    try {
      await insightsApi.prSend(chat.id, pr.number, chosen, props.busy);
      props.onToast(props.busy ? `${chosen.length} comment${chosen.length > 1 ? "s" : ""} queued for when the agent is free` : `Sent ${chosen.length} comment${chosen.length > 1 ? "s" : ""} to the agent`);
    } catch (e) {
      props.onToast(String(e));
    } finally {
      setSending(false);
    }
  };
  const state = pr.state === "OPEN" ? (DECISION[pr.reviewDecision] ?? "open") : pr.state.toLowerCase();

  return (
    <div className="pr">
      <button className="pr-head" onClick={() => setOpen((o) => !o)} title={pr.title}>
        <span className={"pr-st pr-" + (pr.reviewDecision || pr.state).toLowerCase()}>●</span>
        <span className="pr-title">PR #{pr.number} · {pr.title}</span>
        <span className="dim small">{state} · {pr.comments.length} open</span>
      </button>
      {open && (
        <>
          {pr.comments.length === 0 ? (
            <div className="dim small pr-empty">No open review comments.</div>
          ) : (
            <div className="pr-list">
              {pr.comments.map((c) => (
                <label key={c.id} className={"pr-c" + (picked.has(c.id) ? " on" : "")}>
                  <input type="checkbox" checked={picked.has(c.id)} onChange={() => toggle(c.id)} />
                  <div className="pr-cb">
                    <div className="small">
                      <span className="pr-who">@{c.author || "someone"}</span>{" "}
                      <span className="dim">{c.path ? `${c.path}${c.line ? `:${c.line}` : ""}` : c.kind === "review" ? "review" : "comment"}</span>
                    </div>
                    <div className="pr-body">{c.body}</div>
                    {c.replies.length > 0 && <div className="dim small">↳ {c.replies.length} repl{c.replies.length > 1 ? "ies" : "y"}</div>}
                  </div>
                </label>
              ))}
            </div>
          )}
          <div className="pr-acts">
            <button className="btn primary" disabled={!chosen.length || sending} onClick={send} title={props.busy ? "The agent is busy: queued for its next turn" : ""}>
              {sending ? "…" : `${props.busy ? "Queue" : "Send"} ${chosen.length || ""} to agent`}
            </button>
            <button className="c-x" title="Refresh PR" onClick={load}>↻</button>
            <a className="dim small pr-link" href={pr.url} onClick={(e) => { e.preventDefault(); api.openExternal(pr.url).catch((x) => props.onToast(String(x))); }}>open on GitHub ↗</a>
          </div>
        </>
      )}
    </div>
  );
}

// ---- background: new comments on open PRs ----------------------------------

const SEEN_KEY = "corral.prSeen";
function seenMap(): Record<string, string[]> {
  try {
    return JSON.parse(localStorage.getItem(SEEN_KEY) || "{}");
  } catch {
    return {};
  }
}
/** Remembers the comments shown; returns the ones not seen before (none on the first look). */
export function markSeen(chatId: string, comments: PrComment[]): PrComment[] {
  const m = seenMap();
  const before = m[chatId];
  m[chatId] = comments.map((c) => c.id).slice(-200);
  try {
    localStorage.setItem(SEEN_KEY, JSON.stringify(m));
  } catch {
    /* private mode: no memory, no harm */
  }
  if (!before) return [];
  const old = new Set(before);
  return comments.filter((c) => !old.has(c.id));
}

const POLL_MS = 5 * 60_000;

/** Every few minutes, checks chats on their own branch for new PR comments and notifies. */
export function PrWatch(props: { chats: Chat[] }) {
  const chats = useRef(props.chats);
  chats.current = props.chats;
  useEffect(() => {
    let alive = true;
    const tick = async () => {
      for (const c of chats.current.filter((c) => c.branch && !c.archived)) {
        if (!alive) return;
        const pr = await insightsApi.prStatus(c.id).catch(() => null);
        if (!pr || pr.state !== "OPEN") continue;
        const fresh = markSeen(c.id, pr.comments);
        if (fresh.length) {
          const who = fresh[0].author ? `@${fresh[0].author}: ` : "";
          api.notify(`${c.title} · ${fresh.length} new PR comment${fresh.length > 1 ? "s" : ""}`, who + fresh[0].body.slice(0, 120), c.id).catch(() => {});
        }
      }
    };
    const first = window.setTimeout(tick, 30_000);
    const t = window.setInterval(tick, POLL_MS);
    return () => {
      alive = false;
      clearTimeout(first);
      clearInterval(t);
    };
  }, []);
  return null;
}
