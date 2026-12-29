// Pinned project dashboards: per repo, its chats, open worktrees, the latest
// test result seen in its sessions, and spend over the last 7 days.
// Pins live in this Mac's localStorage; the data comes from dash.rs.
import { useCallback, useEffect, useState } from "react";
import { shortPath, type Chat, type Profile, type Snapshot } from "./api";
import { cost, dollars, short as fmt } from "./usage";
import type { PaletteItem } from "./Palette";
import { speedApi, type Dash } from "./speedApi";
import { ago } from "./sessionSearch";
import "./speed.css";

const PINS = "corral.pinnedRepos";
const OPEN = "corral:dash";

export function loadPins(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(PINS) ?? "[]");
    return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
  } catch { return []; }
}
function savePins(p: string[]) {
  try { localStorage.setItem(PINS, JSON.stringify(p)); } catch { /* storage off */ }
  window.dispatchEvent(new Event(PINS));
}
export function togglePin(repo: string) {
  const p = loadPins();
  savePins(p.includes(repo) ? p.filter((x) => x !== repo) : [...p, repo]);
}
/** Opens the dashboard for `repo` from anywhere (palette, menus). */
export function openDash(repo: string) {
  window.dispatchEvent(new CustomEvent(OPEN, { detail: repo }));
}

/** A chat's repo: where its worktree came from, else its folder. */
export const repoOf = (c: Chat) => c.origin ?? c.cwd;

const base = (p: string) => p.split("/").filter(Boolean).pop() ?? p;

/** ⌘K rows: one dashboard per repo with chats, pinned ones first. */
export function dashItems(chats: Chat[], home: string): PaletteItem[] {
  const pins = loadPins();
  const repos = new Map<string, number>();
  for (const c of chats) if (!c.archived && !c.model && repoOf(c).startsWith("/")) repos.set(repoOf(c), (repos.get(repoOf(c)) ?? 0) + 1);
  for (const p of pins) if (!repos.has(p)) repos.set(p, 0);
  return [...repos.entries()]
    .sort((a, b) => Number(pins.includes(b[0])) - Number(pins.includes(a[0])) || b[1] - a[1])
    .map(([repo, n]) => ({
      id: "dash:" + repo,
      label: `Dashboard: ${base(repo)}`,
      hint: `${shortPath(repo, home)} · ${n} chat${n === 1 ? "" : "s"}${pins.includes(repo) ? " · pinned" : ""}`,
      run: () => openDash(repo),
    }));
}

function usePins(): string[] {
  const [pins, setPins] = useState(loadPins);
  useEffect(() => {
    const on = () => setPins(loadPins());
    window.addEventListener(PINS, on);
    window.addEventListener("storage", on);
    return () => { window.removeEventListener(PINS, on); window.removeEventListener("storage", on); };
  }, []);
  return pins;
}

/** Sidebar section: pinned repos; also hosts the dashboard overlay. */
export function PinnedProjects(props: { snap: Snapshot | null; profileById: Map<string, Profile>; onOpenChat: (id: string) => void; onNewHere?: (folder: string) => void }) {
  const pins = usePins();
  const [open, setOpen] = useState<string | null>(null);
  useEffect(() => {
    const on = (e: Event) => setOpen((e as CustomEvent<string>).detail);
    window.addEventListener(OPEN, on);
    return () => window.removeEventListener(OPEN, on);
  }, []);
  const home = props.snap?.home ?? "";
  const chats = (props.snap?.chats ?? []).filter((c) => !c.archived);
  return (
    <>
      {pins.length > 0 && (
        <div className="grp pins">
          <div className="grp-h">Pinned projects</div>
          {pins.map((r) => {
            const n = chats.filter((c) => repoOf(c) === r).length;
            return (
              <button key={r} className={"row pin" + (open === r ? " on" : "")} title={shortPath(r, home)} onClick={() => setOpen(r)}>
                <span className="pin-ic" aria-hidden>▦</span>
                <span className="name">{base(r)}</span>
                <span className="meta">{n || ""}</span>
              </button>
            );
          })}
        </div>
      )}
      {open && (
        <ProjectDash
          repo={open}
          snap={props.snap}
          profileById={props.profileById}
          pinned={pins.includes(open)}
          onClose={() => setOpen(null)}
          onOpenChat={(id) => { setOpen(null); props.onOpenChat(id); }}
          onNewHere={props.onNewHere ? (f) => { setOpen(null); props.onNewHere!(f); } : undefined}
        />
      )}
    </>
  );
}

/** A dashboard is in front: Esc is for that. */
export const dashOpen = () => !!document.querySelector(".dash-scrim");

