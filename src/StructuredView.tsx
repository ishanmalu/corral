import { createContext, memo, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { openLink, openPageFile } from "./made";
import { isPage, parseLinks } from "./links";
import { listen } from "@tauri-apps/api/event";
import { api, type Chat, type Profile } from "./api";
import { askText } from "./approval";
import { MODES } from "./chatOptions";
import { PixelLogo } from "./Logo";
import { Markdown } from "./Markdown";
import { alreadyIn, isPiece, reader, type Ask, type Ev, type Item, type Tool } from "./stream";
import { useKept } from "./useKept";

/** One line that says what a tool call does. */
function summary(input: Ev): string {
  return input.command ?? input.file_path ?? input.path ?? input.pattern ?? input.url ?? input.query ?? input.description ?? "";
}

/** The chat's folder, so a path in a reply opens the right file. */
const CwdCtx = createContext("");
/** The chat's Claude account, so artifact links open signed in as it. */
const ClaudeCtx = createContext<{ chat: string; account?: { id: string; agent: string } }>({ chat: "" });
const SayCtx = createContext<(m: string) => void>(() => {});
function Linked({ text }: { text: string }) {
  const cwd = useContext(CwdCtx);
  const claude = useContext(ClaudeCtx);
  const say = useContext(SayCtx);
  const links = parseLinks(text);
  if (!links.length) return <>{text}</>;
  const out: React.ReactNode[] = [];
  let at = 0;
  links.forEach((l, i) => {
    if (l.start > at) out.push(text.slice(at, l.start));
    const t = text.slice(l.start, l.end);
    out.push(
      <a key={i} className="st-link" href={l.url ?? "#"} title={l.url ? l.url : l.path && isPage(l.path, l.line) ? "Open it here · ⌥ for your editor" : "Open in your editor"}
        onClick={(e) => {
          e.preventDefault(); e.stopPropagation();
          if (l.url) openLink(l.url, claude.account, claude.chat).catch((x) => say(String(x)));
          else if (l.path && isPage(l.path, l.line) && !e.altKey) openPageFile(claude.chat, l.path).catch((x) => say(String(x)));
          else if (l.path) api.openFile(cwd, l.path, l.line, l.col).catch((x) => say(String(x)));
        }}>{t}</a>,
    );
    at = l.end;
  });
  if (at < text.length) out.push(text.slice(at));
  return <>{out}</>;
}

const Body = memo(function Body({ text }: { text: string }) { return <Markdown text={text} As={Linked} />; });

const ToolCard = memo(function ToolCard({ tool }: { tool: Tool }) {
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
});

// Claude Code as a chat: messages, tool calls you can open, approvals inline.
export function StructuredView(props: { chat: Chat; profile: Profile; working: boolean; onError: (m: string) => void; onChanged: () => void }) {
  const { chat } = props;
  const [items, setItems] = useState<Item[]>([]);
  const [draft, setDraft] = useKept("chat:" + chat.id, "");
  const [mode, setMode] = useState(chat.mode ?? "acceptEdits");
  useEffect(() => setMode(chat.mode ?? "acceptEdits"), [chat.mode]); // the header can change it too
  const scroller = useRef<HTMLDivElement>(null);
  const stick = useRef(true);

  useEffect(() => {
    let alive = true;
    let early: string[] | null = [];
    let frame = 0;
    const log = reader();
    let had: ((line: string) => boolean) | null = null;
    const take = (l: string) => { if (had && !isPiece(l) && had(l)) log.drop(); else log.add([l]); };
    const draw = () => { frame ||= requestAnimationFrame(() => { frame = 0; if (alive) setItems(log.items()); }); };
    const un = listen<{ id: string; text: string }>("chat-stream", (e) => {
      if (e.payload.id !== chat.id) return;
      if (early) early.push(e.payload.text);
      else { take(e.payload.text); draw(); }
    });
    // Listen first, then read what came before: nothing falls in between, and nothing shows twice.
    un.then(() => api.structuredHistory(chat.id)).catch((e) => { props.onError(`Couldn't read this chat: ${e}`); return []; }).then((h) => {
      if (!alive) return;
      log.add(h);
      had = alreadyIn(h);
      early?.forEach(take);
      early = null;
      window.setTimeout(() => { had = null; }, 1500); // anything later is new, even if you say the same thing twice
      setItems(log.items());
    });
    return () => {
      alive = false;
      cancelAnimationFrame(frame);
      un.then((f) => f());
    };
  }, [chat.id]);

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
      setDraft((d) => (d.trim() ? `${text}\n\n${d}` : text)); // anything typed since stays
      props.onError(String(e));
    }
  };

  const answer = (a: Ask, allow: boolean, always = false) =>
    api.structuredAnswer(chat.id, a.requestId, allow, a.input, always ? a.suggestions ?? null : null).catch((e) => props.onError(String(e)));

  const { id: account, agent } = props.profile;
  const link = useMemo(() => ({ chat: chat.id, account: { id: account, agent } }), [chat.id, account, agent]);
  return (
    <SayCtx.Provider value={props.onError}><CwdCtx.Provider value={chat.cwd}><ClaudeCtx.Provider value={link}>
    <div className="mchat st">
      <div className="st-bar">
        <PixelLogo id="claude" size={13} color={props.profile.color || undefined} />
        <span className="dim small">Chat view · Claude Code</span>
        <span className="grow" />
        <div className="seg small-seg">
          {MODES.map(([id, label, tip]) => (
            <button
              key={id}
              className={mode === id ? "on" : ""}
              title={tip}
              onClick={async () => {
                setMode(id);
                await api.structuredMode(chat.id, id).then(props.onChanged).catch((e) => { setMode(chat.mode ?? "acceptEdits"); props.onError(String(e)); });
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
                  <span className="s-waiting">◍</span> {it.name}: <code>{askText(it.input, it.description) || "doesn't say what it's for"}</code>
                </div>
                {it.answered ? (
                  <div className="dim small">{it.allowed ? "Allowed" : "Denied"}</div>
                ) : (
                  <div className="st-ask-b">
                    {askText(it.input, it.description) && <button className="ap-b yes" onClick={() => answer(it, true)}>Allow</button>}
                    {askText(it.input, it.description) && Array.isArray(it.suggestions) && it.suggestions.length > 0 && (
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
          data-draft={"chat:" + chat.id}
          aria-label="Message Claude Code"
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
    </ClaudeCtx.Provider></CwdCtx.Provider></SayCtx.Provider>
  );
}
