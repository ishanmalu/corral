// Input helpers for chats: hold-to-talk voice prompts, dropping files onto a
// terminal, and pasting screenshots into one. Mounted once by App.
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import * as T from "./terms";
import { speedApi } from "./speedApi";
import { addToKept } from "./useKept";

export type VoiceKey = "alt-space" | "ctrl-space" | "fn" | "off";
export const VOICE_KEYS: [VoiceKey, string][] = [["alt-space", "Hold ⌥Space"], ["ctrl-space", "Hold ⌃Space"], ["fn", "Hold Fn"], ["off", "Off"]];
const KEY_STORE = "corral.voiceKey";

export function loadVoiceKey(): VoiceKey {
  try {
    const v = localStorage.getItem(KEY_STORE) as VoiceKey | null;
    if (v && VOICE_KEYS.some(([k]) => k === v)) return v;
  } catch {
    /* defaults */
  }
  return "ctrl-space"; // ⌥Space opens the quick prompt
}
export function saveVoiceKey(k: VoiceKey) {
  try {
    localStorage.setItem(KEY_STORE, k);
  } catch {
    /* not saved */
  }
  window.dispatchEvent(new CustomEvent("corral-voice-key", { detail: k }));
}

/** Shell-quotes a path so it can be typed into any shell or agent prompt. */
export function shellQuote(p: string): string {
  return /^[\w@%+=:,./-]+$/.test(p) ? p : `'${p.replace(/'/g, `'\\''`)}'`;
}

/** The composer textarea to type into, when the chat isn't a terminal. */
function composer(): HTMLTextAreaElement | HTMLInputElement | null {
  const a = document.activeElement;
  // The terminal has a hidden box of its own; words put there never reach the chat.
  if ((a instanceof HTMLTextAreaElement && !a.classList.contains("xterm-helper-textarea")) || (a instanceof HTMLInputElement && a.type === "text")) return a;
  if (T.shownChat()) return null;
  const all = Array.from(document.querySelectorAll<HTMLTextAreaElement>("textarea"));
  return all.find((t) => t.offsetParent !== null && !t.disabled) ?? null;
}

/** Types @ where you are, so the agent offers its files. */
export function typeAt(): boolean {
  const box = composer();
  if (box) return insertInto(box, "@");
  const id = T.shownChat();
  if (id) T.type(id, "@");
  return !!id;
}

/** Inserts text where the user is typing: the active terminal or the chat composer. Never presses Enter. */
export function insertIntoChat(text: string): boolean {
  if (!text) return false;
  const box = composer();
  if (box) return insertInto(box, text);
  const id = T.shownChat();
  if (id) {
    T.insertText(id, text);
    return true;
  }
  return false;
}

function insertInto(box: HTMLTextAreaElement | HTMLInputElement, text: string): true {
  const start = box.selectionStart ?? box.value.length;
  const end = box.selectionEnd ?? start;
  const before = box.value.slice(0, start);
  const add = (before && !/\s$/.test(before) ? " " : "") + text;
  // React tracks the value itself: go through the native setter, then fire input.
  const proto = box instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, "value")?.set?.call(box, before + add + box.value.slice(end));
  box.dispatchEvent(new Event("input", { bubbles: true }));
  box.focus();
  box.setSelectionRange(start + add.length, start + add.length);
  return true;
}

function matches(k: VoiceKey, e: KeyboardEvent): boolean {
  if (k === "alt-space") return e.code === "Space" && e.altKey && !e.metaKey && !e.ctrlKey;
  if (k === "ctrl-space") return e.code === "Space" && e.ctrlKey && !e.metaKey && !e.altKey;
  if (k === "fn") return e.key === "Fn" || e.key === "FnLock";
  return false;
}

async function blobB64(f: Blob): Promise<string> {
  const buf = new Uint8Array(await f.arrayBuffer());
  let s = "";
  for (let i = 0; i < buf.length; i += 0x8000) s += String.fromCharCode(...buf.subarray(i, i + 0x8000));
  return btoa(s);
}

type Phase = { state: "idle" } | { state: "listening" | "finishing"; text: string } | { state: "error"; text: string };

export function InputLayer({ onToast }: { onToast?: (msg: string) => void }) {
  const [phase, setPhase] = useState<Phase>({ state: "idle" });
  const [hover, setHover] = useState<{ x: number; y: number; w: number; h: number; what: string } | null>(null);
  const keyRef = useRef<VoiceKey>(loadVoiceKey());
  const holding = useRef(false);
  /** Where you were when you started talking: that's where the words go, even if you've moved on. */
  const into = useRef<{ box: HTMLTextAreaElement | HTMLInputElement | null; id: string | null }>({ box: null, id: null });
  const toast = useRef(onToast);
  toast.current = onToast;

  // Pasted screenshots → a 0600 file in Corral's data folder → its path in the terminal.
  useEffect(() => {
    T.onPasteImage(async (id, file) => {
      try {
        const ext = (file.type.split("/")[1] || "png").replace("jpeg", "jpg");
        const path = await invoke<string>("save_paste", { id, data: await blobB64(file), ext });
        T.insertText(id, shellQuote(path) + " ");
      } catch (e) {
        toast.current?.(`Couldn't paste the image: ${e}`);
      }
    });
  }, []);

  // Files dropped on a terminal pane → their quoted paths at the cursor.
  useEffect(() => {
    let un: (() => void) | undefined;
    let gone = false;
    const at = (p: { x: number; y: number }) => {
      const r = window.devicePixelRatio || 1;
      const hit = document.elementFromPoint(p.x / r, p.y / r);
      const el = hit?.closest<HTMLElement>(".term, .mchat") ?? null;
      return { el, id: T.chatAt(p.x / r, p.y / r), chat: el?.classList.contains("mchat") ? el : null };
    };
    try {
      getCurrentWebview()
        .onDragDropEvent((ev) => {
          const p = ev.payload;
          if (p.type === "over" || p.type === "enter") {
            const { el, id, chat } = at(p.position);
            const b = id || chat ? el?.getBoundingClientRect() : undefined;
            setHover(b ? { x: b.left, y: b.top, w: b.width, h: b.height, what: chat && !chat.classList.contains("st") ? "Drop to attach the picture" : "Drop to insert the path" } : null);
          } else if (p.type === "drop") {
            setHover(null);
            const { id, chat } = at(p.position);
            if (!p.paths.length) return;
            const typed = p.paths.map(shellQuote).join(" ") + " ";
            const box = chat?.querySelector("textarea");
            if (id) T.insertText(id, typed);
            else if (chat?.classList.contains("st")) box && insertInto(box, typed);
            else if (chat) window.dispatchEvent(new CustomEvent("corral-pictures", { detail: p.paths }));
          } else setHover(null);
        })
        .then((f) => (gone ? f() : (un = f)))
        .catch(() => {});
    } catch {
      /* no Tauri window (plain browser) */
    }
    return () => {
      gone = true;
      un?.();
    };
  }, []);

  // Hold-to-talk.
  useEffect(() => {
    const clearLater = () => window.setTimeout(() => setPhase((p) => (p.state === "error" ? { state: "idle" } : p)), 5000);
    const un = listen<{ kind: string; text: string }>("voice", ({ payload: { kind, text } }) => {
      if (kind === "partial" || kind === "ready") setPhase((p) => (p.state === "listening" || p.state === "finishing" ? { ...p, text: text || p.text } : p));
      else if (kind === "final") {
        setPhase({ state: "idle" });
        const t = text.trim();
        if (!t) return;
        const { box, id } = into.current;
        if (box?.isConnected) insertInto(box, t);
        else if (box?.dataset.draft) { addToKept(box.dataset.draft, t); toast.current?.("Added to the chat you were in"); }
        else if (box) toast.current?.(`That box closed before you finished: “${t}”`);
        else if (id) T.insertText(id, t);
        else if (!insertIntoChat(t)) toast.current?.("Open a chat to dictate into it.");
      } else if (kind === "error") {
        holding.current = false;
        setPhase({ state: "error", text });
        clearLater();
      }
    }).catch(() => () => {});
    const onKey = (e: Event) => (keyRef.current = (e as CustomEvent<VoiceKey>).detail);
    const begin = () => {
      holding.current = true;
      const box = composer();
      into.current = { box, id: box ? null : T.shownChat() };
      setPhase({ state: "listening", text: "" });
      invoke("voice_start", { locale: navigator.language || null }).catch((err) => {
        holding.current = false;
        setPhase({ state: "error", text: String(err) });
        clearLater();
      });
    };
    const end = () => {
      if (!holding.current) return;
      holding.current = false;
      setPhase((p) => (p.state === "listening" ? { state: "finishing", text: p.text } : p));
      invoke("voice_stop").catch(() => {});
    };
    const down = (e: KeyboardEvent) => {
      if (!matches(keyRef.current, e)) return;
      e.preventDefault();
      e.stopPropagation();
      if (!e.repeat && !holding.current) begin();
    };
    const up = (e: KeyboardEvent) => {
      if (!holding.current) return;
      const k = keyRef.current;
      const released = k === "fn" ? e.key === "Fn" || e.key === "FnLock" : e.code === "Space" || e.key === "Alt" || e.key === "Control";
      if (released) {
        e.preventDefault();
        e.stopPropagation();
        end();
      }
    };
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    window.addEventListener("blur", end);
    window.addEventListener("corral-voice-key", onKey);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("blur", end);
      window.removeEventListener("corral-voice-key", onKey);
      un.then((f) => f());
    };
  }, []);

  return (
    <>
      {hover && (
        <div className="drop-hint" style={{ left: hover.x, top: hover.y, width: hover.w, height: hover.h }}>
          <span>{hover.what}</span>
        </div>
      )}
      {phase.state !== "idle" && (
        <div className={"voice-pill " + phase.state} role="status" aria-live="polite">
          <span className="voice-dot" aria-hidden />
          <span className="voice-text">
            {phase.state === "error" ? phase.text : phase.text || (phase.state === "listening" ? "Listening… let go to insert" : "Finishing…")}
          </span>
        </div>
      )}
    </>
  );
}

/** One settings row: which key to hold for voice prompts. */
export function VoiceSetting() {
  const [k, setK] = useState<VoiceKey>(loadVoiceKey());
  const [quick, setQuick] = useState("");
  useEffect(() => { speedApi.hotkeyGet().then(setQuick).catch(() => {}); }, []);
  const taken = (v: VoiceKey) => (v === "alt-space" && quick === "Alt+Space") || (v === "ctrl-space" && /^(Ctrl|Control)\+Space$/.test(quick));
  return (
    <div className="lbl">
      <span title="Speech is recognised on this Mac. Nothing is sent anywhere by Corral.">Voice prompts</span>
      <div className="seg">
        {VOICE_KEYS.map(([v, label]) => (
          <button key={v} className={k === v ? "on" : ""} aria-pressed={k === v} disabled={taken(v)} title={taken(v) ? "The quick prompt uses this key. Change it there first." : undefined} onClick={() => (setK(v), saveVoiceKey(v))}>
            {label}
          </button>
        ))}
      </div>
    </div>
  );
}
