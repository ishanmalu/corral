import { forwardRef, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { SwitchHint, useForecasts, type Forecast } from "./usageSmarts";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { blank } from "./approval";
import { api, onAgent, onUsage, type Approval, type Chat, type Profile, type Sample, type Snapshot } from "./api";
import { logoFor, PixelLogo } from "./Logo";
import { ago, clockTime, eta, evenMark, parseUsage, SESSION_MS, STALE_MS, until, WEEK_MS, type Usage, type Window } from "./usage";
import { sortProfiles } from "./App";
import { PlanBadge, usePlans } from "./automationUi";
import type { PlanStatus } from "./api";
import { useArm } from "./useArm";
import { DEFAULT_TRAY, loadTray, onTrayChange, type TrayPrefs } from "./trayPrefs";

// Accounts whose plan limits Corral can read.
const METERED = new Set(["claude", "codex"]);
const PANEL_W = 320;
// Tallest the panel gets before its list scrolls: most of the screen, up to 640.
const maxH = () => Math.max(240, Math.min(640, (window.screen?.availHeight || 800) - 80));

// The menu bar panel: every metered account, both limit windows, at a glance.
export function Panel() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [usage, setUsage] = useState<Record<string, Usage>>({});
  const [refreshing, setRefreshing] = useState(false);
  const [history, setHistory] = useState<Record<string, Sample[]>>({});
  const [approvals, setApprovals] = useState<Approval[]>([]);
  /** Why the last Allow or Deny didn't go through. */
  const [failed, setFailed] = useState<string | null>(null);
  const [prefs, setPrefs] = useState(loadTray);
  useEffect(() => onTrayChange(setPrefs), []);
  const [, tick] = useState(0);
  const root = useRef<HTMLDivElement>(null);

  const asked = useRef(0);
  const load = useCallback(async () => {
    const n = ++asked.current;
    const latest = () => n === asked.current; // answers come side by side: an older one must not win
    const s = await api.state();
    if (!latest()) return;
    setSnap(s);
    api.usageHistory().then(setHistory).catch(() => {});
    api.approvals().then((a) => { if (latest()) setApprovals(a); }).catch(() => {});
    const u: Record<string, Usage> = {};
    for (const [pid, json] of Object.entries(s.usage ?? {})) {
      const p = parseUsage(json, 0);
      if (p) u[pid] = p;
    }
    setUsage((old) => {
      // Keep the live "updated" time for entries that arrived as events.
      for (const k of Object.keys(u)) if (old[k] && old[k].at > u[k].at) u[k] = { ...u[k], at: old[k].at };
      return u;
    });
  }, []);

  const refresh = useCallback(() => {
    setRefreshing(true);
    api
      .refreshUsage()
      .catch(() => {})
      .finally(() => {
        setRefreshing(false);
        load();
      });
  }, [load]);

  // Agent events can arrive many times a second; reload at most once a second.
  const last = useRef(0);
  const timer = useRef<number | null>(null);
  const throttled = useCallback(() => {
    if (document.hidden) return; // opening the panel loads everything
    const wait = 1000 - (Date.now() - last.current);
    if (wait <= 0) {
      last.current = Date.now();
      load();
    } else if (timer.current == null) {
      timer.current = window.setTimeout(() => {
        timer.current = null;
        last.current = Date.now();
        load();
      }, wait);
    }
  }, [load]);

  useEffect(() => {
    load();
    const subs = [
      listen("panel-open", () => {
        load();
        refresh();
      }),
      onAgent(() => throttled()),
      // Structured chats ask for permission over their stream.
      listen<{ text: string }>("chat-stream", (e) => {
        if (/can_use_tool|corral_answer/.test(e.payload.text)) throttled();
      }),
      onUsage((pid, json) => {
        const p = parseUsage(json);
        if (p) setUsage((u) => ({ ...u, [pid]: p }));
      }),
    ];
    const keys = (e: KeyboardEvent) => {
      if (e.key === "Escape") getCurrentWindow().hide().catch(() => {});
      const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
      if (e.key === "r" && !e.metaKey && !typing) refresh();
      if (e.key === "Enter" && !typing && !(e.target instanceof HTMLButtonElement)) api.panelOpen().catch(() => {});
    };
    window.addEventListener("keydown", keys);
    // Countdowns and "updated" times stay current while the panel is open.
    const clock = window.setInterval(() => !document.hidden && tick((n) => n + 1), 30_000);
    return () => {
      subs.forEach((s) => s.then((f) => f()));
      window.removeEventListener("keydown", keys);
      window.clearInterval(clock);
    };
  }, [load, refresh, throttled]);

  // The window hugs its content (up to a cap; the list scrolls past that).
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    const fit = () => {
      // Sum the children's natural heights: the list may be squeezed by a short window, so el.scrollHeight alone would never let it grow back.
      const natural = Array.from(el.children).reduce((t, c) => t + (c as HTMLElement).scrollHeight, 0) + 2;
      const h = Math.min(maxH(), Math.ceil(natural));
      getCurrentWindow().setSize(new LogicalSize(PANEL_W, h)).catch(() => {});
    };
    fit();
    const ro = new ResizeObserver(fit);
    for (const c of Array.from(el.children)) { ro.observe(c); for (const g of Array.from(c.children)) ro.observe(g); }
    return () => ro.disconnect();
  });

  if (!snap) return <div className="panel" ref={root} />;
  return (
    <PanelView
      ref={root}
      profiles={snap.profiles}
      usage={usage}
      identities={snap.identities ?? {}}
      running={snap.running.length + snap.streaming.length}
      refreshing={refreshing}
      onRefresh={refresh}
      prefs={prefs}
      history={history}
      chats={snap.chats}
      approvals={approvals}
      failed={failed}
      onAnswer={(a, allow) => {
        setApprovals((l) => l.filter((x) => x !== a));
        setFailed(null);
        api.answerApproval(a.chatId, allow, a.since).catch((e) => setFailed(`${a.title}: ${String(e)}`)).finally(load);
      }}
    />
  );
}

