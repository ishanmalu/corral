// Usage smarts: account routing, limit forecasts, cost of the last turn, the
// prompt-cache clock, context health and handoff notes. Logic lives in
// corral-core/src/routing.rs; this file is the UI and its small helpers.
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Chat, Profile } from "./api";
import type { Hooked } from "./Sidebar";
import { clockTime, cost, dollars, short } from "./usage";
import { useArm } from "./useArm";
import "./usageSmarts.css";

type Tok = { input: number; output: number; cacheWrite: number; cacheRead: number };
export interface Headroom { id: string; name: string; score: number; left: number | null; runsOut: number | null; why: string }
export interface Forecast { session: number | null; weekly: number | null; first: number | null; switchTo: [string, string] | null }

export const smartsApi = {
  route: (agent: string, folder: string | null = null, model: string | null = null) => invoke<Headroom[]>("route_accounts", { agent, folder, model }),
  routedProfile: (profile: string, folder: string, model: string | null = null) => invoke<string>("routed_profile", { profile, folder, model }),
  forecasts: () => invoke<Record<string, Forecast>>("limit_forecasts"),
  smartRouting: () => invoke<boolean>("smart_routing"),
  setSmartRouting: (on: boolean) => invoke<void>("set_smart_routing", { on }),
  handoffChat: (id: string, to: string | null = null) => invoke<Chat>("handoff_chat", { id, to }),
};

// ---- forecasts -------------------------------------------------------------------

/** Run-out forecasts per account; refreshed when `key` changes and every minute. */
export function useForecasts(key: unknown): Record<string, Forecast> {
  const [f, setF] = useState<Record<string, Forecast>>({});
  useEffect(() => {
    let live = true;
    const load = () => smartsApi.forecasts().then((x) => live && setF(x ?? {})).catch(() => {});
    load();
    const t = window.setInterval(() => !document.hidden && load(), 60_000);
    return () => {
      live = false;
      window.clearInterval(t);
    };
  }, [key]);
  return f;
}

/** Only forecasts inside this horizon are worth a mention. */
const SOON_MS = 5 * 3600_000;

/** The account that runs out first (within 5 hours), for the menu bar. */
export function soonest(profiles: Profile[], f: Record<string, Forecast>, now = Date.now()): { p: Profile; at: number } | null {
  let best: { p: Profile; at: number } | null = null;
  for (const p of profiles) {
    const at = f[p.id]?.first;
    if (at && at > now && at - now < SOON_MS && (!best || at < best.at)) best = { p, at };
  }
  return best;
}

/** Soonest "runs out at" time across accounts, when one is on pace to run out soon. */
export function soonestRunOut(profiles: Profile[], f: Record<string, Forecast>): number | null {
  return soonest(profiles, f)?.at ?? null;
}

/** Menu bar title plus a short "↓5:44" when an account is burning fast and the user asked for it. */
export function forecastTray(title: string, profiles: Profile[], f: Record<string, Forecast>, on = true): string {
  const s = on ? soonest(profiles, f) : null;
  if (!s) return title;
  const t = new Date(s.at).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" }).replace(/\s?[AP]M$/i, "");
  const note = `↓${t}`;
  return title ? `${title} ${note}` : note;
}

/** "→ switch to Max before then", under an account's meters (menu bar panel). */
export function SwitchHint({ profileId, f }: { profileId: string; f: Record<string, Forecast> }) {
  const x = f[profileId];
  if (!x?.first || !x.switchTo) return null;
  return <span className="us-hint" title="This account has room and isn't on track to run out">→ switch to {x.switchTo[1]} before {clockTime(x.first)}</span>;
}

// ---- routing ---------------------------------------------------------------------

/**
 * The account a new chat should start on. With smart routing on, the one with
 * clearly more headroom; otherwise `p`, plus a tip when another has much more room.
 */
export async function routeNewChat(p: Profile, folder: string, model: string | null, profiles: Profile[], say: (m: string) => void): Promise<Profile> {
  if (p.agent !== "claude" && p.agent !== "codex") return p;
  try {
    if (await smartsApi.smartRouting()) {
      const id = await smartsApi.routedProfile(p.id, folder, model);
      const to = profiles.find((x) => x.id === id);
      if (to && to.id !== p.id) {
        say(`Smart routing: started on ${to.name}, it has more room than ${p.name}`);
        return to;
      }
      return p;
    }
    const ranked = await smartsApi.route(p.agent, folder, model);
    const mine = ranked.find((h) => h.id === p.id);
    const best = ranked[0];
    if (best && mine && best.id !== p.id && best.score > mine.score + 25) say(`Tip: ${best.name} has more room (${best.why}) · turn on smart routing in Settings → Accounts`);
  } catch {
    /* routing is a nicety; never block a new chat */
  }
  return p;
}

