import { invoke } from "@tauri-apps/api/core";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import { SigninBrowserSetting, SmartRoutingSetting } from "./usageSmarts";
import { PhoneSettings, ShareSettings } from "./PhoneSettings";
import { PolishSettings } from "./prUi";
import { StorageSettings } from "./StorageSettings";
import { SkillsPlugins } from "./skillsUi";
import { api, shortPath, type Agent, type ModelInfo, type Profile, type Snapshot } from "./api";
import { ago, until, type Usage } from "./usage";
import { sortProfiles } from "./App";
import { logoFor, PixelLogo } from "./Logo";
import { DEFAULT_PREFS, SKINS, useLivePrefs, type Prefs } from "./prefs";
import { Backdrop, BACKDROPS } from "./Backdrop";
import type { Chat, McpServer } from "./api";
import { MenuBarSettings } from "./MenuBarSettings";
import { VoiceSetting } from "./Input";
import { SpeakSetting } from "./voiceReply";
import { AutopilotSettings, UsageHistory } from "./autopilotUi";
import { AutomationSettings } from "./automationUi";
import { TeamCard } from "./raceUi";
import { CommandsSettings, LeanSettingsCard } from "./leanUi";
import { UnattendedSettings } from "./awayUi";
import { usePage } from "./usePage";
import { useArm } from "./useArm";
import { useKept } from "./useKept";
import { ShortcutSettings } from "./Shortcuts";
import { keyLabel, withKey } from "./keys";

// Accounts first: it's where you start.
const SECTIONS = ["Accounts", "Menu bar", "Shortcuts", "Models", "Agents", "Lean", "Unattended", "Commands", "Extensions", "Appearance", "Phone", "Data", "Storage", "System"];
const KEYWORDS: Record<string, string> = {
  Unattended: "keep awake sleep caffeinate safe commands allow ask rules permissions approvals",
  "Menu bar": "menu bar tray top bar usage panel status percent limits compact style text icon forecast runs out hidden accounts",
  Shortcuts: "shortcuts keyboard keys keybinds hotkey raycast global quick chat turn off features disable menu bar icon voice brain news",
  Accounts: "accounts sign-in login usage limits colour group separate shared folders add new delete web chat ssh server remote",
  Models: "models openrouter ollama kimi free api key keys chat direct openai anthropic google gemini groq your own endpoint monthly limits caps spend local",
  Agents: "agents claude codex cursor grok opencode gemini install permissions trust folders actions ask each time never ask autopilot automation continue limits second opinion checks",
  Lean: "lean mode tokens cheaper model compact cache budget claude.md skills mcp rtk router plug-ins plugins hooks budgets short prompts",
  Commands: "commands slash / custom prompts sync claude code",
  Extensions: "extensions mcp servers tools per account skills plugins blood browser chrome test",
  System: "system command line cli terminal corral install sign-in windows open source licences licenses notices credits",
  Appearance: "appearance customize theme dark light backdrop intensity speed interface animations text size change review offer after polish font size density accent colour color motion animation terminal cursor voice talk speak speech read replies aloud kokoro dictation microphone",
  Phone: "phone iphone mobile app remote pair qr tailscale approvals slack discord alerts webhooks companion devices",
  Data: "data storage location archived chats restore delete stats privacy export import share team file conventions",
  Storage: "storage disk space free up clean delete build folders files node_modules target worktrees size gb",
};
const COLORS = ["#7c9cff", "#5fd4a0", "#f2b56b", "#e07a9a", "#b28cff", "#6cc7d9", "#d9d36c", "#8a8a92"];
const PROVIDERS = [
  { id: "openrouter", label: "OpenRouter" },
  { id: "ollama", label: "Ollama (local)" },
  { id: "openai", label: "OpenAI" },
  { id: "anthropic", label: "Anthropic" },
  { id: "google", label: "Google" },
  { id: "groq", label: "Groq" },
  { id: "custom", label: "Your endpoint" },
];

type Props = {
  snap: Snapshot;
  usage: Record<string, Usage>;
  onChange: () => Promise<unknown>;
  onSignIn: (p: Profile) => void;
  onError: (m: string) => void;
  initial?: string;
};

export const Settings = memo(function Settings(props: Props) {
  const [section, setSection] = useState(props.initial ?? "Accounts");
  // Follow requests to jump to a section while Settings is already open.
  useEffect(() => {
    if (props.initial) setSection(props.initial);
  }, [props.initial]);
  const [q, setQ] = useState("");
  const page = useRef<HTMLDivElement>(null);
  usePage(page, false);
  const shown = SECTIONS.filter(
    (s) => {
      const hay = (s + " " + (KEYWORDS[s] ?? "")).toLowerCase();
      return q.toLowerCase().split(/\s+/).filter(Boolean).every((w) => hay.includes(w));
    },
  );

  return (
    <div className="settings" ref={page} role="region" aria-label="Settings">
      <nav className="s-nav">
        <input className="s-search" placeholder="Search settings" aria-label="Search settings" value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && shown[0]) setSection(shown[0]); }} />
        {!shown.length && <p className="dim small s-none" role="status">No settings match</p>}
        {shown.map((s) => (
          <button key={s} className={"s-item" + (s === section ? " on" : "")} onClick={() => setSection(s)}>
            {s}
          </button>
        ))}
      </nav>
      {/* A new section starts at its top. */}
      <div className="s-body" key={section}>
        {section === "Accounts" ? (
          <Accounts {...props} />
        ) : section === "Menu bar" ? (
          <MenuBarSettings snap={props.snap} usage={props.usage} />
        ) : section === "Shortcuts" ? (
          <ShortcutSettings say={props.onError} />
        ) : section === "Models" ? (
          <Models onError={props.onError} onChange={props.onChange} />
        ) : section === "Agents" ? (
          <Agents snap={props.snap} onChange={props.onChange} />
        ) : section === "System" ? (
          <System onError={props.onError} />
        ) : section === "Lean" ? (
          <div className="s-sec">
            <h2>Lean</h2>
            <p className="dim">Use less of each plan for the same work. Lean mode leaves out your personal plugins, skills and extra MCP servers, sends routine work to cheaper models and compacts long chats. In testing it used about 73% less.</p>
            <LeanSettingsCard snap={props.snap} onChange={props.onChange} say={props.onError} />
          </div>
        ) : section === "Unattended" ? (
          <UnattendedSettings say={props.onError} />
        ) : section === "Commands" ? (
          <div className="s-sec">
            <h2>Commands</h2>
            <p className="dim">Your own / commands. Type / in {withKey("search", "jump")} to run one: a prompt template sent to the current chat, or one of Corral's actions.</p>
            <CommandsSettings say={props.onError} />
          </div>
        ) : section === "Extensions" ? (
          <Extensions snap={props.snap} onChange={props.onChange} onError={props.onError} />
        ) : section === "Appearance" ? (
          <Appearance />
        ) : section === "Phone" ? (
          <PhoneSettings onError={props.onError} />
        ) : section === "Storage" ? (
          <StorageSettings home={props.snap.home} onError={props.onError} />
        ) : (
          <Data onChange={props.onChange} onError={props.onError} />
        )}
      </div>
    </div>
  );
});

