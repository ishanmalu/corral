// Brain: one page for everything your agents do. Live (which project and chat is on which file),
// Agents (saved ones, their runs and schedules) and Map (how it all links up).
import { useEffect, useRef, useState } from "react";
import { AgentsPage } from "./AgentsPage";
import { api, shortPath, type Chat, type Profile, type Snapshot } from "./api";
import { Brain, brainApi } from "./Brain";
import { byProject, doing, short, since, type Activity } from "./brainLive";
import { logoFor, PixelLogo } from "./Logo";
import { dashOpen } from "./projectDash";
import { usePage } from "./usePage";
import { ago } from "./usage";
import "./brain.css";

const logoOf = (p?: Profile) => (p ? logoFor(p) : "web");

export type BrainTab = "live" | "agents" | "map";
const TABS: [BrainTab, string][] = [["live", "Live"], ["agents", "Agents"], ["map", "Map"]];

export function BrainPage(props: {
  tab: BrainTab; /** The ones that are turned on. */ tabs: BrainTab[]; onTab: (t: BrainTab) => void;
  snap: Snapshot; statusOf: (c: Chat) => string;
  agents: string[]; accounts: { id: string; name: string; agent: string }[]; folders: string[];
  /** Something is in front of this page: Esc belongs to that. */
  covered: boolean;
  onOpenChat: (id: string) => void; onNew: () => void; onClose: () => void; say: (m: string) => void;
}) {
  const { tab, snap, covered, onClose, say } = props;
  const page = useRef<HTMLDivElement>(null);
  usePage(page, false);
  const [acts, setActs] = useState<Activity[] | null>(null);
  const [err, setErr] = useState("");
  useEffect(() => {
    if (tab === "agents") return;
    let on = true, busy = false;
    const tick = async () => {
      if (busy || document.hidden) return; // a slow answer: don't pile up more
      busy = true;
      const a = await brainApi.activity().catch((e) => String(e));
      busy = false;
      if (!on) return;
      if (typeof a === "string") return setErr(a); // what was there stays
      setErr("");
      setActs(a);
    };
    tick();
    const t = window.setInterval(tick, 2000);
    return () => { on = false; clearInterval(t); };
  }, [tab]);
  useEffect(() => {
    if (tab !== "live") return; // the other two have things of their own to close first
    const k = (e: KeyboardEvent) => { if (e.key === "Escape" && !covered && !dashOpen()) { e.preventDefault(); e.stopPropagation(); onClose(); } };
    window.addEventListener("keydown", k, true);
    return () => window.removeEventListener("keydown", k, true);
  }, [tab, covered, onClose]);
  // The app hears about working and waiting first; the files come from the Mac.
  const status = new Map(snap.chats.map((c) => [c.id, props.statusOf(c)]));
  const live = (acts ?? []).filter((a) => status.has(a.chatId)).map((a) => { const s = status.get(a.chatId); return { ...a, state: s === "waiting" || s === "working" ? s : "idle" }; });
  const n = (s: string) => live.filter((a) => a.state === s).length;

  return (
    <div className="bp" ref={page} role="region" aria-label="Brain">
      <header className="bp-top">
        <div className="seg" role="group" aria-label="Brain pages">
          {TABS.filter(([id]) => props.tabs.includes(id)).map(([id, label]) => <button key={id} className={tab === id ? "on" : ""} aria-pressed={tab === id} onClick={() => props.onTab(id)}>{label}</button>)}
        </div>
        {tab !== "agents" && acts && (
          <span className="dim small" role="status">{[n("waiting") && `${n("waiting")} need${n("waiting") === 1 ? "s" : ""} you`, n("working") && `${n("working")} working`, n("idle") && `${n("idle")} idle`].filter(Boolean).join(" · ") || "Nothing is running"}</span>
        )}
        <span className="grow" />
        <button className="btn" onClick={onClose}>Close <kbd>esc</kbd></button>
      </header>
      <div className="bp-body">
        {tab === "live" ? <LiveView acts={acts && live} err={err} snap={snap} onOpenChat={props.onOpenChat} onNew={props.onNew} say={say} />
          : tab === "agents" ? <AgentsPage agents={props.agents} accounts={props.accounts} folders={props.folders} say={say} covered={covered} onClose={onClose} onOpenChat={props.onOpenChat} />
          : <Brain snap={snap} acts={live} statusOf={props.statusOf} covered={covered} onOpenChat={props.onOpenChat} onClose={onClose} onToast={say} />}
      </div>
    </div>
  );
}

