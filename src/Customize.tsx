// The Customize window (⌘⇧,): looks, type, layout, sidebar and top bar, with a
// live mini preview. Every change applies instantly and is saved on this Mac.
import { useEffect, useRef, useState } from "react";
import { DEFAULT_PREFS, FONTS, PRESETS, SKINS, THEMES, TOP_SETS, themeFrom, topSet, useLivePrefs, type Prefs, type ThemeId, type UiFont } from "./prefs";

export type CustomizeTab = "looks" | "type" | "layout" | "sidebar" | "topbar" | "home";
const TABS: [CustomizeTab, string][] = [["looks", "Looks"], ["type", "Type"], ["layout", "Layout"], ["sidebar", "Sidebar"], ["topbar", "Top bar"], ["home", "Home"]];

export const SIDE_PARTS: [string, string, string?][] = [
  ["groupby", "Account / project switch"],
  ["pinned", "Pinned projects"],
  ["meta", "Folder and time on chats", "shown on hover"],
  ["brain", "Brain"],
  ["news", "Model news"],
  ["design", "Design studio"],
  ["agents", "Agents"],
  ["board", "Task board"],
  ["shortcuts", "Shortcut hints"],
];
export const TOP_PARTS: [string, string, string?][] = [
  ["activity", "Working now", "how many agents are running"],
  ["reset", "Next reset", "when a tight account gets room back"],
  ["inbox", "Inbox", "what needs you"],
  ["search", "Search"],
  ["rings", "Usage rings", "limits left per agent"],
];
export const CHAT_PARTS: [string, string, string?][] = [
  ["options", "Model and permissions"],
  ["changes", "Changes"],
  ["plan", "Plan progress", "the agent's own to-do list"],
  ["context", "Context meter", "always shown when nearly full"],
  ["branch", "Branch"],
  ["view", "Chat / terminal switch"],
  ["next", "Next steps", "Continue and Run tests, when the agent is idle"],
  ["auto", "Auto menu", "queue, schedules, move account"],
  ["undo", "Undo a turn"],
  ["split", "Add a pane"],
  ["cost", "Tokens and cost"],
  ["account", "Account name"],
  ["path", "Folder"],
  ["badges", "Model and CLAUDE.md badges"],
  ["turn", "Last turn's cost and cache", "a second row under the bar"],
];
export const HOME_PARTS: [string, string, string?][] = [
  ["tasks", "Left to do"],
  ["usage", "Usage", "limits per account"],
  ["recent", "Recent chats"],
  ["start", "Start", "one card per account"],
  ["tiles", "Big numbers", "needs you, working, turns"],
  ["activity", "Last 14 days"],
  ["tokens", "Token history"],
  ["web", "Web chats"],
];

const LOOK_KEYS: (keyof Prefs)[] = ["theme", "accent", "uiFont", "uiSize", "radius", "density", "sideSide", "sideStyle", "glass", "glassBlur", "glassClear", "sideHide", "sideTools", "topHide", "topQuiet", "homeHide", "statusLine", "skin", "icons", "smoothScroll", "customBg", "motion"];

type PartKey = "sideHide" | "topHide" | "homeHide";

const ACCENTS = ["#7c9cff", "#9bb4ff", "#b28cff", "#e07a9a", "#d97757", "#f2b56b", "#6fcf97", "#10a37f", "#6cc7d9", "#e7e7ea"];

