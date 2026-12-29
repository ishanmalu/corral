// Automation UI (engine: corral-core/src/automation.rs): schedules palette,
// the Settings card (review gate, second opinion, routine models, spending
// plans), plan badges and second-opinion notes for the review screen.
import { useEffect, useState } from "react";
import { api, type AutomationPrefs, type Chat, type PlanStatus, type ReviewNote, type Schedule, type Snapshot } from "./api";
import type { PaletteItem } from "./Palette";
import { withKey } from "./keys";

const MODELS = [
  ["", "Chat's own model"],
  ["haiku", "Haiku"],
  ["sonnet", "Sonnet"],
  ["opus", "Opus"],
] as const;

export function describe(s: Schedule): string {
  const t = s.trigger;
  if (t.kind === "cron") return `cron ${t.expr}`;
  if (t.kind === "commit") return "on a new commit";
  return `when ${t.glob} changes`;
}

/** The "Schedules" palette for one chat. */
export function schedulePalette(chat: Chat, done: () => void, say: (m: string) => void) {
  const list = chat.auto?.schedules ?? [];
  return {
    title: `Schedules · ${chat.title}`,
    placeholder: "cron 0 9 * * 1-5 run the tests · commit review it · files src/**/*.rs …",
    items: list.map(
      (s): PaletteItem => ({
        id: "s" + s.id,
        label: s.prompt,
        hint: `${describe(s)} · ↵ remove`,
        confirm: "↵ again to remove",
        run: () => api.setSchedules(chat.id, list.filter((x) => x.id !== s.id)).then(done).catch((e) => say(String(e))),
      }),
    ),
    extra: (q: string): PaletteItem | null =>
      /^(cron|commit|files)\s+\S/i.test(q.trim())
        ? {
            id: "__sched",
            label: q.trim(),
            hint: "add schedule",
            run: () =>
              api
                .addSchedule(chat.id, q.trim())
                .then(() => {
                  done();
                  say("Schedule added · sent when it fires, or queued if the chat is busy");
                })
                .catch((e) => say(String(e))),
          }
        : null,
    footer: "cron: minute hour day month weekday · commit: a new commit in this repo · files: a glob, checked every 20 s",
  };
}

/** Plan status for every account, refreshed each minute. */
export function usePlans(): Record<string, PlanStatus> {
  const [plans, setPlans] = useState<Record<string, PlanStatus>>({});
  useEffect(() => {
    const load = () => api.planStatus().then(setPlans).catch(() => {});
    load();
    const t = setInterval(() => !document.hidden && load(), 60_000);
    return () => clearInterval(t);
  }, []);
  return plans;
}

export function PlanBadge({ p }: { p?: PlanStatus }) {
  if (!p) return null;
  return (
    <span
      className={`plan-badge ${p.over ? "over" : ""}`}
      title={`Plan: under ${p.target}% this week · ${Math.round(p.used)}% used, even pace ${Math.round(p.pace)}%, heading for ${Math.round(p.projected)}%`}
    >
      {p.over ? `over plan · ${p.target}%` : `plan ${p.target}%`}
    </span>
  );
}

