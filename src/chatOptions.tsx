// Model and permission mode for one chat, from its header.
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, type Chat } from "./api";
import * as T from "./terms";

const MODELS: [string, string, string][] = [
  ["", "Account default", "Whatever this account uses"],
  ["opus", "Opus", "Most capable"],
  ["sonnet", "Sonnet", "Fast and capable"],
  ["haiku", "Haiku", "Quickest, cheapest"],
  ["opusplan", "Opus plan", "Opus plans, Sonnet builds"],
];
export const MODES: [string, string, string][] = [
  ["manual", "Ask first", "Asks before edits and commands"],
  ["acceptEdits", "Accept edits", "Edits freely, asks before commands"],
  ["plan", "Plan only", "Reads and plans, changes nothing"],
  ["auto", "Auto", "Decides what's safe to run on its own"],
];

export function ChatOptions(props: { chat: Chat; running: boolean; idle: boolean; say: (m: string) => void; onChanged?: () => void; /** Turned off in the top bar: the "…" menu still opens it. */ hidden?: boolean }) {
  const { chat } = props;
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ top: number; right: number }>({ top: 0, right: 0 });
  const toggle = () => {
    const r = box.current?.getBoundingClientRect();
    if (r) setPos({ top: r.bottom + 6, right: Math.max(8, window.innerWidth - r.right) });
    setOpen((o) => !o);
  };
  const box = useRef<HTMLSpanElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node) && !pop.current?.contains(e.target as Node)) setOpen(false); };
    // Before the terminal, which keeps every key it sees.
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setOpen(false); } };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc, true);
    return () => { window.removeEventListener("mousedown", close); window.removeEventListener("keydown", esc, true); };
  }, [open]);
  useEffect(() => {
    const h = (e: Event) => {
      if ((e as CustomEvent<string>).detail !== chat.id) return;
      const r = box.current?.parentElement?.getBoundingClientRect();
      setPos({ top: (r?.bottom ?? 36) + 10, right: 12 });
      setOpen(true);
    };
    window.addEventListener("corral-model", h);
    return () => window.removeEventListener("corral-model", h);
  }, [chat.id]);
  const model = chat.agentModel ?? "";
  const mode = chat.mode ?? (chat.structured ? "acceptEdits" : "");
  const modelName = MODELS.find((m) => m[0] === model)?.[1] ?? model;
  const modeName = MODES.find((m) => m[0] === mode)?.[1];

  const pickModel = async (m: string) => {
    setOpen(false);
    try {
      await api.chatOptions(chat.id, { model: m });
      props.onChanged?.();
      if (!chat.structured && props.running) {
        // Typed in after your own unsent words, it would send them.
        if (props.idle && T.hasDraft(chat.id)) props.say(`Model saved. You have unsent text in this chat: send or clear it, then type /model ${m || "default"} to switch now.`);
        else if (props.idle) {
          await api.write(chat.id, `/model ${m || "default"}\r`);
          props.say(`Switched to ${MODELS.find((x) => x[0] === m)?.[1]}`);
        } else props.say("Model saved: it switches when this turn ends and the chat restarts");
      } else props.say(`${MODELS.find((x) => x[0] === m)?.[1]} for this chat`);
    } catch (e) { props.say(String(e)); }
  };
  const pickMode = async (m: string) => {
    setOpen(false);
    try {
      await api.chatOptions(chat.id, { mode: m });
      props.onChanged?.();
      props.say(chat.structured ? `${MODES.find((x) => x[0] === m)?.[1]} from your next message` : props.running ? "Mode saved: applies when this chat next starts" : `${MODES.find((x) => x[0] === m)?.[1]} for this chat`);
    } catch (e) { props.say(String(e)); }
  };

  return (
    <span className="copts" ref={box}>
      {!props.hidden && <button className="copts-chip" onClick={toggle} aria-haspopup="menu" aria-expanded={open} title="Model and permission mode for this chat">
        {modelName || "Default"}{modeName ? <span className="dim"> · {modeName}</span> : null} ▾
      </button>}
      {/* On the page itself: the bar clips what hangs out of it. */}
      {open && createPortal(
        <div className="copts-pop" ref={pop} style={{ top: pos.top, right: pos.right }} role="menu">
          <div className="copts-h">Model</div>
          {MODELS.map(([id, name, hint]) => (
            <button key={id || "def"} role="menuitemradio" aria-checked={id === model} className={id === model ? "on" : ""} onClick={() => pickModel(id)}>
              <span>{name}</span><span className="dim">{hint}</span>
            </button>
          ))}
          <div className="copts-h">Permissions</div>
          {MODES.map(([id, name, hint]) => (
            <button key={id} role="menuitemradio" aria-checked={id === mode} className={id === mode ? "on" : ""} onClick={() => pickMode(id)}>
              <span>{name}</span><span className="dim">{hint}</span>
            </button>
          ))}
        </div>,
        document.body,
      )}
    </span>
  );
}
