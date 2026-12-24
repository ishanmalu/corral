import { useEffect, useRef, useState } from "react";
import type { Chat } from "./api";
import { short } from "./usage";
import { insightsApi, type FileEdit, type Replay as R, type Step } from "./insightsApi";
import { usePage } from "./usePage";
import "./insights.css";

const ICON: Record<Step["kind"], string> = { user: "›", assistant: "⏺", thinking: "∴", tool: "⚒", result: "⎿" };
const time = (ms: number) => (ms ? new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit", second: "2-digit" }) : "");
const bytes = (n: number) => (n < 1024 ? `${n} B` : n < 1 << 20 ? `${(n / 1024).toFixed(1)} KB` : `${(n / (1 << 20)).toFixed(1)} MB`);

function EditDiff(props: { e: FileEdit }) {
  const old = props.e.old ? props.e.old.split("\n") : [];
  const neu = props.e.new ? props.e.new.split("\n") : [];
  return (
    <pre className="c-diff">
      <div className="d-hunk">{props.e.path}</div>
      {old.map((l, i) => <div key={"o" + i} className="d-line d-del">-{l}</div>)}
      {neu.map((l, i) => <div key={"n" + i} className="d-line d-add">+{l}</div>)}
    </pre>
  );
}

/** A Claude chat's session as a timeline. ←/→ or the slider scrub; click an edit to see its diff. */
export function Replay(props: { chat: Chat; onClose: () => void }) {
  const page = useRef<HTMLDivElement>(null);
  usePage(page);
  const [r, setR] = useState<R | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [at, setAt] = useState(0);
  const [diff, setDiff] = useState<number | null>(null);
  const rows = useRef<(HTMLDivElement | null)[]>([]);

  useEffect(() => {
    insightsApi.replay(props.chat.id).then((x) => { setR(x); setAt(Math.max(0, x.steps.length - 1)); }).catch((e) => setErr(String(e)));
  }, [props.chat.id]);
  const n = r?.steps.length ?? 0;
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (e.key === "Escape") props.onClose();
      else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        e.preventDefault();
        setAt((a) => Math.max(0, Math.min(n - 1, a + (e.key === "ArrowRight" ? 1 : -1) * (e.shiftKey ? 10 : 1))));
      }
    };
    window.addEventListener("keydown", k, true);
    return () => window.removeEventListener("keydown", k, true);
  }, [n, props]);
  useEffect(() => {
    rows.current[at]?.scrollIntoView({ block: "nearest" });
  }, [at]);

  const cur = r?.steps[at];
  const pick = (i: number) => { setAt(i); setDiff(r?.steps[i].edits.length ? (diff === i ? null : i) : null); };
  return (
    <div className="ins-scrim" onMouseDown={props.onClose}>
      <div className="ins-sheet rp" onMouseDown={(e) => e.stopPropagation()} ref={page} role="dialog" aria-modal="true" aria-label="Session replay">
        <div className="c-head">
          <span>Replay · {props.chat.title}</span>
          {r && <span className="dim small">{n} steps · {short(r.total.input + r.total.output + r.total.cacheWrite + r.total.cacheRead)} tokens{r.truncated ? " · first part only" : ""}</span>}
          <span className="grow" />
          <button className="c-x" title="Close (esc)" onClick={props.onClose}>×</button>
        </div>
        {err ? <div className="c-empty dim">{err}</div> : !r ? <div className="c-empty dim">Reading the log…</div> : n === 0 ? <div className="c-empty dim">Nothing in this session yet.</div> : (
          <>
            <div className="rp-scrub">
              <input type="range" min={0} max={n - 1} value={at} onChange={(e) => setAt(Number(e.target.value))} aria-label="Step" />
              <span className="dim small">{at + 1}/{n} · {time(cur?.at ?? 0)} · ←/→</span>
            </div>
            <div className="rp-list">
              {r.steps.map((s, i) => (
                <div key={i} ref={(el) => { rows.current[i] = el; }} className={"rp-s rp-" + s.kind + (i === at ? " on" : "") + (i > at ? " later" : "") + (s.error ? " err" : "")} onClick={() => pick(i)}>
                  <span className="rp-i">{ICON[s.kind]}</span>
                  <div className="rp-b">
                    <div className="rp-meta dim small">
                      {time(s.at)}
                      {s.tool && <> · <b>{s.tool}</b></>}
                      {s.size != null && <> · {bytes(s.size)}{s.error ? " · error" : ""}</>}
                      {s.tokens && <> · {short(s.tokens.input + s.tokens.cacheRead + s.tokens.cacheWrite)} in / {short(s.tokens.output)} out</>}
                      {s.edits.length > 0 && <> · <button className="link" aria-expanded={diff === i} onClick={(e) => { e.stopPropagation(); pick(i); }}>{diff === i ? "hide diff" : "show diff"}</button></>}
                    </div>
                    <div className="rp-t">{s.text}</div>
                    {diff === i && s.edits.map((e, j) => <EditDiff key={j} e={e} />)}
                  </div>
                </div>
              ))}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
