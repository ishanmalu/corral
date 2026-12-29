// Autopilot in the UI: the right-click menu, the palettes (queue, keep going,
// daily, compare, inbox), sidebar chips, settings and the usage history chart.
// The engine itself runs in corral-core (autopilot.rs); this only drives it.
// Split out of App.tsx; App passes in what it needs as `AutoDeps`.
import { cacheWarning, smartsApi } from "./usageSmarts";
import { useEffect, useState } from "react";
import { api, type Chat, type Profile, type Sample, type Snapshot } from "./api";
import type { PaletteItem } from "./Palette";
import { clockTime, type Usage } from "./usage";
import { parseRun } from "./autopilot";
import { schedulePalette } from "./automationUi";
import { keyLabel } from "./keys";

export type AutoMode = "queue" | "run" | "daily" | "compare" | "inbox" | "schedule";
export type MenuItem = { label: string; run: () => void; danger?: boolean; confirm?: string } | "sep";
export interface PaletteSpec {
  title?: string;
  placeholder: string;
  items: PaletteItem[];
  extra?: (q: string) => PaletteItem | null;
  footer?: string;
}

export interface AutoDeps {
  snap: Snapshot | null;
  profiles: Profile[];
  usage: Record<string, Usage>;
  running: Set<string>;
  /** Idle right now (turn finished, nothing pending). */
  isIdle: (id: string) => boolean;
  statusOf: (c: Chat) => string;
  waitingMessage: (id: string) => string;
  refresh: () => Promise<unknown>;
  say: (m: string) => void;
  openChat: (id: string, mode?: "view" | "fresh" | "resume") => Promise<void> | void;
  openAuto: (id: string | null, mode: AutoMode) => void;
  close: () => void;
  answer: (c: Chat, yes: boolean) => void;
  canAnswer: (c: Chat) => boolean;
  /** What it wants to do; "" when Corral can't tell, and then Allow isn't offered. */
  asking: (c: Chat) => string;
  showGrid: (ids: string[]) => void;
  openReview: (id: string) => void;
  saveTemplate?: (c: Chat) => void;
}

/** Agents the autopilot can drive (Corral sees their turns end). */
export const AUTO_AGENTS = new Set(["claude", "codex"]);

/** % left of the tighter window, or null when unknown. */
export function leftOf(u: Usage | undefined): number | null {
  const l = [u?.session?.left, u?.weekly?.left, u?.modelWeekly?.left].filter((x): x is number => x != null);
  return l.length ? Math.round(Math.min(...l)) : null;
}

/** Same kind of account with the most room (for new chats, compare, moves). */
export function roomiest(profiles: Profile[], usage: Record<string, Usage>, agent: string, except?: string): Profile | undefined {
  return profiles
    .filter((p) => p.agent === agent && p.id !== except)
    .map((p) => ({ p, l: leftOf(usage[p.id]) ?? -1 }))
    .sort((a, b) => b.l - a.l)[0]?.p;
}

/** " · 62% left · most room" for the account picker. */
export function roomHint(p: Profile, profiles: Profile[], usage: Record<string, Usage>): string {
  const mine = leftOf(usage[p.id]);
  if (mine == null) return "";
  const best = profiles.filter((o) => o.agent === p.agent).length > 1 && roomiest(profiles, usage, p.agent)?.id === p.id;
  return ` · ${mine}% left${best ? " · most room" : ""}`;
}

const wrap = (d: AutoDeps, p: Promise<unknown>, msg?: string) =>
  p
    .then(() => {
      d.refresh();
      if (msg) d.say(msg);
    })
    .catch((e) => d.say(String(e)));

