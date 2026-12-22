import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { api, type Chat, type ModelInfo, type Profile } from "./api";
import { PixelLogo } from "./Logo";
import { InterfaceStudio } from "./InterfaceStudio";
import { usePage } from "./usePage";
import { ACCOUNT, HEADLESS, type Pick } from "./designUi";

type Variant = { id: string; provider: string; model: string; svg: string; error: string | null; busy?: boolean };
type Brand = { name: string; colors: string[]; fonts: string[]; voice: string; logo: string | null };
const FONTS = ["system-ui, sans-serif", "Georgia, serif", "ui-monospace, monospace", "'Helvetica Neue', Arial, sans-serif", "'Avenir Next', sans-serif"];
const KINDS: [string, string][] = [["logo", "Logo"], ["icon", "App icon"], ["hero", "Landing hero"], ["card", "Social card"]];
const NAMES: Record<string, string> = { openrouter: "OpenRouter", openai: "OpenAI", anthropic: "Anthropic", google: "Google", groq: "Groq", custom: "Your endpoint", ollama: "Ollama" };
/** Good first picks per provider, used when they're in the list. */
const PREFER = ["anthropic/claude-sonnet", "openai/gpt-5", "google/gemini-2.5-pro", "claude-sonnet", "gpt-5", "gemini-2.5-pro", "x-ai/grok", "deepseek/deepseek-chat", "qwen/qwen3-coder"];

/** What was made and saved, kept while Corral is open so closing the studio loses nothing. */
type Saved = { path: string; folder: string };
const kept: { out: Variant[]; stars: Set<string>; saved: Record<string, Saved>; brief: string; kind: string; tell: ((id: string, x: Partial<Variant>) => void) | null } = { out: [], stars: new Set(), saved: {}, brief: "", kind: "logo", tell: null };
const patch = (l: Variant[], id: string, x: Partial<Variant>) => l.map((o) => (o.id === id ? { ...o, ...x, busy: false } : o));
const finish = (id: string, x: Partial<Variant>) => { kept.out = patch(kept.out, id, x); kept.tell?.(id, x); };

const src = (svg: string) => "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg);

/** Models to offer on an account; the agent's own default comes first. */
const ACCOUNT_MODELS: Record<string, string[]> = { claude: ["opus", "sonnet", "haiku"] };

