import { useEffect, useMemo, useState } from "react";
import { api, providerName, type Chat, type Profile, type Snapshot, type Tok, type TokenStats } from "./api";
import { cost, dollars, until, WEEK_MS, type Usage } from "./usage";
import { logoFor, logoKey, LOGO_COLOR, PixelLogo } from "./Logo";
import { board, todoOrder, type Task } from "./boardApi";
import { keyLabel } from "./keys";

const GLYPH: Record<string, string> = { working: "◉", waiting: "◍", idle: "○", done: "✓", stopped: "·", error: "✕" };

/** Logo glyph + brand-ish colour per agent kind. */
export const BRAND: Record<string, { mark: string; color: string; name: string }> = {
  claude: { mark: "✳", color: "#d97757", name: "Claude" },
  codex: { mark: "◎", color: "#10a37f", name: "Codex" },
  chat: { mark: "❖", color: "#7b7ff7", name: "OpenRouter" },
  gemini: { mark: "✦", color: "#4f8df9", name: "Gemini" },
  kimi: { mark: "◐", color: "#9aa7ff", name: "Kimi" },
  copilot: { mark: "◉", color: "#a371f7", name: "Copilot" },
  cursor: { mark: "⌖", color: "var(--t1)", name: "Cursor" },
  grok: { mark: "𝕏", color: "var(--t1)", name: "Grok" },
  opencode: { mark: "◫", color: "var(--t1)", name: "OpenCode" },
  qwen: { mark: "◈", color: "#7c5cff", name: "Qwen" },
  amp: { mark: "⚡", color: "#f2b56b", name: "Amp" },
  droid: { mark: "◆", color: "#f08a5d", name: "Droid" },
  goose: { mark: "◇", color: "#d9d36c", name: "Goose" },
  crush: { mark: "◍", color: "#e07a9a", name: "Crush" },
  aider: { mark: "▲", color: "#5fd4a0", name: "Aider" },
  web: { mark: "◌", color: "#6cc7d9", name: "Web" },
  shell: { mark: "›", color: "#8a8a92", name: "Terminal" },
};
export const brand = (agent: string) => BRAND[agent] ?? { mark: "•", color: "#8a8a92", name: agent };

export interface RingData {
  agent: string;
  /** 0–100: usage left when the agent reports it, else share of your turns. */
  value: number;
  label: string;
  title: string;
}

/** Top agents by turns in the last 7 days; Claude's ring is real usage left. */
export function topRings(snap: Snapshot, profiles: Profile[], usage: Record<string, Usage>, count = 3): RingData[] {
  const week = new Map<string, number>();
  for (const t of snap.turns) if (t.day > snap.today - 7) week.set(t.agent, (week.get(t.agent) ?? 0) + t.n);
  const total = [...week.values()].reduce((a, b) => a + b, 0);
  // Agents with usage data count as "used" even before any turns are recorded.
  for (const p of profiles) if (usage[p.id]?.weekly && !week.has(p.agent)) week.set(p.agent, 0);
  const left = (agent: string) => {
    const ws = profiles.filter((p) => p.agent === agent).map((p) => usage[p.id]?.weekly).filter(Boolean);
    return ws.length ? Math.min(...ws.map((w) => w!.left)) : null;
  };
  return [...week.entries()]
    .sort((a, b) => b[1] - a[1])
    .slice(0, count)
    .map(([agent, n]) => {
      const l = left(agent);
      const share = total ? Math.round((100 * n) / total) : 0;
      const b = brand(agent);
      return l != null
        ? { agent, value: l, label: `${Math.round(l)}%`, title: `${b.name}: ${Math.round(l)}% left this week · ${n} turns` }
        : { agent, value: share, label: `${n}`, title: `${b.name}: ${n} turns this week (${share}% of all)` };
    });
}

function greeting() {
  const h = new Date().getHours();
  return h < 5 ? "Late night" : h < 12 ? "Good morning" : h < 18 ? "Good afternoon" : "Good evening";
}

