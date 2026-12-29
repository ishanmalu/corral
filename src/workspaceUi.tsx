import { PixelLogo, logoFor } from "./Logo";
// Chat templates (palette modes) and the sidebar's "By project" view.
import { useCallback, useEffect, useState, type MouseEvent as ReactMouseEvent } from "react";
import { shortPath, type Chat, type Profile } from "./api";
import type { PaletteItem } from "./Palette";
import type { PaletteSpec } from "./autopilotUi";
import { chatProjects, templates as tplApi, type Template } from "./boardApi";

export type WsMode = "tplsave" | "tplpick" | "newhere" | "tpldel";

/** Saved templates, reloaded on demand. */
export function useTemplates(): [Template[], () => void] {
  const [list, setList] = useState<Template[]>([]);
  const reload = useCallback(() => {
    tplApi.list().then(setList).catch(() => {});
  }, []);
  useEffect(reload, [reload]);
  return [list, reload];
}

export interface WsDeps {
  templates: Template[];
  reloadTemplates: () => void;
  profiles: Profile[];
  /** Recent folders (from chats), for picking one. */
  folders: string[];
  home: string;
  say: (m: string) => void;
  refresh: () => Promise<unknown>;
  openChat: (id: string, mode?: "view" | "fresh" | "resume") => Promise<void> | void;
  close: () => void;
  /** Switch to another palette mode with its argument (chat id, template id, folder). */
  open: (mode: WsMode, arg: string | null) => void;
  startNew: (p: Profile, folder: string, worktree: boolean) => void;
}

const desc = (t: Template) =>
  [t.agent, t.worktree ? "worktree" : "", t.agent === "claude" ? (t.structured ? `chat view${t.mode ? ` · ${t.mode}` : ""}` : "terminal") : "", t.folder ? t.folder.split("/").pop() : "", t.prompt ? "prompt" : ""]
    .filter(Boolean)
    .join(" · ");

let opening = false;
export async function openTemplate(d: WsDeps, t: Template, folder: string | null) {
  if (opening) return; // a second Enter before the first chat exists
  opening = true;
  try {
    const chat = await tplApi.use(t.id, folder);
    d.close();
    opening = false;
    await d.refresh();
    await d.openChat(chat.id, t.prompt || t.structured ? "view" : "fresh");
    d.say(`Opened from template · ${t.name}`);
  } catch (e) {
    d.say(String(e));
  } finally {
    opening = false;
  }
}

/** Template rows for the top of ⌘N. */
export function templateItems(d: WsDeps): PaletteItem[] {
  const rows: PaletteItem[] = d.templates.map((t) => ({
    id: "tpl:" + t.id,
    label: t.name,
    hint: "template · " + desc(t),
    run: () => (t.folder ? openTemplate(d, t, null) : d.open("tplpick", t.id)),
  }));
  if (d.templates.length) rows.push({ id: "__tpldel", label: "Delete a template…", hint: `${d.templates.length} saved`, run: () => d.open("tpldel", null) });
  return rows;
}

const folderRows = (d: WsDeps, run: (f: string) => void): PaletteItem[] =>
  d.folders.map((f) => ({ id: f, label: f.split("/").filter(Boolean).pop() ?? f, hint: shortPath(f, d.home), run: () => run(f) }));

/** Palette for a templates / project mode, or null to fall through. */
export function wsPalette(d: WsDeps, mode: string | null, arg: string | null, chat: Chat | undefined): PaletteSpec | null {
  if (mode === "tplsave" && chat) {
    return {
      title: `Save as template · ${chat.title}`,
      placeholder: "Template name  (optionally: name | starter prompt)",
      items: [],
      extra: (q) => {
        const [name, ...rest] = q.split("|");
        if (!name.trim()) return null;
        return {
          id: "__save",
          label: `Save “${name.trim()}”`,
          hint: rest.length ? "with starter prompt" : "agent, worktree, view and folder from this chat",
          run: () =>
            tplApi
              .fromChat(chat.id, name.trim(), rest.join("|").trim())
              .then(() => { d.reloadTemplates(); d.close(); d.say(`Template saved · ${name.trim()} · find it in New chat`); })
              .catch((e) => d.say(String(e))),
        };
      },
      footer: "Keeps this chat's agent, worktree on/off, terminal or chat view, mode and folder",
    };
  }
  if (mode === "tplpick") {
    const t = d.templates.find((x) => x.id === arg);
    if (!t) return null;
    return {
      title: `Template · ${t.name} · folder`,
      placeholder: "Project folder, or type a path…",
      items: folderRows(d, (f) => openTemplate(d, t, f)),
      extra: (q) => (/^[~/]/.test(q.trim()) ? { id: "__path", label: q.trim(), hint: "open path", run: () => openTemplate(d, t, q.trim()) } : null),
    };
  }
  if (mode === "tpldel") {
    return {
      title: "Delete a template",
      placeholder: "Which template?",
      items: d.templates.map((t) => ({
        id: t.id,
        label: t.name,
        hint: desc(t),
        confirm: "↵ again to delete it (saved agent too)",
        run: () => tplApi.remove(t.id).then(() => { d.reloadTemplates(); d.close(); d.say(`Template deleted · ${t.name}`); }).catch((e) => d.say(String(e))),
      })),
    };
  }
  if (mode === "newhere" && arg) {
    const name = arg.split("/").filter(Boolean).pop() ?? arg;
    return {
      title: `New chat in ${name}`,
      placeholder: "Account or template…",
      items: [
        ...d.templates.map((t) => ({ id: "tpl:" + t.id, label: t.name, hint: "template · " + desc(t), run: () => openTemplate(d, t, arg) })),
        ...d.profiles
          .filter((p) => !["web", "chat", "ssh"].includes(p.agent))
          .map((p) => ({ id: p.id, label: `${p.group} · ${p.name}`, hint: p.agent, color: p.color, run: (alt: boolean) => d.startNew(p, arg, alt) })),
      ],
      footer: "↵ open here   ⌥↵ open in a new git worktree",
    };
  }
  return null;
}