/** Right-click items for a chat the autopilot can drive. */
export function autoMenu(d: AutoDeps, c: Chat, agent: string): MenuItem[] {
  const a = c.auto;
  // Accounts with no room left aren't worth moving to.
  const others = agent === "claude" ? d.profiles.filter((o) => o.agent === "claude" && o.id !== c.profileId && (leftOf(d.usage[o.id]) ?? 100) > 1) : [];
  return [
    "sep",
    { label: `Review changes…  ${keyLabel("fullreview")}`.trimEnd(), run: () => d.openReview(c.id) },
    a?.resumeAt
      ? { label: `Cancel continue at ${clockTime(a.resumeAt)}`, run: () => wrap(d, api.setResume(c.id, null)) }
      : { label: "Continue when limit resets", run: () => wrap(d, api.setResume(c.id, 0).then((x) => d.say(`Will continue at ${clockTime(x.resumeAt!)}`))) },
    { label: a?.queue.length ? `Queue (${a.queue.length})…` : "Queue a prompt…", run: () => d.openAuto(c.id, "queue") },
    a?.run ? { label: "Stop task run", run: () => wrap(d, api.stopRun(c.id)) } : { label: "Keep going until done…", run: () => d.openAuto(c.id, "run") },
    a?.daily
      ? { label: `Stop daily prompt (${a.daily.at})`, run: () => wrap(d, api.setDaily(c.id, null, "")) }
      : { label: "Send a prompt every day…", run: () => d.openAuto(c.id, "daily") },
    { label: a?.schedules?.length ? `Schedules (${a.schedules.length})…` : "Schedule a prompt (cron, commit, files)…", run: () => d.openAuto(c.id, "schedule") },
    ...(c.origin
      ? [{ label: a?.reviewGate ? "✓ Review before commit" : "Review before commit", run: () => wrap(d, api.setReviewGate(c.id, !a?.reviewGate), a?.reviewGate ? "Commits no longer wait for a review" : "The agent's commits now wait until you review its changes") }]
      : []),
    { label: "Compare: try a prompt twice…", run: () => d.openAuto(c.id, "compare") },
    ...(d.saveTemplate ? [{ label: "Save as template…", run: () => d.saveTemplate!(c) }] : []),
    ...others.flatMap((o) => {
      const l = leftOf(d.usage[o.id]);
      const me = d.profiles.find((x) => x.id === c.profileId);
      return [{
        confirm: cacheWarning(c.id, me),
        label: `Move to ${o.name}${l != null ? ` · ${l}% left` : ""}`,
        run: () =>
          wrap(
            d,
            api.moveChat(c.id, o.id).then(() => d.openChat(c.id, "view")),
            a?.resumeAt ? `Moved to ${o.name} · continuing there` : `Moved to ${o.name} · same conversation`,
          ),
      }, {
        confirm: cacheWarning(c.id, me),
        label: `Fresh chat on ${o.name} with handoff`,
        run: () =>
          wrap(d, smartsApi.handoffChat(c.id, o.id).then((n) => d.openChat(n.id, "view")), `Fresh chat on ${o.name} · handoff summary sent`),
      }];
    }),
    "sep",
  ];
}

