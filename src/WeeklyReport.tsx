import { useEffect, useMemo, useRef, useState } from "react";
import { usePage } from "./usePage";
import { api, type Tok } from "./api";
import { cost, dollars, localDay, short } from "./usage";
import { insightsApi, type WeeklyReport as Report } from "./insightsApi";
import "./insights.css";

const sum = (t: Tok) => t.input + t.output + t.cacheWrite + t.cacheRead;
const hourLabel = (h: number) => `${h % 12 || 12}${h < 12 ? "am" : "pm"}`;
const dayLabel = (d: string) => new Date(d + "T12:00:00Z").toLocaleDateString(undefined, { weekday: "short" });

/** The three busiest hours of the day, busiest first. */
export function busiest(hours: number[], n = 3): number[] {
  return hours
    .map((v, h) => [v, h] as const)
    .filter(([v]) => v > 0)
    .sort((a, b) => b[0] - a[0] || a[1] - b[1])
    .slice(0, n)
    .map(([, h]) => h);
}

export function reportMarkdown(r: Report): string {
  const d = (ms: number) => new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
  const L: string[] = [`# Corral weekly report`, ``, `${d(r.from)} – ${d(r.to)}`, ``];
  L.push(`- **Turns:** ${r.turns}`, `- **Tokens:** ${short(sum(r.tokens))} (≈ ${dollars(cost(r.byModel))} at API prices)`);
  L.push(`- **Commits:** ${r.commits} · **Merges:** ${r.merges}`, `- **Limits hit:** ${r.limits} · **Continues:** ${r.continues}`);
  const top = busiest(r.hours);
  if (top.length) L.push(`- **Busiest hours:** ${top.map(hourLabel).join(", ")}`);
  const table = (title: string, head: string, rows: string[][]) => {
    if (!rows.length) return;
    L.push(``, `## ${title}`, ``, `| ${head} |`, `|${head.split("|").map(() => "---").join("|")}|`, ...rows.map((x) => `| ${x.join(" | ")} |`));
  };
  table("Turns by agent", "Agent | Turns", r.turnsByAgent.map((c) => [c.key, String(c.n)]));
  table("Turns by account", "Account | Turns", r.turnsByAccount.map((c) => [c.key, String(c.n)]));
  table("Tokens by model", "Model | Tokens | Est. cost", r.byModel.map(([m, t]) => [m, short(sum(t)), dollars(cost([[m, t]]))]));
  const pc = projectCost(r);
  if (r.activeMinutes) L.push(`- **Agents working:** ${hm(r.activeMinutes)}`);
  table("By project", "Project | Tokens | Est. cost | Time", r.byProject.map(([p, t]) => [p, short(sum(t)), dollars(pc.get(p) ?? 0), hm(r.minutesByProject?.find((m) => m.key === p)?.n ?? 0)]));
  table("Commits by chat", "Chat | Commits", r.commitsByChat.map((c) => [c.title, String(c.commits)]));
  table("Limits by account", "Account | Limits hit", r.limitsByAccount.map((c) => [c.key, String(c.n)]));
  return L.join("\n") + "\n";
}

/** Hours and minutes, "3 h 20 min". */
export function hm(min: number): string {
  if (!min) return "—";
  const h = Math.floor(min / 60), m = min % 60;
  return h ? `${h} h${m ? ` ${m} min` : ""}` : `${m} min`;
}
/** Estimated cost per project, priced by the models each one used. */
function projectCost(r: Report): Map<string, number> {
  return new Map((r.projectModels ?? []).map(([p, by]) => [p, cost(by)]));
}

function Bars(props: { rows: { label: string; n: number; hint?: string }[] }) {
  const max = Math.max(1, ...props.rows.map((r) => r.n));
  if (!props.rows.length) return <div className="dim small">Nothing yet.</div>;
  return (
    <div className="wr-bars">
      {props.rows.map((r) => (
        <div key={r.label} className="wr-bar">
          <span className="wr-bl" title={r.label}>{r.label}</span>
          <span className="wr-track"><span style={{ width: `${(r.n / max) * 100}%` }} /></span>
          <span className="wr-bn">{r.hint ?? r.n}</span>
        </div>
      ))}
    </div>
  );
}

