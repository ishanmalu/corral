// The floating prompt box: opened by the global hotkey or "Quick chat…" in the
// menu bar. Sends to the current chat, a recent one, or a new chat in a folder.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, shortPath, type Chat, type Profile, type Snapshot } from "./api";
import { currentChat, speedApi } from "./speedApi";
import "./speed.css";

type Target = { kind: "chat"; id: string } | { kind: "new"; folder: string };

/** Accounts a prompt can start: terminal agents that work in a folder. */
const startable = (p: Profile) => !["web", "chat", "shell", "ssh"].includes(p.agent);

/** Key event → "Alt+Shift+K" (the shortcut syntax the backend parses). */
export function shortcutOf(e: { key: string; code: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean }): string | null {
  if (["Meta", "Control", "Alt", "Shift"].includes(e.key)) return null;
  const mods = [e.metaKey && "Cmd", e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift"].filter(Boolean) as string[];
  if (!mods.length) return null;
  // Option changes e.key on a Mac; the physical key is in e.code.
  const k = e.code.startsWith("Key") ? e.code.slice(3) : e.code.startsWith("Digit") ? e.code.slice(5) : e.code;
  return [...mods, k].join("+");
}

/** "Alt+Shift+Space" → "⌥⇧Space". */
export function prettyShortcut(s: string): string {
  if (!s) return "off";
  const sym: Record<string, string> = { cmd: "⌘", command: "⌘", commandorcontrol: "⌘", super: "⌘", ctrl: "⌃", control: "⌃", alt: "⌥", option: "⌥", shift: "⇧" };
  return s.split("+").map((p) => sym[p.toLowerCase()] ?? p).join("");
}

export function QuickPrompt() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [target, setTarget] = useState<Target | null>(null);
  const [profileId, setProfileId] = useState<string>("");
  const [text, setText] = useState("");
  const unsent = useRef("");
  unsent.current = text.trim();
  const sending = useRef(false);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [hotkey, setHotkey] = useState("");
  const [recording, setRecording] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);

  const load = useCallback(async (from?: string | null) => {
    const s = await api.state();
    setSnap(s);
    setErr(null);
    const cur = currentChat();
    const live = s.chats.filter((c) => !c.archived && !c.model);
    setTarget((t) => {
      // Unsent text stays with the chat it was written for; otherwise it's the chat you're in now.
      if (unsent.current && (t?.kind === "new" || (t && live.some((c) => c.id === t.id)))) return t;
      const c = live.find((x) => x.id === cur) ?? [...live].sort((a, b) => b.lastActive - a.lastActive)[0];
      return c ? { kind: "chat", id: c.id } : { kind: "new", folder: s.home };
    });
    setProfileId((p) => p || s.profiles.find((x) => x.agent === "claude")?.id || s.profiles.find(startable)?.id || "");
    setPicking(from === "tray");
    window.setTimeout(() => box.current?.focus(), 30);
  }, []);

  useEffect(() => {
    load().catch(() => {});
    speedApi.hotkeyGet().then(setHotkey).catch(() => {});
    const un = listen<string | null>("quick-open", (e) => { load(e.payload).catch(() => {}); });
    return () => { un.then((f) => f()); };
  }, [load]);

  const profiles = useMemo(() => new Map((snap?.profiles ?? []).map((p) => [p.id, p])), [snap]);
  const recent = useMemo(() => (snap?.chats ?? []).filter((c) => !c.archived && !c.model && startable(profiles.get(c.profileId) ?? ({ agent: "web" } as Profile))).sort((a, b) => b.lastActive - a.lastActive).slice(0, 8), [snap, profiles]);
  const folders = useMemo(() => {
    const seen = new Set<string>();
    for (const c of recent) seen.add(c.origin ?? c.cwd);
    return [...seen].slice(0, 5);
  }, [recent]);
  const home = snap?.home ?? "";
  const chat = target?.kind === "chat" ? snap?.chats.find((c) => c.id === target.id) : undefined;

  const hide = () => { setPicking(false); speedApi.quickHide().catch(() => {}); };

  const send = async (openAfter: boolean) => {
    const t = text.trim();
    if (!t || !target || sending.current) return;
    sending.current = true;
    setBusy(true);
    setErr(null);
    try {
      let id: string;
      if (target.kind === "chat") id = target.id;
      else {
        if (!profileId) throw "Add an account first.";
        id = (await api.createChat(profileId, target.folder, false)).id;
        setTarget({ kind: "chat", id }); // trying again uses this chat, not another new one
        api.state().then(setSnap).catch(() => {});
      }
      await api.sendPrompt(id, t);
      setText("");
      if (openAfter) await speedApi.quickOpenMain(id);
      else hide();
    } catch (e) {
      setErr(String(e));
    } finally {
      sending.current = false;
      setBusy(false);
    }
  };

  const chooseFolder = async () => {
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const dir = await open({ directory: true, defaultPath: home });
      if (typeof dir === "string") { setTarget({ kind: "new", folder: dir }); setPicking(false); box.current?.focus(); }
    } catch { /* dialog closed */ }
  };

  const label = (c: Chat) => `${c.title} · ${profiles.get(c.profileId)?.name ?? ""}`;
  const pick = (t: Target) => { setTarget(t); setPicking(false); window.setTimeout(() => box.current?.focus(), 0); };

  return (
    <div className="qp" onKeyDown={(e) => { if (e.key === "Escape") { e.preventDefault(); if (picking) setPicking(false); else hide(); } }}>
      <div className="qp-to">
        <span className="qp-k">to</span>
        <button className="qp-target" onClick={() => setPicking((p) => !p)} aria-expanded={picking} title="Choose where this goes (Tab)">
          {target?.kind === "chat" && chat ? (
            <>
              <i className="dot" style={{ background: profiles.get(chat.profileId)?.color }} />
              {label(chat)}
              {chat.id === currentChat() && <span className="qp-cur">current</span>}
            </>
          ) : target?.kind === "new" ? (
            <>New chat in {shortPath(target.folder, home)}</>
          ) : "…"}
          <span className="qp-caret">▾</span>
        </button>
        {target?.kind === "new" && (
          <select className="qp-acct" value={profileId} onChange={(e) => setProfileId(e.target.value)} aria-label="Account">
            {(snap?.profiles ?? []).filter(startable).map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        )}
      </div>
      {picking ? (
        <div
          className="qp-pick"
          role="listbox"
          ref={(el) => { if (el && !el.contains(document.activeElement)) el.querySelector<HTMLElement>(".qp-row")?.focus(); }}
          onKeyDown={(e) => {
            if (e.key !== "ArrowDown" && e.key !== "ArrowUp" && e.key !== "Tab") return;
            e.preventDefault();
            const rows = [...e.currentTarget.querySelectorAll<HTMLElement>(".qp-row")];
            const i = rows.indexOf(document.activeElement as HTMLElement);
            const step = e.key === "ArrowUp" || (e.key === "Tab" && e.shiftKey) ? -1 : 1;
            rows[(i + step + rows.length) % rows.length]?.focus();
          }}
        >
          {recent.length > 0 && <div className="qp-h">Recent chats</div>}
          {recent.map((c) => (
            <button key={c.id} role="option" aria-selected={target?.kind === "chat" && target.id === c.id} className="qp-row" onClick={() => pick({ kind: "chat", id: c.id })}>
              <i className="dot" style={{ background: profiles.get(c.profileId)?.color }} />
              <span className="qp-t">{c.title}</span>
              <span className="qp-m">{profiles.get(c.profileId)?.name} · {shortPath(c.origin ?? c.cwd, home)}</span>
            </button>
          ))}
          <div className="qp-h">New chat in</div>
          {folders.map((f) => (
            <button key={f} role="option" aria-selected={false} className="qp-row" onClick={() => pick({ kind: "new", folder: f })}>
              <span className="qp-t">{shortPath(f, home)}</span>
            </button>
          ))}
          <button className="qp-row" onClick={chooseFolder}><span className="qp-t">Choose a folder…</span></button>
        </div>
      ) : (
        <textarea
          ref={box}
          className="qp-in"
          value={text}
          placeholder={target?.kind === "new" ? "What should the new chat do?" : "Send a prompt…"}
          spellCheck={false}
          readOnly={busy}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(e.metaKey); }
            else if (e.key === "Tab") { e.preventDefault(); setPicking(true); }
          }}
        />
      )}
      <div className="qp-foot">
        {err ? <span className="qp-err">{err}</span> : <span>↵ send · ⌘↵ send and open · ⇥ change chat · esc close</span>}
        <button
          className={"qp-key" + (recording ? " rec" : "")}
          title="The shortcut that opens this box from anywhere. Click, then press a new one (Delete turns it off)."
          onClick={() => setRecording(true)}
          onBlur={() => setRecording(false)}
          onKeyDown={(e) => {
            if (!recording) return;
            e.preventDefault();
            e.stopPropagation();
            if (e.key === "Escape") { setRecording(false); return; }
            const next = e.key === "Backspace" || e.key === "Delete" ? "" : shortcutOf(e.nativeEvent);
            if (next === null) return;
            speedApi.hotkeySet(next).then(() => { setHotkey(next); setErr(null); }).catch((x) => setErr(String(x))).finally(() => setRecording(false));
          }}
        >
          {recording ? "press keys…" : prettyShortcut(hotkey)}
        </button>
      </div>
    </div>
  );
}