/** The palette for an autopilot mode, or null to fall through. */
export function autoPalette(d: AutoDeps, mode: string | null, chat: Chat | undefined): PaletteSpec | null {
  if (mode === "inbox") return inbox(d);
  if (!chat) return null;
  const id = chat.id;
  if (mode === "queue") {
    const q = chat.auto?.queue ?? [];
    const idle = d.isIdle(id) && d.running.has(id) && !q.length;
    return {
      title: `Queue · ${chat.title}`,
      placeholder: "A prompt to send when the current turn ends…",
      items: q.map((text, i) => ({
        id: `q${i}`,
        label: `${i + 1}. ${text}`,
        hint: "↵ remove",
        confirm: "↵ again to remove",
        run: () => wrap(d, api.setQueue(id, q.filter((_, j) => j !== i))),
      })),
      extra: (t) =>
        t.trim()
          ? {
              id: "__queue",
              label: t.trim(),
              hint: idle ? "send now (it's idle)" : "add to the queue",
              run: () => {
                d.close();
                // Idle right now: no reason to wait for a turn to end.
                wrap(d, idle ? api.sendPrompt(id, t.trim()) : api.queuePrompt(id, t.trim()));
              },
            }
          : null,
      footer: q.length ? "Type to add another · pick one to remove it" : "Each prompt is sent when the previous turn ends · works with the window closed",
    };
  }
  if (mode === "schedule") return schedulePalette(chat, () => { d.close(); d.refresh(); }, d.say);
  if (mode === "run") {
    return {
      title: `Keep going · ${chat.title}`,
      placeholder: "What should it keep working on? e.g. make all tests pass",
      items: [],
      extra: (t) => {
        const { text, max, check } = parseRun(t);
        return text
          ? {
              id: "__run",
              label: text,
              hint: check ? `until \`${check}\` passes · up to ${max} turns` : `start · up to ${max} turns`,
              run: async () => {
                d.close();
                if (!d.running.has(id) && !chat.structured) await d.openChat(id, chat.hasConversation ? "resume" : "fresh");
                wrap(d, check ? api.startRunUntil(id, text, max, check) : api.startRun(id, text, max));
              },
            }
          : null;
      },
      footer: "Sent again after each turn until it ends with “TASK COMPLETE”, or add “until: bun test” to stop when that command passes · “x20” at the end for 20 turns (default 10)",
    };
  }
  if (mode === "daily") {
    return {
      title: `Every day · ${chat.title}`,
      placeholder: "09:00 check for failing tests and fix them",
      items: [],
      extra: (t) => {
        const m = t.trim().match(/^(\d{1,2}):(\d{2})\s+(.+)$/);
        if (!m) return null;
        const at = `${m[1].padStart(2, "0")}:${m[2]}`;
        return {
          id: "__daily",
          label: m[3],
          hint: `every day at ${at}`,
          run: () => {
            d.close();
            wrap(d, api.setDaily(id, at, m[3]), `Daily at ${at} · sent by Corral, or queued if it's busy`);
          },
        };
      },
      footer: "Start with a time (24h), then the prompt · runs while Corral is open, even with the window closed",
    };
  }
  if (mode === "compare") {
    const p = d.profiles.find((x) => x.id === chat.profileId);
    const folder = chat.origin ?? chat.cwd;
    const other = p ? roomiest(d.profiles, d.usage, p.agent, p.id) : undefined;
    return {
      title: `Compare · ${chat.title}`,
      placeholder: "The prompt to try twice, each in its own git worktree…",
      items: [],
      extra: (t) =>
        t.trim() && p
          ? {
              id: "__compare",
              label: t.trim(),
              hint: other ? `${p.name} vs ${other.name}` : `twice on ${p.name}`,
              run: async () => {
                d.close();
                try {
                  const accounts = [p, other ?? p];
                  const made = await Promise.all(accounts.map((a) => api.createChat(a.id, folder, true)));
                  await Promise.all(made.map((c) => api.sendPrompt(c.id, t.trim())));
                  await d.refresh();
                  await d.openChat(made[0].id, "view");
                  d.showGrid([made[1].id]);
                  d.say("Two attempts side by side · open ± on each to compare and merge the better one");
                } catch (e) {
                  d.say(String(e));
                }
              },
            }
          : null,
      footer: `Both start from ${folder.split("/").pop()} in separate worktrees, ${other ? "on two accounts" : "on the same account"}`,
    };
  }
  return null;
}