// ---- By project ----------------------------------------------------------------

export interface ProjectViewProps {
  chats: Chat[];
  home: string;
  active: string | null;
  profileById: Map<string, Profile>;
  glyph: (c: Chat) => { cls: string; text: string; label: string };
  onOpenChat: (id: string) => void;
  chatMenu: (c: Chat) => (e: ReactMouseEvent) => void;
  onNewHere: (folder: string) => void;
  renaming: string | null;
  onRename: (id: string | null) => void;
  onRenamed: (c: Chat, title: string) => void;
}

/** A chat's name in the sidebar, being edited. */
export function RenameField({ c, onRename, onRenamed }: { c: Chat } & Pick<ProjectViewProps, "onRename" | "onRenamed">) {
  return (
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
        if (v && v !== c.title) onRenamed(c, v);
        onRename(null);
      }}
    />
  );
}

export function ProjectView(props: ProjectViewProps) {
  const { chats, home } = props;
  const [roots, setRoots] = useState<Record<string, string>>({});
  const key = chats.map((c) => c.id + c.cwd).join(",");
  useEffect(() => {
    chatProjects().then(setRoots).catch(() => {});
  }, [key]);
  const groups = new Map<string, Chat[]>();
  for (const c of chats) {
    const r = props.profileById.get(c.profileId)?.agent === "chat" ? "" : roots[c.id] ?? c.origin ?? c.cwd;
    if (!groups.has(r)) groups.set(r, []);
    groups.get(r)!.push(c);
  }
  const sorted = [...groups.entries()].sort((a, b) => Math.max(...b[1].map((c) => c.lastActive)) - Math.max(...a[1].map((c) => c.lastActive)));
  if (!sorted.length) return <div className="grp-h">No chats yet</div>;
  return (
    <>
      {sorted.map(([root, cs]) => {
        const branches = new Set(cs.map((c) => c.branch).filter(Boolean)).size;
        const name = root.split("/").filter(Boolean).pop() ?? "Models · no project";
        return (
          <div key={root} className="acct proj">
            <div className="acct-h" title={shortPath(root, home)}>
              <span className="acct-n">{name}</span>
              {branches > 0 && <span className="acct-a">{branches} branch{branches === 1 ? "" : "es"}</span>}
              {root && <button className="ghost add" title="New chat here" aria-label={`New chat in ${name}`} onClick={() => props.onNewHere(root)}>+</button>}
            </div>
            {cs.map((c) => {
              const g = props.glyph(c);
              const p = props.profileById.get(c.profileId);
              return (
                <button key={c.id} className={"row" + (props.active === c.id ? " on" : "")} onClick={() => props.onOpenChat(c.id)} onDoubleClick={() => props.onRename(c.id)} onContextMenu={props.chatMenu(c)} title={c.branch ? `worktree · ${c.branch}` : undefined}>
                  <span className={"glyph " + g.cls} aria-label={g.label}>{g.text}</span>
                  {props.renaming === c.id ? <RenameField c={c} onRename={props.onRename} onRenamed={props.onRenamed} /> : <span className="name">{c.title}</span>}
                  {c.branch && <span className="wt">⎇</span>}
                  {p && <span className="pv-acct" title={`${p.group} · ${p.name}`}><PixelLogo id={logoFor(p)} size={11} color={p.color || undefined} /></span>}
                </button>
              );
            })}
          </div>
        );
      })}
    </>
  );
}
