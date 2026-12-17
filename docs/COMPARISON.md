# Corral vs T3 Code, herdr and Spotify Xirp

December 2026. Based on each project's public docs and write-ups; none of the others were run side by side with Corral.

## What each one is

| | **Corral** | **T3 Code** | **herdr** | **Spotify Xirp** |
|---|---|---|---|---|
| Shape | Native Mac app (Tauri) | Web, desktop and mobile clients on a local server | Terminal multiplexer (Rust TUI) | Desktop app |
| Source | Private (this repo) | Open source | Open source (check licence) | Closed, public beta since Aug 2026 |
| Agents | Claude Code (many accounts), Codex/Gemini CLIs, model chats (OpenRouter, Ollama), web chats, SSH | Codex, Claude Code, Cursor, Grok, OpenCode, Antigravity | pi, Claude Code, Codex, droid, amp, opencode (+ any CLI as a plain pane) | Claude, Gemini CLI, Codex |
| Who pays | Your own plans and keys | Your own plans and keys | Your own plans and keys | Your own plans and keys |
| Big idea | Every account and agent in one window, with plan usage always visible | One polished GUI for every agent, on every device | tmux that knows what each agent is doing | Sessions start with company context (services, owners, docs, decisions) |

## Feature by feature

✓ has it · ◐ partly · — no · ? not documented

| Feature | Corral | T3 Code | herdr | Xirp |
|---|---|---|---|---|
| Real terminal per agent | ✓ | ✓ | ✓ | ? |
| Chat-style view with tool cards | ✓ (Claude) | ✓ | — | ✓ |
| Several accounts of the same agent, kept apart | ✓ | — | — | — |
| Plan usage, limits and pace per account | ✓ | — | — | — |
| Working / waiting / done status per agent | ✓ | ✓ | ✓ | ? |
| Git worktree per chat | ✓ | ✓ | — | ? |
| Diff review, commit, merge, PR | ✓ | ✓ | — | ? |
| Checkpoints / undo a turn | ✓ | ✓ | — | ? |
| Same task on several agents (race) | ✓ | ◐ (`delegate_task` to another model) | — | ? |
| Task board / queue | ✓ | — | — | ? |
| Graph of projects, chats and agent files | ✓ (Brain) | — | — | ◐ (service context) |
| File browser and editor | — | ✓ | — | ? |
| Live app preview | — | ✓ | — | ? |
| Phone / web client | ◐ (phone remote) | ✓ | — | — |
| Survives closing the app; attach over SSH | ◐ (SSH chats) | ◐ (host must stay awake) | ✓ | — |
| Agents can drive the app (socket/API) | ✓ (`corral` CLI, local API) | ✓ | ✓ | ? |
| Voice in | ✓ (on-device) | — | — | — |
| **Voice out (replies read aloud)** | ✓ **new** (Mac voices or Kokoro-82M, local) | — | — | — |
| **Model news feed** | ✓ **new** | — | — | — |
| Company context (owners, docs, ADRs) | — | — | — | ✓ |
| Runs on Linux / Windows | — | ✓ | ✓ | ? |
| Open source | — | ✓ | ✓ | — |

## Where Corral is already ahead

- **Several accounts of one agent** with their own config, sandbox and folder allow-list. Nobody else does this.
- **Usage and limits** for every account, in the window and the menu bar.
- **Voice both ways**, all on-device and free.
- **Brain, task board, race mode, review mode, model news** in one place.

## What's missing, most valuable first

1. **Open source.** T3 Code and herdr win trust and contributors just by being open.
2. **Server mode + web/phone client.** T3 Code's best idea: agents run on one machine, every device shows the same threads. Corral has a phone remote; making the local API serve the full UI would close the gap.
3. **Detach and reattach.** herdr keeps agents alive when the window closes and attaches over SSH. Corral could move PTYs into a small background daemon.
4. **File browser, editor and live preview** beside the chat (T3 Code).
5. **Project context on start** (Xirp): pull README, owners, ADRs and recent PRs into the first prompt. Brain already knows most of this.
6. **Linux and Windows builds.** Tauri supports both; the Swift voice helper and `say` need fallbacks (Whisper.cpp in, Kokoro out).
7. **More agents with exact status:** Cursor CLI, Grok, Antigravity, amp, droid, pi.
8. **Agents changing the UI** (T3 Code nightly): let an agent add a panel or command via a small plugin API.

## Making it open source and better than both

**Licence.** Apache-2.0 if you want the widest use and companies to adopt it; AGPL-3.0 if you want forks that host it to share their changes. Apache-2.0 suits a desktop app best.

