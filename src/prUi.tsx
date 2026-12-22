// PR flow and polish: commit → push (always confirmed) → open a PR, CI checks
// on the chat, review-mode line comments, the first-run tour, opt-in local
// error reports, and accessibility helpers (icon-button labels, high contrast).
// Kept out of the shared files so parallel branches don't collide.
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, onMenu, type Chat } from "./api";
import { insightsApi, type PrStatus } from "./insightsApi";
import "./polish.css";

// ---- types and calls (mirror crates/corral-core/src/prflow.rs) --------------

export interface PrDraft {
  branch: string;
  base: string;
  changes: string[];
  commits: string[];
  commitMessage: string;
  title: string;
  body: string;
  pushed: boolean;
  unpushed: number;
  gh: boolean;
}
export interface Check {
  name: string;
  /** pass, fail, pending, skipping or cancel */
  bucket: string;
  workflow: string;
  link: string;
}
export interface LineComment {
  path: string;
  line: number | null;
  endLine: number | null;
  code: string;
  body: string;
}
export interface ErrorEvent {
  at: number;
  kind: string;
  message: string;
  stack: string;
}

export const prflowApi = {
  draft: (id: string) => invoke<PrDraft>("pr_draft", { id }),
  commit: (id: string, message: string) => invoke<string>("pr_commit", { id, message }),
  push: (id: string) => invoke<void>("pr_push", { id }),
  create: (id: string, title: string, body: string, base: string, draft: boolean) => invoke<string>("pr_create", { id, title, body, base, draft }),
  checks: (id: string) => invoke<Check[]>("pr_checks", { id }),
  sendChecks: (id: string, number: number, checks: Check[], queue: boolean) => invoke<void>("pr_send_checks", { id, number, checks, queue }),
  sendComments: (id: string, comments: LineComment[], queue: boolean) => invoke<void>("review_send_comments", { id, comments, queue }),
  report: (events: ErrorEvent[]) => invoke<string>("error_report", { events }),
  saveReport: (events: ErrorEvent[]) => invoke<string>("error_report_save", { events }),
};

// ---- PR flow ----------------------------------------------------------------

const errText = (e: unknown) => String(e).replace(/^Error:\s*/, "");
const CHECK_ICON: Record<string, string> = { pass: "✓", fail: "✕", pending: "●", skipping: "–", cancel: "⊘" };
const CHECK_WORD: Record<string, string> = { pass: "passed", fail: "failed", pending: "running", skipping: "skipped", cancel: "cancelled" };

const FLOW_EVENT = "corral:prflow";
/** Opens the commit → push → PR steps for a chat (the Changes panel's "Open PR…"). */
export const openPrFlow = (chatId: string) => window.dispatchEvent(new CustomEvent(FLOW_EVENT, { detail: chatId }));

