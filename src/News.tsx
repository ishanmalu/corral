// Model news: new models (OpenRouter's public list) plus posts from labs and the
// community (OpenAI, Google DeepMind, Hugging Face, Simon Willison, Hacker News).
// and posts on X by AI labs and people (AINews recaps, or live with your own X API key). The core caches results and refreshes every 30 minutes.
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { usePage } from "./usePage";

export interface NewsItem { title: string; url: string; source: string; at: number; kind: "model" | "post" | "x"; summary: string }
interface News { at: number; items: NewsItem[]; failed: string[]; live?: boolean; x_error?: string | null }

const SEEN = "corral.newsSeen";
export const getNews = (force = false) => invoke<News>("news_get", { force });
export function newsSeen(): number {
  try { return Number(localStorage.getItem(SEEN) || 0); } catch { return 0; }
}
const URLS = "corral.newsUrls";
/** Links that were in the list last time. null = never opened. */
function seenUrls(): Set<string> | null {
  try { const v = localStorage.getItem(URLS); return v ? new Set(JSON.parse(v) as string[]) : null; } catch { return null; }
}
function markSeen(items: NewsItem[]) {
  try { localStorage.setItem(SEEN, String(Math.floor(Date.now() / 1000))); localStorage.setItem(URLS, JSON.stringify(items.map((i) => i.url).slice(0, 600))); } catch {}
}
/** New since `seen`, or older but listed only now (some sources are slow). */
export const isNew = (i: { at: number; url: string }, seen: number, urls: Set<string> | null) => i.at > seen || (!!urls && !urls.has(i.url) && i.at > seen - 3 * 86400);

