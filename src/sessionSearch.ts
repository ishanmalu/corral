import { invoke } from "@tauri-apps/api/core";
// ⌘K full-text search: every account's Claude sessions plus Corral's own chats
// (crates/corral-core/src/search.rs). Picking a hit opens its chat at the match.
import type { PaletteItem } from "./Palette";
import type { Profile, Snapshot } from "./api";
import { speedApi, type SessionHit } from "./speedApi";

export interface SearchDeps {
  snap: Snapshot | null;
  profileById: Map<string, Profile>;
  openChat: (id: string, mode?: "view" | "fresh" | "resume") => void | Promise<void>;
  say: (msg: string) => void;
}

/** "2026-11-28T09:00:00Z" → "2d ago". */
export function ago(ts: string, now = Date.now()): string {
  const t = Date.parse(ts);
  if (!ts || Number.isNaN(t)) return "";
  const m = Math.max(0, Math.round((now - t) / 60_000));
  if (m < 60) return `${m || 1}m ago`;
  const h = Math.round(m / 60);
  if (h < 48) return `${h}h ago`;
  return `${Math.round(h / 24)}d ago`;
}

/** Scrolls the open chat to the matched text, when it's on screen as text. */
export function reveal(at: string) {
  const needle = at.split("\n").find((l) => l.trim().length > 3)?.trim().slice(0, 60);
  if (!needle) return;
  window.setTimeout(() => {
    const find = (window as any).find as undefined | ((s: string, cs: boolean, back: boolean, wrap: boolean) => boolean);
    try {
      window.getSelection()?.removeAllRanges();
      find?.(needle, false, false, true);
    } catch { /* not supported */ }
  }, 450);
}

export async function openHit(h: SessionHit, d: SearchDeps) {
  try {
    if (h.chatId) {
      await d.openChat(h.chatId);
    } else if (h.session && h.profileId) {
      const id = await speedApi.sessionOpen(h.profileId, h.session, h.cwd, h.title);
      await d.openChat(id, "resume");
    } else {
      d.say("That session's account isn't in Corral any more.");
      return;
    }
    if (h.at) reveal(h.at);
  } catch (e) {
    d.say(String(e));
  }
}

/** Keeps a one-line hint short enough to leave room for the title. */
export function tightSnippet(snippet: string, q: string, max = 44): string {
  const s = snippet.replace(/^…|…$/g, "");
  if (s.length <= max) return snippet;
  const term = q.trim().split(/\s+/)[0]?.toLowerCase() ?? "";
  const i = Math.max(0, s.toLowerCase().indexOf(term));
  const start = Math.max(0, Math.min(i - 16, s.length - max));
  return (start > 0 ? "…" : "") + s.slice(start, start + max).trim() + (start + max < s.length ? "…" : "");
}

/** A new chat in the same folder, seeded with a summary of the past one (not its full history). */
export async function forkHit(h: SessionHit, d: SearchDeps) {
  try {
    let id = h.chatId;
    if (!id && h.session && h.profileId) id = await speedApi.sessionOpen(h.profileId, h.session, h.cwd, h.title);
    if (!id) { d.say("That session's account isn't in Corral any more."); return; }
    const c = await invoke<{ id: string }>("handoff_chat", { id, to: null });
    await d.openChat(c.id, "view");
    d.say("New chat started with a summary of the old one");
  } catch (e) {
    d.say(String(e));
  }
}

export async function searchItems(q: string, d: SearchDeps): Promise<PaletteItem[]> {
  const hits = await speedApi.sessionSearch(q);
  const forks: PaletteItem[] = hits.slice(0, 3).map((h) => ({
    id: "fork:" + (h.chatId ?? h.session ?? h.title),
    label: `New chat from “${h.title}”`,
    hint: "fresh chat, seeded with a summary of that one",
    color: h.profileId ? d.profileById.get(h.profileId)?.color : undefined,
    run: () => { forkHit(h, d); },
  }));
  return [...hits.map((h) => {
    const p = h.profileId ? d.profileById.get(h.profileId) : undefined;
    const where = [p?.name, ago(h.ts), h.more ? `+${h.more}` : ""].filter(Boolean).join(" · ");
    return {
      id: "find:" + (h.chatId ?? h.session ?? h.title),
      label: h.title,
      hint: h.snippet ? `${tightSnippet(h.snippet, q)}${where ? " · " + where : ""}` : where || "name",
      color: p?.color,
      run: () => { openHit(h, d); },
    };
  }), ...forks];
}