/** "Ship" section in the Changes panel: commit, push, open PR, then CI checks. */
export function PrFlow(props: { chat: Chat; busy: boolean; onToast: (s: string) => void; onChanged?: () => void }) {
  const { chat, onToast } = props;
  const [open, setOpen] = useState(false);
  const [d, setD] = useState<PrDraft | null>(null);
  const [msg, setMsg] = useState("");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [base, setBase] = useState("");
  const [asDraft, setAsDraft] = useState(false);
  const [confirmPush, setConfirmPush] = useState(false);
  const [working, setWorking] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [pr, setPr] = useState<PrStatus | null>(null);

  const loadPr = useCallback(() => {
    insightsApi.prStatus(chat.id).then(setPr, () => setPr(null));
  }, [chat.id]);
  useEffect(loadPr, [loadPr]);

  const loadDraft = useCallback(() => {
    setErr(null);
    prflowApi.draft(chat.id).then(
      (x) => {
        setD(x);
        setMsg(x.commitMessage);
        setTitle(x.title);
        setBody(x.body);
        setBase(x.base);
      },
      (e) => setErr(errText(e)),
    );
  }, [chat.id]);
  useEffect(() => {
    if (open) loadDraft();
  }, [open, loadDraft]);
  const head = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const go = (e: Event) => {
      if ((e as CustomEvent).detail !== chat.id) return;
      setOpen(true);
      head.current?.scrollIntoView({ block: "nearest" });
      head.current?.focus();
    };
    window.addEventListener(FLOW_EVENT, go);
    return () => window.removeEventListener(FLOW_EVENT, go);
  }, [chat.id]);

  const step = async (label: string, f: () => Promise<unknown>, done: string) => {
    setWorking(label);
    setErr(null);
    try {
      await f();
      onToast(done);
      props.onChanged?.();
      loadDraft();
    } catch (e) {
      setErr(errText(e));
    } finally {
      setWorking(null);
    }
  };

  const commit = () => step("commit", () => prflowApi.commit(chat.id, msg), "Committed");
  const push = () => {
    setConfirmPush(false);
    return step("push", () => prflowApi.push(chat.id), `Pushed ${d?.branch ?? "the branch"}`);
  };
  const create = async () => {
    setWorking("create");
    setErr(null);
    try {
      const url = await prflowApi.create(chat.id, title, body, base, asDraft);
      onToast(url ? `Opened ${url}` : "Opened the pull request");
      setOpen(false);
      loadPr();
    } catch (e) {
      setErr(errText(e));
    } finally {
      setWorking(null);
    }
  };

  const hasPr = !!pr && pr.state === "OPEN";
  const needsCommit = (d?.changes.length ?? 0) > 0;
  const needsPush = !!d && (!d.pushed || d.unpushed > 0);
  const nothing = !!d && !needsCommit && d.commits.length === 0;
  const toPush = d ? d.unpushed || d.commits.length : 0;

  return (
    <section className="pf" aria-label="Ship this branch">
      {pr && <PrChecks chat={chat} pr={pr} busy={props.busy} onToast={onToast} />}
      <button ref={head} className="pf-head" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        <span aria-hidden="true">{open ? "▾" : "▸"}</span>
        <span>{hasPr ? "Commit & push more" : "Commit, push & open a PR"}</span>
      </button>
      {open && (
        <div className="pf-body">
          {!d && !err && <div className="dim small">Reading the branch…</div>}
          {err && (
            <div className="pf-err" role="alert">
              {err}
            </div>
          )}
          {d && (
            <>
              <div className="dim small">
                <b>{d.branch}</b> → {d.base} · {d.changes.length} uncommitted · {d.commits.length} commit{d.commits.length === 1 ? "" : "s"} on the branch
                {d.pushed ? (d.unpushed ? ` · ${d.unpushed} not pushed` : " · pushed") : " · never pushed"}
              </div>
              {nothing && <div className="dim small">Nothing to ship yet.</div>}

              {needsCommit && (
                <div className="pf-step">
                  <label className="pf-lbl" htmlFor={`pf-msg-${chat.id}`}>
                    1 · Commit {d.changes.length} file{d.changes.length > 1 ? "s" : ""}
                  </label>
                  <textarea id={`pf-msg-${chat.id}`} rows={Math.min(8, msg.split("\n").length + 1)} value={msg} onChange={(e) => setMsg(e.target.value)} />
                  <div className="pf-acts">
                    <button className="btn primary" disabled={!!working || !msg.trim()} onClick={commit}>
                      {working === "commit" ? "Committing…" : "Commit"}
                    </button>
                  </div>
                </div>
              )}

              {!needsCommit && needsPush && d.commits.length > 0 && (
                <div className="pf-step">
                  <div className="pf-lbl">2 · Push</div>
                  {confirmPush ? (
                    <div className="pf-confirm" role="alertdialog" aria-label="Confirm push">
                      <span>
                        Push {toPush} commit{toPush > 1 ? "s" : ""} on <b>{d.branch}</b> to <b>origin</b>? Others can see it once pushed.
                      </span>
                      <div className="pf-acts">
                        <button className="btn" onClick={() => setConfirmPush(false)}>Cancel</button>
                        <button className="btn primary" autoFocus onClick={push}>Push</button>
                      </div>
                    </div>
                  ) : (
                    <div className="pf-acts">
                      <button className="btn primary" disabled={!!working} onClick={() => setConfirmPush(true)}>
                        {working === "push" ? "Pushing…" : `Push ${d.branch}…`}
                      </button>
                    </div>
                  )}
                </div>
              )}

              {!needsCommit && !needsPush && !hasPr && d.commits.length > 0 && (
                <div className="pf-step">
                  <div className="pf-lbl">3 · Open a pull request</div>
                  {!d.gh ? (
                    <div className="dim small">
                      Install GitHub's CLI to open PRs from here: <code>brew install gh</code>, then <code>gh auth login</code>.
                    </div>
                  ) : (
                    <>
                      <label className="pf-field">
                        <span>Title</span>
                        <input value={title} onChange={(e) => setTitle(e.target.value)} />
                      </label>
                      <label className="pf-field">
                        <span>Description</span>
                        <textarea rows={7} value={body} onChange={(e) => setBody(e.target.value)} />
                      </label>
                      <div className="pf-row">
                        <label className="pf-field pf-base">
                          <span>Into</span>
                          <input value={base} onChange={(e) => setBase(e.target.value)} />
                        </label>
                        <label className="pf-check">
                          <input type="checkbox" checked={asDraft} onChange={(e) => setAsDraft(e.target.checked)} /> Draft
                        </label>
                        <span className="grow" />
                        <button className="btn primary" disabled={!!working || !title.trim() || !base.trim()} onClick={create}>
                          {working === "create" ? "Opening…" : "Open PR"}
                        </button>
                      </div>
                    </>
                  )}
                </div>
              )}
              {!needsCommit && !needsPush && hasPr && <div className="dim small">Everything is pushed to PR #{pr!.number}.</div>}
            </>
          )}
        </div>
      )}
    </section>
  );
}