export function ProjectDash(props: { repo: string; snap: Snapshot | null; profileById: Map<string, Profile>; pinned: boolean; onClose: () => void; onOpenChat: (id: string) => void; onNewHere?: (folder: string) => void }) {
  const [d, setD] = useState<Dash | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const load = useCallback(() => {
    speedApi.projectDash(props.repo).then((x) => { setD(x); setErr(null); }).catch((e) => setErr(String(e)));
  }, [props.repo]);
  useEffect(() => {
    setD(null);
    load();
  }, [load]);
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Escape") props.onClose(); };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [props]);
  const home = props.snap?.home ?? "";
  const chats = (d?.chatIds ?? []).map((id) => props.snap?.chats.find((c) => c.id === id)).filter((c): c is Chat => !!c).sort((a, b) => b.lastActive - a.lastActive);
  const running = new Set(props.snap?.running ?? []);
  const usd = d ? cost(d.week) : 0;
  const tokens = d ? d.week.reduce((s, [, t]) => s + t.input + t.output + t.cacheWrite + t.cacheRead, 0) : 0;
  return (
    <div className="scrim dash-scrim" onMouseDown={props.onClose}>
      <div className="dash" role="dialog" aria-label={`${base(props.repo)} dashboard`} onMouseDown={(e) => e.stopPropagation()}>
        <div className="dash-top">
          <div>
            <div className="dash-name">{base(props.repo)}</div>
            <div className="dash-path">{shortPath(props.repo, home)}</div>
          </div>
          <div className="dash-acts">
            <button className="btn" onClick={load} title="Refresh">↻</button>
            {props.onNewHere && <button className="btn" onClick={() => props.onNewHere!(props.repo)}>New chat here</button>}
            <button className={"btn" + (props.pinned ? " on" : "")} onClick={() => togglePin(props.repo)}>{props.pinned ? "Unpin" : "Pin to sidebar"}</button>
            <button className="btn" onClick={props.onClose} aria-label="Close">✕</button>
          </div>
        </div>
        {err && <div className="dash-err">{err}</div>}
        <div className="dash-tiles">
          <div className="tile">
            <div className="t-k">Spend · 7 days</div>
            <div className="t-v">{d ? dollars(usd) : "…"}</div>
            <div className="t-s">{d ? `${fmt(tokens)} tokens · ${d.sessionsWeek} session${d.sessionsWeek === 1 ? "" : "s"}` : ""}</div>
          </div>
          <div className={"tile" + (d?.test ? (d.test.ok ? " ok" : " bad") : "")}>
            <div className="t-k">Latest tests</div>
            <div className="t-v">{!d ? "…" : d.test ? (d.test.ok ? "Passing" : "Failing") : "Unknown"}</div>
            <div className="t-s" title={d?.test?.summary}>{d?.test ? `${d.test.summary} · ${ago(d.test.ts)}` : d ? "No test run seen in this repo's chats" : ""}</div>
          </div>
          <div className="tile">
            <div className="t-k">Open</div>
            <div className="t-v">{d ? `${chats.length} chat${chats.length === 1 ? "" : "s"}` : "…"}</div>
            <div className="t-s">{d ? `${d.worktrees.length} other worktree${d.worktrees.length === 1 ? "" : "s"} · ${chats.filter((c) => running.has(c.id)).length} running` : ""}</div>
          </div>
        </div>
        <div className="dash-cols">
          <section>
            <h4>Chats</h4>
            {d && chats.length === 0 && <div className="dash-empty">No chats in this repo yet.</div>}
            {chats.map((c) => {
              const p = props.profileById.get(c.profileId);
              return (
                <button key={c.id} className="dash-row" onClick={() => props.onOpenChat(c.id)}>
                  <i className="dot" style={{ background: p?.color }} />
                  <span className="dr-t">{c.title}</span>
                  {running.has(c.id) && <span className="dr-live">running</span>}
                  <span className="dr-m">{[p?.name, c.branch].filter(Boolean).join(" · ")}</span>
                </button>
              );
            })}
          </section>
          <section>
            <h4>Worktrees</h4>
            {d && d.worktrees.length === 0 && <div className="dash-empty">Only the main checkout.</div>}
            {d?.worktrees.map((w) => (
              <button key={w.path} className="dash-row" disabled={!w.chatId} onClick={() => w.chatId && props.onOpenChat(w.chatId)} title={w.path}>
                <span className="dr-t">{w.branch ?? "detached"}</span>
                <span className="dr-m">{w.chatId ? "open chat" : shortPath(w.path, home)}</span>
              </button>
            ))}
            {d && d.week.length > 0 && (
              <>
                <h4>By model · 7 days</h4>
                {d.week.map(([m, t]) => (
                  <div key={m} className="dash-row static">
                    <span className="dr-t">{m}</span>
                    <span className="dr-m">{dollars(cost([[m, t]]))} · {fmt(t.input + t.output + t.cacheWrite + t.cacheRead)}</span>
                  </div>
                ))}
              </>
            )}
          </section>
        </div>
        <div className="dash-foot">Spend is an estimate at API list prices from Claude Code's logs; plan usage isn't billed per token.</div>
      </div>
    </div>
  );
}
