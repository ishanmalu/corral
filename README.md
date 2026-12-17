# Corral

**All your coding agents in one Mac app.** Claude Code across several accounts,
Codex, Gemini, Cursor and a dozen more CLIs, plus chats with any model (OpenRouter,
OpenAI, Anthropic, Google, Groq, Ollama or your own server). Each account's usage
is always visible, and agents can run on their own, on a schedule or on GitHub events.

[MIT licensed](LICENSE) · macOS 11+ · Apple Silicon and Intel · website: [corral.ishanmalu.dev](https://corral.ishanmalu.dev) · source: [github.com/ishanmalu/corral](https://github.com/ishanmalu/corral)

## Install

Download the app from [corral.ishanmalu.dev](https://corral.ishanmalu.dev), or build it from source
(about 5 minutes, see below) and copy `Corral.app` into `/Applications`.

Corral is not notarized yet (an Apple Developer account is on the way). If macOS
says the app is damaged, run `xattr -cr /Applications/Corral.app` once, or
right-click it and choose Open.

## What it does

- **Every agent, real terminals.** Each chat is a real PTY running the agent's own
  CLI. Up to 4 side by side. A chat view for Claude Code with tool cards and approvals.
- **Many accounts, kept apart.** Each account has its own config folder, a scrubbed
  environment and a folder allow-list that is enforced. One account works across
  any number of projects.
- **Usage at a glance.** 5-hour and weekly limits per account, pace and reset times,
  in the window and the menu bar. Smart routing starts new work on the account with room.
- **Agents that run on their own.** Save an agent (account, model, permissions,
  folder, instructions), then run it with one click or ⌘K, on a schedule, when a
  GitHub issue opens or when CI fails. Daily caps, a results feed with
  Merge / Discard, per-step undo and shared project notes. The Mac stays awake for them.
- **Compare.** Give the same task to 2–4 agents, each in its own git worktree, run
  your tests on each and keep the best diff.
- **Design studio.** One brief, several models: logos, app icons, landing heroes and
  social cards side by side. A brand kit per project and favicon export.
- **Any model.** OpenRouter, OpenAI, Anthropic, Google, Groq, Ollama or any
  OpenAI-compatible server, with monthly request caps per key.
- **iPhone app.** Approvals from the lock screen, chats, tasks, saved agents, usage
  and a live view of what your Mac is working on, over your Wi-Fi or Tailscale.
- **Extras.** Brain map of accounts, projects and memory, model news, a terminal
  (⌘T), full-text search, worktrees with commit / merge / PR, MCP per account, a
  `corral` CLI and local API.

## How it's built

```
src/                  React + TypeScript UI (Vite)
  App.tsx             main window: sidebar, grid, palette, keys
  Panel.tsx           menu bar usage panel
  Settings.tsx        accounts, appearance, data, MCP
  usage.ts            parses usage JSON, pace and countdown helpers
src-tauri/            Tauri 2 shell: commands, menu bar item, windows
crates/corral-core/   all the real logic, in plain Rust
  lib.rs              Core: accounts, chats, usage, snapshot
  session.rs          PTY sessions (portable-pty)
  structured.rs       Claude stream-json sessions
  hooks.rs            per-launch hook scripts + event watcher
  guard.rs            folder allow-lists
  env.rs              login PATH + scrubbed agent env
  worktree.rs         lazy git worktrees
  models.rs           model providers (OpenAI-compatible + Ollama), keys in Keychain
  templates.rs        saved agents: schedules, GitHub triggers, caps, results
  design.rs           design studio variants and brand kit
  race.rs             compare: one task on 2–4 agents
  api.rs, cli.rs      local Unix-socket API and the `corral` command
  store.rs            JSON store, atomic owner-only writes
```

The UI only talks to Rust through Tauri commands and events. `corral-core` has no
Tauri dependency, so it's testable on its own (`cargo test`).

## Security

- Data lives in Corral's Application Support folder (`0700`, files `0600`). The
  local API is a Unix socket inside that folder — no network port.
- Agents never see Corral's own environment: only a short allow-list of variables,
  so API keys in your shell don't leak into a chat.
- API keys for model chats are stored in the macOS Keychain.
- Web and sign-in windows get no access to Corral's commands; a strict CSP covers the UI.
- No telemetry.

## Build and run

Needs macOS, [Bun](https://bun.sh), Rust (`brew install rustup`) and the Xcode
command line tools.

```bash
bun install
bun run tauri dev      # run with hot reload
bun run app            # build target/release/bundle/macos/Corral.app
cargo test --workspace # core tests
```

Install by copying `Corral.app` into `/Applications`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, checks and how the code is laid
out, [SECURITY.md](SECURITY.md) to report a vulnerability privately, and the
[Code of Conduct](CODE_OF_CONDUCT.md). `scripts/demo.sh` runs the UI with fake data
at a fixed window size for screen recordings.

## Release build

```bash
bun run release   # universal (Apple Silicon + Intel) Corral.app + .dmg
```

The app isn't signed or notarized yet, so a copy built on another Mac has to be
opened once with **right-click → Open**. If macOS says it's "damaged":

```bash
xattr -cr /Applications/Corral.app
```

On first launch a setup guide checks for Claude Code (offering the official
installer), then walks through signing in. Reopen it any time from ⌘K → Setup guide.
