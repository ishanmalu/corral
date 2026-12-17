import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, type Chat, type Msg, type Profile } from "./api";

// Plain text with ``` fenced code and `inline code`. React escapes everything,
// so model output can never inject markup.
function Body({ text }: { text: string }) {
  const parts = text.split(/```/);
  return (
    <>
      {parts.map((p, i) => {
        if (i % 2 === 1) {
          const nl = p.indexOf("\n");
          const lang = nl > 0 ? p.slice(0, nl).trim() : "";
          const code = nl >= 0 ? p.slice(nl + 1) : p;
          return (
            <pre key={i} className="m-code" data-lang={lang || undefined}>
              <code>{code.replace(/\n$/, "")}</code>
            </pre>
          );
        }
        return (
          <span key={i} className="m-text">
            {p.split(/(`[^`\n]+`)/).map((s, j) =>
              s.length > 2 && s.startsWith("`") && s.endsWith("`") ? <code key={j}>{s.slice(1, -1)}</code> : s,
            )}
          </span>
        );
      })}
    </>
  );
}

export function ChatView(props: {
  chat: Chat;
  profile: Profile;
  streaming: boolean;
  live: string;
  revision: number;
  onError: (m: string) => void;
}) {
  const { chat, streaming, live } = props;
  const [msgs, setMsgs] = useState<Msg[]>([]);
  const [draft, setDraft] = useState("");
  const [pending, setPending] = useState<Msg | null>(null);
  const [images, setImages] = useState<string[]>([]);

  // Paste or drop images: read them as data URIs (max 4, 5 MB each).
  const addFiles = (files: FileList | File[]) => {
    for (const f of Array.from(files)) {
      if (!f.type.startsWith("image/")) continue;
      if (f.size > 5 * 1024 * 1024) {
        props.onError(`${f.name || "Image"} is over 5 MB`);
        continue;
      }
      const r = new FileReader();
      r.onload = () => setImages((im) => (im.length >= 4 ? im : [...im, String(r.result)]));
      r.readAsDataURL(f);
    }
  };
  const scroller = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const stick = useRef(true);

  useEffect(() => {
    let alive = true;
    api.history(chat.id).then((m) => {
      if (!alive) return;
      setMsgs(m);
      setPending(null);
    });
    return () => {
      alive = false;
    };
  }, [chat.id, props.revision]);

  useEffect(() => input.current?.focus(), [chat.id]);

  // Follow the reply as it streams, unless you've scrolled up to read.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [msgs, live, pending]);

  const send = async () => {
    const text = draft.trim();
    if ((!text && images.length === 0) || streaming) return;
    const imgs = images;
    setDraft("");
    setImages([]);
    setPending({ role: "user", content: text, images: imgs });
    stick.current = true;
    try {
      await api.send(chat.id, text, imgs);
    } catch (e) {
      setPending(null);
      setDraft(text);
      setImages(imgs);
      props.onError(String(e));
    }
  };

  const shown: Msg[] = pending ? [...msgs, pending] : msgs;
  const model = chat.model ?? "";
  const short = model.split("/").pop() ?? model;
  const free = model.endsWith(":free") || props.profile.provider === "ollama";

  return (
    <div className="mchat">
      <div
        className="m-scroll"
        ref={scroller}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
      >
        <div className="m-col">
          {shown.length === 0 && !streaming && (
            <div className="m-empty">
              <div>{model}</div>
              <div className="dim">
                {props.profile.provider === "ollama" ? "Runs locally on this Mac" : "Via OpenRouter"}
                {free ? " · free" : ""}
              </div>
            </div>
          )}
          {shown.map((m, i) => (
            <div key={i} className={"m-msg " + m.role}>
              <div className="m-who">{m.role === "user" ? "you" : short}</div>
              <div className="m-body">
                {m.images && m.images.length > 0 && (
                  <div className="m-imgs">{m.images.map((src, j) => <img key={j} src={src} alt="" />)}</div>
                )}
                <Body text={m.content} />
              </div>
            </div>
          ))}
          {streaming && (
            <div className="m-msg assistant">
              <div className="m-who">{short}</div>
              <div className="m-body">{live ? <Body text={live} /> : <span className="dim m-think">thinking…</span>}</div>
            </div>
          )}
        </div>
      </div>
      {images.length > 0 && (
        <div className="m-attach">
          {images.map((src, i) => (
            <span key={i} className="m-thumb">
              <img src={src} alt="" />
              <button title="Remove" onClick={() => setImages((im) => im.filter((_, j) => j !== i))}>×</button>
            </span>
          ))}
        </div>
      )}
      <div
        className="m-input"
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          e.preventDefault();
          addFiles(e.dataTransfer.files);
        }}
      >
        <textarea
          onPaste={(e) => {
            const files = Array.from(e.clipboardData.items).filter((it) => it.kind === "file").map((it) => it.getAsFile()).filter(Boolean) as File[];
            if (files.length) {
              e.preventDefault();
              addFiles(files);
            }
          }}
          ref={input}
          rows={Math.min(8, Math.max(1, draft.split("\n").length))}
          value={draft}
          placeholder={`Message ${short}… (paste or drop images)`}
          spellCheck={false}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              send();
            } else if (e.key === "Escape" && streaming) {
              e.preventDefault();
              api.cancel(chat.id);
            }
          }}
        />
        {streaming ? (
          <button className="btn" onClick={() => api.cancel(chat.id)}>
            Stop <kbd>esc</kbd>
          </button>
        ) : (
          <button className="btn primary" disabled={!draft.trim() && images.length === 0} onClick={send}>
            Send <kbd>↵</kbd>
          </button>
        )}
      </div>
    </div>
  );
}
