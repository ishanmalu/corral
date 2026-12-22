import type { MouseEvent as ReactMouseEvent } from "react";
import { shortPath, type Chat, type Profile, type Snapshot } from "./api";
import { ClaudeMdBadge, LeanChip } from "./leanUi";
import { UndoTurns } from "./awayUi";
import { logoFor, PixelLogo } from "./Logo";
import { NEXT_STEPS } from "./autopilot";
import { AUTO_AGENTS } from "./autopilotUi";
import { cost, dollars, short } from "./usage";
import { PlanChip } from "./planChip";
import { ChatOptions } from "./chatOptions";

type Tok = { input: number; output: number; cacheWrite: number; cacheRead: number };

// The active chat's part of the top bar: title, account, folder, view switch, next steps, autopilot, tokens.
export function ChatHeader(props: {
  chat: Chat;
  profile: Profile;
  home: string;
  isRunning: boolean;
  isIdle: boolean;
  isModel: boolean;
  tokens?: [string, Tok][];
  /** Context window use, from the last reply. */
  context?: { used: number; window: number; model: string };
  split: boolean;
  review: boolean;
  onSwitchView: () => void;
  onNextStep: (text: string) => void;
  onStopRun: () => void;
  onAutoMenu: (e: ReactMouseEvent) => void;
  /** Everything that doesn't fit in a narrow header. */
  onMore: (e: ReactMouseEvent) => void;
  onCommand: (id: string) => void;
  snap?: Snapshot | null;
  say?: (m: string) => void;
  onChanged?: () => void;
}) {
  const { chat, profile } = props;
  return (
    <>
      <div className="ch-info" data-tauri-drag-region>
      <PixelLogo id={logoFor(profile)} color={profile.color || undefined} size={13} />
      <span className="t" data-tauri-drag-region>{chat.title}</span>
      <LeanChip c={chat} snap={props.snap ?? null} model={props.context?.model} />
      {props.profile.agent === "claude" && <ClaudeMdBadge c={chat} snap={props.snap ?? null} />}
      <span className="dim ch-who" data-tauri-drag-region title={`${profile.agent} · ${profile.group} · ${profile.name}`}>
        {profile.name}
      </span>
      {chat.branch && <span className="dim ch-br" data-tauri-drag-region>⎇ {chat.branch}</span>}
      <span className="path" data-tauri-drag-region>{shortPath(chat.origin ?? chat.cwd, props.home)}</span>
      </div>
      <div className="ch-acts">
      {profile.agent === "claude" && (
        <button className="viewswitch" title="Same session, other view" onClick={props.onSwitchView}>
          {chat.structured ? "Terminal" : "Chat view"}
        </button>
      )}
      {profile.agent === "claude" && !chat.structured && props.isRunning && props.isIdle && (
        <span className="nexts" aria-label="Next step">
          {NEXT_STEPS.slice(0, 2).map((s) => (
            <button key={s.label} title={s.text} onClick={() => props.onNextStep(s.text)}>
              {s.label}
            </button>
          ))}
        </span>
      )}
      {AUTO_AGENTS.has(profile.agent) && (
        <span className="nexts" aria-label="Autopilot">
          {chat.auto?.run ? (
            <button className="on" title={`Task run: ${chat.auto.run.prompt} · click to stop`} onClick={props.onStopRun}>
              ↻ {chat.auto.run.done + 1}/{chat.auto.run.max}<span className="hx"> · stop</span>
            </button>
          ) : null}
          <button title="Queue, keep going, every day, compare, move account" onClick={props.onAutoMenu}>
            Auto{chat.auto?.queue.length ? <span className="hx"> · {chat.auto.queue.length} queued</span> : null} ▾
          </button>
        </span>
      )}
      {profile.agent === "claude" && <ChatOptions chat={chat} running={props.isRunning} idle={props.isIdle} say={props.say ?? (() => {})} onChanged={props.onChanged} />}
      {profile.agent === "claude" && <PlanChip chatId={chat.id} live={!props.isIdle} />}
      {(profile.agent === "claude" || profile.agent === "codex") && <UndoTurns chatId={chat.id} say={props.say} />}
      {props.context && (() => {
        const { used, window } = props.context;
        const pct = Math.min(100, Math.round((100 * used) / window));
        return (
          <span
            className={"ctxm" + (pct >= 85 ? " hot" : pct >= 65 ? " warm" : "")}
            title={`Context: ${short(used)} of ${short(window)} tokens (${pct}%)${pct >= 65 ? "\nGetting full: run /compact to summarise and keep replies fast and cheap." : ""}`}
          >
            <i style={{ width: `${pct}%` }} />
            <span>ctx {pct}%</span>
          </span>
        );
      })()}
      {props.tokens && (() => {
        const by = props.tokens;
        const t = by.reduce((a, [, x]) => ({ input: a.input + x.input, output: a.output + x.output, cacheWrite: a.cacheWrite + x.cacheWrite, cacheRead: a.cacheRead + x.cacheRead }), { input: 0, output: 0, cacheWrite: 0, cacheRead: 0 });
        return (
          <span
            className="dim toks"
            title={`This chat · ${short(t.input)} in · ${short(t.output)} out · ${short(t.cacheWrite)} cache write · ${short(t.cacheRead)} cache read\nCost is an estimate at API list prices; plans aren't billed per token.`}
          >
            {short(t.output)} out · ≈{dollars(cost(by))}
          </span>
        );
      })()}
      {!props.isModel && (
        <span className="webnav">
          <button className={props.split ? "on" : ""} title="Add a pane to the grid (⌘⇧S)" onClick={() => props.onCommand("split")}>◫</button>
          <button className={props.review ? "on" : ""} title="Changes (⌘D)" onClick={() => props.onCommand("review")}>±</button>
        </span>
      )}
      <button className="ch-more" title="More" aria-label="More for this chat" aria-haspopup="menu" onClick={props.onMore}>…</button>
      </div>
    </>
  );
}
