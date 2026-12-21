import { useEffect, useState, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent as ReactMouseEvent } from "react";
import { api, shortPath, type Chat, type Profile, type Snapshot } from "./api";
import { logoFor, PixelLogo } from "./Logo";
import { CACHE_MS } from "./autopilot";
import { AutoChips } from "./autopilotUi";
import { ProjectView } from "./workspaceUi";
import { LeanChip } from "./leanUi";
import { PinnedProjects } from "./projectDash";

export type Status = "working" | "waiting" | "idle" | "done" | "stopped" | "error";
export const GLYPH: Record<Status, string> = { working: "◉", waiting: "◍", idle: "○", done: "✓", stopped: "·", error: "✕" };

export interface Hooked {
  state: "working" | "waiting" | "idle";
  message: string;
  since: number;
}

/** Enter / Space on a non-button element acts like a click. */
export function onActivate(run: () => void) {
  return (e: ReactKeyboardEvent) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      e.stopPropagation();
      run();
    }
  };
}

/** Prompt-cache countdown with its own timer, so the sidebar doesn't re-render for it. */
function CacheChip({ since }: { since: number }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const t = window.setInterval(() => !document.hidden && setNow(Date.now()), 15_000);
    return () => clearInterval(t);
  }, []);
  const left = CACHE_MS - (now - since);
  if (left <= 0) return null;
  return (
    <span className={"chip cache" + (left < 60_000 ? " low" : "")} title="Prompt cache still warm · a reply now is cheaper and faster">
      {Math.ceil(left / 60_000)}m
    </span>
  );
}

type Menu = (e: ReactMouseEvent) => void;

export interface SidebarProps {
  snap: Snapshot | null;
  groups: [string, Profile[]][];
  ordered: Chat[];
  active: string | null;
  activeWeb: string | null;
  settings: boolean;
  renaming: string | null;
  hooked: Record<string, Hooked>;
  running: Set<string>;
  profileById: Map<string, Profile>;
  statusOf: (c: Chat) => Status;
  folderName: (path: string) => string;
  accountMenu: (p: Profile) => Menu;
  chatMenu: (c: Chat) => Menu;
  onOpenWeb: (id: string) => void;
  onOpenChat: (id: string) => void;
  onNewFor: (p: Profile) => void;
  onNew: () => void;
  onToggleSettings: () => void;
  onRename: (id: string | null) => void;
  onRenamed: (c: Chat, title: string) => void;
  onChangeFolder: (c: Chat) => void;
  onCloseChat: (c: Chat) => void;
  closeTitle: (c: Chat) => string;
  onReordered: () => void;
  /** "By project" view: new chat in this repo. */
  onNewHere?: (folder: string) => void;
  onOpenBoard?: () => void;
  onOpenAgents?: () => void;
  onOpenDesign?: () => void;
  onOpenBrain?: () => void;
  onOpenNews?: () => void;
  newsOpen?: boolean;
  newsCount?: number;
  brainOpen?: boolean;
  /** Model of each chat's last reply (lean chip). */
  modelOf?: (id: string) => string | undefined;
}

// ↑/↓ between rows while focus is in the sidebar.
function arrowNav(e: ReactKeyboardEvent<HTMLElement>) {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  if ((e.target as HTMLElement).closest("input")) return;
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>("button.row")];
  if (!rows.length) return;
  const cur = rows.indexOf((e.target as HTMLElement).closest("button.row") as HTMLElement);
  const step = e.key === "ArrowDown" ? 1 : -1;
  const next = cur < 0 ? (step > 0 ? 0 : rows.length - 1) : Math.max(0, Math.min(rows.length - 1, cur + step));
  e.preventDefault();
  rows[next].focus();
}