/** ⌘J: everything that needs you or is running on its own, in one list. */
function inbox(d: AutoDeps): PaletteSpec {
  const chats = (d.snap?.chats ?? []).filter((c) => !c.archived);
  const items: PaletteItem[] = [];
  const paused = chats.filter((c) => c.auto?.resumeAt);
  for (const c of chats.filter((c) => d.statusOf(c) === "waiting")) {
    const what = d.asking(c);
    const msg = what || d.waitingMessage(c.id) || "needs you";
    items.push({ id: "w" + c.id, label: `◍ ${c.title}`, hint: msg, run: () => d.openChat(c.id) });
    if (d.canAnswer(c)) {
      if (what) items.push({ id: "y" + c.id, label: `   Allow · ${c.title}`, hint: msg, run: () => { d.answer(c, true); d.close(); } });
      items.push({ id: "n" + c.id, label: `   Deny · ${c.title}`, hint: msg, run: () => { d.answer(c, false); d.close(); } });
    }
  }
  for (const c of chats.filter((c) => d.statusOf(c) === "done")) items.push({ id: "d" + c.id, label: `✓ ${c.title}`, hint: "finished · check it", run: () => d.openChat(c.id) });
  if (paused.length)
    items.push({
      id: "__all",
      label: paused.length === 1 ? "Continue the paused chat" : `Continue all ${paused.length} paused chats`,
      hint: "now, or on the account with most room",
      run: () => {
        d.close();
        api.continueAll().then((n) => { d.refresh(); d.say(n ? `Continued ${n} chat${n > 1 ? "s" : ""}` : "None could continue yet: every account is still out"); }).catch((e) => d.say(String(e)));
      },
    });
  for (const c of paused) items.push({ id: "p" + c.id, label: `⏸ ${c.title}`, hint: `continues at ${clockTime(c.auto!.resumeAt!)}`, run: () => d.openChat(c.id) });
  for (const c of chats.filter((c) => c.auto?.run)) items.push({ id: "r" + c.id, label: `↻ ${c.title}`, hint: `task run ${c.auto!.run!.done + 1}/${c.auto!.run!.max}: ${c.auto!.run!.prompt}`, run: () => d.openChat(c.id) });
  for (const c of chats.filter((c) => c.auto?.queue.length)) items.push({ id: "q" + c.id, label: `≡ ${c.title}`, hint: `${c.auto!.queue.length} queued`, run: () => d.openChat(c.id) });
  return {
    title: "Inbox",
    placeholder: items.length ? "Needs you, paused, and running on its own…" : "All clear · nothing needs you",
    items,
    footer: "↵ open · Allow / Deny answer without opening",
  };
}

/** Sidebar chips: task run, queue, daily, paused. */
export function AutoChips({ c }: { c: Chat }) {
  const a = c.auto;
  if (!a) return null;
  return (
    <>
      {a.run && <span className="chip run" title={`Task run: ${a.run.prompt}`}>↻ {a.run.done + 1}/{a.run.max}</span>}
      {!!a.queue.length && <span className="chip queue" title={a.queue.map((q, i) => `${i + 1}. ${q}`).join("\n")}>≡{a.queue.length}</span>}
      {a.daily && <span className="chip daily" title={`Every day at ${a.daily.at}: ${a.daily.prompt}`}>⏰</span>}
      {a.resumeAt && <span className="chip resume" title="Continues by itself when the limit resets · right-click to cancel">⏸ {clockTime(a.resumeAt)}</span>}
    </>
  );
}