export function Customize({ onClose, start = "looks" }: { onClose: () => void; start?: CustomizeTab }) {
  const [p, set] = useLivePrefs();
  const [tab, setTab] = useState<CustomizeTab>(start);
  const box = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  const flip = (key: PartKey, id: string) =>
    set({ [key]: p[key].includes(id) ? p[key].filter((x) => x !== id) : [...p[key], id] } as Partial<Prefs>);

  useEffect(() => {
    const back = document.activeElement as HTMLElement | null;
    box.current?.focus();
    const k = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopImmediatePropagation();
        closeRef.current();
      } else if (e.key === "Tab" && box.current) {
        const f = [...box.current.querySelectorAll<HTMLElement>("button, input")].filter((x) => !x.hasAttribute("disabled"));
        if (!f.length) return;
        const [first, last] = [f[0], f[f.length - 1]];
        if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
        else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
      }
    };
    window.addEventListener("keydown", k, true);
    return () => { window.removeEventListener("keydown", k, true); back?.focus?.(); };
  }, []);

  const seg = <K extends keyof Prefs>(key: K, opts: [Prefs[K], string][]) => (
    <div className="seg">
      {opts.map(([v, label]) => (
        <button key={String(v)} className={p[key] === v ? "on" : ""} aria-pressed={p[key] === v} onClick={() => set({ [key]: v } as Partial<Prefs>)}>
          {label}
        </button>
      ))}
    </div>
  );
  const toggle = (on: boolean, change: () => void, label: string) => (
    <button className={"cz-toggle" + (on ? " on" : "")} role="switch" aria-checked={on} aria-label={label} onClick={change} />
  );
  const parts = (key: PartKey, list: [string, string, string?][]) =>
    list.map(([id, label, hint]) => (
      <div className="cz-row" key={id}>
        <span>
          {label}
          {hint && <small>{hint}</small>}
        </span>
        {toggle(!p[key].includes(id), () => flip(key, id), label)}
      </div>
    ));

  const themeIds = [...(Object.keys(THEMES) as Exclude<ThemeId, "custom">[]), "custom" as const];

  return (
    <div className="scrim cz-scrim" onMouseDown={onClose}>
      <div className="cz" ref={box} tabIndex={-1} role="dialog" aria-modal aria-label="Customize Corral" onMouseDown={(e) => e.stopPropagation()}>
        <nav className="cz-nav">
          <h3>Customize</h3>
          {TABS.map(([id, label]) => (
            <button key={id} className={tab === id ? "on" : ""} aria-current={tab === id ? "page" : undefined} onClick={() => setTab(id)}>
              {label}
            </button>
          ))}
          <span className="grow" />
          <button onClick={() => set(LOOK_KEYS.reduce((o, k) => ({ ...o, [k]: DEFAULT_PREFS[k] }), {} as Partial<Prefs>))}>Reset look</button>
          <button onClick={onClose}>
            Done <kbd>esc</kbd>
          </button>
        </nav>

        <div className="cz-body">
          {tab === "looks" && (
            <>
              <h4>Style</h4>
              <div className="cz-grid">
                {SKINS.map((k) => (
                  <button key={k.id} className={"cz-card cz-skin sk-" + k.id + (p.skin === k.id ? " on" : "")} aria-pressed={p.skin === k.id} onClick={() => set(k.p)}>
                    <span className="cz-skin-pv" aria-hidden><i /><b /><b /></span>
                    <span>{k.label}</span>
                    <small>{k.hint}</small>
                  </button>
                ))}
              </div>
              {p.skin === "apple" && (
                <div className="cz-row" style={{ marginTop: 6 }}>
                  <span>Glass colour<small>dark glass, or light glass on white</small></span>
                  {seg("theme", [["apple", "Black"], ["appleLight", "White"]])}
                </div>
              )}
              {p.skin === "nokia" && (
                <div className="cz-acts" style={{ marginTop: 10 }}>
                  <button className="btn primary" onClick={() => window.dispatchEvent(new Event("corral-snake"))}>Play Snake</button>
                </div>
              )}

              <h4>Presets</h4>
              <div className="cz-grid">
                {PRESETS.map((pr) => (
                  <button key={pr.id} className="cz-card" onClick={() => set(pr.p)}>
                    <span>{pr.label}</span>
                    <small>{pr.hint}</small>
                  </button>
                ))}
              </div>

              <h4>Theme</h4>
              <div className="cz-grid">
                {themeIds.map((id) => {
                  const th = id === "custom" ? themeFrom(p.customBg) : THEMES[id];
                  const t1 = ("t1" in th && th.t1) || "#e7e7ea";
                  return (
                    <button key={id} className={"cz-card" + (p.theme === id ? " on" : "")} aria-pressed={p.theme === id} onClick={() => set({ theme: id })}>
                      <span className="cz-sw" style={{ background: th.bg }}>
                        <i style={{ background: th.side, borderRight: `1px solid ${th.line}` }} />
                        <b>
                          <u style={{ background: p.accent, width: "70%" }} />
                          <u style={{ background: t1, opacity: 0.35, width: "90%" }} />
                          <u style={{ background: t1, opacity: 0.2, width: "55%" }} />
                        </b>
                      </span>
                      <span>{id === "custom" ? "Custom" : THEMES[id].label}</span>
                    </button>
                  );
                })}
              </div>
              {p.theme === "custom" && (
                <div className="cz-row">
                  <span>
                    Custom background<small>Corral builds the rest of the palette from it</small>
                  </span>
                  <input className="cz-color" type="color" value={p.customBg} onChange={(e) => set({ customBg: e.target.value })} aria-label="Custom background" />
                </div>
              )}

              <h4>Accent</h4>
              <div className="swatches">
                {ACCENTS.map((c) => (
                  <button key={c} className={"sw" + (p.accent === c ? " on" : "")} style={{ background: c }} aria-label={`Accent ${c}`} aria-pressed={p.accent === c} onClick={() => set({ accent: c })} />
                ))}
                <input className="cz-color" type="color" value={p.accent} onChange={(e) => set({ accent: e.target.value })} aria-label="Any accent colour" title="Any colour" />
              </div>

              <h4>Glass</h4>
              <div className="cz-row">
                <span>Frosted glass<small>top bar, menus, sidebar and this window</small></span>
                {toggle(p.glass, () => set({ glass: !p.glass }), "Frosted glass")}
              </div>
              <div className="cz-row">
                <span>Blur</span>
                <label className="cz-range">
                  <input type="range" min={0} max={50} step={2} value={p.glassBlur} onChange={(e) => set({ glassBlur: Number(e.target.value) })} aria-label="Glass blur" />
                  <output>{p.glassBlur}px</output>
                </label>
              </div>
              <div className="cz-row">
                <span>Clearness<small>how much shows through</small></span>
                <label className="cz-range">
                  <input type="range" min={0} max={80} step={5} value={p.glassClear} onChange={(e) => set({ glassClear: Number(e.target.value) })} aria-label="Glass clearness" />
                  <output>{p.glassClear}%</output>
                </label>
              </div>

              <h4>Feel</h4>
              <div className="cz-row">
                <span>Icons in the sidebar<small>Apple-style line icons</small></span>
                {toggle(p.icons, () => set({ icons: !p.icons }), "Sidebar icons")}
              </div>
              <div className="cz-row">
                <span>Smooth scrolling</span>
                {toggle(p.smoothScroll, () => set({ smoothScroll: !p.smoothScroll }), "Smooth scrolling")}
              </div>
              <div className="cz-row">
                <span>Animations</span>
                {toggle(p.motion, () => set({ motion: !p.motion }), "Animations")}
              </div>
            </>
          )}

          {tab === "type" && (
            <>
              <h4>Interface font</h4>
              <div className="cz-grid">
                {(Object.keys(FONTS) as UiFont[]).map((id) => (
                  <button key={id} className={"cz-card" + (p.uiFont === id ? " on" : "")} aria-pressed={p.uiFont === id} onClick={() => set({ uiFont: id })}>
                    <span className="cz-font" style={{ fontFamily: FONTS[id].stack }}>Aa</span>
                    <span style={{ fontFamily: FONTS[id].stack }}>{FONTS[id].label}</span>
                  </button>
                ))}
              </div>
              <div className="cz-row" style={{ marginTop: 10 }}>
                <span>Interface size</span>
                <label className="cz-range">
                  <input type="range" min={11} max={16} step={0.5} value={p.uiSize} onChange={(e) => set({ uiSize: Number(e.target.value) })} aria-label="Interface size" />
                  <output>{p.uiSize}px</output>
                </label>
              </div>

              <h4>Terminal</h4>
              <div className="cz-row">
                <span>Font</span>
                {seg("termFont", [["JetBrains Mono", "JetBrains"], ["SF Mono", "SF Mono"], ["Menlo", "Menlo"], ["Monaco", "Monaco"]])}
              </div>
              <div className="cz-row">
                <span>Text size</span>
                <label className="cz-range">
                  <input type="range" min={10} max={20} step={1} value={p.fontSize} onChange={(e) => set({ fontSize: Number(e.target.value) })} aria-label="Terminal text size" />
                  <output>{p.fontSize}px</output>
                </label>
              </div>
              <div className="cz-row">
                <span>Cursor</span>
                {seg("cursor", [["block", "Block"], ["bar", "Bar"], ["underline", "Underline"]])}
              </div>
            </>
          )}

          {tab === "layout" && (
            <>
              <h4>Sidebar</h4>
              <div className="cz-row">
                <span>Side</span>
                {seg("sideSide", [["left", "Left"], ["right", "Right"]])}
              </div>
              <div className="cz-row">
                <span>Style<small>solid panel, blended into the window, or a floating card</small></span>
                {seg("sideStyle", [["solid", "Solid"], ["blend", "Blend"], ["floating", "Floating"]])}
              </div>
              <h4>Window</h4>
              <div className="cz-row">
                <span>Status line<small>counts and shortcuts along the bottom</small></span>
                {toggle(p.statusLine, () => set({ statusLine: !p.statusLine }), "Status line")}
              </div>
              <h4>Shape</h4>
              <div className="cz-row">
                <span>Corners</span>
                {seg("radius", [["sharp", "Sharp"], ["soft", "Soft"], ["round", "Round"]])}
              </div>
              <div className="cz-row">
                <span>Density</span>
                {seg("density", [["compact", "Compact"], ["comfortable", "Comfortable"], ["spacious", "Spacious"]])}
              </div>
              <p className="dim small" style={{ marginTop: 14 }}>Drag the sidebar's edge to change its width; double-click the edge to reset it.</p>
            </>
          )}

          {tab === "sidebar" && (
            <>
              <h4>Tools at the bottom</h4>
              <div className="cz-row">
                <span>Show as<small>a row of icons leaves more room for chats</small></span>
                {seg("sideTools", [["list", "List"], ["icons", "Icons"]])}
              </div>
              <h4>Show in the sidebar</h4>
              {parts("sideHide", SIDE_PARTS)}
              <p className="dim small" style={{ marginTop: 10 }}>New chat and Settings always stay. Everything you hide is still in ⌘K.</p>
            </>
          )}

          {tab === "topbar" && (
            <>
              <h4>How much it shows</h4>
              <div className="cz-grid">
                {TOP_SETS.map((s) => (
                  <button key={s.id} className={"cz-card" + (topSet(p) === s.id ? " on" : "")} aria-pressed={topSet(p) === s.id} onClick={() => set(s.p)}>
                    <span className="cz-bar" aria-hidden>
                      <u />
                      <em />
                      {(s.id === "all" ? [18, 12, 22, 9, 9, 9, 9] : s.id === "simple" ? [18, 9, 9] : []).map((w, i) => <i key={i} style={{ width: w }} />)}
                    </span>
                    <span>{s.label}</span>
                    <small>{s.hint}</small>
                  </button>
                ))}
              </div>
              <p className="dim small" style={{ marginTop: 10 }}>What you hide stays in the bar's … menu and in ⌘K. Right-click the bar to switch any time.</p>
              <h4>Everywhere</h4>
              <div className="cz-row">
                <span>Only when it matters<small>leaves out an empty inbox, an idle counter and a half-empty context meter</small></span>
                {toggle(p.topQuiet, () => set({ topQuiet: !p.topQuiet }), "Only when it matters")}
              </div>
              {parts("topHide", TOP_PARTS)}
              <h4>In a chat</h4>
              {parts("topHide", CHAT_PARTS)}
            </>
          )}

          {tab === "home" && (
            <>
              <h4>Show on Home</h4>
              {parts("homeHide", HOME_PARTS)}
              <p className="dim small" style={{ marginTop: 10 }}>Chats that need you always show.</p>
            </>
          )}
        </div>

        <aside className="cz-pv" aria-hidden>
          <span>Preview</span>
          <Mini p={p} />
          <p>Changes apply to the whole app as you make them.</p>
        </aside>
      </div>
    </div>
  );
}