export function SmartRoutingSetting() {
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => {
    smartsApi.smartRouting().then(setOn).catch(() => setOn(false));
  }, []);
  return (
    <label className="us-setting">
      <input type="checkbox" checked={!!on} disabled={on == null} onChange={(e) => {
          const v = e.target.checked;
          smartsApi.setSmartRouting(v).then(() => setOn(v)).catch(() => {});
        }} />
      <span>
        <b>Smart routing</b>
        <span className="dim"> · new chats and board tasks start on the account with the most headroom (5-hour and weekly room, reset times, pace and model)</span>
      </span>
    </label>
  );
}

/** Where sign-in links from agents open: Corral's private window per account, or a real browser. */
export function SigninBrowserSetting() {
  const [st, setSt] = useState<{ pick: string; installed: string[] } | null>(null);
  useEffect(() => { invoke<{ pick: string; installed: string[] }>("signin_browser_get").then(setSt).catch(() => {}); }, []);
  if (!st) return null;
  const name = (b: string) => b.replace(" Browser", "").replace("Google ", "").replace("Microsoft ", "");
  const opts = [["corral", "Corral window"], ["default", "Default browser"], ...st.installed.map((b) => [b, name(b)])];
  return (
    <div className="us-setting">
      <span>
        <b>Sign-in opens in</b>
        <span className="dim"> · {st.pick === "corral"
          ? "a private window per account, so each account keeps its own login"
          : "your browser, where you're already signed in. Use a different browser profile per account if they share one Google login"}</span>
      </span>
      <div className="seg" style={{ marginTop: 6 }}>
        {opts.map(([v, l]) => (
          <button key={v} className={st.pick === v ? "on" : ""} onClick={() => invoke("signin_browser_set", { pick: v }).then(() => setSt({ ...st, pick: v })).catch(() => {})}>{l}</button>
        ))}
      </div>
    </div>
  );
}

// ---- cost of the last turn ------------------------------------------------------

export interface TurnCost { tokens: number; usd: number; at: number }
const sum = (t: Tok) => t.input + t.output + t.cacheWrite + t.cacheRead;

/** Token and cost growth per chat since the previous reading: the turn that just finished. */
export function turnDelta(prev: [string, Tok][] | undefined, next: [string, Tok][]): [string, Tok][] | null {
  if (!prev) return null;
  const before = new Map(prev);
  const out: [string, Tok][] = [];
  for (const [m, t] of next) {
    const b = before.get(m) ?? { input: 0, output: 0, cacheWrite: 0, cacheRead: 0 };
    const d = { input: t.input - b.input, output: t.output - b.output, cacheWrite: t.cacheWrite - b.cacheWrite, cacheRead: t.cacheRead - b.cacheRead };
    if (sum(d) > 0) out.push([m, d]);
  }
  return out.length ? out : null;
}

export function useTurnCosts(tokens: Record<string, [string, Tok][]>): Record<string, TurnCost> {
  const prev = useRef<Record<string, [string, Tok][]>>({});
  const [costs, setCosts] = useState<Record<string, TurnCost>>({});
  useEffect(() => {
    const add: Record<string, TurnCost> = {};
    for (const [id, by] of Object.entries(tokens)) {
      const d = turnDelta(prev.current[id], by);
      if (d) add[id] = { tokens: d.reduce((a, [, t]) => a + sum(t), 0), usd: cost(d), at: Date.now() };
      prev.current[id] = by;
    }
    if (Object.keys(add).length) setCosts((c) => ({ ...c, ...add }));
  }, [tokens]);
  return costs;
}

// ---- prompt cache -----------------------------------------------------------------

/** Claude subscriptions keep the prompt cache about an hour; API keys and others ~5 minutes. */
export const cacheWindowMs = (p: Profile | undefined) => (p?.agent === "claude" && !p.provider ? 60 : 5) * 60_000;

/** When each chat's last turn ended (from hook state), for the cache clock. */
const lastTurn = new Map<string, number>();
export function useCacheClock(hooked: Record<string, Hooked>) {
  useEffect(() => {
    for (const [id, h] of Object.entries(hooked)) if (h.state === "idle" && h.since) lastTurn.set(id, h.since);
  }, [hooked]);
}

