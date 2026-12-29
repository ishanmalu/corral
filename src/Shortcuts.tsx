// Settings → Shortcuts: change or clear any shortcut, and turn off what you don't use.
import { useEffect, useRef, useState } from "react";
import { api } from "./api";
import { speedApi } from "./speedApi";
import { VoiceSetting } from "./Input";
import { ACTIONS, applyMenuKeys, clash, keyFor, OFTEN, PAGES, prettyShortcut, recording, saveKeys, shortcutOf, useKeys, type Keys } from "./keys";
import { useArm } from "./useArm";

/** A shortcut you click, then press the new keys. Delete clears it, Esc leaves it. */
export function KeyButton({ value, label, className, typed, onSet }: { value: string; label: string; className?: string; typed?: boolean; onSet: (next: string) => void }) {
  const [on, setOn] = useState(false);
  const me = useRef<HTMLButtonElement>(null);
  const set = useRef(onSet);
  set.current = onSet;
  useEffect(() => {
    if (!on) return;
    recording.on = true;
    // The app menu would take ⌘N and friends before this window sees them.
    applyMenuKeys(true).catch(() => {});
    const key = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopImmediatePropagation();
      const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
      if (plain && e.key === "Escape") return setOn(false);
      const next = plain && (e.key === "Backspace" || e.key === "Delete") ? "" : shortcutOf(e, typed);
      if (next === null) return;
      setOn(false);
      set.current(next);
    };
    const away = (e: Event) => { if (e.type === "blur" || !me.current?.contains(e.target as Node)) setOn(false); };
    window.addEventListener("keydown", key, true);
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("blur", away);
    return () => {
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("blur", away);
      recording.on = false;
      applyMenuKeys().catch(() => {});
    };
  }, [on, typed]);
  return (
    <button ref={me} type="button" className={(className ?? "sk-key") + (on ? " rec" : "") + (value ? "" : " none")} aria-label={`${label}: ${value ? prettyShortcut(value) : "no shortcut"}. Change it`}
      title="Click, then press the new keys. Delete clears it, Esc cancels." onClick={() => setOn((x) => !x)}>
      <span aria-live="polite">{on ? "Press keys…" : value ? prettyShortcut(value) : "None"}</span>
    </button>
  );
}

const PAGE_HINT: Record<string, string> = { news: "also stops looking for news", brain: "Live and Map", agents: "a tab in the Brain · saved schedules keep running", design: "designs your chats made still open" };

export function ShortcutSettings({ say }: { say: (m: string) => void }) {
  const k = useKeys();
  const [quick, setQuick] = useState("");
  const [tray, setTray] = useState(true);
  const [err, setErr] = useState<{ id: string; text: string } | null>(null);
  const [armed, arm] = useArm();
  useEffect(() => {
    speedApi.hotkeyGet().then(setQuick).catch(() => {});
    api.trayGet().then(setTray).catch(() => {});
  }, []);
  const save = (next: Keys) => { try { saveKeys(next); } catch (e) { say(String(e)); } };
  const setKey = (id: string, s: string) => {
    const bad = clash(id, s, k, quick);
    setErr(bad ? { id, text: bad } : null);
    if (bad) return;
    const { [id]: _, ...rest } = k.keys, key = id === "go" && s ? s.slice(0, -1) + "1" : s;
    save({ ...k, keys: key === ACTIONS.find((a) => a.id === id)?.key ? rest : { ...rest, [id]: key } });
  };
  const setGlobal = (s: string) => {
    const bad = clash("quick", s, k);
    setErr(bad ? { id: "quick", text: bad } : null);
    if (!bad) speedApi.hotkeySet(s).then(() => setQuick(s)).catch((e) => setErr({ id: "quick", text: String(e) }));
  };
  const why = (id: string) => err?.id === id && <small className="sk-err" role="alert">{err.text}</small>;
  const changed = Object.keys(k.keys).length > 0;

  return (
    <div className="s-sec">
      <h2>Shortcuts</h2>
      <p className="dim">Click a shortcut, then press the new keys. Delete clears it. Turn off the features you don't use.</p>

      <h3>Anywhere on your Mac</h3>
      <div className="sk-list">
        <div className="sk-row">
          <span>Quick chat box<small>opens over any app. Off until you choose keys.</small>{why("quick")}
            {OFTEN[quick] && err?.id !== "quick" && <small className="sk-err">{OFTEN[quick]} usually uses {prettyShortcut(quick)}, and then both open. Choose other keys here or there.</small>}
          </span>
          <KeyButton value={quick} label="Quick chat box" onSet={setGlobal} />
        </div>
      </div>

      <h3>Features you use</h3>
      <div className="sk-list">
        <label className="sk-row">
          <span>Menu bar icon<small>the icon and usage panel at the top of your screen</small></span>
          <input type="checkbox" checked={tray} onChange={(e) => { const on = e.target.checked; api.trayShow(on).then(() => setTray(on)).catch((x) => say(String(x))); }} />
        </label>
        {ACTIONS.filter((a) => PAGES.includes(a.id)).map((a) => (
          <label className="sk-row" key={a.id}>
            <span>{a.label}{PAGE_HINT[a.id] && <small>{PAGE_HINT[a.id]}</small>}</span>
            <input type="checkbox" checked={!k.off.includes(a.id)} onChange={(e) => {
              const off = e.target.checked ? k.off.filter((x) => x !== a.id) : [...k.off, a.id];
              // Its shortcut may have gone to something else while it was off.
              const lost = e.target.checked && clash(a.id, keyFor(a.id, { ...k, off }), { ...k, off }, quick);
              save({ off, keys: lost ? { ...k.keys, [a.id]: "" } : k.keys });
            }} />
          </label>
        ))}
      </div>
      <div className="form"><VoiceSetting /></div>
      <p className="dim small">A page you turn off leaves the sidebar, search and its shortcut. Nothing is deleted.</p>

      {["Chats", "Pages", "App"].map((g) => (
        <div key={g}>
          <h3>{g === "App" ? "Corral" : g}</h3>
          {g === "Chats" && <p className="dim small">In a terminal, ⌘A selects what you typed. Then type over it, or press ⌘C, ⌘X or Delete. ⌘A again selects everything.</p>}
          <div className="sk-list">
            {ACTIONS.filter((a) => a.group === g && !k.off.includes(a.id)).map((a) => (
              <div className="sk-row" key={a.id}>
                <span>{a.label}{why(a.id)}</span>
                {k.keys[a.id] !== undefined && <button className="st-link small" onClick={() => setKey(a.id, a.key)}>Undo</button>}
                <KeyButton typed value={keyFor(a.id, k)} label={a.label} onSet={(s) => setKey(a.id, s)} />
              </div>
            ))}
          </div>
        </div>
      ))}
      <button className={"btn" + (armed ? " danger" : "")} disabled={!changed} onClick={() => { if (arm("keys")) { setErr(null); save({ ...k, keys: {} }); } }}>{armed ? "Reset every shortcut?" : "Reset shortcuts"}</button>

    </div>
  );
}
