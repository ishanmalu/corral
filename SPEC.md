# Corral — spec

> Early design notes, kept for history. The README and the code are the current truth.

One Mac app to run every coding agent and chat model I use — Claude Code (several
accounts), Codex, Gemini — side by side, with usage always visible. Replaces opening
Claude Code / Codex apps separately. Look: herdr-clean. Shape: T3 Code-ish shell.

## Decisions
- **Tauri 2** Mac app (Rust core + web UI). Same UI served to phone over Tailscale.
- **v1 = real terminal panes** (PTY + xterm.js) with status, approvals, usage around them.
  Structured chat view (Claude stream-json, Codex app-server, ACP) comes later.
- **Separation = per-profile allow-lists** (own config dir, clean env, allowed folders).
- **Nothing auto-starts.** A chat does nothing until I send the first message.
- **No automatic account switching.** One-click "Continue on <account>" only.

## Concepts
- **Profile** = one account: name, group (Personal / Work / custom), agent
  (claude | codex | gemini | chat), config dir (`CLAUDE_CONFIG_DIR` / `CODEX_HOME`),
  colour, icon, allowed folders, MCP/skills set. Unlimited profiles, any group.
- **Chat** = profile + project folder + (lazy) git worktree + PTY session.
- **Daemon** = Rust background process owning all PTYs; survives window close.

## Layout
```
┌ workspace ▾ ─────────┬ ferry · claude · Personal·Main   ⎇ chat/ferry  ◎97 ✳63 ┐
│ Home ⌘1  Inbox ⌘2    │                                                      │
│ PERSONAL·MAIN        │   live agent pane                                    │
│  ◉ ferry             │                                                      │
│  ◍ meadow     wait   │                                                      │
│ WORK·ACME            ├──────────────────────────────────────────────────────┤
│  ○ api               │ ⚠ meadow: npm install three      [a]llow [d]eny [o]pen│
│ ● daemon · local     │                                                      │
│ ⚙ Settings ⌘,        │ 3 working · 1 waiting · ⌘K                           │
└──────────────────────┴──────────────────────────────────────────────────────┘
```
Status glyphs: ◉ working (pulse) · ◍ waiting (amber, only loud colour) · ○ idle · ✓ done · ✕ error.
Inbox = everything waiting on me / finished, across all profiles.

## Keys
⌘K palette · ⌘N new chat · ⌘1–9 jump · ⌘J next waiting · ⌘\ split · a/d approve/deny ·
⌘W archive · ⌘, settings · ⌘/ cheat sheet. All remappable.

## Visual rules
One mono font, two weights. Near-black bg, 3 text greys. Colour only for profile accents
+ status. Hairlines, no cards-in-cards, no shadows. Lucide outline icons, muted. 4px grid,
32px rows. 120–180ms fades only; reduce-motion respected. Empty states = one line.

## Usage
- Top-right pill: % left per provider (hover: per account, click: Accounts page).
- Accounts page per provider: total left, "lasts the week at this pace".
  Per account: session % + reset countdown, weekly bar with even-pace marker, pace
  (n under / on pace / n over), daily sparkline (local history).
- Low (<15%) badge on chats; "Continue on <other account>" button — never automatic.
- Sources (official only, never read OAuth tokens): Claude Code status-line/hook JSON
  rate-limit fields; Codex app-server rate-limit request. Unknown → "—".
  TODO: verify field names against current CLI versions before building.

## Settings
System · Work · Models · Accounts · Devices · Appearance · Data · Agents · Extensions ·
Integrations, plus a search box. Header tiles: daemon status, accounts ready,
tool updates, database size/backup.
- **Accounts**: profiles, sign-in (agent's own login into a fresh dir), groups, colours,
  allowed folders, usage.
- **Appearance**: theme (dark/light/system/OLED, custom JSON), accent, font + sizes,
  density, sidebar grouping (profile/project/status), status-line contents, keybinds,
  notifications per profile/event, quiet hours, phone visibility per profile.
- **Data**: SQLite in App Support (0700, optional Keychain-keyed encryption); retention per
  profile; full-text search scoped by profile; export MD/JSON; wipe with exact preview;
  exclude from backups; storage + worktree cleanup.
- **Agents**: binary path, version, default flags, permission mode, hook status,
  skip-approvals toggle (off; red badge when on).
- **Extensions**: one MCP + skills library, matrix of server × profile (default off),
  written into each agent's own config format inside that profile's dir only; secrets in
  Keychain; health + tool list; per-project overrides; per-profile instructions.
- **Devices**: paired phones (QR + one-time code), trusted vs approve-only, revoke.
- **Integrations**: GitHub (PRs), Tailscale, macOS notifications, ntfy push, editor.

## Security
1. Daemon binds 127.0.0.1 only; phone via Tailscale only. Per-device token, strict
   Origin check on HTTP + WebSocket (blocks drive-by localhost attacks).
2. App never touches agent credentials; API keys in Keychain; logs redacted.
3. Each profile: own config dir, scrubbed env, folder allow-list enforced (refuse, not warn).
4. Agents keep their own approval modes; worktree per chat; approval shows exact command
   + cwd; risky patterns highlighted.
5. Local-only data, no telemetry. Pinned deps, manual updates.

## Build order
- **v0.1** daemon + PTY sessions, sidebar, ⌘N/⌘K, profiles with config dirs, persistence,
  clean theme. Claude + Codex.
- **v0.2** hooks → exact status + approval bar + notifications; lazy worktrees + finish flow.
- **v0.3** usage pill + Accounts page.
- **v0.4** Extensions (MCP matrix), Appearance personalisation, Data settings.
- **v0.5** phone UI over Tailscale + device pairing.
- **later** structured chat view, ACP, plain model chat, sandboxing.