/** Warm cache: minutes left in its window; null when nothing is known. */
export function cacheLeft(chatId: string, p: Profile | undefined, now = Date.now()): number | null {
  const at = lastTurn.get(chatId);
  if (!at) return null;
  return Math.max(0, Math.round((at + cacheWindowMs(p) - now) / 60_000));
}

/** What the button says before an action throws away a warm cache (it takes a second click). Undefined: nothing to lose. */
export function cacheWarning(chatId: string, p: Profile | undefined): string | undefined {
  return cacheLeft(chatId, p) ? "Cache is warm, next reply costs more. Move?" : undefined;
}

// ---- the strip under the chat header ---------------------------------------------

export function SmartsBar(props: {
  chat: Chat;
  profile: Profile;
  profiles: Profile[];
  turn?: TurnCost;
  context?: { used: number; window: number; model: string };
  forecast?: Forecast;
  idle: boolean;
  send: (text: string) => void;
  openChat: (id: string, mode?: "view" | "fresh" | "resume") => unknown;
  refresh: () => unknown;
  say: (m: string) => void;
  /** Only the warnings: no last-turn cost or cache state. */
  brief?: boolean;
}) {
  const { chat, profile } = props;
  const [, tick] = useState(0);
  useEffect(() => {
    const t = window.setInterval(() => tick((n) => n + 1), 30_000);
    return () => window.clearInterval(t);
  }, []);
  const [hid, setHid] = useState<string | null>(null);
  const claude = profile.agent === "claude";
  const pct = props.context ? Math.min(100, Math.round((100 * props.context.used) / props.context.window)) : null;
  const left = cacheLeft(chat.id, profile);
  const fc = props.forecast;
  const soon = fc?.first && fc.first - Date.now() < 90 * 60_000 ? fc.first : null;

  const [armed, arm] = useArm(4000);
  const [handing, setHanding] = useState(false);
  const handoff = async (to: string | null) => {
    if (handing || (to && cacheWarning(chat.id, profile) && !arm(to))) return;
    setHanding(true);
    try {
      const c = await smartsApi.handoffChat(chat.id, to);
      await props.refresh();
      await props.openChat(c.id, "view");
      props.say(`Fresh chat${to ? ` on ${props.profiles.find((p) => p.id === to)?.name}` : ""} · handoff summary sent`);
    } catch (e) {
      props.say(String(e));
    } finally {
      setHanding(false);
    }
  };

  const warnCtx = claude && pct != null && pct >= 80 && hid !== "ctx";
  const warnLimit = !!soon && hid !== "lim";
  const info = !props.brief && (!!props.turn || (claude && left != null));
  if (!info && !warnCtx && !warnLimit) return null;
  return (
    <div className="us-bar" role="status">
      {info && props.turn && (
        <span className="us-chip" title={`The last turn used ${props.turn.tokens.toLocaleString()} tokens (cache reads included).\nCost is an estimate at API list prices; plans aren't billed per token.`}>
          last turn {short(props.turn.tokens)} tok · ≈{dollars(props.turn.usd)}
        </span>
      )}
      {info && claude && left != null && (
        <span
          className={"us-chip" + (left > 0 ? " warm" : " cold")}
          title={left > 0 ? `Prompt cache probably warm for ~${left} more min. Switching model or account now throws it away.` : "Prompt cache has likely expired: the next reply re-reads the whole conversation at full price."}
        >
          {left > 0 ? `cache warm · ${left}m` : "cache cold"}
        </span>
      )}
      {warnLimit && (
        <span className="us-warn">
          {profile.name} runs out ~{clockTime(soon!)} at this pace
          {fc?.switchTo && claude && (
            <>
              <button disabled={handing} onClick={() => handoff(fc.switchTo![0])} title="Fresh chat on that account, seeded with a summary of this one">{armed === fc.switchTo[0] ? cacheWarning(chat.id, profile) ?? "Move?" : `Continue on ${fc.switchTo[1]}`}</button>
            </>
          )}
          <button className="x" aria-label="Dismiss" onClick={() => setHid("lim")}>×</button>
        </span>
      )}
      {warnCtx && (
        <span className="us-warn">
          Context {pct}% full
          <button disabled={!props.idle} title={props.idle ? "Summarise the conversation in place" : "Wait for the turn to end"} onClick={() => props.send("/compact")}>/compact</button>
          <button disabled={handing} title="New chat in this folder, seeded with a summary of this one" onClick={() => handoff(null)}>Fresh chat with handoff</button>
          <button className="x" aria-label="Dismiss" onClick={() => setHid("ctx")}>×</button>
        </span>
      )}
    </div>
  );
}
