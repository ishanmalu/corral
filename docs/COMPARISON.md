# Corral vs T3 Code, herdr and Spotify Xirp

December 2026. Based on each project's public docs and write-ups; none of the others were run side by side with Corral.

## What each one is

| | **Corral** | **T3 Code** | **herdr** | **Spotify Xirp** |
|---|---|---|---|---|
| Shape | Native Mac app (Tauri) | Web, desktop and mobile clients on a local server | Terminal multiplexer (Rust TUI) | Desktop app |
| Source | Open source (MIT) | Open source | Open source (check licence) | Closed, public beta since Aug 2026 |
| Agents | Claude Code (many accounts), Codex/Gemini CLIs, model chats (OpenRouter, Ollama), web chats, SSH | Codex, Claude Code, Cursor, Grok, OpenCode, Antigravity | pi, Claude Code, Codex, droid, amp, opencode (+ any CLI as a plain pane) | Claude, Gemini CLI, Codex |
| Who pays | Your own plans and keys | Your own plans and keys | Your own plans and keys | Your own plans and keys |
| Big idea | Every account and agent in one window, with plan usage always visible | One polished GUI for every agent, on every device | tmux that knows what each agent is doing | Sessions start with company context (services, owners, docs, decisions) |

## Feature by feature

✓ has it · ◐ partly · — no · ? not documented

| Feature | Corral | T3 Code | herdr | Xirp |
|---|---|---|---|---|
| Real terminal per agent | ✓ | ✓ | ✓ | ? |
| Chat-style view with tool cards | ✓ (Claude) | ✓ | — | ✓ |
| Several accounts of the same agent, kept apart | ✓ (with folder allow-lists) | ✓ | — | — |
| Plan usage, limits and pace per account | ✓ | ✓ | — | — |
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
| Voice in | ✓ (on-device) | ✓ | — | — |
| **Voice out (replies read aloud)** | ✓ (Mac voices or Kokoro-82M, local) | ✓ | — | — |
| **Model news feed** | ✓ **new** | — | — | — |
| Company context (owners, docs, ADRs) | — | — | — | ✓ |
| Runs on Linux / Windows | — | ✓ | ✓ | ? |
| Open source | ✓ | ✓ | ✓ | — |

## Where Corral is already ahead

- **Several accounts of one agent** with their own config, sandbox and an enforced folder allow-list. T3 Code also has several accounts, but its docs show no folder allow-list.
- **Usage and limits** in the menu bar, and routing of new work to the account with room.
- **Brain, task board, race mode, review mode, model news** in one place.

## What's missing, most valuable first

1. **Server mode + web/phone client.** T3 Code's best idea: agents run on one machine, every device shows the same threads. Corral has a phone remote; making the local API serve the full UI would close the gap.
2. **Detach and reattach.** herdr keeps agents alive when the window closes and attaches over SSH. Corral could move PTYs into a small background daemon.
3. **File browser, editor and live preview** beside the chat (T3 Code).
4. **Project context on start** (Xirp): pull README, owners, ADRs and recent PRs into the first prompt. Brain already knows most of this.
5. **Linux and Windows builds.** Tauri supports both; the Swift voice helper and `say` need fallbacks (Whisper.cpp in, Kokoro out).
6. **More agents with exact status:** Cursor CLI, Grok, Antigravity, amp, droid, pi.
7. **Agents changing the UI** (T3 Code nightly): let an agent add a panel or command via a small plugin API.

## Sources

- T3 Code: [Better Stack guide](https://betterstack.com/community/guides/ai/t3-code/), [flaviocopes deep dive](https://flaviocopes.com/t3-code.md), [AGENTS.md](https://raw.githubusercontent.com/pingdotgg/t3code/main/AGENTS.md)
- herdr: [README](https://raw.githubusercontent.com/ogulcancelik/herdr/master/README.md), [Better Stack guide](https://betterstack.com/community/guides/ai/herdr-ai-agent/), [Thoughtworks Radar](https://www.thoughtworks.com/cn/radar/tools/herdr)
- Xirp: [Spotify announcement](https://portal.spotify.com/blog/introducing-xirp), [Better Stack guide](https://betterstack.com/community/guides/ai/xirp-agent/), [Spotify engineering talk](https://engineering.atspotify.com/2026/6/code-with-claude-coding-is-no-longer-the-constraint)
- Voice: [Kokoro local setup](https://localaimaster.com/blog/kokoro-tts-local-setup), [best local TTS on Mac](https://www.promptquorum.com/power-local-llm/best-local-tts-mac)

## December 2026 update: wider field (Codex app, Cursor, Happy, Omnara, Vibe Kanban, Sculptor, Nimbalyst)

Since the list above, Corral added: clickable file paths, a live preview window, a live plan per chat, model and permission choice per chat, skills and plugins on/off, cost per project, a task board that collects what chats leave undone, a design studio, Claude artifacts, and a native iPhone app (approvals while it is open).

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

Nobody else found has usage-based routing between accounts, autopilot after a limit reset, Claude-vs-Codex race, the Brain graph, weekly cost per project, or on-device voice both ways.

## January 2027 update: T3 Code 0.1.18

Read from the terminal with `gh`: T3 Code's user guide on its main branch on 2 January 2027, checked against Corral's code. T3 Code itself was not installed or run.

In T3 Code, missing in Corral, most valuable first:

| Gap | What T3 Code does | Value |
|---|---|---|
| Git start and publish | New project starts a repository; clone from a URL; publish a local project to a host | High |
| Files beside the chat | Browse and edit workspace files in a side panel | High |
| Full web client and Android app | The same threads on web, iOS and Android, with an optional relay (no Tailscale needed) | High |
| Background service | Agents keep running with the app closed, also on a Linux server | High |
| Side chats | Ask a quick question next to a thread, then add the answer to it | Medium |
| Issues | Link GitHub, Linear or Jira issues to a thread | Medium |
| Projects with several repositories | One thread edits and reviews all of them | Medium |
| PR watching | CI, reviews and conflicts wake the thread that owns the PR. Corral starts a saved agent on a failed CI run | Medium |
| Move a thread to another machine | The conversation and the Git work go along | Medium |
| Live simulators and emulators | iOS and Android devices stream beside the chat; agents can use them | Medium |
| Steer a running turn | Send now to change the current turn, or queue for the next | Medium |
| Snooze, settle and groups | Hide threads until a time, a reply or a merged PR | Low–medium |
| Workflows in TypeScript | Steps that survive a restart, with questions to you | Low–medium |
| Secrets from 1Password | An agent asks; the value stays out of the chat | Low–medium |
| Windows and Linux | Desktop builds for both | Low–medium |
| Guest links, home screen widgets, managed policy, other languages | For teams and phones | Low |

Corral has, and T3 Code's guide does not show: usage-based routing between accounts, folder allow-lists per account, the task board with page checks, the Design studio, the Brain map, model news and web chats.

- Source: [T3 Code user guide](https://github.com/pingdotgg/t3code/tree/main/docs/user)