/** The PR's CI checks, polled lightly while the chat is open. */
export function PrChecks(props: { chat: Chat; pr: PrStatus; busy: boolean; onToast: (s: string) => void }) {
  const { chat, pr } = props;
  const [checks, setChecks] = useState<Check[] | null>(null);
  const [failed, setFailed] = useState("");
  const [sending, setSending] = useState(false);
  const pending = useRef(false);

  const load = useCallback(() => {
    prflowApi.checks(chat.id).then(
      (c) => {
        setChecks(c);
        setFailed("");
        pending.current = c.some((x) => x.bucket === "pending");
      },
      (e) => setFailed(errText(e)),
    );
  }, [chat.id]);
  useEffect(() => {
    load();
    if (pr.state !== "OPEN") return; // merged or closed: they won't change
    // Every minute while checks run, every five otherwise; never while hidden.
    let last = Date.now();
    const t = window.setInterval(() => {
      if (document.hidden) return;
      const wait = pending.current ? 60_000 : 300_000;
      if (Date.now() - last >= wait) {
        last = Date.now();
        load();
      }
    }, 15_000);
    return () => clearInterval(t);
  }, [load, pr.state]);

  const failing = (checks ?? []).filter((c) => c.bucket === "fail" || c.bucket === "cancel");
  const count = (b: string) => (checks ?? []).filter((c) => c.bucket === b).length;
  const state = pr.state === "OPEN" ? (pr.reviewDecision ? pr.reviewDecision.toLowerCase().replace(/_/g, " ") : "open") : pr.state.toLowerCase();
  const send = async () => {
    setSending(true);
    try {
      await prflowApi.sendChecks(chat.id, pr.number, failing, props.busy);
      props.onToast(props.busy ? "Failing checks queued for when the agent is free" : `Sent ${failing.length} failing check${failing.length > 1 ? "s" : ""} to the agent`);
    } catch (e) {
      props.onToast(errText(e));
    } finally {
      setSending(false);
    }
  };

  return (
    <div className="pf-checks" role="group" aria-label={`Pull request ${pr.number} checks`}>
      <div className="pf-chead">
        <span className="pf-num">Checks</span>
        <span className="dim small">PR #{pr.number}{chat.branch ? "" : ` · ${state}`}</span>
        <span className="grow" />
        {checks && checks.length > 0 && (
          <span className="small" role="status">
            {count("pass") > 0 && <span className="pf-pass">✓ {count("pass")} </span>}
            {failing.length > 0 && <span className="pf-fail">✕ {failing.length} </span>}
            {count("pending") > 0 && <span className="pf-pend">● {count("pending")}</span>}
          </span>
        )}
        <button className="c-x" aria-label="Refresh checks" title="Refresh checks" onClick={load}>
          ↻
        </button>
      </div>
      {failed && <div className="dim small" role="alert">Couldn't read the checks: {failed}</div>}
      {checks === null ? (
        !failed && <div className="dim small">Reading checks…</div>
      ) : checks.length === 0 ? (
        <div className="dim small">No CI checks on this PR.</div>
      ) : (
        <ul className="pf-clist">
          {checks.map((c) => (
            <li key={c.name + c.workflow} className={"pf-c pf-" + c.bucket}>
              <span aria-hidden="true">{CHECK_ICON[c.bucket] ?? "·"}</span>
              <span className="pf-cname">{c.workflow ? `${c.workflow} / ${c.name}` : c.name}</span>
              <span className="sr-only">{CHECK_WORD[c.bucket] ?? c.bucket}</span>
              {c.link && (
                <a href={c.link} onClick={(e) => { e.preventDefault(); api.openExternal(c.link).catch((x) => props.onToast(errText(x))); }} className="dim small" aria-label={`Open the ${c.name} log`}>
                  log ↗
                </a>
              )}
            </li>
          ))}
        </ul>
      )}
      {failing.length > 0 && (
        <button className="btn primary pf-send" disabled={sending} onClick={send}>
          {sending ? "…" : `${props.busy ? "Queue" : "Send"} failing checks to the agent`}
        </button>
      )}
    </div>
  );
}

// ---- first-run tour ---------------------------------------------------------

const TOUR_KEY = "corral.tourSeen";
const TOUR_EVENT = "corral:tour";
const store = {
  get: (k: string) => {
    try {
      return localStorage.getItem(k);
    } catch {
      return null;
    }
  },
  set: (k: string, v: string | null) => {
    try {
      if (v == null) localStorage.removeItem(k);
      else localStorage.setItem(k, v);
    } catch {
      /* private mode */
    }
  },
};

/** Opens the tour again (Help ▸ Corral Tour, or the palette). */
export const openTour = () => window.dispatchEvent(new Event(TOUR_EVENT));

const SCREENS = [
  {
    icon: "◎",
    title: "Accounts",
    text: "Add each Claude Code or Codex login as its own account. Every chat runs on one, with its sign-in kept apart from the others, and you can move a chat to another account any time.",
  },
  {
    icon: "◔",
    title: "Limits",
    text: "Corral reads each account's 5-hour and weekly limits. When one runs low, start new chats on the account with the most room, or move a paused chat over.",
  },
  {
    icon: "↻",
    title: "Autopilot",
    text: "Queue prompts for when an agent is free, and let paused chats continue by themselves once a limit resets. Risky steps still wait for you.",
  },
];

/** Keeps Tab inside a modal dialog. */
export function trapTab(e: React.KeyboardEvent<HTMLElement>) {
  if (e.key !== "Tab") return;
  const els = [...e.currentTarget.querySelectorAll<HTMLElement>("button:not([disabled]), [href], input:not([disabled]), textarea:not([disabled]), select, [tabindex]:not([tabindex='-1'])")];
  if (!els.length) return;
  const first = els[0];
  const lastEl = els[els.length - 1];
  if (e.shiftKey && document.activeElement === first) {
    lastEl.focus();
    e.preventDefault();
  } else if (!e.shiftKey && document.activeElement === lastEl) {
    first.focus();
    e.preventDefault();
  }
}

/** Three short screens after the setup guide. Shown once, skippable, re-openable from Help. */
export function Tour({ ready }: { ready: boolean }) {
  const [open, setOpen] = useState(false);
  const [i, setI] = useState(0);
  const primary = useRef<HTMLButtonElement>(null);
  const prevFocus = useRef<Element | null>(null);

  useEffect(() => {
    if (ready && !store.get(TOUR_KEY)) setOpen(true);
  }, [ready]);
  useEffect(() => {
    const show = () => {
      setI(0);
      setOpen(true);
    };
    window.addEventListener(TOUR_EVENT, show);
    const un = onMenu((id) => {
      if (id === "help:tour") show();
    });
    return () => {
      window.removeEventListener(TOUR_EVENT, show);
      un.then((f) => f()).catch(() => {});
    };
  }, []);
  useEffect(() => {
    if (!open) return;
    if (!prevFocus.current) prevFocus.current = document.activeElement;
    primary.current?.focus();
  }, [open, i]);

  const close = useCallback(() => {
    store.set(TOUR_KEY, "1");
    setOpen(false);
    (prevFocus.current as HTMLElement | null)?.focus?.();
    prevFocus.current = null;
  }, []);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
      else if (e.key === "ArrowRight") setI((x) => Math.min(x + 1, SCREENS.length - 1));
      else if (e.key === "ArrowLeft") setI((x) => Math.max(x - 1, 0));
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open, close]);

  if (!open) return null;
  const s = SCREENS[i];
  const last = i === SCREENS.length - 1;
  return (
    <div className="tour-back">
      <div className="tour" role="dialog" aria-modal="true" aria-labelledby="tour-title" aria-describedby="tour-text" onKeyDown={trapTab}>
        <div className="tour-icon" aria-hidden="true">
          {s.icon}
        </div>
        <div className="tour-step dim small" aria-live="polite">
          {i + 1} of {SCREENS.length}
        </div>
        <h2 id="tour-title">{s.title}</h2>
        <p id="tour-text">{s.text}</p>
        <div className="tour-dots">
          {SCREENS.map((x, k) => (
            <button key={x.title} aria-label={`${x.title}, screen ${k + 1}`} aria-current={k === i ? "step" : undefined} className={k === i ? "on" : ""} onClick={() => setI(k)} />
          ))}
        </div>
        <div className="tour-acts">
          <button className="btn" onClick={close}>
            Skip tour
          </button>
          <span className="grow" />
          {i > 0 && (
            <button className="btn" onClick={() => setI(i - 1)}>
              Back
            </button>
          )}
          <button ref={primary} className="btn primary" onClick={() => (last ? close() : setI(i + 1))}>
            {last ? "Get started" : "Next"}
          </button>
        </div>
      </div>
    </div>
  );
}