/** Settings card: what Corral may do on its own. */
export function AutopilotSettings({ snap, onChange }: { snap: Snapshot; onChange: () => void }) {
  const c = snap.claude;
  const [topic, setTopic] = useState(c.ntfyTopic ?? "");
  const [server, setServer] = useState(c.ntfyServer ?? "https://ntfy.sh");
  const save = (patch: Partial<Snapshot["claude"]>) => api.changeClaudePrefs(() => patch).then(onChange);
  const generate = () => {
    const abc = "abcdefghijklmnopqrstuvwxyz234567";
    const t = "corral-" + Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => abc[b & 31]).join("");
    setTopic(t);
    save({ ntfyTopic: t });
  };
  const toggles: [keyof Snapshot["claude"], string][] = [
    ["notifyApprovals", "Needs approval"],
    ["notifyFinished", "Finished"],
    ["notifyAutopilot", "Autopilot acted"],
  ];
  return (
    <div className="card">
      <div className="card-h"><span>Autopilot</span><span className="dim small">what Corral does between turns</span></div>
      {c.permissionMode === "bypassPermissions" && (
        <p className="small" style={{ color: "var(--warn, #e5a50a)", margin: "0 0 8px" }}>
          Permission mode is “bypass”: daily prompts and Keep going will run commands unattended, with no approval.
        </p>
      )}
      <div className="form" style={{ border: 0, padding: 0 }}>
        <div className="lbl">
          <span>On a limit</span>
          <div className="seg">
            <button className={!c.autoSwitch ? "on" : ""} aria-pressed={!!(!c.autoSwitch)} onClick={() => save({ autoSwitch: false })}>Wait for the reset</button>
            <button className={c.autoSwitch ? "on" : ""} aria-pressed={!!(c.autoSwitch)} onClick={() => save({ autoSwitch: true })}>Move to the account with most room</button>
          </div>
        </div>
        <div className="lbl">
          <span>Notify me</span>
          <div className="seg">
            {toggles.map(([k, label]) => (
              <button key={k} className={c[k] !== false ? "on" : ""} aria-pressed={c[k] !== false} onClick={() => save({ [k]: c[k] === false })}>
                {label}
              </button>
            ))}
          </div>
        </div>
        <div className="lbl">
          <span>Quiet hours</span>
          <div className="seg" style={{ gap: 6, alignItems: "center" }}>
            <input type="time" aria-label="Quiet from" value={c.quietFrom ?? ""} onChange={(e) => save({ quietFrom: e.target.value || null })} />
            <span className="dim small">to</span>
            <input type="time" aria-label="Quiet to" value={c.quietTo ?? ""} onChange={(e) => save({ quietTo: e.target.value || null })} />
          </div>
        </div>
        <div className="lbl">
          <span>Phone</span>
          <div className="seg" style={{ gap: 6, flexWrap: "wrap" }}>
            <input
              value={topic}
              placeholder="ntfy topic, e.g. corral-7f3k2"
              onChange={(e) => setTopic(e.target.value)}
              onBlur={() => save({ ntfyTopic: topic.trim() || null })}
              style={{ minWidth: 220 }}
            />
            <button onClick={generate}>Generate</button>
          </div>
        </div>
        <div className="lbl">
          <span>ntfy server</span>
          <div className="seg">
            <input
              value={server}
              placeholder="https://ntfy.sh"
              onChange={(e) => setServer(e.target.value)}
              onBlur={() => save({ ntfyServer: server.trim().replace(/\/+$/, "") || "https://ntfy.sh" })}
              style={{ minWidth: 220 }}
            />
          </div>
        </div>
      </div>
      <p className="dim small" style={{ marginTop: 8 }}>
        A limit always schedules a continue at the reset. Quiet hours silence desktop notifications only. With a phone topic, Corral posts
        to your ntfy server when a chat hits a limit, a task run ends, a daily prompt runs, or a chat asks for approval: install the ntfy
        app and subscribe to the same topic. Messages carry chat titles, not their content; anyone who knows the topic can read them, so
        use Generate for one that's hard to guess.
      </p>
    </div>
  );
}

/** Settings → Accounts: the last 7 days of each account's limits. */
export function UsageHistory({ profiles }: { profiles: Profile[] }) {
  const [hist, setHist] = useState<Record<string, Sample[]>>({});
  useEffect(() => {
    api.usageHistory().then(setHist).catch(() => {});
  }, []);
  const shown = profiles.filter((p) => (hist[p.id]?.length ?? 0) > 1);
  if (!shown.length) return null;
  const W = 560;
  const H = 70;
  const from = Date.now() - 7 * 24 * 3600_000;
  const x = (t: number) => (((t - from) / (7 * 24 * 3600_000)) * W).toFixed(1);
  const y = (v: number) => (H - (v / 100) * H).toFixed(1);
  const line = (pts: Sample[], k: "s" | "w") =>
    pts.filter((s) => s[k] != null && s.at >= from).map((s, i) => `${i ? "L" : "M"}${x(s.at)},${y(s[k]!)}`).join("");
  return (
    <div className="card uh">
      <div className="card-h">
        <span>Usage, last 7 days</span>
        <span className="dim small"><i className="uh-k s" /> 5-hour <i className="uh-k w" /> weekly · % used</span>
      </div>
      {shown.map((p) => (
        <div key={p.id} className="uh-row">
          <span className="uh-name"><span className="pn-dot" style={{ background: p.color || "var(--t3)" }} /> {p.name}</span>
          <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" className="uh-svg" role="img" aria-label={`${p.name} usage, last 7 days`}>
            {[1, 2, 3, 4, 5, 6].map((d) => (
              <line key={d} x1={(d * W) / 7} x2={(d * W) / 7} y1={0} y2={H} className="uh-grid" />
            ))}
            <path d={line(hist[p.id], "s")} className="uh-s" />
            <path d={line(hist[p.id], "w")} className="uh-w" />
          </svg>
        </div>
      ))}
    </div>
  );
}