// Home: a calm dashboard. What needs you, how much you have left, what you've
// been using, and every way to start — one click each.
export function Home(props: {
  snap: Snapshot;
  profiles: Profile[];
  usage: Record<string, Usage>;
  recent: Chat[];
  statusOf: (c: Chat) => string;
  needYou: Chat[];
  working: number;
  onNew: (p: Profile) => void;
  onOpen: (c: Chat) => void;
  onWeekly?: () => void;
  onAddWeb: (site: string) => void;
  onSettings: (section: string) => void;
  onQuickStart?: () => void;
  /** Chats paused for a limit, and a way to continue them all now. */
  paused?: number;
  onContinueAll?: () => void;
  onTasks: () => void;
  /** Sections turned off in Customize › Home. */
  hide?: string[];
}) {
  const { snap, profiles, usage } = props;
  const show = (id: string) => !props.hide?.includes(id);
  const installed = new Set(snap.agents.filter((a) => a.installed).map((a) => a.id));
  const agentLabel = (id: string) => snap.agents.find((a) => a.id === id)?.label ?? id;
  const starters = profiles.filter((p) => p.agent !== "web" && installed.has(p.agent));
  const webs = profiles.filter((p) => p.agent === "web");
  const webOrder = ["claude", "chatgpt", "gemini", "kimi", "grok", "deepseek", "perplexity", "mistral", "qwen"];
  const addable = snap.sites
    .filter((s) => !webs.some((w) => w.provider === s.id))
    .sort((a, b) => webOrder.indexOf(a.id) - webOrder.indexOf(b.id));
  const missing = snap.agents.filter((a) => !a.installed && a.install).length;
  const byId = new Map(profiles.map((p) => [p.id, p]));

  const stats = useMemo(() => {
    const days = Array.from({ length: 14 }, (_, i) => snap.today - 13 + i);
    const perDay = days.map((d) => snap.turns.filter((t) => t.day === d).reduce((a, t) => a + t.n, 0));
    const byAgent = new Map<string, number>();
    for (const t of snap.turns) if (t.day > snap.today - 7) byAgent.set(t.agent, (byAgent.get(t.agent) ?? 0) + t.n);
    const week = [...byAgent.values()].reduce((a, b) => a + b, 0);
    const today = perDay[perDay.length - 1];
    const created = snap.chats.filter((c) => c.createdAt > Date.now() - WEEK_MS).length;
    return { perDay, max: Math.max(1, ...perDay), byAgent: [...byAgent.entries()].sort((a, b) => b[1] - a[1]), week, today, created };
  }, [snap]);

  const claude = profiles.filter((p) => p.agent === "claude" || p.agent === "codex");
  // Fresh limits whenever you come home (free: no model call).
  useEffect(() => {
    api.refreshUsage().catch(() => {});
  }, []);

  // What's left to do; looked at again when a chat starts or finishes.
  const [todo, setTodo] = useState<Task[]>([]);
  useEffect(() => {
    const load = () => board.get().then((b) => setTodo(todoOrder(b.tasks.filter((t) => t.status === "todo").sort((a, z) => a.order - z.order)))).catch(() => {});
    load();
    const t = window.setInterval(() => !document.hidden && load(), 15_000);
    window.addEventListener("corral-tasks", load);
    return () => { clearInterval(t); window.removeEventListener("corral-tasks", load); };
  }, [props.working]);

  const sub = (p: Profile) => {
    if (p.agent === "chat") return `${providerName(p.provider)} · models`;
    const login = snap.agents.find((a) => a.id === p.agent)?.separateLogin ? (p.configDir ? " · own login" : " · shared login") : "";
    return p.name === agentLabel(p.agent) ? `${p.group}${login}` : `${agentLabel(p.agent)}${login}`;
  };

  return (
    <div className="home">
      <div className="h-col">
        <div className="h-head">
          <div>
            <div className="h-title">{greeting()}</div>
            <div className="h-sub dim">
              {[
                new Date().toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" }),
                ...(show("tiles") ? [] : [
                  props.needYou.length ? `${props.needYou.length} need${props.needYou.length === 1 ? "s" : ""} you` : "",
                  props.working ? `${props.working} working` : "",
                  stats.today ? `${stats.today} turn${stats.today === 1 ? "" : "s"} today` : "",
                ]),
              ].filter(Boolean).join(" · ")}
            </div>
          </div>
          <div className="h-actions">
            {!!props.paused && props.onContinueAll && (
              <button className="btn" onClick={props.onContinueAll} title="Each paused chat continues now, or moves to the account with most room">
                ▶ Continue {props.paused === 1 ? "the paused chat" : `${props.paused} paused chats`}
              </button>
            )}
            {props.onWeekly && (
              <button className="btn" onClick={props.onWeekly} title="Turns, tokens, cost, commits and limits over the last 7 days">Your week</button>
            )}
            {props.onQuickStart && (
              <button className="btn primary" onClick={props.onQuickStart} title="Pick a folder; Claude starts there on the account with the most room">
                Open folder…
              </button>
            )}
          </div>
        </div>

        {show("tiles") && <div className="h-tiles">
          <div className={"h-tile" + (props.needYou.length || props.paused ? " hot" : "")}>
            <div className="tl">Needs you</div>
            <div className="tv-big">{props.needYou.length + (props.paused ?? 0)}</div>
            {!!props.paused && <div className="dim small">{props.paused} paused</div>}
          </div>
          <div className="h-tile">
            <div className="tl">Working now</div>
            <div className="tv-big">{props.working}</div>
          </div>
          <div className="h-tile">
            <div className="tl">Turns today</div>
            <div className="tv-big">{stats.today}</div>
          </div>
          <div className="h-tile">
            <div className="tl">This week</div>
            <div className="tv-big">{stats.week}</div>
            <div className="dim small">turns · {stats.created} new chat{stats.created === 1 ? "" : "s"}</div>
          </div>
        </div>}

        {props.needYou.length > 0 && (
          <div className="h-list need">
            {props.needYou.slice(0, 4).map((c) => (
              <button key={c.id} className="h-row" onClick={() => props.onOpen(c)}>
                <span className={"glyph s-" + props.statusOf(c)}>{GLYPH[props.statusOf(c)]}</span>
                <span className="h-name">{c.title}</span>
                <span className="dim">{props.statusOf(c) === "waiting" ? "needs approval" : "finished"} · open</span>
              </button>
            ))}
          </div>
        )}

        {show("tasks") && todo.length > 0 && (
          <>
            <div className="h-sec h-left">Left to do <span className="dim">{todo.length}</span><button className="btn small" onClick={props.onTasks}>Open tasks</button></div>
            <div className="h-list">
              {todo.slice(0, 5).map((t) => (
                <button key={t.id} className="h-row" onClick={props.onTasks} title={t.prompt}>
                  <span className="glyph s-idle">○</span>
                  <span className="h-name">{t.title}</span>
                  <span className="dim h-from">{t.yours ? "for you · " : ""}{t.fromTitle ?? t.folder.split("/").filter(Boolean).pop()}</span>
                </button>
              ))}
            </div>
          </>
        )}

        {(show("usage") || show("activity")) && <div className={"h-two" + (show("usage") && show("activity") ? "" : " one")}>
          {show("usage") && <div className="h-panel">
            <div className="h-sec">Usage</div>
            {claude.length === 0 && <div className="dim small">Add a Claude or Codex account to track its limits.</div>}
            {(() => {
              // Two accounts reporting identical limits are almost surely one Claude login.
              const sig = (p: Profile) => {
                const u = usage[p.id];
                return u?.session && u?.weekly ? `${Math.round(u.session.left)}|${Math.round(u.weekly.left)}|${u.weekly.resetsText ?? u.weekly.resetsAt}` : "";
              };
              const seen = new Map<string, string>();
              return claude.map((p) => {
                const u = usage[p.id];
                const s = sig(p);
                const twin = s && seen.get(s);
                if (s && !twin) seen.set(s, p.name);
                const bar = (label: string, w?: { left: number; resetsAt: number | null; resetsText?: string }) => {
                  const used = w ? Math.round(100 - w.left) : null;
                  const reset = w?.resetsText ? `resets ${w.resetsText}` : w?.resetsAt ? `resets in ${until(w.resetsAt)}` : "";
                  return (
                    <div className="hu-row">
                      <span className="hu-l">{label}</span>
                      <span className="hu-bar"><i style={{ width: `${used ?? 0}%`, background: used != null && used > 85 ? "var(--red)" : LOGO_COLOR[logoKey(p.agent)] }} /></span>
                      <span className="hu-v">{used == null ? "—" : `${used}%`}</span>
                      <span className="hu-r dim">{reset}</span>
                    </div>
                  );
                };
                return (
                  <div key={p.id} className="h-usage2">
                    <div className="hu-h">
                      <PixelLogo id={logoFor(p)} color={p.color || undefined} size={12} />
                      <span>{p.name}</span>
                      {twin && <span className="hu-warn" title="Both report the same limits and reset times">same Claude login as {twin}?</span>}
                    </div>
                    {u?.session || u?.weekly ? (
                      <>
                        {bar("5h", u?.session)}
                        {bar("Week", u?.weekly)}
                      </>
                    ) : (
                      <div className="dim small">No limits reported yet · check this account is signed in</div>
                    )}
                  </div>
                );
              });
            })()}
          </div>}

          {show("activity") && <div className="h-panel">
            <div className="h-sec">Last 14 days</div>
            <div className="spark" title="Completed turns per day">
              {stats.perDay.map((n, i) => (
                <span key={i} className={"spark-b" + (i === stats.perDay.length - 1 ? " today" : "")} style={{ height: `${Math.max(4, (100 * n) / stats.max)}%` }} title={`${n} turns`} />
              ))}
            </div>
            <div className="h-agents">
              {stats.byAgent.length === 0 && <div className="dim small">Your most-used agents show up here as you work.</div>}
              {stats.byAgent.slice(0, 5).map(([agent, n]) => {
                const b = brand(agent);
                return (
                  <div key={agent} className="h-agent">
                    <span className="h-agent-m"><PixelLogo id={agent} size={12} /></span>
                    <span className="h-agent-n">{b.name}</span>
                    <span className="h-agent-bar"><i style={{ width: `${(100 * n) / Math.max(1, stats.week)}%`, background: LOGO_COLOR[logoKey(agent)] ?? b.color }} /></span>
                    <span className="dim small">{n}</span>
                  </div>
                );
              })}
            </div>
          </div>}
        </div>}

        {show("tokens") && <TokensPanel />}

        {(show("start") || !snap.chats.length) && <><div className="h-sec">Start</div>
        <div className="h-grid">
          {starters.map((p) => {
            const b = brand(p.agent);
            return (
              <button key={p.id} className="h-card" onClick={() => props.onNew(p)}>
                <span className="h-mark"><PixelLogo id={logoFor(p)} color={p.color || undefined} size={16} title={b.name} /></span>
                <span className="h-name">{p.name}</span>
                <span className="h-kind dim">{sub(p)}</span>
              </button>
            );
          })}
        </div></>}

        {show("web") && <><div className="h-sec">
          Web chats <span className="dim">· the real site, your sign-in, its free or paid usage</span>
        </div>
        <div className="h-grid">
          {webs.map((p) => (
            <button key={p.id} className="h-card" onClick={() => props.onNew(p)}>
              <span className="h-mark"><PixelLogo id={logoFor(p)} color={p.color || undefined} size={16} /></span>
              <span className="h-name">{p.name}</span>
              <span className="h-kind dim">web · signed in once</span>
            </button>
          ))}
          {addable.map((s) => (
            <button key={s.id} className="h-card add" onClick={() => props.onAddWeb(s.id)}>
              <span className="h-mark faded"><PixelLogo id={s.id} size={16} /></span>
              <span className="h-name">{s.label}</span>
              <span className="h-kind dim">add</span>
            </button>
          ))}
        </div></>}

        {show("recent") && props.recent.length > 0 && (
          <>
            <div className="h-sec">Recent</div>
            <div className="h-list">
              {props.recent.map((c) => {
                const st = props.statusOf(c);
                const p = byId.get(c.profileId);
                return (
                  <button key={c.id} className="h-row" onClick={() => props.onOpen(c)}>
                    <span className={"glyph s-" + st}>{GLYPH[st] ?? "·"}</span>
                    <span className="h-name">{c.title}</span>
                    <span className="dim">{p ? `${brand(p.agent).name} · ${p.name}` : ""}</span>
                  </button>
                );
              })}
            </div>
          </>
        )}

        <div className="h-foot dim">
          {keyLabel("new") && <span><kbd>{keyLabel("new")}</kbd> new</span>}
          {keyLabel("jump") && <span><kbd>{keyLabel("jump")}</kbd> jump</span>}
          {keyLabel("next") && <span><kbd>{keyLabel("next")}</kbd> next that needs you</span>}
          {keyLabel("home") && <span><kbd>{keyLabel("home")}</kbd> home</span>}
          <button className="link" onClick={() => props.onSettings("Accounts")}>Add an account</button>
          <button className="link" onClick={() => window.dispatchEvent(new CustomEvent("corral-customize", { detail: "home" }))}>Choose what's on Home</button>
          {missing > 0 && (
            <button className="link" onClick={() => props.onSettings("Agents")}>{missing} more agent{missing === 1 ? "" : "s"} you can install</button>
          )}
        </div>
      </div>
    </div>
  );
}