function Mini({ p }: { p: Prefs }) {
  const hide = (id: string) => p.sideHide.includes(id);
  const top = (id: string) => !p.topHide.includes(id);
  return (
    <div className={`cz-mini ${p.sideSide === "right" ? "right" : ""} ${p.sideStyle}`}>
      <div className="cz-mside">
        {!hide("pinned") && <em>Pinned</em>}
        {!hide("pinned") && <div>corral</div>}
        <em>Work</em>
        <div className="on">Fix login redirect</div>
        <div>Add dark mode</div>
        <em>Personal</em>
        <div>Portfolio copy</div>
        <div className="sp" />
        {p.sideTools === "icons" ? (
          <div className="ic">{["brain", "news", "design", "agents", "board"].filter((x) => !hide(x)).map((x) => <i key={x} />)}<i /></div>
        ) : (
          <>
            {!hide("agents") && <div>Agents</div>}
            {!hide("brain") && <div>Brain</div>}
            <div>Settings</div>
          </>
        )}
      </div>
      <div className="cz-mmain">
        <div className="cz-mbar">
          <span>Fix login redirect</span>
          {top("options") && <s className="q">Opus</s>}
          {top("auto") && <s className="q">Auto</s>}
          {top("changes") && <i />}
          {top("split") && <i />}
          {top("activity") && <s>2</s>}
          {top("inbox") && <i />}
          {top("search") && <i />}
          {top("rings") && <i className="g" />}
        </div>
        <div className="cz-mchat">
          <p className="you">Fix the login redirect</p>
          <p>
            <b>Claude</b> Found it in <b>auth.ts</b>: the callback drops the return path. Patched and tested.
          </p>
        </div>
      </div>
    </div>
  );
}
