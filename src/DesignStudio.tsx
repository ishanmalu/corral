import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { api, type ModelInfo } from "./api";
import { PixelLogo } from "./Logo";

type Variant = { provider: string; model: string; svg: string; error: string | null };
type Pick = { provider: string; model: string };
type Brand = { name: string; colors: string[]; fonts: string[]; voice: string; logo: string | null };
const FONTS = ["system-ui, sans-serif", "Georgia, serif", "ui-monospace, monospace", "'Helvetica Neue', Arial, sans-serif", "'Avenir Next', sans-serif"];
const KINDS: [string, string][] = [["logo", "Logo"], ["icon", "App icon"], ["hero", "Landing hero"], ["card", "Social card"]];
const NAMES: Record<string, string> = { openrouter: "OpenRouter", openai: "OpenAI", anthropic: "Anthropic", google: "Google", groq: "Groq", custom: "Your endpoint", ollama: "Ollama" };
/** Good first picks per provider, used when they're in the list. */
const PREFER = ["anthropic/claude-sonnet", "openai/gpt-5", "google/gemini-2.5-pro", "claude-sonnet", "gpt-5", "gemini-2.5-pro", "x-ai/grok", "deepseek/deepseek-chat", "qwen/qwen3-coder"];

const src = (svg: string) => "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg);