export function Sidebar(props: SidebarProps) {
  const { snap, groups, ordered, active, activeWeb, settings, renaming, hooked, running, profileById } = props;
  let n = 0;
  const [byProject, setByProject] = useState(() => { try { return localStorage.getItem("corral.sideBy") === "project"; } catch { return false; } });
  const setBy = (v: boolean) => { setByProject(v); try { localStorage.setItem("corral.sideBy", v ? "project" : "account"); } catch { /* ignore */ } };
  const [w, setW] = useState(() => { try { return Math.min(420, Math.max(200, Number(localStorage.getItem("corral.sideW")) || 248)); } catch { return 248; } });
  const drag = (e: React.PointerEvent) => {
    e.preventDefault();
    const x0 = e.clientX, w0 = w;
    let last = w0;
    document.body.classList.add("side-resizing");
    const dir = document.documentElement.dataset.side === "right" ? -1 : 1;
    const move = (ev: PointerEvent) => { last = Math.min(420, Math.max(200, w0 + dir * (ev.clientX - x0))); setW(last); };
    const up = () => {
      window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up);
      document.body.classList.remove("side-resizing");
      try { localStorage.setItem("corral.sideW", String(last)); } catch { /* ignore */ }
    };
    window.addEventListener("pointermove", move); window.addEventListener("pointerup", up);
  };
  return (
    <aside className="side" style={{ width: w }}>
      <div className="side-grip" role="separator" aria-orientation="vertical" aria-label="Resize sidebar" title="Drag to resize · double-click to reset" onPointerDown={drag} onDoubleClick={() => { setW(248); try { localStorage.removeItem("corral.sideW"); } catch { /* ignore */ } }} />
      <div className="side-top" data-tauri-drag-region />
      <div className="side-by" data-part="groupby" role="tablist" aria-label="Group chats">
        <button role="tab" aria-selected={!byProject} className={!byProject ? "on" : ""} onClick={() => setBy(false)}><svg viewBox="0 0 16 16" aria-hidden><circle cx="8" cy="5.5" r="2.6"/><path d="M3 13.5c.8-2.4 2.7-3.6 5-3.6s4.2 1.2 5 3.6"/></svg>By account</button>
        <button role="tab" aria-selected={byProject} className={byProject ? "on" : ""} onClick={() => setBy(true)}><svg viewBox="0 0 16 16" aria-hidden><path d="M2 4.5c0-.8.6-1.4 1.4-1.4h3l1.4 1.6h4.8c.8 0 1.4.6 1.4 1.4v5.6c0 .8-.6 1.4-1.4 1.4H3.4c-.8 0-1.4-.6-1.4-1.4z"/></svg>By project</button>
      </div>
      <div className="side-scroll" onKeyDown={arrowNav}>
        <div data-part="pinned"><PinnedProjects snap={snap} profileById={profileById} onOpenChat={props.onOpenChat} onNewHere={props.onNewHere} /></div>
        {byProject && (
          <ProjectView
            chats={ordered.filter((c) => profileById.get(c.profileId)?.agent !== "chat")}
            home={snap?.home ?? ""}
            active={settings ? null : active}
            profileById={profileById}
            glyph={(c) => { const st = props.statusOf(c); return { cls: "s-" + st, text: GLYPH[st], label: st }; }}
            onOpenChat={props.onOpenChat}
            chatMenu={props.chatMenu}
            onNewHere={(f) => props.onNewHere?.(f)}
          />
        )}
        {!byProject && groups.map(([group, ps]) => (
          <div key={group} className="grp">
            <div className="grp-h">{group}</div>
            {ps.map((p) => {
              if (p.agent === "web") {
                return (
                  <button
                    key={p.id}
                    className={"row web" + (activeWeb === p.id && !settings && !props.newsOpen && !props.brainOpen ? " on" : "")}
                    onContextMenu={props.accountMenu(p)}
                    onClick={() => props.onOpenWeb(p.id)}
                  >
                    <PixelLogo id={logoFor(p)} color={p.color || undefined} size={12} />
                    <span className="name">{p.name}</span>
                    <span className="meta">web</span>
                  </button>
                );
              }
              const chats = ordered.filter((c) => c.profileId === p.id);
              const missing = snap?.agentsFound?.[p.agent] === false;
              return (
                <div key={p.id} className="acct">
                  <div
                    className="acct-h"
                    onContextMenu={props.accountMenu(p)}
                    draggable
                    onDragStart={(e) => e.dataTransfer.setData("text/corral-acct", p.id)}
                    onDragOver={(e) => e.dataTransfer.types.includes("text/corral-acct") && e.preventDefault()}
                    onDrop={(e) => {
                      const from = e.dataTransfer.getData("text/corral-acct");
                      if (!from || from === p.id || !ps.some((x) => x.id === from)) return; // within its section
                      const sib = ps.map((x) => x.id).filter((x) => x !== from);
                      sib.splice(sib.indexOf(p.id), 0, from);
                      api.reorder(sib).then(props.onReordered);
                    }}
                  >
                    <PixelLogo id={logoFor(p)} color={p.color || undefined} size={12} />
                    <span className="acct-n">{p.name}</span>
                    <span className="acct-a">{missing ? "not installed" : p.agent === "chat" ? p.provider : p.group}</span>
                    {!missing && (
                      <button className="ghost add" title="New chat" aria-label={`New ${p.name} chat`} onClick={() => props.onNewFor(p)}>+</button>
                    )}
                  </div>
                  {chats.map((c) => {
                    n++;
                    const st = props.statusOf(c);
                    const h = hooked[c.id];
                    const cacheSince = !c.auto?.resumeAt && h && h.state === "idle" && running.has(c.id) && profileById.get(c.profileId)?.agent === "claude" ? h.since : 0;
                    const fold = () => props.onChangeFolder(c);
                    const close = () => props.onCloseChat(c);
                    return (
                      <button
                        key={c.id}
                        className={"row" + (active === c.id && !settings && !props.newsOpen && !props.brainOpen ? " on" : "")}
                        onContextMenu={props.chatMenu(c)}
                        draggable
                        onDragStart={(e) => e.dataTransfer.setData("text/corral-chat", c.id)}
                        onDragOver={(e) => e.dataTransfer.types.includes("text/corral-chat") && e.preventDefault()}
                        onDrop={(e) => {
                          const from = e.dataTransfer.getData("text/corral-chat");
                          if (!from || from === c.id) return;
                          const sib = chats.map((x) => x.id).filter((x) => x !== from);
                          if (!chats.some((x) => x.id === from)) return; // only within this account
                          sib.splice(sib.indexOf(c.id), 0, from);
                          api.reorder(sib).then(props.onReordered);
                        }}
                        onClick={() => props.onOpenChat(c.id)}
                        onDoubleClick={() => props.onRename(c.id)}
                        title={c.branch ? `worktree · ${c.branch}` : undefined}
                      >
                        <span className={"glyph s-" + st} aria-label={st}>{GLYPH[st]}</span>
                        {renaming === c.id ? (
                          <input
                            className="rename"
                            // Focus after the menu that opened this has closed (it takes focus back),
                            // with the old name selected so typing replaces it.
                            ref={(el) => {
                              if (el && document.activeElement !== el) window.setTimeout(() => { el.focus(); el.select(); }, 0);
                            }}
                            defaultValue={c.title}
                            onClick={(e) => e.stopPropagation()}
                            onKeyDown={(e) => {
                              if (e.key === "Enter") e.currentTarget.blur();
                              else if (e.key === "Escape") {
                                e.currentTarget.value = c.title;
                                e.currentTarget.blur();
                              }
                            }}
                            // Clicking away keeps the new name; an empty name keeps the old one.
                            onBlur={(e) => {
                              const v = e.currentTarget.value.trim();
                              if (v && v !== c.title) props.onRenamed(c, v);
                              props.onRename(null);
                            }}
                          />
                        ) : (
                          <span className="name">{c.title}</span>
                        )}
                        {c.branch && <span className="wt">⎇</span>}
                        <AutoChips c={c} />
                        <LeanChip c={c} snap={snap} model={props.modelOf?.(c.id)} />
                        {cacheSince ? <CacheChip since={cacheSince} /> : null}
                        {renaming !== c.id && profileById.get(c.profileId)?.agent !== "chat" && (
                          <span
                            className="fold"
                            data-part="meta"
                            role="button"
                            tabIndex={0}
                            title={`${shortPath(c.origin ?? c.cwd, snap?.home ?? "")} · click to work in another folder`}
                            onClick={(e) => {
                              e.stopPropagation();
                              fold();
                            }}
                            onKeyDown={onActivate(fold)}
                          >
                            {props.folderName(c.origin ?? c.cwd)}
                          </span>
                        )}
                        <span
                          className="row-x"
                          role="button"
                          tabIndex={0}
                          aria-label={`Close ${c.title}`}
                          title={props.closeTitle(c)}
                          onClick={(e) => {
                            e.stopPropagation();
                            close();
                          }}
                          onKeyDown={onActivate(close)}
                        >
                          ×
                        </span>
                        <span className="meta">{n <= 9 ? `⌘${n}` : ""}</span>
                      </button>
                    );
                  })}
                </div>
              );
            })}
          </div>
        ))}
      </div>
      <div className="side-foot">
        {props.onOpenBrain && (
          <button data-part="brain" className={"foot" + (props.brainOpen ? " on" : "")} onClick={props.onOpenBrain}>
            <span><svg className="foot-ic" viewBox="0 0 16 16" aria-hidden><path d="M6 3.5a2 2 0 0 0-2 2v.3A2.2 2.2 0 0 0 3 9.8 2.2 2.2 0 0 0 5.5 12.5 1.8 1.8 0 0 0 8 13V4.5a1.6 1.6 0 0 0-2-1Z"/><path d="M10 3.5a2 2 0 0 1 2 2v.3a2.2 2.2 0 0 1 1 4 2.2 2.2 0 0 1-2.5 2.7A1.8 1.8 0 0 1 8 13"/></svg>Brain</span><kbd>⌘B</kbd>
          </button>
        )}
        {props.onOpenNews && (
          <button data-part="news" className={"foot" + (props.newsOpen ? " on" : "")} onClick={props.onOpenNews}>
            <span><svg className="foot-ic" viewBox="0 0 16 16" aria-hidden><rect x="2.5" y="3" width="11" height="10" rx="2"/><path d="M5 6.5h6M5 9h6M5 11h3.5"/></svg>Model news</span>{props.newsCount ? <span className="foot-badge">{props.newsCount > 99 ? "99+" : props.newsCount}</span> : null}
          </button>
        )}
        {props.onOpenDesign && (
          <button data-part="design" className="foot" onClick={props.onOpenDesign}>
            <span><svg className="foot-ic" viewBox="0 0 16 16" aria-hidden><path d="M8 2.5a5.5 5.5 0 1 0 0 11c.8 0 1.2-.6 1-1.3-.3-.9.3-1.7 1.2-1.7h1.3a2 2 0 0 0 2-2A5.8 5.8 0 0 0 8 2.5Z"/><circle cx="5.3" cy="7" r=".8"/><circle cx="8" cy="5.2" r=".8"/><circle cx="10.7" cy="7" r=".8"/></svg>Design studio</span>
          </button>
        )}
        {props.onOpenAgents && (
          <button data-part="agents" className="foot" onClick={props.onOpenAgents}>
            <span><svg className="foot-ic" viewBox="0 0 16 16" aria-hidden><rect x="3" y="5" width="10" height="8" rx="2.5"/><path d="M8 5V3M6 9h.01M10 9h.01"/></svg>Agents</span><kbd>⌘⇧A</kbd>
          </button>
        )}
        {props.onOpenBoard && (
          <button data-part="board" className="foot" onClick={props.onOpenBoard}>
            <span><svg className="foot-ic" viewBox="0 0 16 16" aria-hidden><rect x="2.5" y="3" width="3.2" height="10" rx="1"/><rect x="6.4" y="3" width="3.2" height="7" rx="1"/><rect x="10.3" y="3" width="3.2" height="5" rx="1"/></svg>Task board</span><kbd>⌘⇧T</kbd>
          </button>
        )}
        <button className="foot" onClick={props.onNew}>
          <span><svg className="foot-ic" viewBox="0 0 16 16" aria-hidden><path d="M8 3.5v9M3.5 8h9"/></svg>New chat</span><kbd>⌘N</kbd>
        </button>
        <button className={"foot" + (settings ? " on" : "")} onClick={props.onToggleSettings}>
          <span><svg className="foot-ic" viewBox="0 0 16 16" aria-hidden><circle cx="8" cy="8" r="2"/><path d="M8 1.8v1.6M8 12.6v1.6M1.8 8h1.6M12.6 8h1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M3.6 12.4l1.1-1.1M11.3 4.7l1.1-1.1"/></svg>Settings</span><kbd>⌘,</kbd>
        </button>
      </div>
    </aside>
  );
}