// ---- opt-in error reports ---------------------------------------------------

const REPORTS_KEY = "corral.errorReports";
const EVENTS_KEY = "corral.errorEvents";
const REPORT_EVENT = "corral:report";
const MAX_EVENTS = 50;

export const reportsOn = () => store.get(REPORTS_KEY) === "on";
function events(): ErrorEvent[] {
  try {
    return JSON.parse(store.get(EVENTS_KEY) || "[]");
  } catch {
    return [];
  }
}
function record(kind: string, message: string, stack = "") {
  if (!reportsOn() || !message) return;
  const list = [...events(), { at: Date.now(), kind, message: message.slice(0, 2000), stack: (stack ?? "").slice(0, 4000) }].slice(-MAX_EVENTS);
  store.set(EVENTS_KEY, JSON.stringify(list));
}

/** Records uncaught errors locally, only when the user turned reports on. Never sends anything. */
export function installErrorCapture() {
  window.addEventListener("error", (e) => record("error", e.message, e.error?.stack));
  window.addEventListener("unhandledrejection", (e) => {
    const r = e.reason;
    record("rejection", r instanceof Error ? r.message : String(r), r instanceof Error ? r.stack : "");
  });
}

export const openErrorReport = () => window.dispatchEvent(new Event(REPORT_EVENT));