function UsageCell({ u }: { u?: Usage }) {
  if (!u || (!u.session && !u.weekly)) {
    return <span className="dim small">{u ? "no limits reported yet" : "—"}</span>;
  }
  const row = (label: string, w?: { left: number; resetsAt: number | null; resetsText?: string }) => {
    if (!w) return null;
    const used = Math.round(100 - w.left);
    const reset = w.resetsText ? `resets ${w.resetsText}` : w.resetsAt ? `resets in ${until(w.resetsAt)}` : "";
    return (
      <span className="u-row" title={reset}>
        <span className="u-l">{label}</span>
        <span className="u-bar"><i style={{ width: `${used}%` }} className={used > 85 ? "low" : ""} /></span>
        <span className="u-n">{used}%</span>
      </span>
    );
  };
  return (
    <span className="usage">
      {row("5h", u.session)}
      {row("Week", u.weekly)}
      {u.at > 0 && <span className="u-sub">updated {ago(u.at)}</span>}
    </span>
  );
}

interface Draft {
  id?: string;
  host?: string;
  remoteCommand?: string;
  site?: string;
  url?: string;
  name: string;
  group: string;
  agent: Agent;
  color: string;
  isolated: boolean;
  folders: string;
  provider: string;
}

const blank = (): Draft => ({ name: "", group: "Personal", agent: "claude", color: COLORS[0], isolated: true, folders: "", provider: "openrouter" });