export function DesignStudio(props: { folders: string[]; profiles: Profile[]; chats: Chat[]; chat: Chat | null; covered: boolean; openChat: (id: string) => void; say: (m: string) => void; onClose: () => void }) {
  const accounts = useMemo(() => props.profiles.filter((p) => HEADLESS.includes(p.agent)), [props.profiles]);
  const page = useRef<HTMLDivElement>(null);
  usePage(page);
  const [tab, setTab] = useState<"ui" | "graphics">("ui");
  const [ready, setReady] = useState<string[]>([]);
  const [models, setModels] = useState<Record<string, ModelInfo[]>>({});
  const [picks, setPicks] = useState<Pick[]>([]);
  const [brief, setBrief] = useState(kept.brief);
  const [kind, setKind] = useState(kept.kind);
  const [tries, setTries] = useState(2);
  const [out, setOut] = useState<Variant[]>(kept.out);
  const [stars, setStars] = useState<Set<string>>(kept.stars);
  const [folder, setFolder] = useState(props.chat && props.folders.includes(props.chat.origin ?? props.chat.cwd) ? props.chat.origin ?? props.chat.cwd : props.folders[0] ?? "");
  const [big, setBig] = useState<string | null>(null);
  const [brand, setBrand] = useState<Brand | null>(null);
  const [useBrand, setUseBrand] = useState(true);
  const [saved, setSaved] = useState(kept.saved);
  // A slow answer for another project, or an older save, must not replace what's on screen.
  const at = useRef(folder);
  at.current = folder;
  const saves = useRef(0);
  useEffect(() => {
    setBrand(null);
    if (folder) invoke<Brand>("brand_get", { folder }).then((b) => { if (at.current === folder) setBrand(b); }).catch(() => {});
  }, [folder]);
  const saveBrand = async (b: Brand) => {
    const n = ++saves.current;
    setBrand(b);
    try { const r = await invoke<Brand>("brand_set", { folder, brand: b }); if (at.current === folder && n === saves.current) setBrand(r); } catch (e) { props.say(String(e)); }
  };
  const inDesign = (s: Saved) => s.path.split("/design/").pop() ?? null;
  // The project it was saved in, which may not be the one picked now.
  const setLogo = async (s: Saved) => {
    try {
      const b = s.folder === folder && brand ? brand : await invoke<Brand>("brand_get", { folder: s.folder });
      const r = await invoke<Brand>("brand_set", { folder: s.folder, brand: { ...b, logo: inDesign(s) } });
      if (at.current === s.folder) setBrand(r);
      props.say(`Logo set for ${s.folder.split("/").filter(Boolean).pop()}`);
    } catch (e) { props.say(String(e)); }
  };
  const hasBrand = !!brand && (!!brand.name || brand.colors.length > 0 || !!brand.voice);

  // The account you're already working with designs by default. Models with a key are extra.
  useEffect(() => {
    const mine = accounts.find((p) => p.id === props.chat?.profileId) ?? accounts[0];
    if (mine) setPicks([{ provider: ACCOUNT + mine.id, model: "" }]);
    api.providers().then(async (st) => {
      const r = Object.keys(NAMES).filter((p) => st[p]);
      setReady(r);
      const all: Record<string, ModelInfo[]> = {};
      await Promise.all(r.map(async (p) => { all[p] = await api.models(p).catch(() => []); }));
      setModels(all);
      if (mine) return;
      for (const pref of PREFER) for (const p of r) {
        const m = all[p]?.find((x) => x.id.startsWith(pref));
        if (m) return setPicks([{ provider: p, model: m.id }]);
      }
      if (r[0] && all[r[0]]?.[0]) setPicks([{ provider: r[0], model: all[r[0]][0].id }]);
    }).catch((e) => props.say(String(e)));
  }, []);
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Escape" && !props.covered && !document.querySelector(".cs-over")) { e.preventDefault(); big != null ? setBig(null) : props.onClose(); } };
    window.addEventListener("keydown", k, true);
    return () => window.removeEventListener("keydown", k, true);
  }, [big, props]);

  const runs = useMemo(() => picks.flatMap((p) => Array.from({ length: tries }, () => [p.provider, p.model] as [string, string])), [picks, tries]);
  const busy = out.some((v) => v.busy);
  const stop = () => { for (const v of out) if (v.busy) invoke("design_stop", { job: v.id }).catch(() => {}); };
  useEffect(() => { kept.out = out; kept.stars = stars; kept.saved = saved; kept.brief = brief; kept.kind = kind; }, [out, stars, saved, brief, kind]);
  // Closing the studio doesn't stop designs being made: they're here when it opens again.
  useEffect(() => { kept.tell = (id, x) => setOut((l) => patch(l, id, x)); return () => { kept.tell = null; }; }, []);
  const go = (moreLike: string | null) => {
    if (!brief.trim() || !runs.length || busy) return;
    const made: Variant[] = runs.slice(0, 8).map(([provider, model]) => ({ id: Math.random().toString(36).slice(2), provider, model, svg: "", error: null, busy: true }));
    kept.out = moreLike ? [...made, ...out] : made;
    setOut(kept.out);
    if (!moreLike) { setStars(new Set()); setSaved({}); }
    made.forEach((v, n) => {
      const done = (x: Partial<Variant>) => { finish(v.id, x); if (!kept.tell && !kept.out.some((o) => o.busy)) props.say("Your designs are ready in the Design studio."); };
      invoke<Variant>("design_svg", { job: v.id, provider: v.provider, model: v.model, brief, kind, n, moreLike, folder: useBrand && hasBrand ? folder : null })
        .then((x) => done({ svg: x.svg, error: x.error }), (e) => done({ error: String(e) }));
    });
  };
  const label = (p: { provider: string; model: string }) => {
    const a = accounts.find((x) => ACCOUNT + x.id === p.provider);
    return a ? a.name + (p.model ? ` · ${p.model}` : "") : p.model.split("/").pop() || p.provider;
  };
  const logo = (p: Pick) => accounts.find((x) => ACCOUNT + x.id === p.provider)?.agent ?? (p.provider === "openrouter" ? p.model.split("/")[0].replace("x-ai", "grok").replace("google", "gemini").replace("anthropic", "claude").replace("meta-llama", "meta") : p.provider);
  const picker = (
    <div className="ds-picks">
      {picks.map((p, i) => (
        <span className="ds-pick" key={i}>
          <PixelLogo id={logo(p)} size={12} />
          {label(p)}
          <button aria-label={`Remove ${label(p)}`} onClick={() => setPicks(picks.filter((_, j) => j !== i))}>×</button>
        </span>
      ))}
      <select aria-label="Add a designer" value="" onChange={(e) => { const [pv, ...m] = e.target.value.split("|"); if (pv) setPicks([...picks, { provider: pv, model: m.join("|") }]); }}>
        <option value="">+ add another</option>
        {accounts.map((a) => (
          <optgroup key={a.id} label={a.name}>
            <option value={`${ACCOUNT}${a.id}|`}>{a.name} · default model</option>
            {(ACCOUNT_MODELS[a.agent] ?? []).map((m) => <option key={m} value={`${ACCOUNT}${a.id}|${m}`}>{a.name} · {m}</option>)}
          </optgroup>
        ))}
        {ready.map((p) => (
          <optgroup key={p} label={NAMES[p]}>
            {(models[p] ?? []).slice(0, 200).map((m) => <option key={m.id} value={`${p}|${m.id}`}>{m.name}{m.free ? " · free" : ""}</option>)}
          </optgroup>
        ))}
      </select>
    </div>
  );
  const save = async (i: string) => {
    const v = out.find((x) => x.id === i);
    if (!v) return;
    if (!folder) return props.say("Pick a project folder to save into.");
    try { const p = await invoke<string>("design_save", { folder, name: `${kind}-${brief.split(/\s+/).slice(0, 3).join("-")}`, svg: v.svg }); setSaved((s) => ({ ...s, [i]: { path: p, folder } })); props.say(`Saved ${p}`); }
    catch (e) { props.say(String(e)); }
  };

  const addAccount = () => window.dispatchEvent(new CustomEvent("corral-settings", { detail: "Accounts" }));
  const bigV = out.find((v) => v.id === big);
  return (
    <div className="ag-page ds-page" ref={page} role="dialog" aria-modal="true" aria-label="Design studio">
      <header className="ag-top" data-tauri-drag-region>
        <div><b>Design studio</b></div>
        <div className="seg" role="group" aria-label="What to design"><button aria-pressed={tab === "ui"} className={tab === "ui" ? "on" : ""} onClick={() => setTab("ui")}>Interface</button><button aria-pressed={tab === "graphics"} className={tab === "graphics" ? "on" : ""} onClick={() => setTab("graphics")}>Logos and graphics</button></div>
        {props.folders.length > 0 && <select className="ds-proj" aria-label="Project" value={folder} onChange={(e) => setFolder(e.target.value)}>{props.folders.map((f) => <option key={f} value={f} title={f}>{f.split("/").filter(Boolean).slice(-2).join("/")}</option>)}</select>}
        <div className="grow" data-tauri-drag-region />
        <button className="btn" onClick={props.onClose}>Close <kbd>esc</kbd></button>
      </header>
      <InterfaceStudio hidden={tab !== "ui"} covered={props.covered} picks={picks} label={label} picker={picker} chats={props.chats} profiles={props.profiles} chat={props.chat} folder={folder} brand={useBrand && hasBrand} say={props.say} openChat={props.openChat} signedIn={ready.length > 0 || accounts.length > 0} addAccount={addAccount} />
      {tab === "graphics" && <div className="cs">
        <section className="cs-main"><div className="cs-stage">
          {out.length > 0 ? <div className="ds-pad">
            <div className="ds-grid">
              {out.map((v) => { const i = v.id; return (
                <div className={"ds-card" + (stars.has(i) ? " starred" : "")} key={i}>
                  {v.busy ? <div className="ds-wait" /> : v.svg ? <button className="ds-look" aria-label={`Look closer at ${label(v)}`} onClick={() => setBig(i)}><img src={src(v.svg)} alt="" /></button> : <div className="ds-err">{v.error}</div>}
                  <div className="ds-foot">
                    <span className="dim small" title={v.model}>{label(v)}</span>
                    <div className="grow" />
                    {v.svg && <>
                      <button title="Star" aria-label={stars.has(i) ? "Remove star" : "Star"} aria-pressed={stars.has(i)} onClick={() => { const s = new Set(stars); s.has(i) ? s.delete(i) : s.add(i); setStars(s); }}>{stars.has(i) ? "★" : "☆"}</button>
                      <button title="More like this" disabled={busy} onClick={() => go(v.svg)}>More like this</button>
                      {!saved[i] ? <button title="Save into the project" onClick={() => save(i)}>Save</button> : <>
                        <button title="Use as the brand's logo" onClick={() => setLogo(saved[i])}>Set as logo</button>
                        <button title="Favicons, app icon and touch icon into design/icons" onClick={async () => { try { const f = await invoke<string[]>("design_export_icons", { folder: saved[i].folder, svg: inDesign(saved[i]) }); props.say(`Made ${f.length} icons in design/icons`); } catch (e) { props.say(String(e)); } }}>Export icons</button>
                      </>}
                    </>}
                  </div>
                </div>
              ); })}
            </div>
          </div> : <div className="cs-start"><b>Make a logo, icon or picture</b><p className="dim">Say what it's for on the right. Each designer makes a few, you keep the best as SVG in your project.</p>
            <div className="cs-chips">{["A calm logo for a small coffee roaster", "An app icon for a running tracker", "A landing hero for a budgeting app"].map((t) => <button key={t} className="btn" onClick={() => { setBrief(t); setKind(/icon/.test(t) ? "icon" : /hero/.test(t) ? "hero" : "logo"); }}>{t}</button>)}</div></div>}
        </div></section>
        <aside className="cs-side"><div className="cs-scroll">
          <label className="cs-h" htmlFor="ds-brief">What's it for?</label>
          <textarea id="ds-brief" rows={3} autoFocus value={brief} onChange={(e) => setBrief(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) go(null); }}
            placeholder="e.g. a calm logo for Lumen, a small coffee roaster in Helsinki, warm and modern" />
          <div className="cs-sec"><div className="cs-h">Make a</div><div className="seg ds-kind" role="group" aria-label="What to make">{KINDS.map(([k, l]) => <button key={k} aria-pressed={kind === k} className={kind === k ? "on" : ""} onClick={() => setKind(k)}>{l}</button>)}</div></div>
          <div className="cs-sec"><div className="cs-h">Designed by</div>{ready.length > 0 || accounts.length > 0 ? picker : <div className="cs-none"><p className="small">Sign in to Claude, Codex or Copilot in Corral, or add a model key. Designs run on your own account.</p><button className="btn" onClick={addAccount}>Add an account</button></div>}</div>
          {brand && <div className="cs-sec"><div className="cs-h">Brand<label className="ds-use"><input type="checkbox" checked={useBrand} onChange={(e) => setUseBrand(e.target.checked)} /> Use it</label></div>
            {brand && (
              <div className="ds-brand">
                                <input aria-label="Brand name" className="ds-bn" value={brand.name} placeholder="Name" onChange={(e) => setBrand({ ...brand, name: e.target.value })} onBlur={() => saveBrand(brand)} />
                {brand.colors.map((c, i) => (
                  <span key={i} className="ds-sw">
                    <input type="color" aria-label={`Brand colour ${i + 1}`} value={c.length === 7 ? c : "#000000"} onChange={(e) => setBrand({ ...brand, colors: brand.colors.map((x, j) => (j === i ? e.target.value : x)) })} onBlur={() => saveBrand(brand)} />
                    <button aria-label="Remove this colour" title="Remove this colour" onClick={() => saveBrand({ ...brand, colors: brand.colors.filter((_, j) => j !== i) })}>×</button>
                  </span>
                ))}
                {brand.colors.length < 6 && <button className="ds-add" title="Add a colour" onClick={() => saveBrand({ ...brand, colors: [...brand.colors, "#7c9cff"] })}>+ colour</button>}
                <select aria-label="Brand font" value={brand.fonts[0] ?? ""} onChange={(e) => saveBrand({ ...brand, fonts: e.target.value ? [e.target.value] : [] })}>
                  <option value="">Any font</option>{FONTS.map((f) => <option key={f} value={f}>{f.split(",")[0].replace(/'/g, "")}</option>)}
                </select>
                <input aria-label="How the brand feels" className="ds-bv" value={brand.voice} placeholder="Feel: calm, warm, modern" onChange={(e) => setBrand({ ...brand, voice: e.target.value })} onBlur={() => saveBrand(brand)} />
                {brand.logo && <span className="dim small">logo: {brand.logo}</span>}
                
              </div>
            )}
          </div>}
          </div>
          <div className="cs-go">
            <div className="seg" role="group" aria-label="Tries from each designer">{[1, 2, 3].map((n) => <button key={n} title={`${n} from each designer`} aria-pressed={tries === n} className={tries === n ? "on" : ""} onClick={() => setTries(n)}>{n}</button>)}</div>
            {busy ? <button className="btn primary" onClick={stop}>Stop</button> : <button className="btn primary" disabled={!brief.trim() || !runs.length} title={!runs.length ? "Pick who designs it first" : !brief.trim() ? "Say what it's for first" : undefined} onClick={() => go(null)}>Make {Math.max(1, Math.min(runs.length, 8))} <kbd>⌘↵</kbd></button>}
          </div>
        </aside>
      </div>}
      {bigV?.svg && (
        <div className="scrim" onMouseDown={() => setBig(null)}><img className="ds-big" src={src(bigV.svg)} alt="" /></div>
      )}
    </div>
  );
}
