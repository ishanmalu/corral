// Spoken replies: when a Claude chat finishes a turn, Corral can read the reply
// aloud with a free on-device voice (macOS voices, or Kokoro-82M once set up).
// Paired with hold-to-talk input this makes a hands-free voice loop for coding.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";

export interface SpeakPrefs {
  on: boolean;
  engine: "system" | "kokoro";
  voice: string;
  kokoroVoice: string;
  rate: number;
  /** Only read chats you're looking at (otherwise any chat that finishes). */
  focusedOnly: boolean;
}

const KEY = "corral.speak";
const DEFAULTS: SpeakPrefs = { on: false, engine: "system", voice: "", kokoroVoice: "af_heart", rate: 1, focusedOnly: true };

export function speakPrefs(): SpeakPrefs {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) || "{}") };
  } catch {
    return DEFAULTS;
  }
}
function save(p: SpeakPrefs) {
  try { localStorage.setItem(KEY, JSON.stringify(p)); } catch {}
}

/** Turns a markdown reply into something pleasant to hear: no code, no symbols, not too long. */
export function forSpeech(md: string, max = 1400): string {
  let t = md
    .replace(/```[\s\S]*?```/g, " (code omitted) ")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/^\s*[-*+]\s+/gm, "")
    .replace(/^\s*\|.*\|\s*$/gm, "")
    .replace(/[*_~>#]/g, "")
    .replace(/https?:\/\/\S+/g, "link")
    .replace(/\n{2,}/g, ". ")
    .replace(/\s+/g, " ")
    .trim();
  if (t.length > max) {
    const cut = t.slice(0, max);
    t = cut.slice(0, Math.max(cut.lastIndexOf(". "), max * 0.6)) + ". The rest is on screen.";
  }
  return t;
}

export async function speak(text: string) {
  const p = speakPrefs();
  const t = forSpeech(text);
  if (!t) return;
  await invoke("speak_text", { text: t, engine: p.engine, voice: p.engine === "kokoro" ? p.kokoroVoice : p.voice || null, rate: p.rate });
}

export const stopSpeaking = () => invoke("speak_stop").catch(() => {});

/** Called when a chat's turn ends. */
export async function speakReply(chatId: string, focused: boolean) {
  const p = speakPrefs();
  if (!p.on || (p.focusedOnly && !focused)) return;
  const text = await invoke<string | null>("last_reply", { id: chatId }).catch(() => null);
  if (text) await speak(text).catch(() => {});
}

/** A small floating "Speaking · Stop" pill while audio plays. Esc also stops it. */
export function SpeakingPill() {
  const [on, setOn] = useState(false);
  const [err, setErr] = useState("");
  useEffect(() => {
    const un = listen<string>("speak", (e) => {
      if (e.payload === "start") { setOn(true); setErr(""); }
      else if (e.payload === "end") setOn(false);
      else if (e.payload.startsWith("error:")) { setOn(false); setErr(e.payload.slice(6)); window.setTimeout(() => setErr(""), 5000); }
    });
    return () => { un.then((f) => f()); };
  }, []);
  useEffect(() => {
    if (!on) return;
    const k = (e: KeyboardEvent) => { if (e.key === "Escape") stopSpeaking(); };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [on]);
  if (err) return <div className="spk-pill err">{err}</div>;
  if (!on) return null;
  return (
    <div className="spk-pill" role="status" aria-live="polite">
      <span className="spk-wave" aria-hidden><i /><i /><i /><i /></span>
      Speaking
      <button onClick={stopSpeaking} title="Stop · esc">Stop</button>
    </div>
  );
}

const KOKORO_VOICES = [
  ["af_heart", "Heart (US, female)"], ["af_bella", "Bella (US, female)"], ["af_nicole", "Nicole (US, female)"],
  ["am_michael", "Michael (US, male)"], ["am_fenrir", "Fenrir (US, male)"], ["bf_emma", "Emma (UK, female)"], ["bm_george", "George (UK, male)"],
];

/** Settings › Terminal: read replies aloud. */
export function SpeakSetting() {
  const [p, setP] = useState(speakPrefs);
  const [voices, setVoices] = useState<string[]>([]);
  const [st, setSt] = useState<{ uv: boolean; kokoro: boolean } | null>(null);
  const [setup, setSetup] = useState("");
  const set = (patch: Partial<SpeakPrefs>) => { const n = { ...p, ...patch }; setP(n); save(n); };
  useEffect(() => {
    invoke<string[]>("speak_voices").then(setVoices).catch(() => {});
    const check = () => invoke<{ uv: boolean; kokoro: boolean }>("speak_status").then(setSt).catch(() => {});
    check();
    const un = listen<string>("kokoro-setup", (e) => {
      if (e.payload === "done") { setSetup(""); check(); }
      else setSetup(e.payload.startsWith("error:") ? e.payload.slice(6) : e.payload);
    });
    return () => { un.then((f) => f()); };
  }, []);
  const busy = !!setup && !setup.includes("failed");
  return (
    <div className="spk-set">
      <label className="row-check">
        <input type="checkbox" checked={p.on} onChange={(e) => set({ on: e.target.checked })} />
        <span>Read replies aloud when a Claude chat finishes</span>
      </label>
      {p.on && (
        <>
          <label className="row-check">
            <input type="checkbox" checked={p.focusedOnly} onChange={(e) => set({ focusedOnly: e.target.checked })} />
            <span>Only the chat I'm looking at</span>
          </label>
          <div className="spk-row">
            <span className="dim small">Engine</span>
            <div className="spk-seg">
              <button className={p.engine === "system" ? "on" : ""} aria-pressed={!!(p.engine === "system")} onClick={() => set({ engine: "system" })}>Mac voices</button>
              <button className={p.engine === "kokoro" ? "on" : ""} aria-pressed={!!(p.engine === "kokoro")} onClick={() => set({ engine: "kokoro" })}>Kokoro · local AI</button>
            </div>
          </div>
          {p.engine === "system" ? (
            <div className="spk-row">
              <span className="dim small">Voice</span>
              <select value={p.voice} onChange={(e) => set({ voice: e.target.value })}>
                <option value="">System default</option>
                {voices.map((v) => <option key={v} value={v}>{v}</option>)}
              </select>
            </div>
          ) : (
            <>
              <div className="spk-row">
                <span className="dim small">Voice</span>
                <select value={p.kokoroVoice} onChange={(e) => set({ kokoroVoice: e.target.value })}>
                  {KOKORO_VOICES.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
                </select>
              </div>
              {st && !st.uv && <p className="dim small">Kokoro runs with uv. Install it once in a terminal: <code>brew install uv</code></p>}
              {st && st.uv && !st.kokoro && (
                <p className="dim small spk-dl">
                  Kokoro-82M is a free, open (Apache-2.0) voice model that runs on this Mac. It downloads once, about 330 MB.
                  <button className="btn" disabled={busy} onClick={() => { setSetup("Starting…"); invoke("kokoro_setup").catch((e) => setSetup(String(e))); }}>
                    {setup || "Download Kokoro"}
                  </button>
                </p>
              )}
              {st?.kokoro && <p className="dim small">Kokoro is ready. The first reply takes a few seconds longer while it loads.</p>}
            </>
          )}
          <div className="spk-row">
            <span className="dim small">Speed {p.rate.toFixed(1)}×</span>
            <input type="range" min={0.7} max={1.6} step={0.1} value={p.rate} onChange={(e) => set({ rate: Number(e.target.value) })} />
            <button className="btn" onClick={() => speak("Corral here. Your agent finished. Two files changed and the tests pass.").catch(() => {})}>Test</button>
          </div>
          <p className="dim small">Pair it with hold-to-talk to code hands-free. Esc stops speaking.</p>
        </>
      )}
    </div>
  );
}