function Accounts({ snap, usage, onChange, onSignIn, onError }: Props) {
  // Kept: Escape closes Settings, not what you were writing.
  const [draft, setDraft] = useKept<Draft | null>("settings:account", null);
  const [armed, setArmed] = useState<string | null>(null);
  const groups = [...new Set(snap.profiles.map((p) => p.group))];
  const runningProfiles = new Set(snap.chats.filter((c) => snap.running.includes(c.id)).map((c) => c.profileId));
  const info = useMemo(() => new Map(snap.agents.map((a) => [a.id, a])), [snap.agents]);
  const label = (id: string) => info.get(id)?.label ?? id;
  const agentChoices = useMemo(
    () => [...snap.agents].sort((a, b) => Number(b.installed) - Number(a.installed)),
    [snap.agents],
  );

  const save = async () => {
    if (!draft) return;
    // Tidy each folder: "~/Users/me/x" (a pasted full path after "~/") and "/Users/me/x" both become "~/x".
    const home = snap.home.replace(/\/+$/, "");
    const tidy = (s: string) => {
      const p = s.startsWith("~" + home) ? s.slice(1) : s;
      return home && (p === home || p.startsWith(home + "/")) ? "~" + p.slice(home.length) : p;
    };
    const allowedFolders = draft.folders.split("\n").map((s) => tidy(s.trim())).filter(Boolean);
    try {
      if (draft.id) {
        const cur = snap.profiles.find((p) => p.id === draft.id)!;
        await api.updateProfile({ ...cur, name: draft.name, group: draft.group, color: draft.color, allowedFolders });
      } else {
        await api.addProfile({
          name: draft.name,
          group: draft.group,
          agent: draft.agent,
          color: draft.color,
          isolated: draft.isolated,
          allowedFolders,
          provider: draft.agent === "chat" ? draft.provider : draft.agent === "web" ? draft.site ?? "kimi" : null,
          url: draft.agent === "web" ? draft.url?.trim() || null : null,
          host: draft.agent === "ssh" ? draft.host?.trim() || null : null,
          remoteCommand: draft.agent === "ssh" ? draft.remoteCommand?.trim() || null : null,
        });
      }
      setDraft(null);
      await onChange();
    } catch (e) {
      onError(String(e));
    }
  };

  const chatsOf = (p: Profile) => snap.chats.filter((c) => c.profileId === p.id).length;
  const remove = async (p: Profile) => {
    if (armed !== p.id) {
      setArmed(p.id);
      return;
    }
    try {
      if (p.agent === "web") await api.webClose(p.id);
      await api.deleteProfile(p.id);
      setArmed(null);
      await onChange();
    } catch (e) {
      onError(String(e));
    }
  };

  const installedCount = snap.agents.filter((a) => a.installed && a.id !== "shell" && a.id !== "chat").length;
  const draftInfo = draft ? info.get(draft.agent) : undefined;

  return (
    <div className="s-sec">
      <div className="tiles">
        <div className="tile"><div className="tl">Accounts</div><div className="tv"><i className="dot ok" />{snap.profiles.length} set up</div></div>
        <div className="tile"><div className="tl">Running</div><div className="tv">{snap.running.length + snap.streaming.length} chat{snap.running.length + snap.streaming.length === 1 ? "" : "s"}</div></div>
        <div className="tile"><div className="tl">Agents installed</div><div className="tv">{installedCount} of {snap.agents.length - 2}</div></div>
      </div>

      <h2>Accounts</h2>
      <p className="dim">
        Each account is its own sign-in. “Shared” uses the login your terminal already has; “Separate” keeps its own login that
        nothing else can see. Folders limit where an account can work. Usage bars show how much of each plan limit is used,
        when Claude Code reports it.
      </p>
      <UsageHistory profiles={snap.profiles} />
      <SmartRoutingSetting />
      <SigninBrowserSetting />

      <div className="table accounts">
        <div className="tr th">
          <span />
          <span>Account</span>
          <span>Agent</span>
          <span>Folders</span>
          <span>Usage (% used)</span>
          <span />
        </div>
        {sortProfiles(snap.profiles).map((p) => {
          const a = info.get(p.agent);
          return (
            <div key={p.id} className="tr">
              <PixelLogo id={logoFor(p)} color={p.color || undefined} size={13} />
              <span>
                <div>{p.name}</div>
                <div className="sub">
                  {p.group}
                  {a?.separateLogin && (p.configDir ? " · separate login" : " · shared login")}
                  {snap.identities[p.id] && (
                    <span className="ident" title={snap.identities[p.id].email ?? ""}>
                      {" · "}
                      {snap.identities[p.id].organization ?? snap.identities[p.id].email}
                      {snap.identities[p.id].plan ? ` (${snap.identities[p.id].plan!.replace("claude_", "")})` : ""}
                    </span>
                  )}
                  {(() => {
                    const me = snap.identities[p.id]?.account;
                    const twin = me && snap.profiles.find((o) => o.id !== p.id && snap.identities[o.id]?.account === me);
                    return twin ? <span className="hu-warn"> · same login as {twin.name}</span> : null;
                  })()}
                  {p.provider && ` · ${PROVIDERS.find((x) => x.id === p.provider)?.label ?? p.provider}`}
                </div>
              </span>
              <span className={"clip" + (a?.installed ? "" : " dim")} title={a?.installed ? "" : "Not installed"}>
                {label(p.agent)}
              </span>
              <span className="dim clip">{p.agent === "chat" || p.agent === "web" ? "—" : p.allowedFolders.length ? p.allowedFolders.join(", ") : "Any"}</span>
              {p.agent === "claude" || p.agent === "codex" ? (
                <UsageCell u={usage[p.id]} />
              ) : (
                <span className="dim small">{["shell", "chat", "web"].includes(p.agent) ? "" : "not reported by this agent"}</span>
              )}
              <span className="acts">
                {a?.installed && !["shell", "chat", "web"].includes(p.agent) && (
                  <button className="link" onClick={() => onSignIn(p)}>Sign in</button>
                )}
                <button
                  className="link"
                  onClick={() =>
                    setDraft({
                      id: p.id,
                      name: p.name,
                      group: p.group,
                      agent: p.agent,
                      color: p.color,
                      isolated: !!p.configDir,
                      folders: p.allowedFolders.join("\n"),
                      provider: p.provider ?? "openrouter",
                    })
                  }
                >
                  Edit
                </button>
                <button
                  className={"link" + (armed === p.id ? " danger" : "")}
                  disabled={runningProfiles.has(p.id)}
                  title={runningProfiles.has(p.id) ? "Stop its running chats first" : ""}
                  onClick={() => remove(p)}
                  onBlur={() => setArmed(null)}
                >
                  {armed === p.id ? (chatsOf(p) ? `Delete it and its ${chatsOf(p)} chat${chatsOf(p) === 1 ? "" : "s"}?` : "Confirm delete") : "Delete"}
                </button>
              </span>
            </div>
          );
        })}
        {!draft && (
          <button className="tr add-row" onClick={() => setDraft(blank())}>
            <span />
            <span>+ Add account</span>
          </button>
        )}
      </div>

      {draft && (
        <div className="form">
          <h3>{draft.id ? "Edit account" : "New account"}</h3>
          <label>
            <span>Name</span>
            <input autoFocus value={draft.name} placeholder="e.g. Side projects" onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
          </label>
          <label>
            <span>Group</span>
            <input list="groups" value={draft.group} onChange={(e) => setDraft({ ...draft, group: e.target.value })} />
            <datalist id="groups">{groups.map((g) => <option key={g} value={g} />)}</datalist>
          </label>
          <label>
            <span>Agent</span>
            <select disabled={!!draft.id} value={draft.agent} onChange={(e) => setDraft({ ...draft, agent: e.target.value })}>
              {agentChoices.map((a) => (
                <option key={a.id} value={a.id} disabled={!a.installed}>
                  {a.label}
                  {a.installed ? "" : " — not installed"}
                </option>
              ))}
            </select>
          </label>
          {draft.agent === "web" && !draft.id && (
            <>
              <label>
                <span>Site</span>
                <select value={draft.site ?? "kimi"} onChange={(e) => setDraft({ ...draft, site: e.target.value, name: draft.name || (snap.sites.find((x) => x.id === e.target.value)?.label ?? "") })}>
                  {snap.sites.map((x) => <option key={x.id} value={x.id}>{x.label}</option>)}
                </select>
              </label>
              <label>
                <span>Or address</span>
                <input value={draft.url ?? ""} placeholder="https://… (optional, any chat site)" onChange={(e) => setDraft({ ...draft, url: e.target.value })} />
              </label>
            </>
          )}
          {draft.agent === "ssh" && !draft.id && (
            <>
              <label>
                <span>Host</span>
                <input value={draft.host ?? ""} placeholder="me@server, or an alias from ~/.ssh/config" onChange={(e) => setDraft({ ...draft, host: e.target.value })} />
              </label>
              <label>
                <span>Runs</span>
                <input value={draft.remoteCommand ?? ""} placeholder="claude (what to start in the remote folder)" onChange={(e) => setDraft({ ...draft, remoteCommand: e.target.value })} />
              </label>
            </>
          )}
          {draft.agent === "chat" && (
            <div className="lbl">
              <span>Provider</span>
              <div className="seg">
                {PROVIDERS.map((p) => (
                  <button key={p.id} disabled={!!draft.id} className={draft.provider === p.id ? "on" : ""} onClick={() => setDraft({ ...draft, provider: p.id })}>
                    {p.label}
                  </button>
                ))}
              </div>
            </div>
          )}
          {draftInfo?.separateLogin && (
            <div className="lbl">
              <span>Login</span>
              <div className="seg">
                <button disabled={!!draft.id} className={draft.isolated ? "on" : ""} onClick={() => setDraft({ ...draft, isolated: true })}>Separate</button>
                <button disabled={!!draft.id} className={!draft.isolated ? "on" : ""} onClick={() => setDraft({ ...draft, isolated: false })}>Shared with terminal</button>
              </div>
            </div>
          )}
          <div className="lbl">
            <span>Colour</span>
            <div className="swatches">
              {COLORS.map((c) => (
                <button key={c} className={"sw" + (draft.color === c ? " on" : "")} style={{ background: c }} aria-label={`Colour ${c}`} aria-pressed={draft.color === c} title={c} onClick={() => setDraft({ ...draft, color: c })} />
              ))}
            </div>
          </div>
          {draft.agent !== "chat" && draft.agent !== "web" && draft.agent !== "ssh" && (
            <label>
              <span>Folders</span>
              <textarea
                rows={3}
                value={draft.folders}
                placeholder={"One per line, e.g. ~/work/acme\nEmpty = anywhere not owned by another group"}
                onChange={(e) => setDraft({ ...draft, folders: e.target.value })}
              />
            </label>
          )}
          <div className="form-acts">
            <button className="btn primary" onClick={save}>{draft.id ? "Save" : "Add account"}</button>
            <button className="btn" onClick={() => setDraft(null)}>Cancel</button>
          </div>
          {draft.id && draftInfo?.separateLogin && (
            <p className="dim small">
              Agent and login can't change after creation. Login files live in{" "}
              {shortPath(snap.profiles.find((p) => p.id === draft.id)?.configDir ?? "the agent's default folder", snap.home)}.
            </p>
          )}
        </div>
      )}
    </div>
  );
}