/** Shows the exact redacted report and lets the user copy or save it. */
export function ErrorReport() {
  const [open, setOpen] = useState(false);
  const [text, setText] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const load = useCallback(() => {
    setText(null);
    prflowApi.report(events()).then(setText, (e) => setText(errText(e)));
  }, []);
  useEffect(() => {
    const show = () => {
      setNote("");
      setOpen(true);
      load();
    };
    window.addEventListener(REPORT_EVENT, show);
    const un = onMenu((id) => {
      if (id === "help:report") show();
    });
    return () => {
      window.removeEventListener(REPORT_EVENT, show);
      un.then((f) => f()).catch(() => {});
    };
  }, [load]);
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
        e.stopPropagation();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open]);
  if (!open) return null;
  const n = events().length;
  return (
    <div className="tour-back">
      <div className="tour er" role="dialog" aria-modal="true" aria-labelledby="er-title" onKeyDown={trapTab}>
        <h2 id="er-title">Error report</h2>
        <p className="dim small">
          {reportsOn() ? `${n} error${n === 1 ? "" : "s"} recorded on this Mac.` : "Error reports are off, so nothing is being recorded. Turn them on in Settings ▸ Appearance."} Below is
          exactly what the file holds. Corral never sends it anywhere: attach it to a GitHub issue yourself if you like.
        </p>
        <pre className="er-text" tabIndex={0} aria-label="Report contents">
          {text ?? "Building the report…"}
        </pre>
        {note && (
          <div className="small" role="status">
            {note}
          </div>
        )}
        <div className="tour-acts">
          <button className="btn" disabled={!n} onClick={() => { store.set(EVENTS_KEY, null); load(); setNote("Cleared."); }}>
            Clear errors
          </button>
          <span className="grow" />
          <button className="btn" disabled={!text} onClick={() => navigator.clipboard.writeText(text ?? "").then(() => setNote("Copied."), () => setNote("Couldn't copy."))}>
            Copy
          </button>
          <button className="btn" disabled={!text} onClick={() => prflowApi.saveReport(events()).then((p) => setNote(`Saved to ${p}`), (e) => setNote(errText(e)))}>
            Save to Downloads
          </button>
          <button className="btn primary" autoFocus onClick={() => setOpen(false)}>
            Done
          </button>
        </div>
      </div>
    </div>
  );
}

