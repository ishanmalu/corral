// Model news: new models (OpenRouter's public list) plus posts from labs and the
// community (OpenAI, Google DeepMind, Hugging Face, Simon Willison, Hacker News).
// Free sources, no keys. The core caches results and refreshes every 30 minutes.
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useMemo, useState } from "react";

export interface NewsItem { title: string; url: string; source: string; at: number; kind: "model" | "post"; summary: string }
interface News { at: number; items: NewsItem[]; failed: string[] }

const SEEN = "corral.newsSeen";
export const getNews = (force = false) => invoke<News>("news_get", { force });
export function newsSeen(): number {
  try { return Number(localStorage.getItem(SEEN) || 0); } catch { return 0; }
}
function markSeen() {
  try { localStorage.setItem(SEEN, String(Math.floor(Date.now() / 1000))); } catch {}
}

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
export function useNewsCount(): number {
  const [n, setN] = useState(0);
  useEffect(() => {
    let live = true;
    const tick = () => getNews().then((x) => { if (live) setN(x.items.filter((i) => i.at > newsSeen()).length); }).catch(() => {});
    const first = window.setTimeout(tick, 8000);
    const id = window.setInterval(tick, 30 * 60 * 1000);
    const reset = () => setN(0);
    window.addEventListener("corral-news-seen", reset);
    return () => { live = false; window.clearTimeout(first); window.clearInterval(id); window.removeEventListener("corral-news-seen", reset); };
  }, []);
  return n;
}

type Tab = "all" | "model" | "post";

export function NewsView({ onClose }: { onClose: () => void }) {
  const [news, setNews] = useState<News | null>(null);
  const [busy, setBusy] = useState(false);
  const [tab, setTab] = useState<Tab>("all");
  const [src, setSrc] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [seen] = useState(newsSeen);
  const load = useCallback((force: boolean) => {
    setBusy(true);
    getNews(force).then(setNews).catch(() => {}).finally(() => setBusy(false));
  }, []);
  useEffect(() => {
    load(false);
    markSeen();
    window.dispatchEvent(new CustomEvent("corral-news-seen"));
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
    <div className="nw">
      <div className="nw-top">
        <div className="nw-title">
          <span>Model news</span>
          <span className="dim small">{news ? `updated ${ago(news.at)} ago · ${models} new models in 3 weeks` : "loading…"}</span>
        </div>
        <div className="nw-tabs" role="tablist">
          {(["all", "model", "post"] as Tab[]).map((t) => (
            <button key={t} role="tab" aria-selected={tab === t} className={tab === t ? "on" : ""} onClick={() => { setTab(t); setSrc(null); }}>
              {t === "all" ? "All" : t === "model" ? "New models" : "Articles"}
            </button>
          ))}
        </div>
        <input className="nw-q" placeholder="Filter" value={q} onChange={(e) => setQ(e.target.value)} />
        <button className="nw-btn" disabled={busy} onClick={() => load(true)} title="Fetch again now">{busy ? "Refreshing…" : "Refresh"}</button>
        <button className="nw-x" aria-label="Close news" title="Close · esc" onClick={onClose}>×</button>
      </div>
      <div className="nw-chips">
        {sources.map(([s, n]) => (
          <button key={s} className={src === s ? "on" : ""} onClick={() => setSrc(src === s ? null : s)}>{s} <span>{n}</span></button>
        ))}
      </div>
      <div className="nw-list">
        {!news && <div className="nw-empty dim">Fetching the latest…</div>}
        {news && !items.length && <div className="nw-empty dim">Nothing matches.</div>}
        {groups.map(([d, list]) => (
          <section key={d}>
            <h4>{d}</h4>
            {list.map((i) => (
              <a key={i.url} className={"nw-item " + i.kind + (i.at > seen ? " new" : "")} href={i.url} onClick={(e) => { e.preventDefault(); invoke("open_external", { url: i.url }).catch(() => {}); }}>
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
        <div className="dim small nw-fail">Sources: OpenRouter model list, OpenAI, Google DeepMind, Hugging Face, Simon Willison, Hacker News (100+ points). All free, no account.</div>
      </div>
    </div>
  );
}