function LiveView({ acts, err, snap, onOpenChat, onNew, say }: { acts: Activity[] | null; err: string; snap: Snapshot; onOpenChat: (id: string) => void; onNew: () => void; say: (m: string) => void }) {
  // Seconds only count on this page, so only this page is drawn for them.
  const [now, setNow] = useState(Date.now);
  const any = !!acts?.some((a) => a.state !== "idle");
  useEffect(() => {
    setNow(Date.now());
    const t = window.setInterval(() => !document.hidden && setNow(Date.now()), any ? 1000 : 15_000);
    return () => clearInterval(t);
  }, [any]);
  const profiles = new Map<string, Profile>(snap.profiles.map((p) => [p.id, p]));
  const chats = new Map<string, Chat>(snap.chats.map((c) => [c.id, c]));
  if (!acts) return <p className="lv-none dim" role="status">{err ? `Couldn't read what your chats are doing: ${err}. Trying again…` : "Looking at your chats…"}</p>;
  if (!acts.length) {
    const recent = snap.chats.filter((c) => c.cwd !== "~").sort((a, b) => b.lastActive - a.lastActive).slice(0, 6);
    return (
      <div className="lv">
        <div className="lv-empty">
          <b>Nothing is running</b>
          <p className="dim">Start a chat, and you see here which project it works in and which file it is on.</p>
          <button className="btn primary" onClick={onNew}>New chat</button>
        </div>
        {recent.length > 0 && <>
          <h3 className="ag-sub">Last worked on</h3>
          <div className="lv-recent">{recent.map((c) => (
            <button key={c.id} onClick={() => onOpenChat(c.id)}>
              <PixelLogo id={logoOf(profiles.get(c.profileId))} size={13} /><b>{c.title}</b><span className="dim">{shortPath(c.origin ?? c.cwd, snap.home)}</span><span className="dim">{ago(c.lastActive)}</span>
            </button>
          ))}</div>
        </>}
      </div>
    );
  }
  const told = new Set<string>(); // git speaks for a folder: say it once, not once per chat
  return (
    <div className="lv">
      {byProject(acts).map((p) => (
        <section className="lv-proj" key={p.path} aria-label={p.name}>
          <header><b>{p.name}</b><span className="dim small clip">{shortPath(p.path, snap.home)}</span></header>
          {p.acts.map((a) => {
            const c = chats.get(a.chatId), prof = c && profiles.get(c.profileId);
            const first = !told.has(a.cwd);
            told.add(a.cwd);
            return <LiveChat key={a.chatId} a={a} now={now} home={snap.home} logo={logoOf(prof)} account={[prof?.name, c?.branch].filter(Boolean).join(" · ")} changed={first ? a.changed : []} onOpen={() => onOpenChat(a.chatId)} say={say} />;
          })}
        </section>
      ))}
    </div>
  );
}

function LiveChat({ a, now, home, logo, account, changed, onOpen, say }: { a: Activity; now: number; home: string; logo: string; account: string; changed: Activity["changed"]; onOpen: () => void; say: (m: string) => void }) {
  const [all, setAll] = useState(false);
  const d = doing(a, now, home);
  const open = (path: string) => api.openFile(a.cwd, path).catch((e) => say(String(e)));
  const add = changed.reduce((t, f) => t + f.added, 0), del = changed.reduce((t, f) => t + f.deleted, 0);
  return (
    <div className={"lv-chat " + a.state}>
      <button className="lv-name" title="Open this chat" onClick={onOpen}>
        <i className="lv-dot" /><PixelLogo id={logo} size={13} /><b>{a.title}</b>{account && <span className="dim small">{account}</span>}
      </button>
      <div className="lv-now" key={`${d.verb}${d.what}${d.on ? d.at : ""}`}>
        <span>{d.verb}</span>
        {d.what && (d.file ? <button className="lv-file" title={`Open ${d.file}`} onClick={() => open(d.file!)}>{d.what}</button> : <code title={d.what}>{d.what}</code>)}
        {d.at > 0 && <time className="dim small">{since(d.at, now)}</time>}
      </div>
      {a.recent.length > 0 && (
        <ul className="lv-files" aria-label="Last files">
          {a.recent.map((f) => (
            <li key={f.path}><button className={f.path === d.file ? "on" : ""} title={`${f.path}\n${f.edited ? "changed" : "read"} by this chat`} onClick={() => open(f.path)}>
              <em>{f.edited ? "changed" : "read"}</em>{short(f.path, a, home)}{f.at > 0 && <time>{since(f.at, now)}</time>}
            </button></li>
          ))}
        </ul>
      )}
      {changed.length > 0 && (
        <>
          <button className="lv-more" aria-expanded={all} onClick={() => setAll(!all)}>{all ? "▾" : "▸"} {changed.length === 60 ? "60+" : changed.length} changed file{changed.length === 1 ? "" : "s"} in this folder <b className="add">+{add}</b> <b className="del">−{del}</b></button>
          {all && <div className="lv-diff">{changed.map((f) => (
            <div key={f.path}><span className={"st-" + f.status.replace(/\?/g, "n")}>{f.status === "??" ? "new" : f.status}</span><code title={f.path}>{f.path}</code><span><b className="add">+{f.added}</b> <b className="del">−{f.deleted}</b></span></div>
          ))}</div>}
        </>
      )}
    </div>
  );
}
