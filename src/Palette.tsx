import { useEffect, useMemo, useRef, useState } from "react";

export interface PaletteItem {
  id: string;
  label: string;
  hint?: string;
  color?: string;
  disabled?: boolean;
  /** Shown instead of the hint after a first Enter or click; the second one runs it. */
  confirm?: string;
  run: (alt: boolean, shift?: boolean) => void;
}

// Lower score = better; -1 = no match. Start of the name beats start of a word beats anywhere; letters in order last.
function score(q: string, s: string): number {
  if (!q) return 0;
  const a = q.toLowerCase().trim();
  const b = s.toLowerCase();
  if (!a) return 0;
  if (b.startsWith(a)) return 0;
  const word = b.search(new RegExp("[\\s/_.\\-]" + a.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")));
  if (word >= 0) return 10 + word;
  const direct = b.indexOf(a);
  if (direct >= 0) return 40 + direct;
  let i = 0;
  let gaps = 0;
  for (let j = 0; j < b.length && i < a.length; j++) {
    if (b[j] === a[i]) i++;
    else if (i > 0) gaps++;
  }
  // letters scattered across a long label are noise, not a match ("replay" in "weekly report · your last 7 days")
  return i === a.length && gaps <= a.length * 2 + 2 ? 100 + gaps : -1;
}

/** The name counts first; the grey hint only when the name doesn't match. */
function rank(q: string, it: PaletteItem): number {
  const l = score(q, it.label);
  if (l >= 0) return l;
  const h = it.hint ? score(q, it.hint) : -1;
  return h >= 0 && h < 100 ? 300 + h : -1;
}

export function Palette(props: {
  placeholder: string;
  title?: string;
  items: PaletteItem[];
  onClose: () => void;
  extra?: (q: string) => PaletteItem | null;
  footer?: string;
  /** Slower results (e.g. full-text search), fetched as you type. */
  more?: (q: string) => Promise<PaletteItem[]>;
  /** "/" commands: when this returns a list for the query, it replaces the rows. */
  slash?: (q: string) => PaletteItem[] | null;
}) {
  const [q, setQ] = useState("");
  const [sel, setSel] = useState(0);
  const [armed, setArmed] = useState<string | null>(null);
  const [found, setFound] = useState<PaletteItem[]>([]);
  useEffect(() => {
    if (!props.more || q.trim().length < 3) {
      setFound([]);
      return;
    }
    let alive = true;
    const t = window.setTimeout(() => {
      props.more!(q).then((r) => alive && setFound(r)).catch(() => {});
    }, 180);
    return () => {
      alive = false;
      clearTimeout(t);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [q]);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const shown = useMemo(() => {
    const sl = props.slash?.(q);
    if (sl) return sl;
    const ranked = props.items
      .map((it, i) => ({ it, s: rank(q, it), i }))
      .filter((x) => x.s >= 0)
      .sort((x, y) => x.s - y.s || x.i - y.i)
      .map((x) => x.it);
    const ex = props.extra?.(q);
    const seen = new Set(ranked.map((r) => r.id));
    const extraFound = found.filter((f) => !seen.has(f.id));
    return [...(ex ? [ex] : []), ...ranked, ...extraFound];
  }, [q, props.items, props.extra, found, props.slash]);

  useEffect(() => {
    input.current?.focus();
    // The window may not have been key when the palette opened.
    const refocus = () => input.current?.focus();
    window.addEventListener("focus", refocus);
    return () => window.removeEventListener("focus", refocus);
  }, []);
  // Back to the top only when what you typed changes, not each time the list refreshes under the mouse.
  useEffect(() => setSel(0), [q]);
  useEffect(() => setArmed(null), [q, sel]);
  useEffect(() => setSel((s) => Math.min(s, Math.max(0, shown.length - 1))), [shown.length]);
  // Keyboard moves scroll the list; the mouse never does, so hover can't chase the scroll.
  const byKey = useRef(false);
  useEffect(() => {
    if (!byKey.current) return;
    byKey.current = false;
    list.current?.querySelector(".pi.on")?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const run = (it?: PaletteItem, alt = false, shift = false) => {
    if (!it || it.disabled) return;
    if (it.confirm && armed !== it.id) return setArmed(it.id);
    setArmed(null);
    it.run(alt, shift);
  };

  return (
    <div className="scrim" onMouseDown={props.onClose}>
      <div className="palette" role="dialog" aria-modal="true" aria-label={props.title ?? "Search and commands"} onMouseDown={(e) => e.stopPropagation()}>
        {props.title && <div className="p-title">{props.title}</div>}
        <input
          ref={input}
          role="combobox"
          aria-label={props.placeholder}
          aria-expanded={shown.length > 0}
          aria-controls="p-list"
          aria-autocomplete="list"
          aria-activedescendant={shown[sel] ? `p-${sel}` : undefined}
          value={q}
          placeholder={props.placeholder}
          spellCheck={false}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") { e.preventDefault(); const n = Math.min(sel + 1, shown.length - 1); if (n !== sel) { byKey.current = true; setSel(n); } }
            else if (e.key === "ArrowUp") { e.preventDefault(); const n = Math.max(sel - 1, 0); if (n !== sel) { byKey.current = true; setSel(n); } }
            else if (e.key === "Enter") { e.preventDefault(); run(shown[sel], e.altKey, e.shiftKey); }
            else if (e.key === "Tab") e.preventDefault(); // the arrows move; Tab would leave for the page behind
            else if (e.key === "Escape") { e.preventDefault(); props.onClose(); }
          }}
        />
        <div className="p-list" id="p-list" role="listbox" ref={list}>
          {shown.length === 0 && q.trim() !== "" && <div className="p-empty" role="status">Nothing matches</div>}
          {shown.map((it, i) => (
            <div
              key={it.id}
              id={`p-${i}`}
              role="option"
              aria-selected={i === sel}
              aria-disabled={it.disabled || undefined}
              className={"pi" + (i === sel ? " on" : "") + (it.disabled ? " off" : "")}
              onMouseMove={() => i !== sel && setSel(i)}
              onMouseDown={(e) => e.preventDefault()}
              onClick={(e) => run(it, e.altKey, e.shiftKey)}
            >
              {it.color && <i className="dot" style={{ background: it.color }} />}
              <span className="pl">{it.label}</span>
              {armed === it.id ? <span className="ph warn" role="status">{it.confirm}</span> : it.hint && <span className="ph">{it.hint}</span>}
            </div>
          ))}
        </div>
        {props.footer && <div className="p-foot">{props.footer}</div>}
      </div>
    </div>
  );
}
