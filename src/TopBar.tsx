// The top-right of the main window: live activity, what needs you, the next
// limit reset, and the usage rings with a hover card per account.
import { useState } from "react";
import { createPortal } from "react-dom";
import type { Profile, Snapshot } from "./api";
import { topRings, type RingData } from "./Home";
import { PixelLogo, logoFor } from "./Logo";
import { SESSION_MS, WEEK_MS, evenMark, until, type Usage, type Window } from "./usage";
import { withKey } from "./keys";

const METERED = new Set(["claude", "codex"]);

export function TopBar(props: {
  snap: Snapshot;
  profiles: Profile[];
  usage: Record<string, Usage>;
  working: number;
  needYou: number;
  paused: number;
  onHome: () => void;
  onInbox: () => void;
  onSearch: () => void;
  onNext: () => void;
  /** Parts turned off in Customize › Top bar. */
  hide?: string[];
  /** Leave out counters that are at zero. */
  quiet?: boolean;
}) {
  const { snap, profiles, usage } = props;
  const [card, setCard] = useState(false);
  const accounts = profiles.filter((p) => METERED.has(p.agent) && (usage[p.id]?.session || usage[p.id]?.weekly));
  // The soonest reset among accounts that are nearly out: when you get room back.
  const tight = accounts
    .map((p) => usage[p.id])
    .flatMap((u) => [u?.session, u?.weekly])
    .filter((w): w is Window => !!w && w.left < 20 && !!w.resetsAt)
    .sort((a, b) => a.resetsAt! - b.resetsAt!)[0];
  const inbox = props.needYou + props.paused;
  const show = (id: string) => !props.hide?.includes(id);
  return (
    <div className="tb">
      {show("activity") && (!props.quiet || props.working > 0) && <button className={"tb-act" + (props.working ? " on" : "")} onClick={props.onNext} title={props.working ? `${props.working} working · ${withKey("Jump to the next one that needs you", "next")}` : "Nothing running"}>
        <span className="eq" aria-hidden>
          <i />
          <i />
          <i />
        </span>
        <span>{props.working ? `${props.working} working` : "idle"}</span>
      </button>}

      {tight && show("reset") && (
        <span className="tb-chip" title="Soonest reset for an account that's nearly out">
          ↺ {until(tight.resetsAt)}
        </span>
      )}

      {show("inbox") && (!props.quiet || inbox > 0) && <button className={"tb-icon" + (inbox ? " hot" : "")} onClick={props.onInbox} title={`${withKey("Inbox", "inbox")}${inbox ? ` · ${props.needYou} need you · ${props.paused} paused` : " · all clear"}`} aria-label="Inbox">
        <svg width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinejoin="round">
          <path d="M2 9.5 4 3h8l2 6.5V13H2z" />
          <path d="M2 9.5h3.5l1 1.5h3l1-1.5H14" />
        </svg>
        {inbox > 0 && <span className="tb-badge">{inbox}</span>}
      </button>}

      {show("search") && <button className="tb-icon" onClick={props.onSearch} title={withKey("Search and commands", "jump")} aria-label="Search">
        <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round">
          <circle cx="7" cy="7" r="4.5" />
          <path d="m10.5 10.5 3 3" />
        </svg>
      </button>}

      {show("rings") && <span className="tb-rings" onMouseEnter={() => setCard(true)} onMouseLeave={() => setCard(false)}>
        <button className="gauges" onClick={props.onHome} aria-label="Usage · open Home">
          {topRings(snap, profiles, usage).map((r) => (
            <Gauge key={r.agent} r={r} />
          ))}
        </button>
        {/* On the page itself: the bar clips what hangs out of it. */}
        {card && accounts.length > 0 && createPortal(
          <div className="tb-card" role="tooltip">
            <div className="tb-card-h">Limits</div>
            {accounts.map((p) => (
              <div key={p.id} className="tb-acct">
                <div className="tb-who">
                  <PixelLogo id={logoFor(p)} color={p.color || undefined} size={11} />
                  <span>{p.name}</span>
                  <span className="dim">{p.group}</span>
                </div>
                <Bar label="5h" w={usage[p.id]?.session} period={SESSION_MS} />
                <Bar label="Week" w={usage[p.id]?.weekly} period={WEEK_MS} />
                {usage[p.id]?.modelWeekly && <Bar label={usage[p.id]!.modelWeekly!.name} w={usage[p.id]?.modelWeekly} period={WEEK_MS} />}
              </div>
            ))}
          </div>,
          document.body,
        )}
      </span>}
    </div>
  );
}

function Bar({ label, w, period }: { label: string; w?: Window; period: number }) {
  if (!w) return null;
  const used = Math.round(100 - w.left);
  const even = evenMark(w, period);
  return (
    <div className={"tb-bar" + (used >= 90 ? " hot" : used >= 75 ? " warm" : "")}>
      <span className="tb-k">{label}</span>
      <span className="tb-track">
        <i style={{ width: `${used}%` }} />
        {even != null && <b style={{ left: `${100 - even}%` }} />}
      </span>
      <span className="tb-n">{used}%</span>
      <span className="tb-r dim">{w.resetsAt ? until(w.resetsAt) : ""}</span>
    </div>
  );
}

/**
 * A thin arc with the number inside. For metered agents the number is % of the
 * weekly limit left, and the arc goes green → amber → red as it runs low;
 * otherwise it's this week's share of turns, in a neutral tone.
 */
function Gauge({ r }: { r: RingData }) {
  const metered = r.label.endsWith("%");
  const v = Math.max(0, Math.min(100, r.value));
  const size = 26;
  const stroke = 2.5;
  const rad = (size - stroke) / 2;
  const c = 2 * Math.PI * rad;
  const tone = !metered ? "n" : v <= 15 ? "r" : v <= 40 ? "a" : "g";
  return (
    <span className={`gauge g-${tone}`} title={r.title}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden>
        <circle cx={size / 2} cy={size / 2} r={rad} className="gauge-track" strokeWidth={stroke} />
        <circle
          cx={size / 2}
          cy={size / 2}
          r={rad}
          className="gauge-arc"
          strokeWidth={stroke}
          strokeDasharray={`${(c * v) / 100} ${c}`}
          transform={`rotate(-90 ${size / 2} ${size / 2})`}
        />
      </svg>
      <span className="gauge-n">{metered ? Math.round(v) : r.label}</span>
    </span>
  );
}