const fmt = (n: number) => (n >= 1e9 ? `${(n / 1e9).toFixed(1)}B` : n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${(n / 1e3).toFixed(1)}k` : `${n}`);
const sum = (t: Tok) => t.input + t.output + t.cacheWrite + t.cacheRead;

/** All-time Claude Code token history, read locally from its own logs. */
function TokensPanel() {
  const [s, setS] = useState<TokenStats | null>(null);
  const [err, setErr] = useState(false);
  useEffect(() => {
    let alive = true;
    api.tokenStats().then((x) => alive && setS(x)).catch(() => alive && setErr(true));
    return () => {
      alive = false;
    };
  }, []);
  if (err) return null;
  const max = s ? Math.max(1, ...s.byDay.map((d) => d[1])) : 1;
  const list = (title: string, rows: [string, Tok][]) => {
    const top = Math.max(1, ...rows.map((r) => sum(r[1])));
    return (
      <div className="tk-list">
        <div className="tk-sub">{title}</div>
        {rows.map(([name, t]) => (
          <div key={name} className="tk-row" title={`in ${fmt(t.input)} · out ${fmt(t.output)} · cache read ${fmt(t.cacheRead)} · cache write ${fmt(t.cacheWrite)}`}>
            <span className="tk-n">{name.replace(/^claude-/, "")}</span>
            <span className="tk-bar"><i style={{ width: `${(100 * sum(t)) / top}%` }} /></span>
            <span className="tk-v">{fmt(sum(t))}</span>
          </div>
        ))}
      </div>
    );
  };
  return (
    <div className="h-panel tk">
      <div className="h-sec">
        Claude Code tokens <span className="dim">· all history{s?.firstDay ? ` since ${s.firstDay}` : ""} · read locally</span>
      </div>
      {!s ? (
        <div className="dim small tk-loading">Counting your history…</div>
      ) : (
        <>
          <div className="tk-tiles">
            <div><div className="tl">Total</div><div className="tv-big">{fmt(sum(s.total))}</div></div>
            <div><div className="tl">Output</div><div className="tv-big">{fmt(s.total.output)}</div></div>
            <div><div className="tl">Input</div><div className="tv-big">{fmt(s.total.input)}</div></div>
            <div><div className="tl">Cache read</div><div className="tv-big">{fmt(s.total.cacheRead)}</div></div>
            <div><div className="tl">Replies</div><div className="tv-big">{fmt(s.messages)}</div></div>
            <div title="At API list prices, for comparison: plans aren't billed per token">
              <div className="tl">≈ API cost</div>
              <div className="tv-big">{dollars(cost(s.byModel))}</div>
            </div>
          </div>
          <div className="spark tk-spark" title="Tokens per day, last 30 days">
            {s.byDay.map(([d, n]) => (
              <span key={d} className="spark-b" style={{ height: `${Math.max(3, (100 * n) / max)}%` }} title={`${d}: ${fmt(n)}`} />
            ))}
          </div>
          <div className="tk-cols">
            {list("By model", s.byModel)}
            {list("By project", s.byProject)}
            {s.byAccount.length > 1 && list("By account", s.byAccount)}
          </div>
        </>
      )}
    </div>
  );
}