/** Second-opinion notes for one change: same file, and the line inside it if given. */
export function notesFor(notes: ReviewNote[] | undefined, path: string, newNos: (number | null)[]): ReviewNote[] {
  if (!notes?.length) return [];
  const nums = newNos.filter((n): n is number => n != null);
  const lo = Math.min(...nums);
  const hi = Math.max(...nums);
  return notes.filter((n) => n.file.replace(/^[ab]\//, "") === path && (n.line == null || !nums.length || (n.line >= lo && n.line <= hi)));
}

export function AutomationSettings({ snap, onChange }: { snap: Snapshot; onChange: () => void }) {
  const a: AutomationPrefs = snap.claude.automation ?? {};
  const plans = usePlans();
  const save = (patch: Partial<AutomationPrefs>) => api.changeClaudePrefs((c) => ({ automation: { ...c.automation, ...patch } })).then(onChange);
  const claude = snap.profiles.filter((p) => p.agent === "claude");
  const models = a.models ?? {};
  const pick = (value: string | null | undefined, set: (v: string | null) => void) => (
    <select value={value ?? ""} onChange={(e) => set(e.target.value || null)}>
      {MODELS.map(([v, l]) => (
        <option key={v} value={v}>{l}</option>
      ))}
    </select>
  );
  return (
    <div className="card">
      <div className="card-h"><span>Automation</span><span className="dim small">checks, reviews and spending</span></div>
      <div className="form" style={{ border: 0, padding: 0 }}>
        <div className="lbl">
          <span>Review before commit</span>
          <div className="seg">
            <button className={!a.reviewGate ? "on" : ""} aria-pressed={!!(!a.reviewGate)} onClick={() => save({ reviewGate: false })}>Per chat</button>
            <button className={a.reviewGate ? "on" : ""} aria-pressed={!!(a.reviewGate)} onClick={() => save({ reviewGate: true })}>Every worktree chat</button>
          </div>
        </div>
        <p className="dim small" style={{ margin: "0 0 10px" }}>
          A git pre-commit hook goes into Corral's own worktrees only, never your main checkout. After a turn that changes files, the agent can't commit until you open {withKey("Review changes", "fullreview")} and apply it. Turn it on for one chat from its right-click menu.
        </p>
        <div className="lbl">
          <span>Second opinion</span>
          {pick(a.secondOpinion, (v) => save({ secondOpinion: v }))}
          {a.secondOpinion && (
            <select value={a.secondOpinionAccount ?? ""} onChange={(e) => save({ secondOpinionAccount: e.target.value || null })}>
              <option value="">on the chat's own account</option>
              {claude.map((p) => (
                <option key={p.id} value={p.id}>on {p.name}</option>
              ))}
            </select>
          )}
        </div>
        <p className="dim small" style={{ margin: "0 0 10px" }}>
          {a.secondOpinion ? `After each turn that changes files, ${a.secondOpinion} reads the diff and leaves notes in Review changes.` : "Off. Pick a model to have it review each turn's diff (it uses that account's limits)."}
        </p>
        <div className="lbl"><span>Cheaper model for</span></div>
        <div className="lbl"><span className="dim">Queued prompts</span>{pick(models.queued, (v) => save({ models: { ...models, queued: v } }))}</div>
        <div className="lbl"><span className="dim">Scheduled prompts</span>{pick(models.scheduled, (v) => save({ models: { ...models, scheduled: v } }))}</div>
        <div className="lbl"><span className="dim">Until-green fixes</span>{pick(models.check, (v) => save({ models: { ...models, check: v } }))}</div>
        <div className="lbl"><span className="dim">Commit / test prompts</span>{pick(models.commit, (v) => save({ models: { ...models, commit: v } }))}</div>
        <div className="lbl"><span className="dim">Planning, hard fixes</span>{pick(models.planning, (v) => save({ models: { ...models, planning: v } }))}</div>
        <p className="dim small" style={{ margin: "0 0 10px" }}>
          Applies to structured chats only: they switch model for that one prompt, then back. Terminal chats keep the model they started with, because Claude Code can't change it mid-session from outside.
        </p>
        <div className="lbl"><span>Spending plan</span><span className="dim small">keep each account under a share of its weekly limit</span></div>
        {claude.map((p) => {
          const target = a.plans?.[p.id] ?? 0;
          return (
            <div className="lbl" key={p.id}>
              <span className="dim">{p.name}</span>
              <select
                value={target}
                onChange={(e) => {
                  const next = { ...(a.plans ?? {}) };
                  const v = Number(e.target.value);
                  if (v) next[p.id] = v;
                  else delete next[p.id];
                  save({ plans: next });
                }}
              >
                <option value={0}>No plan</option>
                {[50, 60, 70, 80, 90].map((v) => (
                  <option key={v} value={v}>Under {v}%</option>
                ))}
              </select>
              <PlanBadge p={plans[p.id]} />
            </div>
          );
        })}
        <p className="dim small" style={{ margin: 0 }}>
          When an account runs ahead of an even pace toward its plan, new chats and autopilot pick other accounts, and its queued work waits (with a notice) until it's back on pace.
        </p>
      </div>
    </div>
  );
}