function ago(at: number): string {
  const s = Date.now() / 1000 - at;
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))}m`;
  if (s < 86400) return `${Math.round(s / 3600)}h`;
  return `${Math.round(s / 86400)}d`;
}

function day(at: number): string {
  const d = new Date(at * 1000), t = new Date();
  const y = new Date(); y.setDate(t.getDate() - 1);
  if (d.toDateString() === t.toDateString()) return "Today";
  if (d.toDateString() === y.toDateString()) return "Yesterday";
  return d.toLocaleDateString(undefined, { weekday: "long", month: "short", day: "numeric" });
}

/** Count of items newer than the last visit, for the sidebar badge. Polls every 30 minutes. */
export function useNewsCount(on = true): number {
  const [n, setN] = useState(0);
  useEffect(() => {
    if (!on) return;
    let live = true;
    const tick = () => { if (document.hidden) return; const urls = seenUrls(); getNews().then((x) => { if (live) setN(x.items.filter((i) => i.kind !== "x" && isNew(i, newsSeen(), urls)).length); }).catch(() => {}); };
    const first = window.setTimeout(tick, 8000);
    const id = window.setInterval(tick, 30 * 60 * 1000);
    const reset = () => setN(0);
    window.addEventListener("corral-news-seen", reset);
    return () => { live = false; window.clearTimeout(first); window.clearInterval(id); window.removeEventListener("corral-news-seen", reset); };
  }, [on]);
  return n;
}

type Tab = "all" | "model" | "post" | "x";
const TABS: [Tab, string][] = [["all", "All"], ["x", "Posts on X"], ["model", "New models"], ["post", "Articles"]];

export function NewsView({ onClose }: { onClose: () => void }) {
  const [news, setNews] = useState<News | null>(null);
  const [busy, setBusy] = useState(false);
  const [tab, setTab] = useState<Tab>("all");
  const [src, setSrc] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [err, setErr] = useState("");
  const page = useRef<HTMLDivElement>(null);
  usePage(page, false);
  const [seen] = useState(newsSeen);
  const [urls] = useState(seenUrls);
  const [hasKey, setHasKey] = useState(false);
  const [keyOpen, setKeyOpen] = useState(false);
  const [key, setKey] = useState("");
  const [keyMsg, setKeyMsg] = useState("");
  useEffect(() => { invoke<boolean>("x_key_set").then(setHasKey).catch(() => {}); }, []);
  const load = useCallback((force: boolean) => {
    setBusy(true);
    getNews(force).then((x) => { setNews(x); setErr(""); markSeen(x.items); }).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  }, []);
  const saveKey = async (v: string) => {
    try {
      await (v ? invoke("set_key", { provider: "x", key: v }) : invoke("delete_key", { provider: "x" }));
      setKey(""); setHasKey(!!v); setKeyMsg(""); if (!v) setKeyOpen(false);
      load(true);
    } catch (e) { setKeyMsg(String(e)); }
  };
  useEffect(() => {
    load(false);
    // Left open, it keeps itself up to date.
    const id = window.setInterval(() => document.hidden || load(false), 5 * 60 * 1000);
    window.dispatchEvent(new CustomEvent("corral-news-seen"));
    return () => window.clearInterval(id);
  }, [load]);
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Escape" && !(e.target instanceof HTMLInputElement && q)) onClose(); };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose, q]);

  const items = useMemo(() => {
    const s = q.trim().toLowerCase();
    return (news?.items ?? []).filter((i) => (tab === "all" || i.kind === tab) && (!src || i.source === src) && (!s || (i.title + " " + i.summary + " " + i.source).toLowerCase().includes(s)));
  }, [news, tab, src, q]);
  const sources = useMemo(() => {
    const m = new Map<string, number>();
    for (const i of news?.items ?? []) if (tab === "all" || i.kind === tab) m.set(i.source, (m.get(i.source) ?? 0) + 1);
    return [...m.entries()].sort((a, b) => b[1] - a[1]).slice(0, 14);
  }, [news, tab]);
  const groups = useMemo(() => {
    const g: [string, NewsItem[]][] = [];
    for (const i of items) {
      const d = day(i.at);
      if (g.length && g[g.length - 1][0] === d) g[g.length - 1][1].push(i);
      else g.push([d, [i]]);
    }
    return g;
  }, [items]);
  const models = news?.items.filter((i) => i.kind === "model").length ?? 0;

  return (
    <div className="nw" ref={page} role="region" aria-label="Model news">
      <div className="nw-top">
        <div className="nw-title">
          <span className="dim small">{news ? `updated ${ago(news.at)} ago · ${models} new model${models === 1 ? "" : "s"} in 3 weeks` : err ? "not loaded" : "loading…"}</span>
        </div>
        <div className="nw-tabs" role="tablist">
          {TABS.map(([t, name]) => (
            <button key={t} role="tab" aria-selected={tab === t} className={tab === t ? "on" : ""} onClick={() => { setTab(t); setSrc(null); }}>
              {name}
            </button>
          ))}
        </div>
        <input className="nw-q" placeholder="Filter" aria-label="Filter news" value={q} onChange={(e) => setQ(e.target.value)} />
        <button className="nw-btn" disabled={busy} onClick={() => load(true)} title="Fetch again now">{busy ? "Refreshing…" : "Refresh"}</button>
        <button className="nw-x" aria-label="Close news" title="Close · esc" onClick={onClose}>×</button>
      </div>
      <div className="nw-chips">
        {sources.map(([s, n]) => (
          <button key={s} className={src === s ? "on" : ""} onClick={() => setSrc(src === s ? null : s)}>{s} <span>{n}</span></button>
        ))}
      </div>
      {tab === "x" && (
        <div className="nw-x-bar">
          <span className="dim small">{news?.x_error ? news.x_error : hasKey && news?.live ? "Live from X, checked every 30 minutes." : "Collected each weekday by AINews. Add your own X API key to get posts within 30 minutes."}</span>
          <button className="nw-btn" aria-expanded={keyOpen} onClick={() => setKeyOpen(!keyOpen)}>{hasKey ? "X key" : "Get live posts"}</button>
          {keyOpen && (
            <form onSubmit={(e) => { e.preventDefault(); if (key.trim()) saveKey(key.trim()); }}>
              <input className="nw-q" type="password" autoFocus autoComplete="off" aria-label="X API bearer token" placeholder="X API bearer token" value={key} onChange={(e) => setKey(e.target.value)} />
              <button className="nw-btn" disabled={!key.trim() || busy}>Save</button>
              {hasKey && <button type="button" className="nw-btn" onClick={() => saveKey("")}>Remove key</button>}
              <button type="button" className="nw-btn" onClick={() => invoke("open_external", { url: "https://docs.x.com/x-api/getting-started/pricing" }).catch(() => {})}>How to get one</button>
              <span className="dim small">X charges your developer account about $0.005 for each post read. Corral reads at most 100 a day (about $0.50). The key stays in your Mac's Keychain.</span>
              {keyMsg && <span className="cs-bad">{keyMsg}</span>}
            </form>
          )}
        </div>
      )}
      <div className="nw-list">
        {err && <div className="nw-empty dim" role="alert">Couldn't get the news: {err} <button className="nw-btn" disabled={busy} onClick={() => load(true)}>{busy ? "Trying…" : "Try again"}</button></div>}
        {!news && !err && <div className="nw-empty dim">Fetching the latest…</div>}
        {news && !items.length && <div className="nw-empty dim">Nothing matches.</div>}
        {groups.map(([d, list]) => (
          <section key={d}>
            <h4>{d}</h4>
            {list.map((i) => (
              <a key={i.url} className={"nw-item " + i.kind + (isNew(i, seen, urls) ? " new" : "")} href={i.url} onClick={(e) => { e.preventDefault(); invoke("open_external", { url: i.url }).catch(() => {}); }}>
                <span className="nw-kind">{i.kind === "model" ? "MODEL" : i.source}</span>
                <span className="nw-main">
                  <span className="nw-t">{i.title}</span>
                  {i.summary && <span className="nw-s dim small">{i.summary}</span>}
                </span>
                <span className="nw-meta dim small">{i.kind === "model" ? i.source + " · " : ""}{ago(i.at)}</span>
              </a>
            ))}
          </section>
        ))}
        {news && news.failed.length > 0 && <div className="dim small nw-fail">Couldn't reach: {news.failed.join(", ")}. Showing the rest.</div>}
        <div className="dim small nw-fail">Sources: OpenRouter model list, OpenAI, Google DeepMind, Hugging Face, Simon Willison, Hacker News (100+ points), and AINews by Latent Space for posts on X. Unless they come live from X, the words shown on posts are the recap's; open one to read the original.</div>
      </div>
    </div>
  );
}