interface ViewProps {
  profiles: Profile[];
  usage: Record<string, Usage>;
  identities: Snapshot["identities"];
  running: number;
  refreshing: boolean;
  onRefresh: () => void;
  prefs?: TrayPrefs;
  history?: Record<string, Sample[]>;
  chats?: Chat[];
  approvals?: Approval[];
  failed?: string | null;
  onAnswer?: (a: Approval, allow: boolean) => void;
}

/** Pure layout, so it can be previewed without the app around it. */
export const PanelView = forwardRef<HTMLDivElement, ViewProps>(function PanelView(
  { profiles, usage, identities, running, refreshing, onRefresh, prefs = DEFAULT_TRAY, history = {}, chats = [], approvals = [], failed, onAnswer },
  ref,
) {
  const forecasts = useForecasts(history);
  const all = sortProfiles(profiles).filter((p) => METERED.has(p.agent));
  const accounts = all.filter((p) => !prefs.hidden.includes(p.id));
  const latest = Math.max(0, ...accounts.map((p) => usage[p.id]?.at ?? 0));
  const paused = chats.filter((c) => !c.archived && c.auto?.resumeAt).length;
  const plans = usePlans();
  const [armed, arm] = useArm();
  return (
    <div className={`panel ${prefs.compact ? "pn-compact" : ""}`} ref={ref}>
      <div className="pn-head">
        <span className="pn-title">Usage</span>
        <span className="pn-legend">{prefs.metric === "left" ? "% left" : "% used"}</span>
        <button className="pn-refresh" onClick={onRefresh} disabled={refreshing} title="Refresh now (R)">
          <span className={refreshing ? "pn-spin" : ""}>↻</span>
          <span>{refreshing ? "updating…" : latest ? ago(latest) : "refresh"}</span>
        </button>
      </div>

      {failed && <div className="pn-failed" role="alert">{failed}</div>}
      {approvals.length > 0 && (
        <div className="pn-asks">
          <div className="pn-asks-h">
            <span className="pn-asks-dot" />
            Needs permission <span className="dim">· {approvals.length}</span>
          </div>
          {approvals.map((a) => (
            <div key={`${a.chatId}:${a.since}`} className="pn-ask">
              <div className="pn-ask-who">
                <span className="pn-dot" style={{ background: a.color || "var(--t3)" }} />
                <span className="pn-ask-t">{a.title}</span>
                <span className="dim">{a.account}{a.folder ? ` · ${a.folder}` : ""}</span>
                <span className="dim pn-ask-ago">{ago(a.since)}</span>
              </div>
              <div className="pn-ask-what">
                {a.tool && <span className="pn-tool">{a.tool}</span>}
                <span className="dim">{a.tool ? "" : a.message}</span>
              </div>
              {blank(a.detail) ? <div className="dim small">Corral can't tell what this one is for. Open the chat to answer it.</div> : <pre className="pn-code">{a.detail}</pre>}
              <div className="pn-ask-btns">
                {!blank(a.detail) && <button className="pn-btn primary" onClick={() => onAnswer?.(a, true)} title="Allow this once">Allow</button>}
                <button className="pn-btn" onClick={() => onAnswer?.(a, false)}>Deny</button>
                <button className="pn-btn" onClick={() => api.panelOpen(a.chatId)} title="Open the chat in Corral">Open</button>
              </div>
            </div>
          ))}
        </div>
      )}

      <div className="pn-list">
        {accounts.length === 0 ? (
          <div className="pn-empty">
            {all.length ? "Every account is hidden. Choose which to show in Settings → Menu bar." : "Add a Claude account in Settings to see its limits here."}
          </div>
        ) : (
          accounts.map((p) => (
            <AccountRow
              key={p.id}
              p={p}
              u={usage[p.id]}
              email={identities[p.id]?.email ?? null}
              prefs={prefs}
              hist={history[p.id] ?? []}
              resuming={chats.filter((c) => c.profileId === p.id && !c.archived && c.auto?.resumeAt)}
              plan={plans[p.id]}
              forecasts={forecasts}
            />
          ))
        )}
      </div>

      <div className="pn-foot">
        <span className="pn-run">
          <i className={running ? "on" : ""} />
          {running ? `${running} running` : "all quiet"}
        </span>
        {paused > 0 && (
          <button className="pn-btn" title="Each paused chat continues now, or moves to the account with most room" onClick={() => api.continueAll().catch(() => {})}>
            ▶ {paused}
          </button>
        )}
        <button className="pn-btn pn-icon" onClick={() => api.panelOpen("settings:Menu bar")} title="Customize the menu bar" aria-label="Customize the menu bar">⚙</button>
        <button className="pn-btn primary" onClick={() => api.panelOpen()}>Open Corral</button>
        <button className={"pn-btn" + (armed ? " danger" : "")} onClick={() => { if (arm("quit")) api.quitAll(); }} title="Quit Corral and stop agents">{armed ? "Stop agents and quit?" : "Quit"}</button>
      </div>
    </div>
  );
});

function AccountRow({ p, u, email, prefs, hist = [], resuming = [], plan, forecasts = {} }: { p: Profile; u?: Usage; email: string | null; prefs: TrayPrefs; hist?: Sample[]; resuming?: Chat[]; plan?: PlanStatus; forecasts?: Record<string, Forecast> }) {
  const has = !!(u?.session || u?.weekly);
  const meters = [
    prefs.show5h && <Meter key="5h" label="5h" w={u?.session} period={SESSION_MS} prefs={prefs} />,
    prefs.showWeek && <Meter key="wk" label="Week" w={u?.weekly} period={WEEK_MS} prefs={prefs} />,
    prefs.showWeek && u?.modelWeekly && <Meter key="mw" label={u.modelWeekly.name} w={u.modelWeekly} period={WEEK_MS} prefs={prefs} />,
  ].filter(Boolean);
  // Burn rate: when the 5-hour (or weekly) limit runs out at the current pace.
  const runsOut =
    eta(hist.map((h) => ({ at: h.at, v: h.s })), u?.session, SESSION_MS) ?? eta(hist.map((h) => ({ at: h.at, v: h.w })), u?.weekly, WEEK_MS);
  const stale = u && u.at > 0 && Date.now() - u.at > STALE_MS;
  const nextResume = resuming.map((c) => c.auto!.resumeAt!).sort((a, b) => a - b)[0];
  return (
    <div className="pn-acct" title={email ?? undefined}>
      <div className="pn-who">
        <span className="pn-dot" style={{ background: p.color || "var(--t3)" }} />
        <PixelLogo id={logoFor(p)} color={p.color || undefined} size={11} />
        <span className="pn-name">{p.name}</span>
        <span className="pn-group">{p.group}</span>
        <PlanBadge p={plan} />
        {!prefs.compact && hist.length > 2 && <Spark hist={hist} />}
      </div>
      {has ? meters : <div className="pn-none">No limits reported yet. Check this account is signed in.</div>}
      {(runsOut || stale || nextResume) && (
        <div className="pn-notes">
          {runsOut && <span className="pn-eta" title="At the pace of the last hour">Runs out ~{clockTime(runsOut)} at this pace</span>}
          {runsOut && <SwitchHint profileId={p.id} f={forecasts} />}
          {nextResume && (
            <span className="pn-resume" title={resuming.map((c) => c.title).join(", ")}>
              ⏸ {resuming.length} continue{resuming.length > 1 ? "" : "s"} at {clockTime(nextResume)}
            </span>
          )}
          {stale && <span className="pn-stale" title="Press R to refresh">updated {ago(u!.at)}</span>}
        </div>
      )}
    </div>
  );
}

/** The last 24 hours of 5-hour usage, as a tiny line. */
function Spark({ hist }: { hist: Sample[] }) {
  const from = Date.now() - 24 * 3600_000;
  const pts = hist.filter((h) => h.at >= from && h.s != null);
  if (pts.length < 2) return null;
  const W = 46;
  const H = 12;
  const d = pts.map((h, i) => `${i ? "L" : "M"}${(((h.at - from) / (24 * 3600_000)) * W).toFixed(1)},${(H - (h.s! / 100) * H).toFixed(1)}`).join("");
  return (
    <svg className="pn-spark" width={W} height={H} viewBox={`0 0 ${W} ${H}`} aria-label="5-hour usage, last 24 hours">
      <title>5-hour usage, last 24 hours</title>
      <path d={d} fill="none" stroke="currentColor" strokeWidth="1.2" />
    </svg>
  );
}

function Meter({ label, w, period, prefs }: { label: string; w?: Window; period: number; prefs: TrayPrefs }) {
  if (!w) {
    return (
      <div className="pn-meter">
        <span className="pn-k">{label}</span>
        <span className="pn-bar" />
        <span className="pn-pct dim" title="No usage reported yet">0%</span>
        {prefs.showReset && <span className="pn-reset" />}
      </div>
    );
  }
  const used = Math.round(100 - w.left);
  // How far through the window we are: spending evenly, used% would sit here.
  const remaining = evenMark(w, period);
  const elapsed = remaining == null ? null : 100 - remaining;
  const level = used >= 90 ? "hot" : used >= 75 ? "warm" : elapsed != null && used > elapsed + 10 ? "fast" : "";
  const reset = w.resetsAt ? until(w.resetsAt) : w.resetsText ?? "";
  const pace =
    elapsed == null
      ? ""
      : used > elapsed + 3
        ? `${Math.round(used - elapsed)} pts ahead of an even pace`
        : used < elapsed - 3
          ? `${Math.round(elapsed - used)} pts under an even pace`
          : "on an even pace";
  const tip = [`${used}% used · ${100 - used}% left`, pace, w.resetsAt ? `resets in ${until(w.resetsAt)}` : w.resetsText ? `resets ${w.resetsText}` : ""]
    .filter(Boolean)
    .join(" · ");
  const shown = prefs.metric === "left" ? 100 - used : used;
  return (
    <div className={`pn-meter ${level} ${prefs.showReset ? "" : "no-reset"}`} title={tip}>
      <span className="pn-k">{label}</span>
      <span className="pn-bar">
        <span className="pn-fill" style={{ width: `${Math.max(used, used > 0 ? 2 : 0)}%` }} />
        {prefs.showPace && elapsed != null && <span className="pn-even" style={{ left: `${elapsed}%` }} />}
      </span>
      <span className="pn-pct">{shown}%</span>
      {prefs.showReset && <span className="pn-reset">{reset && `↺ ${reset}`}</span>}
    </div>
  );
}