function Models({ onError, onChange }: { onError: (m: string) => void; onChange: () => Promise<unknown> }) {
  const [armed, arm] = useArm();
  const [status, setStatus] = useState<Record<string, boolean> | null>(null);
  const [key, setKey] = useState("");
  const [orModels, setOrModels] = useState<ModelInfo[] | null>(null);
  const [olModels, setOlModels] = useState<ModelInfo[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");

  const load = async () => {
    setErr("");
    const s = await api.providers().catch((e) => { setErr(String(e)); return {} as Record<string, boolean>; });
    setStatus(s);
    api.models("openrouter").then(setOrModels).catch((e) => { setOrModels(null); setErr(String(e)); });
    if (s.ollama) api.models("ollama").then(setOlModels).catch(() => setOlModels([]));
    else setOlModels(null);
  };
  useEffect(() => {
    load();
  }, []);

  const saveKey = async () => {
    setBusy(true);
    try {
      await api.setKey("openrouter", key);
      setKey("");
      await load();
      await onChange();
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const free = orModels?.filter((m) => m.free) ?? [];
  // One or two notable models per family, newest first by id.
  const families = [/moonshotai\/kimi-k3/, /x-ai\/grok-4\.7$/, /deepseek.*(latest|v4)/, /qwen\/qwen3/, /z-ai\/glm/, /google\/gemini-3/, /openai\/gpt-5/, /anthropic\/claude/];
  const paid = (orModels ?? []).filter((m) => !m.free && !m.id.startsWith("~"));
  const highlights = families.flatMap((re) => paid.filter((m) => re.test(m.id)).sort((a, b) => b.id.localeCompare(a.id)).slice(0, 2));

  return (
    <div className="s-sec">
      <h2>Models</h2>
      <p className="dim">
        Model chats run inside Corral, separate from coding agents. Keys are stored in the macOS Keychain and only sent to the
        provider they belong to.
      </p>

      {err && <div className="card" role="alert">Couldn't load the models: {err} <button className="btn" onClick={load}>Try again</button></div>}
      <div className="card">
        <div className="card-h">
          <span>OpenRouter</span>
          <span className={status?.openrouter ? "ok-t" : "dim"}>{status == null ? "…" : status.openrouter ? "key saved ✓" : "no key"}</span>
        </div>
        <p className="dim small">
          One key for {orModels ? orModels.length : "hundreds of"} models, including Kimi, Grok, DeepSeek, Qwen and {free.length || "several"} free
          ones. Get a key at openrouter.ai → Keys (free models work on a free account).
        </p>
        <div className="row-in">
          <input
            type="password"
            aria-label="OpenRouter key"
            value={key}
            placeholder={status?.openrouter ? "Replace key…" : "sk-or-…"}
            autoComplete="off"
            spellCheck={false}
            onChange={(e) => setKey(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && key.trim() && saveKey()}
          />
          <button className="btn primary" disabled={!key.trim() || busy} onClick={saveKey}>Save</button>
          {status?.openrouter && (
            <button
              className={"btn" + (armed ? " danger" : "")}
              onClick={async () => {
                if (!arm("key")) return;
                await api.deleteKey("openrouter").catch((e) => onError(String(e)));
                await load();
              }}
            >
              {armed ? "Remove the key?" : "Remove"}
            </button>
          )}
        </div>
        {free.length > 0 && (
          <>
            <div className="card-sub">Free right now</div>
            <div className="chips">{free.map((m) => <span key={m.id} className="chip" title={m.id}>{m.name.replace(/\s*\(free\)\s*/i, "")}</span>)}</div>
          </>
        )}
        {highlights.length > 0 && (
          <>
            <div className="card-sub">Also available</div>
            <div className="chips">{highlights.map((m) => <span key={m.id} className="chip" title={m.id}>{m.name}</span>)}</div>
          </>
        )}
      </div>

      <DirectKeys status={status} reload={load} onError={onError} />

      <div className="card">
        <div className="card-h">
          <span>Ollama</span>
          <span className={status?.ollama ? "ok-t" : "dim"}>{status == null ? "…" : status.ollama ? "running ✓" : "not running"}</span>
        </div>
        <p className="dim small">
          Free and fully local.{" "}
          {status?.ollama
            ? `${olModels?.length ?? 0} model${olModels?.length === 1 ? "" : "s"} pulled.`
            : "Start it with `ollama serve` (it's installed), then pull a model, e.g. `ollama pull gemma3`."}
        </p>
        {olModels && olModels.length > 0 && <div className="chips">{olModels.map((m) => <span key={m.id} className="chip">{m.name}</span>)}</div>}
      </div>
      <p className="dim small">To chat: New chat → pick a Models account → pick a model. Add another model account (e.g. Ollama) under Accounts.</p>
    </div>
  );
}

function Agents({ snap, onChange }: { snap: Snapshot; onChange: () => Promise<unknown> }) {
  const onChangeAgents = () => onChange();
  const [copied, setCopied] = useState<string | null>(null);
  const list = [...snap.agents].filter((a) => a.id !== "shell" && a.id !== "chat").sort((a, b) => Number(b.installed) - Number(a.installed));
  return (
    <div className="s-sec">
      <h2>Agents</h2>
      <p className="dim">
        Corral runs each agent's own CLI with the sign-in it already has. Install one and restart Corral: it gets an account
        automatically and shows up in New chat.
      </p>
      <div className="card">
        <div className="card-h"><span>Claude Code permissions</span><span className="dim small">all accounts and projects</span></div>
        <div className="form" style={{ border: 0, padding: 0 }}>
          <div className="lbl">
            <span>Folders</span>
            <div className="seg">
              <button className={snap.claude.trustFolders ? "on" : ""} aria-pressed={!!(snap.claude.trustFolders)} onClick={() => api.changeClaudePrefs(() => ({ trustFolders: true })).then(onChangeAgents)}>Trust automatically</button>
              <button className={!snap.claude.trustFolders ? "on" : ""} aria-pressed={!!(!snap.claude.trustFolders)} onClick={() => api.changeClaudePrefs(() => ({ trustFolders: false })).then(onChangeAgents)}>Ask each time</button>
            </div>
          </div>
          <div className="lbl">
            <span>Actions</span>
            <div className="seg">
              {[["default", "Ask each time"], ["acceptEdits", "Accept edits"], ["auto", "Auto"], ["bypassPermissions", "Never ask"]].map(([id, label]) => (
                <button key={id} className={(snap.claude.permissionMode === id ? "on" : "") + (id === "bypassPermissions" ? " risky" : "")} onClick={() => api.changeClaudePrefs(() => ({ permissionMode: id })).then(onChangeAgents)}>
                  {label}
                </button>
              ))}
            </div>
          </div>
        </div>
        <p className="dim small" style={{ marginTop: 8 }}>
          Applies to new Claude chats. "Never ask" lets Claude run any command without asking — only use it for folders you fully trust.
          Approvals also have an <b>Always</b> button that remembers that one rule.
        </p>
      </div>
      <AutopilotSettings snap={snap} onChange={onChangeAgents} />
      <AutomationSettings snap={snap} onChange={onChangeAgents} />
      <div className="table agents">
        <div className="tr th">
          <span />
          <span>Agent</span>
          <span>Status</span>
          <span>Accounts</span>
          <span>Install</span>
        </div>
        {list.map((a) => (
          <div key={a.id} className="tr">
            <span className={a.installed ? "" : "faded"}><PixelLogo id={a.id} size={13} /></span>
            <span className={a.installed ? "" : "dim"}>{a.label}</span>
            <span className="dim small">
              {a.exactStatus ? "exact (hooks)" : "from activity"}
              {a.resumable ? " · resume" : ""}
            </span>
            <span className="dim small">{a.separateLogin ? "multiple logins" : "one login"}</span>
            {a.installed ? (
              <span className="ok-t small">installed</span>
            ) : (
              <button
                className="link install"
                title="Copy install command"
                onClick={() => {
                  navigator.clipboard.writeText(a.install).catch(() => {});
                  setCopied(a.id);
                  window.setTimeout(() => setCopied((c) => (c === a.id ? null : c)), 1500);
                }}
              >
                <code>{a.install}</code> {copied === a.id ? "copied" : "copy"}
              </button>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}

function Extensions({ snap, onChange, onError }: { snap: Snapshot; onChange: () => Promise<unknown>; onError: (m: string) => void }) {
  const accounts = sortProfiles(snap.profiles).filter((p) => p.agent === "claude" || p.agent === "codex");
  const [draft, setDraft] = useKept<{ name: string; kind: "local" | "remote"; command: string; args: string; url: string; env: string } | null>("settings:mcp", null);
  const [armed, setArmed] = useState<string | null>(null);

  const hasBlood = snap.mcp.some((s) => s.name === "blood-browser");
  const [blood, setBlood] = useState<boolean | null>(null);
  useEffect(() => { if (!hasBlood) api.bloodBrowserInstalled().then(setBlood).catch(() => setBlood(false)); }, [hasBlood]);
  // Private networks: without it, the browser refuses localhost.
  const addBlood = () => api.mcpSave({ id: "", name: "blood-browser", command: "blood-browser", args: ["mcp", "--allow-private-networks", "--window-size", "1280x800"], url: null, envKeys: [], profiles: [] }, {})
    .then(onChange).catch((e) => onError(String(e)));

  const save = async () => {
    if (!draft) return;
    // "KEY=value" lines: names stored, values go to the Keychain.
    const secrets: Record<string, string> = {};
    const envKeys: string[] = [];
    for (const line of draft.env.split("\n").map((l) => l.trim()).filter(Boolean)) {
      const i = line.indexOf("=");
      const k = (i < 0 ? line : line.slice(0, i)).trim();
      envKeys.push(k);
      if (i >= 0) secrets[k] = line.slice(i + 1).trim();
    }
    const server: McpServer = {
      id: "",
      name: draft.name,
      command: draft.kind === "local" ? draft.command : "",
      args: draft.kind === "local" ? draft.args.split(/\s+/).filter(Boolean) : [],
      url: draft.kind === "remote" ? draft.url : null,
      envKeys,
      profiles: [],
    };
    try {
      await api.mcpSave(server, secrets);
      setDraft(null);
      await onChange();
    } catch (e) {
      onError(String(e));
    }
  };

  return (
    <div className="s-sec">
      <h2>Extensions</h2>
      <p className="dim">
        MCP servers give agents extra tools. Add one here, then tick the accounts that get it — every server starts off for
        everyone. Corral hands them to the agent when a chat starts, so your own agent config files are never edited. Secret
        values (tokens) are kept in the Keychain.
      </p>
      {snap.mcp.length === 0 && !draft && <div className="card dim small">No servers yet.</div>}
      {!hasBlood && blood !== null && (
        <div className="card">
          <div className="card-h"><span>Blood Browser</span><span className="dim small">a fast browser for agents</span></div>
          <div className="dim small">
            Agents test each website and game they make in it before they say it's done, with no window and little memory. New chats try it
            before Chrome; chats you already started only get its tools. Chrome stays for sign-ins, sound, video and games it can't run. It's new and hasn't had a security audit, so
            keep it to pages you trust.
          </div>
          <div className="form-acts">
            {blood
              ? <button className="btn" onClick={addBlood}>Add Blood Browser</button>
              : <button className="btn" onClick={() => api.openExternal("https://bloodbrowser.context.dev/docs/install").catch((e) => onError(String(e)))}>How to install it</button>}
          </div>
        </div>
      )}
      {snap.mcp.map((s) => (
        <div key={s.id} className="card">
          <div className="card-h">
            <span>{s.name}</span>
            <span className="dim small clip">{s.url ?? [s.command, ...s.args].join(" ")}</span>
          </div>
          {s.envKeys.length > 0 && <div className="dim small">env: {s.envKeys.join(", ")} (in Keychain)</div>}
          <div className="mcp-grid">
            {accounts.length === 0 && <span className="dim small">Add a Claude or Codex account to use servers.</span>}
            {accounts.map((p) => {
              const on = s.profiles.includes(p.id);
              const blocked = p.agent === "codex" && (!!s.url || s.envKeys.length > 0);
              return (
                <label key={p.id} className={"mcp-acct" + (blocked ? " dim" : "")} title={blocked ? "Codex gets local servers without secrets only" : ""}>
                  <input
                    type="checkbox"
                    checked={on}
                    disabled={blocked}
                    onChange={async (e) => {
                      await api.mcpToggle(s.id, p.id, e.target.checked).catch((x) => onError(String(x)));
                      await onChange();
                    }}
                  />
                  <PixelLogo id={logoFor(p)} color={p.color || undefined} size={12} />
                  <span>{p.name}</span>
                </label>
              );
            })}
          </div>
          <div className="form-acts">
            <button
              className={"link" + (armed === s.id ? " danger" : "")}
              onBlur={() => setArmed(null)}
              onClick={async () => {
                if (armed !== s.id) return setArmed(s.id);
                await api.mcpDelete(s.id).catch((x) => onError(String(x)));
                setArmed(null);
                await onChange();
              }}
            >
              {armed === s.id ? "Confirm remove" : "Remove"}
            </button>
          </div>
        </div>
      ))}
      {draft ? (
        <div className="form">
          <h3>New MCP server</h3>
          <label><span>Name</span><input autoFocus value={draft.name} placeholder="e.g. github" onChange={(e) => setDraft({ ...draft, name: e.target.value })} /></label>
          <div className="lbl">
            <span>Type</span>
            <div className="seg">
              <button className={draft.kind === "local" ? "on" : ""} aria-pressed={!!(draft.kind === "local")} onClick={() => setDraft({ ...draft, kind: "local" })}>Local command</button>
              <button className={draft.kind === "remote" ? "on" : ""} aria-pressed={!!(draft.kind === "remote")} onClick={() => setDraft({ ...draft, kind: "remote" })}>Remote URL</button>
            </div>
          </div>
          {draft.kind === "local" ? (
            <>
              <label><span>Command</span><input value={draft.command} placeholder="npx" onChange={(e) => setDraft({ ...draft, command: e.target.value })} /></label>
              <label><span>Args</span><input value={draft.args} placeholder="-y @modelcontextprotocol/server-github" onChange={(e) => setDraft({ ...draft, args: e.target.value })} /></label>
              <label>
                <span>Env</span>
                <textarea rows={2} value={draft.env} placeholder={"GITHUB_TOKEN=…   (one per line; values go to the Keychain)"} onChange={(e) => setDraft({ ...draft, env: e.target.value })} />
              </label>
            </>
          ) : (
            <label><span>URL</span><input value={draft.url} placeholder="https://…/mcp" onChange={(e) => setDraft({ ...draft, url: e.target.value })} /></label>
          )}
          <div className="form-acts">
            <button className="btn primary" onClick={save}>Add server</button>
            <button className="btn" onClick={() => setDraft(null)}>Cancel</button>
          </div>
        </div>
      ) : (
        <button className="btn" onClick={() => setDraft({ name: "", kind: "local", command: "npx", args: "", url: "", env: "" })}>+ Add MCP server</button>
      )}
      <SkillsPlugins onError={onError} />
    </div>
  );
}

function Appearance() {
  const [armed, arm] = useArm();
  const [p, set] = useLivePrefs();
  const accents = ["#7c9cff", "#d97757", "#10a37f", "#b28cff", "#6cc7d9", "#f2b56b", "#e07a9a", "#e7e7ea"];
  const seg = <K extends keyof Prefs>(key: K, opts: [Prefs[K], string][]) => (
    <div className="seg">
      {opts.map(([v, label]) => (
        <button key={String(v)} className={p[key] === v ? "on" : ""} onClick={() => set({ [key]: v } as Partial<Prefs>)}>
          {label}
        </button>
      ))}
    </div>
  );
  return (
    <div className="s-sec">
      <h2>Appearance</h2>
      <p className="dim">Everything applies right away on this Mac.</p>
      <div className="card">
        <div className="card-h"><span>Customize</span><span className="dim small">{keyLabel("customize")}</span></div>
        <p className="dim">Themes and presets, any font, sidebar side and style, corners, and what shows in the sidebar and top bar, with a live preview.</p>
        <button className="btn primary" onClick={() => window.dispatchEvent(new Event("corral-customize"))}>Open Customize</button>
      </div>

      <div className="card">
        <div className="card-h"><span>Backdrop</span><span className="dim small">behind chats and home</span></div>
        <div className="pv">
          {BACKDROPS.map((b) => (
            <button key={b.id} className={p.backdrop === b.id ? "on" : ""} onClick={() => set({ backdrop: b.id })}>
              {/* Only the chosen one animates; the rest are still frames (cheap). */}
              <Backdrop prefs={{ ...p, backdrop: b.id, intensity: Math.max(p.intensity, 70), motion: p.motion && p.backdrop === b.id }} />
              <span style={{ position: "relative" }}>{b.label}</span>
            </button>
          ))}
        </div>
        {p.backdrop !== "none" && (
          <div className="form" style={{ marginTop: 12 }}>
            <label className="slider">
              <span>Intensity</span>
              <input type="range" min={10} max={100} value={p.intensity} onChange={(e) => set({ intensity: Number(e.target.value) })} />
            </label>
            <label className="slider">
              <span>Speed</span>
              <input type="range" min={0.25} max={2.5} step={0.25} value={p.speed} onChange={(e) => set({ speed: Number(e.target.value) })} />
            </label>
          </div>
        )}
      </div>

      <div className="form">
        <div className="lbl"><span>Theme</span>{p.skin !== "none"
          ? <span className="dim">{SKINS.find((k) => k.id === p.skin)?.label} style is on · <button className="st-link" onClick={() => window.dispatchEvent(new Event("corral-customize"))}>change in Customize</button></span>
          : seg("theme", [["dark", "Dark"], ["oled", "Pure black"], ["dim", "Dim"], ["graphite", "Graphite"], ["midnight", "Midnight"]])}</div>
        <div className="lbl">
          <span>Accent</span>
          <div className="swatches">
            {accents.map((c) => (
              <button key={c} className={"sw" + (p.accent === c ? " on" : "")} style={{ background: c }} aria-label={`Accent ${c}`} aria-pressed={p.accent === c} title={c} onClick={() => set({ accent: c })} />
            ))}
          </div>
        </div>
        <div className="lbl"><span>Interface font</span>{seg("uiFont", [["sans", "SF Pro"], ["rounded", "Rounded"], ["mono", "Mono"]])}</div>
        <div className="lbl"><span>Density</span>{seg("density", [["compact", "Compact"], ["comfortable", "Comfortable"], ["spacious", "Spacious"]])}</div>
        <div className="lbl"><span>Animations</span>{seg("motion", [[true, "On"], [false, "Off"]])}</div>
      </div>

      <h3 style={{ marginTop: 22 }}>Terminal</h3>
      <div className="form">
        <div className="lbl">
          <span>Text size</span>
          {seg("fontSize", [[11, "11"], [12, "12"], [13, "13"], [14, "14"], [15, "15"], [16, "16"]])}
        </div>
        <div className="lbl">
          <span>Font</span>
          {seg("termFont", [["JetBrains Mono", "JetBrains"], ["SF Mono", "SF Mono"], ["Menlo", "Menlo"], ["Monaco", "Monaco"]])}
        </div>
        <div className="lbl"><span>Cursor</span>{seg("cursor", [["block", "Block"], ["bar", "Bar"], ["underline", "Underline"]])}</div>
        <VoiceSetting />
        <SpeakSetting />
      </div>

      <h3 style={{ marginTop: 22 }}>Change review</h3>
      <div className="form">
        <div className="lbl">
          <span>Offer after</span>
          {seg("reviewAt", [[0, "Never"], [3, "3 changes"], [8, "8 changes"], [15, "15 changes"], [30, "30 changes"]])}
        </div>
        <div className="lbl"><span>When it's time</span>{seg("reviewAuto", [[false, "Notify me"], [true, "Open it"]])}</div>
      </div>
      <p className="dim small">After an agent's turn changes at least that many chunks of code, Corral offers the full-screen review ({keyLabel("fullreview") || "in a chat's menu"} any time).</p>
      <PolishSettings />

      <div className="form-acts" style={{ marginTop: 14 }}>
        <button className={"btn" + (armed ? " danger" : "")} onClick={() => { if (arm("reset")) set(DEFAULT_PREFS); }}>{armed ? "Reset your whole look?" : "Reset to defaults"}</button>
      </div>
    </div>
  );
}

function Data({ onChange, onError }: { onChange: () => Promise<unknown>; onError: (m: string) => void }) {
  const [info, setInfo] = useState<[string, number] | null>(null);
  const [armed, setArmed] = useState<string | null>(null);
  const [archived, setArchived] = useState<Chat[]>([]);
  const load = () => {
    api.dataInfo().then(setInfo).catch(() => {});
    api.archivedChats().then(setArchived).catch(() => {});
  };
  const restore = async (c: Chat) => {
    try {
      await api.restoreChat(c.id);
      onError(`Restored ${c.title}`);
      load();
      await onChange();
    } catch (e) {
      onError(String(e));
    }
  };
  useEffect(() => {
    load();
  }, []);
  const run = async (what: string, f: () => Promise<unknown>, done: string) => {
    if (armed !== what) return setArmed(what);
    setArmed(null);
    try {
      await f();
      onError(done);
      await load();
      await onChange();
    } catch (e) {
      onError(String(e));
    }
  };
  return (
    <div className="s-sec">
      <h2>Data</h2>
      <p className="dim">
        Everything stays on this Mac, readable only by you. API and MCP keys are in the Keychain. Nothing is sent anywhere except
        to the agents and providers you use.
      </p>
      <div className="card">
        <div className="card-h"><span>Location</span></div>
        <code className="small clip">{info?.[0] ?? "…"}</code>
      </div>
      <div className="card">
        <div className="card-h"><span>Archived chats</span><span className="dim">{info ? info[1] : "…"}</span></div>
        <p className="dim small">Closing a chat archives it. Restore one to bring it back to the sidebar; deleting removes it and its saved transcript for good.</p>
        {archived.length > 0 && (
          <div className="arch-list">
            {archived.slice(0, 50).map((c) => (
              <div key={c.id} className="arch-row">
                <span className="arch-t">{c.title}</span>
                <span className="dim small arch-p">{c.cwd}</span>
                <button className="btn" onClick={() => restore(c)}>Restore</button>
              </div>
            ))}
          </div>
        )}
        <button
          className={"btn" + (armed === "purge" ? " danger-b" : "")}
          disabled={!info || info[1] === 0}
          onBlur={() => setArmed(null)}
          onClick={() => run("purge", api.purgeArchived, "Archived chats deleted")}
        >
          {armed === "purge" ? `Delete ${info?.[1]} for good?` : "Delete archived chats"}
        </button>
      </div>
      <ShareSettings onChange={onChange} onError={onError} />
      <TeamCard onChange={onChange} onError={onError} />
      <div className="card">
        <div className="card-h"><span>Stats</span></div>
        <p className="dim small">The home page counts finished turns per day (numbers only, never content).</p>
        <button className={"btn" + (armed === "stats" ? " danger-b" : "")} onBlur={() => setArmed(null)} onClick={() => run("stats", api.clearStats, "Stats cleared")}>
          {armed === "stats" ? "Clear all stats?" : "Clear stats"}
        </button>
      </div>
    </div>
  );
}

function System({ onError }: { onError: (m: string) => void }) {
  const [done, setDone] = useState<string | null>(null);
  return (
    <div className="s-sec">
      <h2>System</h2>
      <div className="card">
        <div className="card-h"><span>Command line</span>{done && <span className="ok-t small">installed ✓</span>}</div>
        <p className="dim small">
          Drive Corral from any terminal, script or agent: <code>corral list</code>, <code>corral new claude ~/code/app -m "fix the tests"</code>,{" "}
          <code>corral send app "…"</code>, <code>corral wait app</code>. It talks to the running app over a private socket only you can open.
        </p>
        <button
          className="btn"
          onClick={async () => {
            try {
              setDone(await api.installCli());
            } catch (e) {
              onError(String(e));
            }
          }}
        >
          Install <code>corral</code> command
        </button>
        {done && <p className="dim small">Linked at {done}. If `corral` isn't found, add ~/.local/bin to your PATH.</p>}
      </div>
      <div className="card">
        <div className="card-h"><span>Sign-in windows</span></div>
        <p className="dim small">
          When an agent asks you to sign in, the link opens in a private window for that account — its own cookies, so each of
          your Claude accounts can use a different Google login.
        </p>
      </div>
      <p className="dim small"><button className="st-link" onClick={() => api.openNotices().catch((e) => onError(String(e)))}>Open source licences</button></p>
    </div>
  );
}


/** Keys for the big labs and any OpenAI-compatible server (LM Studio, vLLM, Together, Fireworks…). */
function DirectKeys({ status, reload, onError }: { status: Record<string, boolean> | null; reload: () => Promise<void> | void; onError: (e: string) => void }) {
  const [armed, arm] = useArm();
  const [vals, setVals] = useState<Record<string, string>>({});
  const [url, setUrl] = useState("");
  const rows = [
    { id: "openai", label: "OpenAI", ph: "sk-…" },
    { id: "anthropic", label: "Anthropic", ph: "sk-ant-…" },
    { id: "google", label: "Google Gemini", ph: "AIza…" },
    { id: "groq", label: "Groq", ph: "gsk_…" },
  ];
  const save = async (id: string) => {
    try { await api.setKey(id, vals[id] ?? ""); setVals({ ...vals, [id]: "" }); await reload(); } catch (e) { onError(String(e)); }
  };
  return (
    <div className="card">
      <div className="card-h"><span>Direct API keys</span><span className="dim small">stored in the Keychain</span></div>
      <p className="dim small">Use a lab's own key instead of OpenRouter. Add a model-chat account with that provider in Accounts to chat with it.</p>
      {rows.map((r) => (
        <div className="row-in" key={r.id}>
          <span className="dk-l">{r.label}</span>
          <input type="password" autoComplete="off" spellCheck={false} aria-label={`${r.label} key`} value={vals[r.id] ?? ""}
            placeholder={status?.[r.id] ? "key saved ✓ · replace…" : r.ph}
            onChange={(e) => setVals({ ...vals, [r.id]: e.target.value })}
            onKeyDown={(e) => e.key === "Enter" && (vals[r.id] ?? "").trim() && save(r.id)} />
          <button className="btn" disabled={!(vals[r.id] ?? "").trim()} onClick={() => save(r.id)}>Save</button>
          {status?.[r.id] && <button className={"btn" + (armed === r.id ? " danger" : "")} onClick={async () => { if (!arm(r.id)) return; await api.deleteKey(r.id).catch((e) => onError(String(e))); await reload(); }}>{armed === r.id ? "Remove the key?" : "Remove"}</button>}
        </div>
      ))}
      <SpendCaps />
      <div className="card-sub">Your own endpoint (any OpenAI-compatible server)</div>
      <div className="row-in">
        <input value={url} spellCheck={false} aria-label="Your endpoint's address" placeholder={status?.custom ? "address saved ✓ · replace…" : "http://localhost:1234/v1"} onChange={(e) => setUrl(e.target.value)} />
        <button className="btn" disabled={!url.trim()} onClick={async () => {
          try { await invoke("set_custom_url", { url }); setUrl(""); await reload(); } catch (e) { onError(String(e)); }
        }}>Save</button>
      </div>
      <div className="row-in">
        <input type="password" autoComplete="off" aria-label="Your endpoint's key" value={vals.custom ?? ""} placeholder="Key (optional)" onChange={(e) => setVals({ ...vals, custom: e.target.value })} />
        <button className="btn" disabled={!(vals.custom ?? "").trim()} onClick={() => save("custom")}>Save</button>
      </div>
    </div>
  );
}

/** Monthly request caps per API key, with this month's count. */
function SpendCaps() {
  type Spend = { month: string; used: Record<string, number>; caps: Record<string, number> };
  const [sp, setSp] = useState<Spend | null>(null);
  useEffect(() => { invoke<Spend>("spend_get").then(setSp).catch(() => {}); }, []);
  const rows = ["openrouter", "openai", "anthropic", "google", "groq", "custom"];
  if (!sp) return null;
  return (
    <>
      <div className="card-sub">Monthly limits · requests this month, and a cap that stops new ones</div>
      <div className="caps">
        {rows.map((p) => (
          <label key={p} className="cap">
            <span>{p}</span>
            <span className="dim small">{sp.used[p] ?? 0}{sp.caps[p] ? ` / ${sp.caps[p]}` : ""}</span>
            <input type="number" min={0} placeholder="no cap" defaultValue={sp.caps[p] ?? ""}
              onBlur={(e) => invoke<Spend>("spend_set_cap", { provider: p, cap: e.target.value ? +e.target.value : null }).then(setSp).catch(() => {})} />
          </label>
        ))}
      </div>
    </>
  );
}
