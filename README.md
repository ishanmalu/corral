# Corral

**All your coding agents in one Mac app.** Claude Code across several accounts,
Codex, Gemini, Cursor and a dozen more CLIs, plus chats with any model (OpenRouter,
OpenAI, Anthropic, Google, Groq, Ollama or your own server). Each account's usage
is always visible, and agents can run on their own, on a schedule or on GitHub events.

[MIT licensed](LICENSE) · macOS 14+ · Apple Silicon and Intel · website: [corral.ishanmalu.dev](https://corral.ishanmalu.dev) · source: [github.com/ishanmalu/corral](https://github.com/ishanmalu/corral)

## Install

1. **[Download Corral for Mac](https://github.com/ishanmalu/corral/releases/latest/download/Corral.dmg)** (Apple silicon and Intel, macOS 14 or later).
2. Open it and drag Corral into Applications.
3. Open Corral. The setup guide finds Claude Code, or installs it, and helps you sign in.

Releases are signed with an Apple Developer ID and notarized by Apple, so Corral opens like any other Mac app.
You can also [build it from source](#build-and-run).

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
- **Design studio.** Open your running site, a page file, a screenshot or any app's
  window, pick the parts you want changed, and get several redesigns to compare old
  against new. Hand the one you like to a chat to build. Also makes logos, app icons
  and social cards, with a brand kit per project. Runs on your own Claude, Codex or
  Copilot account, or a model key.
- **Any model.** OpenRouter, OpenAI, Anthropic, Google, Groq, Ollama or any
  OpenAI-compatible server, with monthly request caps per key.
- **Task board.** Queue tasks for the account with the most room. What a chat says it
  left undone lands there by itself: continue it in the same chat with one click.
  With Blood Browser installed, a task can also test the pages it changed and show you pictures.
- **iPhone app.** Approve requests, chat, run tasks and saved agents, make designs,
  read the news and see what your Mac is working on, over Tailscale.
- **As simple or as full as you like.** The top bar starts with just the chat's name; everything
  else is in its "…" menu. Settings › Appearance › Customize picks what the top bar, Home and the
  sidebar show, plus skins (Liquid Glass, Vintage, Windows, Nokia…), fonts and spacing.
- **Brain.** See which project and chat is on which file, live. Saved agents and a map of
  accounts, projects and memory in the same place.
- **Extras.** Model news (new models, lab
  posts and posts on X; no key needed, your own X API key makes it live), a terminal
  (⌘T), full-text search, worktrees with commit / merge / PR, MCP per account
  (with [Blood Browser](https://bloodbrowser.context.dev) in one click, so agents test each
  website and game they make, without Chrome), a `corral` CLI and local API.

## How it's built

```
src/                  React + TypeScript UI (Vite)
  App.tsx             main window: sidebar, grid, palette, keys
  Panel.tsx           menu bar usage panel
  Settings.tsx        accounts, appearance, data, MCP
  InterfaceStudio.tsx Design studio: redesign a page or an app
  usage.ts            parses usage JSON, pace and countdown helpers
src-tauri/            Tauri 2 shell: commands, menu bar item, windows
  src/canvas.rs       page picker and snapshots for Design studio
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
  designs.rs          design options shared with the phone
  news.rs             model news
  brain.rs            the Brain map
  remote.rs, remote_extra.rs   iPhone API
  race.rs             compare: one task on 2–4 agents
  api.rs, cli.rs      local Unix-socket API and the `corral` command
  store.rs            JSON store, atomic owner-only writes
mobile/ios/           the iPhone app (SwiftUI)
raycast/              the Raycast extension
```

The UI only talks to Rust through Tauri commands and events. `corral-core` has no
Tauri dependency, so it's testable on its own (`cargo test`).

## Security

- Data lives in Corral's Application Support folder (`0700`, files `0600`). The
  local API is a Unix socket inside that folder. The iPhone connection is off until
  you turn it on; then Corral listens on port 7428 at the address you choose, for
  paired devices only.
- A project that brings its own Claude setup (a `.claude` folder or `.mcp.json`) can run commands,
  so Corral never trusts it for you: you answer Claude's own question once, in the terminal.
- Agents never see Corral's own environment: only a short allow-list of variables,
  so API keys in your shell don't leak into a chat.
- API keys for model chats are stored in the macOS Keychain.
- Web and sign-in windows get no access to Corral's commands; a strict CSP covers the UI.
- No telemetry. Model news fetches public feeds (OpenRouter, Hacker News, OpenAI,
  Google DeepMind, Hugging Face, Simon Willison, Latent Space) about every 30 minutes;
  nothing about you or your code is sent.

## Build and run

Needs macOS, [Bun](https://bun.sh), Rust and the Xcode command line tools
(`xcode-select --install`). With Homebrew:

```bash
brew install rustup
export PATH="$(brew --prefix rustup)/bin:$PATH"   # add to your shell profile too
rustup default stable
```

```bash
bun install
bun run tauri dev      # run with hot reload
bun run app            # build target/release/bundle/macos/Corral.app
cargo test --workspace # core tests
```

The build leaves the app only partly signed. Sign it fully for your own Mac, then
install by copying `Corral.app` into `/Applications`:

```bash
codesign --force --deep --sign - target/release/bundle/macos/Corral.app
```

**You bring your own accounts.** Corral has no server and needs no key from us.
Install at least one agent (Claude Code, Codex, Copilot…) and sign in, or add a model
key in Settings › Models.

**macOS may ask for:** Notifications; Microphone and Speech Recognition (dictation);
Screen Recording (only "Picture an app" in Design studio); Keychain (model keys). After
you rebuild the app yourself, macOS may ask again, because the new build has a
different signature.

**Development and the installed app share data.** `bun run tauri dev` uses the same
folder as the installed app (`~/Library/Application Support/dev.ishanmalu.corral`).
Quit Corral first, or use `bun run dev` for sample data.

**iPhone app.** Needs Xcode 26 or later and an iPhone on iOS 26. Open
`mobile/ios/CorralMobile.xcodeproj`, choose your own team under Signing & Capabilities,
and change the bundle identifier `dev.ishanmalu.corral.mobile` to one of your own. Then
turn on Phone in Corral's settings and scan the code. To try it with sample data, run a
Debug build with the launch argument `-demo`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, checks and how the code is laid
out, [SECURITY.md](SECURITY.md) to report a vulnerability privately, and the
[Code of Conduct](CODE_OF_CONDUCT.md). `scripts/demo.sh` runs the UI with fake data
at a fixed window size for screen recordings.

## Release build

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bun run release   # universal (Apple Silicon + Intel) Corral.app + .dmg
```

`bun run release` alone is not notarized. To sign and notarize it with your own Developer ID, use
`scripts/release.sh` and see [RELEASING.md](RELEASING.md).

On first launch a setup guide checks for Claude Code (offering the official
installer), then walks through signing in. Reopen it any time from ⌘K → Setup guide.

## Trademarks

Corral is an independent project. It isn't made by, affiliated with or endorsed by
Anthropic, OpenAI, Google, GitHub, Microsoft, Apple, Nokia, X or any other company named
here. Product names and logos belong to their owners and are used only to say which
service or style is meant.

The open source software inside the app is listed in
[THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).
