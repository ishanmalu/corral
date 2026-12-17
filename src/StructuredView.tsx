import { createContext, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { parseLinks } from "./links";
import { listen } from "@tauri-apps/api/event";
import { api, type Chat, type Profile } from "./api";
import { PixelLogo } from "./Logo";

type Ev = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

interface Tool {
  id: string;
  name: string;
  input: Ev;
  result?: string;
  error?: boolean;
}
type Ask = { k: "ask"; requestId: string; name: string; input: Ev; description?: string; suggestions?: unknown; answered?: boolean; allowed?: boolean };
type Item =
  | { k: "you"; text: string }
  | { k: "text"; text: string }
  | { k: "tool"; tool: Tool }
  | Ask
  | { k: "done"; ms?: number; error?: boolean };

const MODES: [string, string, string][] = [
  ["manual", "Ask first", "Ask before tools that change things"],
  ["acceptEdits", "Auto-edit", "File edits go ahead; other changes ask"],
  ["plan", "Plan only", "Read and plan, change nothing"],
  ["auto", "Auto", "Claude decides what needs asking"],
];

function textOf(content: unknown): string {
  if (typeof content === "string") return content;
  if (Array.isArray(content)) return content.map((c) => (typeof c === "string" ? c : c?.text ?? "")).join("\n");
  return "";
}

/** Turns the stream-json event log into chat items. */
function build(lines: string[]): Item[] {
  const items: Item[] = [];
  const tools = new Map<string, Tool>();
  const asks = new Map<string, Ask>();
  let partial = "";
  for (const line of lines) {
    let e: Ev;
    try {
      e = JSON.parse(line);
    } catch {
      continue;
    }
    if (e.type === "stream_event") {
      const d = e.event?.delta;
      if (e.event?.type === "content_block_delta" && d?.type === "text_delta") partial += d.text ?? "";
      else if (e.event?.type === "message_start") partial = "";
      continue;
    }
    if (e.type === "corral_user") items.push({ k: "you", text: e.text });
    else if (e.type === "assistant") {
      partial = "";
      for (const b of e.message?.content ?? []) {
        if (b.type === "text" && b.text?.trim()) items.push({ k: "text", text: b.text });
        else if (b.type === "tool_use") {
          const t: Tool = { id: b.id, name: b.name, input: b.input ?? {} };
          tools.set(b.id, t);
          items.push({ k: "tool", tool: t });
        }
      }
    } else if (e.type === "user" && Array.isArray(e.message?.content)) {
      for (const b of e.message.content) {
        const t = b.type === "tool_result" ? tools.get(b.tool_use_id) : undefined;
        if (t) {
          t.result = textOf(b.content);
          t.error = !!b.is_error;
        }
      }
    } else if (e.type === "control_request" && e.request?.subtype === "can_use_tool") {
      const a: Ask = { k: "ask", requestId: e.request_id, name: e.request.display_name ?? e.request.tool_name, input: e.request.input ?? {}, description: e.request.description, suggestions: e.request.permission_suggestions };
      asks.set(e.request_id, a);
      items.push(a);
    } else if (e.type === "corral_answer" && asks.has(e.request_id)) {
      const a = asks.get(e.request_id)!;
      a.answered = true;
      a.allowed = e.allow;
    } else if (e.type === "result") {
      partial = "";
      items.push({ k: "done", ms: e.duration_ms, error: e.is_error });
    }
  }
  if (partial.trim()) items.push({ k: "text", text: partial });
  return items;
}

/** One line that says what a tool call does. */
function summary(input: Ev): string {
  return input.command ?? input.file_path ?? input.path ?? input.pattern ?? input.url ?? input.query ?? input.description ?? "";
}

/** The chat's folder, so a path in a reply opens the right file. */
const CwdCtx = createContext("");
function Linked({ text }: { text: string }) {
  const cwd = useContext(CwdCtx);
  const links = parseLinks(text);
  if (!links.length) return <>{text}</>;
  const out: React.ReactNode[] = [];
  let at = 0;
  links.forEach((l, i) => {
    if (l.start > at) out.push(text.slice(at, l.start));
    const t = text.slice(l.start, l.end);
    out.push(
      <a key={i} className="st-link" href={l.url ?? "#"} title={l.url ? l.url : "Open in your editor"}
        onClick={(e) => {
          e.preventDefault(); e.stopPropagation();
          if (l.url && /^https?:\/\/(localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1\])(:\d+)?(\/|$)/.test(l.url)) invoke("preview_open", { url: l.url }).catch(() => {});
          else if (l.url) invoke("open_external", { url: l.url }).catch(() => {});
          else if (l.path) api.openFile(cwd, l.path, l.line, l.col).catch(() => {});
        }}>{t}</a>,
    );
    at = l.end;
  });
  if (at < text.length) out.push(text.slice(at));
  return <>{out}</>;
}

function Body({ text }: { text: string }) {
  return (
    <>
      {text.split(/```/).map((p, i) =>
        i % 2 ? (
          <pre key={i} className="m-code"><code>{p.replace(/^[^\n]*\n/, "").replace(/\n$/, "")}</code></pre>
        ) : (
          <span key={i} className="m-text">
            {p.split(/(`[^`\n]+`)/).map((s, j) => (s.length > 2 && s[0] === "`" && s.endsWith("`") ? <code key={j}><Linked text={s.slice(1, -1)} /></code> : <Linked key={j} text={s} />))}
          </span>
        ),
      )}
    </>
  );
}