**Before the repo goes public**
1. Run a secret scan over the whole history (`gitleaks detect`), and rewrite history or start a fresh repo if anything turns up.
2. Remove personal paths, emails and account names from code, tests and `SPEC.md`.
3. Add `LICENSE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, issue templates and a short `ARCHITECTURE.md` (the core is already plain Rust in `crates/corral-core`, which is a strength).
4. CI on GitHub Actions: `cargo test`, `tsc`, `vitest`, and a signed, notarised macOS build on tags.
5. Auto-update for the app itself (Tauri updater, signed), so releases reach people.

**Positioning.** "The control room for all your coding agents and accounts": the only tool that runs many accounts side by side, shows every limit, races agents against each other, and talks to you, without reselling tokens.

**Order of work**
1. Open the repo (steps above). Ship to Homebrew (`brew install --cask corral`).
2. Server mode with a web UI (reuse the React app over the existing local API), then the phone client on top.
3. Background daemon so agents survive quitting, plus SSH attach.
4. Linux build, then Windows.
5. File panel, preview, project context on start.
6. Plugin API for agents and the community.

## Sources

- T3 Code: [Better Stack guide](https://betterstack.com/community/guides/ai/t3-code/), [flaviocopes deep dive](https://flaviocopes.com/t3-code.md), [AGENTS.md](https://raw.githubusercontent.com/pingdotgg/t3code/main/AGENTS.md)
- herdr: [README](https://raw.githubusercontent.com/ogulcancelik/herdr/master/README.md), [Better Stack guide](https://betterstack.com/community/guides/ai/herdr-ai-agent/), [Thoughtworks Radar](https://www.thoughtworks.com/cn/radar/tools/herdr)
- Xirp: [Spotify announcement](https://portal.spotify.com/blog/introducing-xirp), [Better Stack guide](https://betterstack.com/community/guides/ai/xirp-agent/), [Spotify engineering talk](https://engineering.atspotify.com/2026/6/code-with-claude-coding-is-no-longer-the-constraint)
- Voice: [Kokoro local setup](https://localaimaster.com/blog/kokoro-tts-local-setup), [best local TTS on Mac](https://www.promptquorum.com/power-local-llm/best-local-tts-mac)

## December 2026 update: wider field (Codex app, Cursor, Happy, Omnara, Vibe Kanban, Sculptor, Nimbalyst)

Since the list above, Corral added: clickable file paths, a live preview window, a live plan per chat, model and permission choice per chat, skills and plugins on/off, cost per project, and a native iPhone app that can approve from the lock screen.

Still missing, most valuable first:

| Gap | Who has it | Value |
|---|---|---|
| Phone access without Tailscale (encrypted relay) | Happy, Omnara, Codex in ChatGPT | High |
| Agents keep running with the Mac asleep (cloud or remote host) | Codex Cloud, Cursor background agents | High |
| Start tasks from Slack or Linear, get a PR back | Cursor, Codex | High |
| Review diffs on the phone | Omnara, Codex mobile | Medium |
| Run agents on SSH hosts from the app | Codex app | Medium |
| Container sandbox per agent | Sculptor | Medium |
| Own dev-server port per worktree | Vibe Kanban | Medium |
| Web dashboard and Android client | Omnara, Happy, Cursor | Medium |
| Windows build | Codex app, Cursor, Vibe Kanban | Medium |
| More agents (OpenCode, Amp, Cursor CLI) | Vibe Kanban, Happier | Low–medium |

Nobody else found has several accounts with usage-based routing, autopilot after a limit reset, Claude-vs-Codex race, the Brain graph, weekly cost per project, or on-device voice both ways.

## Plan: next features (December 2026)

Grouped by what you asked for. Each line says who already has it, and how big it is.

### Any AI model
1. **Your own endpoint**: any OpenAI-compatible URL + key (LM Studio, Groq, Together, Fireworks, vLLM, your own server). Covers almost every model. *Small.*
2. **Direct API keys** for Anthropic, OpenAI and Google, stored in the Keychain, next to OpenRouter and Ollama. *Small.*
3. **More agent CLIs** with exact status: OpenCode, Amp, Cursor CLI, Goose (Vibe Kanban, Happier). *Medium.*

### A proper Agents section
4. **Agents page**: one place to create named agents. Each agent is an account + model + permission mode + folder + standing instructions + skills ("Reviewer", "Release bot", "Designer"). Start a chat from one in a click. *Medium.*
5. **Agent templates** to start from: code reviewer, test writer, docs, dependency updater, bug triage. *Small, after 4.*

### 24/7 agents
6. **Schedules page**: the cron / new-commit / files-changed triggers Corral already has, with a proper UI, history and on/off per agent (Codex Automations). *Medium.*
7. **Stay awake while an always-on agent exists**, and start Corral at login. *Small.*
8. **Run on another machine** (Mac mini, server) over SSH so agents keep going with the laptop closed; the phone and Mac connect to it (Codex SSH hosts, Cursor background agents). *Large.*
9. **Start tasks from Slack, Linear or GitHub issues**, get a PR back (Cursor, Codex). *Medium.*

### Design studio (pick between designs)
10. **Design studio**: write a brief ("logo for my coffee shop, warm, minimal"), Corral runs several agents or models in parallel, each producing a variant (SVG logo, landing-page mockup, colour palette), shows them side by side, you pick, star or ask for "more like this one", and the pick is saved to the project. Builds on race mode. *Medium–large.*

### From competitors
11. Phone access without Tailscale (encrypted relay; Happy, Omnara). *Medium.*
12. Review diffs on the phone (Omnara, Codex mobile). *Small–medium.*
13. Own dev-server port per worktree (Vibe Kanban). *Small.*
14. Container sandbox per agent (Sculptor). *Large.*

### Open source
- Blocker: choose a license (MIT or Apache-2.0) and add LICENSE + manifest fields.
- Decide whether the personal email in commit history stays (rewrite before going public if not).
- Run `cargo deny check licenses` and a JS license check.