export function WeeklyReport(props: { onClose: () => void; onToast: (s: string) => void }) {
  const [r, setR] = useState<Report | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    insightsApi.weeklyReport().then(setR).catch((e) => setErr(String(e)));
  }, []);
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && props.onClose();
    window.addEventListener("keydown", k, true);
    return () => window.removeEventListener("keydown", k, true);
  }, [props]);
  const page = useRef<HTMLDivElement>(null);
  usePage(page);
  const md = useMemo(() => (r ? reportMarkdown(r) : ""), [r]);
  const usd = r ? cost(r.byModel) : 0;
  const maxHour = r ? Math.max(1, ...r.hours) : 1;

  const copy = () => navigator.clipboard.writeText(md).then(() => props.onToast("Report copied as Markdown")).catch((e) => props.onToast(String(e)));
  const save = async () => {
    try {
      const { save: pick } = await import("@tauri-apps/plugin-dialog");
      const path = await pick({ defaultPath: `corral-week-${localDay()}.md`, filters: [{ name: "Markdown", extensions: ["md"] }] });
      if (!path) return;
      await api.reportSave(path, md);
      props.onToast(`Report saved: ${path.split("/").pop()}`);
    } catch (e) { props.onToast(String(e)); }
  };

  return (
    <div className="ins-scrim" onMouseDown={props.onClose}>
      <div className="ins-sheet wr" onMouseDown={(e) => e.stopPropagation()} ref={page} role="dialog" aria-modal="true" aria-label="Your week">
        <div className="c-head">
          <span>Your week</span>
          {r && <span className="dim small">{new Date(r.from).toLocaleDateString(undefined, { day: "numeric", month: "short" })} – today</span>}
          <span className="grow" />
          <button className="btn" disabled={!r} onClick={copy}>Copy Markdown</button>
          <button className="btn" disabled={!r} onClick={save}>Save .md</button>
          <button className="c-x" title="Close (esc)" onClick={props.onClose}>×</button>
        </div>
        {err ? (
          <div className="c-empty dim">{err}</div>
        ) : !r ? (
          <div className="c-empty dim">Adding up the week…</div>
        ) : (
          <div className="wr-body">
            <div className="h-tiles">
              <div className="h-tile"><div className="tl">Turns</div><div className="tv-big">{r.turns}</div></div>
              <div className="h-tile"><div className="tl">Tokens</div><div className="tv-big">{short(sum(r.tokens))}</div><div className="dim small">≈ {dollars(usd)} at API prices</div></div>
              <div className="h-tile"><div className="tl">Commits · merges</div><div className="tv-big">{r.commits} · {r.merges}</div></div>
              <div className={"h-tile" + (r.limits ? " hot" : "")}><div className="tl">Limits · continues</div><div className="tv-big">{r.limits} · {r.continues}</div></div>
            </div>

            <div className="h-sec">Turns per day</div>
            <div className="wr-days">
              {r.byDay.map((d) => (
                <div key={d.key} className="wr-day" title={`${d.key}: ${d.n} turns`}>
                  <span style={{ height: `${(d.n / Math.max(1, ...r.byDay.map((x) => x.n))) * 100}%` }} />
                  <small className="dim">{dayLabel(d.key)}</small>
                </div>
              ))}
            </div>

            <div className="wr-grid">
              <div>
                <div className="h-sec">Turns by agent</div>
                <Bars rows={r.turnsByAgent.map((c) => ({ label: c.key, n: c.n }))} />
                <div className="h-sec">Turns by account</div>
                <Bars rows={r.turnsByAccount.map((c) => ({ label: c.key, n: c.n }))} />
              </div>
              <div>
                <div className="h-sec">Tokens by model</div>
                <Bars rows={r.byModel.map(([m, t]) => ({ label: m, n: sum(t), hint: `${short(sum(t))} · ${dollars(cost([[m, t]]))}` }))} />
                <div className="h-sec">By project <span className="dim">{r.activeMinutes ? `· agents worked ${hm(r.activeMinutes)}` : ""}</span></div>
                <Bars rows={(() => { const pc = projectCost(r); return r.byProject.map(([p, t]) => ({ label: p, n: pc.get(p) || sum(t) / 1e6, hint: `≈${dollars(pc.get(p) ?? 0)} · ${short(sum(t))} · ${hm(r.minutesByProject?.find((m) => m.key === p)?.n ?? 0)}` })); })()} />
              </div>
            </div>

            <div className="h-sec">Busiest hours <span className="dim">{busiest(r.hours).map(hourLabel).join(" · ")}</span></div>
            <div className="wr-hours">
              {r.hours.map((n, h) => (
                <span key={h} title={`${hourLabel(h)}: ${n} turns`} style={{ opacity: 0.12 + (n / maxHour) * 0.88 }} />
              ))}
            </div>
            <div className="wr-hl dim small"><span>12am</span><span>6am</span><span>12pm</span><span>6pm</span><span>11pm</span></div>

            {r.commitsByChat.length > 0 && (
              <>
                <div className="h-sec">Commits by chat</div>
                <Bars rows={r.commitsByChat.map((c) => ({ label: c.title, n: c.commits }))} />
              </>
            )}
            {r.limitsByAccount.length > 0 && (
              <>
                <div className="h-sec">Limits hit</div>
                <Bars rows={r.limitsByAccount.map((c) => ({ label: c.key, n: c.n }))} />
              </>
            )}
            <div className="dim small wr-note">Costs are API-price estimates, not a bill. Turns by account and hours count from when this report was added.</div>
          </div>
        )}
      </div>
    </div>
  );
}

/** On Mondays, one notification that last week's report is ready. */
export function useMondayNudge() {
  useEffect(() => {
    const check = () => {
      const now = new Date();
      if (now.getDay() !== 1 || now.getHours() < 9) return;
      const key = "corral.weeklyNudge";
      const today = localDay(now);
      try {
        if (localStorage.getItem(key) === today) return;
        localStorage.setItem(key, today);
      } catch {
        return;
      }
      insightsApi
        .weeklyReport()
        .then((r) => {
          if (!r.turns) return;
          api.notify("Your week in Corral", `${r.turns} turns · ${short(sum(r.tokens))} tokens · ${r.commits} commits. Open it from Home → Your week.`).catch(() => {});
        })
        .catch(() => {});
    };
    check();
    const t = window.setInterval(check, 30 * 60_000);
    return () => clearInterval(t);
  }, []);
}