function ToolCard({ tool }: { tool: Tool }) {
  const [open, setOpen] = useState(false);
  const isEdit = tool.input.old_string != null || tool.input.new_string != null;
  return (
    <div className={"st-tool" + (tool.error ? " err" : "") + (tool.result == null ? " busy" : "")}>
      <button className="st-tool-h" onClick={() => setOpen(!open)}>
        <span className="st-tool-n">{tool.name}</span>
        <span className="st-tool-s">{tool.input.file_path ? <Linked text={String(tool.input.file_path)} /> : summary(tool.input)}</span>
        <span className="st-tool-st">{tool.result == null ? "running…" : tool.error ? "failed" : "done"}</span>
      </button>
      {open && (
        <div className="st-tool-b">
          {isEdit ? (
            <pre className="c-diff">
              {String(tool.input.old_string ?? "").split("\n").map((l, i) => <div key={"o" + i} className="d-del">-{l}</div>)}
              {String(tool.input.new_string ?? "").split("\n").map((l, i) => <div key={"n" + i} className="d-add">+{l}</div>)}
            </pre>
          ) : (
            <pre className="st-json">{JSON.stringify(tool.input, null, 2)}</pre>
          )}
          {tool.result != null && (
            <pre className="st-out">{tool.result.slice(0, 6000)}{tool.result.length > 6000 ? "\n…" : ""}</pre>
          )}
        </div>
      )}
    </div>
  );
}

// Claude Code as a chat: messages, tool calls you can open, approvals inline.
export function StructuredView(props: { chat: Chat; profile: Profile; working: boolean; onError: (m: string) => void }) {
  const { chat } = props;
  const [lines, setLines] = useState<string[]>([]);
  const [draft, setDraft] = useState("");
  const [mode, setMode] = useState(chat.mode ?? "acceptEdits");
  const scroller = useRef<HTMLDivElement>(null);
  const stick = useRef(true);

  useEffect(() => {
    let alive = true;
    api.structuredHistory(chat.id).then((l) => alive && setLines(l));
    const un = listen<{ id: string; text: string }>("chat-stream", (e) => {
      if (e.payload.id === chat.id) setLines((l) => [...l, e.payload.text]);
    });
    return () => {
      alive = false;
      un.then((f) => f());
    };
  }, [chat.id]);

  const items = useMemo(() => build(lines), [lines]);

  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [items]);

  const send = async () => {
    const text = draft.trim();
    if (!text) return;
    setDraft("");
    stick.current = true;
    try {
      await api.structuredSend(chat.id, text);
    } catch (e) {
      setDraft(text);
      props.onError(String(e));
    }
  };

  const answer = (a: Ask, allow: boolean, always = false) =>
    api.structuredAnswer(chat.id, a.requestId, allow, a.input, always ? a.suggestions ?? null : null).catch((e) => props.onError(String(e)));

  return (
    <CwdCtx.Provider value={chat.cwd}>
    <div className="mchat st">
      <div className="st-bar">
        <PixelLogo id="claude" size={13} color={props.profile.color || undefined} />
        <span className="dim small">Structured · Claude Code</span>
        <span className="grow" />
        <div className="seg small-seg">
          {MODES.map(([id, label, tip]) => (
            <button
              key={id}
              className={mode === id ? "on" : ""}
              title={tip}
              onClick={async () => {
                setMode(id);
                await api.structuredMode(chat.id, id).catch((e) => props.onError(String(e)));
              }}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
      <div
        className="m-scroll"
        ref={scroller}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
      >
        <div className="m-col">
          {items.length === 0 && (
            <div className="m-empty">
              <div>{chat.title}</div>
              <div className="dim">Claude Code as a chat — tool calls, diffs and approvals inline.</div>
            </div>
          )}
          {items.map((it, i) =>
            it.k === "you" ? (
              <div key={i} className="m-msg user"><div className="m-who">you</div><div className="m-body"><Body text={it.text} /></div></div>
            ) : it.k === "text" ? (
              <div key={i} className="m-msg assistant"><div className="m-body"><Body text={it.text} /></div></div>
            ) : it.k === "tool" ? (
              <ToolCard key={i} tool={it.tool} />
            ) : it.k === "ask" ? (
              <div key={i} className={"st-ask" + (it.answered ? " done" : "")}>
                <div className="st-ask-t">
                  <span className="s-waiting">◍</span> {it.name}: <code>{summary(it.input) || it.description}</code>
                </div>
                {it.answered ? (
                  <div className="dim small">{it.allowed ? "Allowed" : "Denied"}</div>
                ) : (
                  <div className="st-ask-b">
                    <button className="ap-b yes" onClick={() => answer(it, true)}>Allow</button>
                    {Array.isArray(it.suggestions) && it.suggestions.length > 0 && (
                      <button className="ap-b" title="Allow and don't ask again for this" onClick={() => answer(it, true, true)}>Always</button>
                    )}
                    <button className="ap-b" onClick={() => answer(it, false)}>Deny</button>
                  </div>
                )}
              </div>
            ) : (
              <div key={i} className={"st-done" + (it.error ? " err" : "")}>
                {it.error ? "stopped with an error" : "done"}
                {it.ms != null && ` · ${(it.ms / 1000).toFixed(1)}s`}
              </div>
            ),
          )}
          {props.working && <div className="m-think dim small st-working">working…</div>}
        </div>
      </div>
      <div className="m-input">
        <textarea
          rows={Math.min(8, Math.max(1, draft.split("\n").length))}
          value={draft}
          placeholder="Ask Claude Code…"
          spellCheck={false}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              send();
            }
          }}
        />
        {props.working ? (
          <button className="btn" onClick={() => api.structuredStop(chat.id)}>Stop</button>
        ) : (
          <button className="btn primary" disabled={!draft.trim()} onClick={send}>Send <kbd>↵</kbd></button>
        )}
      </div>
    </div>
    </CwdCtx.Provider>
  );
}