// ---- accessibility ----------------------------------------------------------

const CONTRAST_KEY = "corral.contrast";
export const applyContrast = (on = store.get(CONTRAST_KEY) === "high") => {
  if (on) document.documentElement.dataset.contrast = "high";
  else delete document.documentElement.dataset.contrast;
};

/**
 * Gives every icon-only button (text is a glyph like × or ↻) a VoiceOver label
 * from its tooltip, now and as the UI changes.
 */
export function labelIconButtons() {
  const fix = () => {
    for (const b of document.querySelectorAll<HTMLElement>("button:not([aria-label]), [role=button]:not([aria-label])")) {
      const t = (b.textContent ?? "").trim();
      if (/[\p{L}\p{N}]{2,}/u.test(t)) continue;
      const tip = b.getAttribute("title");
      if (tip) b.setAttribute("aria-label", tip.replace(/\s*\([^)]*\)\s*$/, ""));
    }
  };
  fix();
  let queued = false;
  const mo = new MutationObserver(() => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      fix();
    });
  });
  mo.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["title"] });
  return () => mo.disconnect();
}

/** Settings rows: high contrast and opt-in error reports. */
export function PolishSettings() {
  const [hc, setHc] = useState(store.get(CONTRAST_KEY) === "high");
  const [rep, setRep] = useState(reportsOn());
  const seg = (on: boolean, set: (v: boolean) => void, label: string) => (
    <div className="seg" role="radiogroup" aria-label={label}>
      {[true, false].map((v) => (
        <button key={String(v)} role="radio" aria-checked={on === v} className={on === v ? "on" : ""} onClick={() => set(v)}>
          {v ? "On" : "Off"}
        </button>
      ))}
    </div>
  );
  return (
    <>
      <h3 style={{ marginTop: 22 }}>Accessibility & error reports</h3>
      <div className="form">
        <div className="lbl">
          <span>High contrast</span>
          {seg(hc, (v) => { setHc(v); store.set(CONTRAST_KEY, v ? "high" : null); applyContrast(v); }, "High contrast")}
        </div>
        <div className="lbl">
          <span>Error reports</span>
          {seg(rep, (v) => { setRep(v); store.set(REPORTS_KEY, v ? "on" : null); if (!v) store.set(EVENTS_KEY, null); }, "Error reports")}
        </div>
      </div>
      <p className="dim small">
        Off by default. When on, Corral keeps the last {MAX_EVENTS} errors on this Mac only, redacted (no prompts, tokens or paths outside the app). Nothing is ever sent.{" "}
        <button className="linkish" onClick={openErrorReport}>See the report</button> · <button className="linkish" onClick={openTour}>Replay the tour</button>
      </p>
    </>
  );
}