export function DesignStudio(props: { folders: string[]; say: (m: string) => void; onClose: () => void }) {
  const [ready, setReady] = useState<string[]>([]);
  const [models, setModels] = useState<Record<string, ModelInfo[]>>({});
  const [picks, setPicks] = useState<Pick[]>([]);
  const [brief, setBrief] = useState("");
  const [kind, setKind] = useState("logo");
  const [tries, setTries] = useState(2);
  const [busy, setBusy] = useState(false);
  const [out, setOut] = useState<Variant[]>([]);
  const [stars, setStars] = useState<Set<number>>(new Set());
  const [folder, setFolder] = useState(props.folders[0] ?? "");
  const [big, setBig] = useState<number | null>(null);
  const [brand, setBrand] = useState<Brand | null>(null);
  const [useBrand, setUseBrand] = useState(true);
  const [savedPaths, setSavedPaths] = useState<Record<number, string>>({});
  useEffect(() => { if (folder) invoke<Brand>("brand_get", { folder }).then(setBrand).catch(() => setBrand(null)); }, [folder]);
  const saveBrand = async (b: Brand) => { setBrand(b); try { setBrand(await invoke<Brand>("brand_set", { folder, brand: b })); } catch (e) { props.say(String(e)); } };
  const hasBrand = !!brand && (!!brand.name || brand.colors.length > 0 || !!brand.voice);

  useEffect(() => {
    api.providers().then(async (st) => {
      const r = Object.keys(NAMES).filter((p) => st[p]);
      setReady(r);
      const all: Record<string, ModelInfo[]> = {};
      await Promise.all(r.map(async (p) => { all[p] = await api.models(p).catch(() => []); }));
      setModels(all);
      // Start with up to three strong models so one click works.
      const first: Pick[] = [];
      for (const pref of PREFER) for (const p of r) {
        const m = all[p]?.find((x) => x.id.startsWith(pref));
        if (m && first.length < 3 && !first.some((f) => f.model === m.id)) first.push({ provider: p, model: m.id });
      }
      if (!first.length && r[0] && all[r[0]]?.[0]) first.push({ provider: r[0], model: all[r[0]][0].id });
      setPicks(first);
    }).catch((e) => props.say(String(e)));
  }, []);
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); big != null ? setBig(null) : props.onClose(); } };
    window.addEventListener("keydown", k, true);
    return () => window.removeEventListener("keydown", k, true);
  }, [big, props]);

  const runs = useMemo(() => picks.flatMap((p) => Array.from({ length: tries }, () => [p.provider, p.model] as [string, string])), [picks, tries]);
  const go = async (moreLike: string | null) => {
    if (!brief.trim() || !runs.length) return;
    setBusy(true);
    try {
      const v = await invoke<Variant[]>("design_generate", { picks: runs.slice(0, 8), brief, kind, moreLike, folder: useBrand && hasBrand ? folder : null });
      setOut(moreLike ? [...v, ...out] : v);
      setStars(new Set());
    } catch (e) { props.say(String(e)); }
    setBusy(false);
  };
  const save = async (i: number) => {
    if (!folder) return props.say("Pick a project folder to save into.");
    try { const p = await invoke<string>("design_save", { folder, name: `${kind}-${brief.split(/\s+/).slice(0, 3).join("-")}`, svg: out[i].svg }); setSavedPaths({ ...savedPaths, [i]: p }); props.say(`Saved ${p}`); }
    catch (e) { props.say(String(e)); }
  };

  return (
    <div className="ag-page">
      <header className="ag-top" data-tauri-drag-region>
        <div><b>Design studio</b><span className="dim"> · one brief, several models, pick the best</span></div>
        <div className="grow" data-tauri-drag-region />
        <button className="btn" onClick={props.onClose}>Close <kbd>esc</kbd></button>
      </header>
      <div className="ag-body">
        {ready.length === 0 ? (
          <div className="empty-card">
            <b>Add a model to start designing</b>
            <p className="dim">Design studio asks several image and design models for the same brief, side by side. One OpenRouter key gives you all of them.</p>
            <button className="btn primary" onClick={() => window.dispatchEvent(new CustomEvent("corral-settings", { detail: "Models" }))}>Open Settings › Models</button>
          </div>
        ) : (
          <div className="ds-form">
            <textarea rows={2} autoFocus value={brief} onChange={(e) => setBrief(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) go(null); }}
              placeholder="What's it for? e.g. “a calm logo for Lumen, a small coffee roaster in Helsinki, warm and modern”" />
            <div className="ds-row">
              <div className="seg">{KINDS.map(([k, l]) => <button key={k} className={kind === k ? "on" : ""} onClick={() => setKind(k)}>{l}</button>)}</div>
              <span className="dim small">tries per model</span>
              <div className="seg">{[1, 2, 3].map((n) => <button key={n} className={tries === n ? "on" : ""} onClick={() => setTries(n)}>{n}</button>)}</div>
              <div className="grow" />
              <button className="btn primary" disabled={busy || !brief.trim() || !runs.length} onClick={() => go(null)}>
                {busy ? "Designing…" : `Make ${Math.min(runs.length, 8)} variants`} <kbd>⌘↵</kbd>
              </button>
            </div>
            {brand && (
              <div className="ds-brand">
                <span className="dim small">Brand</span>
                <input className="ds-bn" value={brand.name} placeholder="Name" onChange={(e) => setBrand({ ...brand, name: e.target.value })} onBlur={() => saveBrand(brand)} />
                {brand.colors.map((c, i) => (
                  <span key={i} className="ds-sw">
                    <input type="color" value={c.length === 7 ? c : "#000000"} onChange={(e) => setBrand({ ...brand, colors: brand.colors.map((x, j) => (j === i ? e.target.value : x)) })} onBlur={() => saveBrand(brand)} />
                    <button title="Remove colour" onClick={() => saveBrand({ ...brand, colors: brand.colors.filter((_, j) => j !== i) })}>×</button>
                  </span>
                ))}
                {brand.colors.length < 6 && <button className="ds-add" title="Add a colour" onClick={() => saveBrand({ ...brand, colors: [...brand.colors, "#7c9cff"] })}>+ colour</button>}
                <select value={brand.fonts[0] ?? ""} onChange={(e) => saveBrand({ ...brand, fonts: e.target.value ? [e.target.value] : [] })}>
                  <option value="">Any font</option>{FONTS.map((f) => <option key={f} value={f}>{f.split(",")[0].replace(/'/g, "")}</option>)}
                </select>
                <input className="ds-bv" value={brand.voice} placeholder="Feel: calm, warm, modern" onChange={(e) => setBrand({ ...brand, voice: e.target.value })} onBlur={() => saveBrand(brand)} />
                {brand.logo && <span className="dim small">logo: {brand.logo}</span>}
                <label className="ds-use"><input type="checkbox" checked={useBrand} onChange={(e) => setUseBrand(e.target.checked)} /> use it</label>
              </div>
            )}
            <div className="ds-picks">
              {picks.map((p, i) => (
                <span className="ds-pick" key={i}>
                  <PixelLogo id={p.provider === "openrouter" ? p.model.split("/")[0].replace("x-ai", "grok").replace("google", "gemini").replace("anthropic", "claude").replace("meta-llama", "meta") : p.provider} size={12} />
                  {p.model.split("/").pop()}
                  <button title="Remove" onClick={() => setPicks(picks.filter((_, j) => j !== i))}>×</button>
                </span>
              ))}
              <select value="" onChange={(e) => { const [pv, ...m] = e.target.value.split("|"); if (pv) setPicks([...picks, { provider: pv, model: m.join("|") }]); }}>
                <option value="">+ add a model</option>
                {ready.map((p) => (
                  <optgroup key={p} label={NAMES[p]}>
                    {(models[p] ?? []).slice(0, 200).map((m) => <option key={m.id} value={`${p}|${m.id}`}>{m.name}{m.free ? " · free" : ""}</option>)}
                  </optgroup>
                ))}
              </select>
            </div>
          </div>
        )}
        {busy && <div className="ds-grid">{runs.slice(0, 8).map((_, i) => <div key={i} className="ds-card ds-wait" />)}</div>}
        {!busy && out.length > 0 && (
          <>
            <div className="ds-row ds-save">
              <span className="dim small">Save picks to</span>
              <select value={folder} onChange={(e) => setFolder(e.target.value)}>{props.folders.map((f) => <option key={f} value={f}>{f}</option>)}</select>
              <span className="dim small">→ design/</span>
            </div>
            <div className="ds-grid">
              {out.map((v, i) => (
                <div className={"ds-card" + (stars.has(i) ? " starred" : "")} key={i}>
                  {v.svg ? <img src={src(v.svg)} alt="" onClick={() => setBig(i)} /> : <div className="ds-err">{v.error}</div>}
                  <div className="ds-foot">
                    <span className="dim small" title={v.model}>{v.model.split("/").pop()}</span>
                    <div className="grow" />
                    {v.svg && <>
                      <button title="Star" onClick={() => { const s = new Set(stars); s.has(i) ? s.delete(i) : s.add(i); setStars(s); }}>{stars.has(i) ? "★" : "☆"}</button>
                      <button title="More like this" disabled={busy} onClick={() => go(v.svg)}>More like this</button>
                      {!savedPaths[i] ? <button title="Save into the project" onClick={() => save(i)}>Save</button> : <>
                        <button title="Use as the brand's logo" onClick={() => brand && saveBrand({ ...brand, logo: savedPaths[i].split("/design/").pop() ?? null })}>Set as logo</button>
                        <button title="Favicons, app icon and touch icon into design/icons" onClick={async () => { try { const f = await invoke<string[]>("design_export_icons", { folder, svg: savedPaths[i].split("/design/").pop() }); props.say(`Made ${f.length} icons in design/icons`); } catch (e) { props.say(String(e)); } }}>Export icons</button>
                      </>}
                    </>}
                  </div>
                </div>
              ))}
            </div>
          </>
        )}
      </div>
      {big != null && out[big]?.svg && (
        <div className="scrim" onMouseDown={() => setBig(null)}><img className="ds-big" src={src(out[big].svg)} alt="" /></div>
      )}
    </div>
  );
}
