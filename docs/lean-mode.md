# Lean mode

Settings → Lean, per Claude account; `/lean on|off|auto` overrides it per chat. Every piece is its own toggle.

| Piece | Default | How |
|---|---|---|
| Cheaper model per job | on | `automation::send_routine`: a model set by hand in Automation wins; otherwise lean picks Sonnet (queued, check, commit), Haiku (scheduled), Opus (planning). Structured chats only (terminals can't switch model mid-session). |
| Only chosen MCP servers | on | `--strict-mcp-config` plus only the servers in `Auto.lean.mcp` (none by default). |
| No skills | off | `--disable-slash-commands`. This is Claude Code's only switch, and it also hides custom commands. |
| Auto-compact | on, 60% | `/compact` when the chat is idle ≥30 s and its context (`chat_context`) passes N%, and between autopilot turns. Waits at least 10 minutes between compacts. |
| Cache-aware | on | Warns once when an idle chat with queued work has under a minute left on its ~5 min prompt cache. |
| Short prompts | on | Keep-going sends the full task once, then `continue`. Until-green sends `continue` plus failing check lines (≤60). |
| Budgets | on | `/lean budget 200k` or `/lean budget 5%`: the run stops, the queue clears and schedules are skipped once the budget is reached. A new run restarts the count. |
| CLAUDE.md check | on, 200 lines | Header chip `md N` lists the config dir's CLAUDE.md plus CLAUDE.md, CLAUDE.local.md and .claude/CLAUDE.md in each folder up the tree. |

## Plug-in point for compressors / routers (RTK, a model router)

`LeanSettings.plugins` (lean.rs, `plugin_env`) holds the plug-ins. Each one is `{name, enabled, env, pathPrepend}` and is **off by default**. When a lean chat launches, an enabled plug-in:

- adds its `env` to the agent's environment (for example `ANTHROPIC_BASE_URL=http://127.0.0.1:3456` for a local router);
- puts `pathPrepend` first on PATH (for example RTK's shim folder). `{data}` expands to Corral's data folder.

Corral never downloads or runs these tools itself. The exact commands and env will come from the token-bench results (`docs/lean-benchmark.md` on `claude/token-bench-*`). Add them there as presets, or enter them in Settings → Lean → Plug-ins.

# Custom / commands

Type `/` in ⌘K. Corral's own commands are listed in `src/slash.ts` `BUILTIN`. Your commands (Settings → Commands, stored in `Db.commands`) are either a prompt template (`{selection}`, `{branch}`, `{folder}`, `$ARGUMENTS`) or a Corral action. The starter set is `/tests`, `/tidy`, `/explain`, `/commit` and `/pr`.

**Sync to Claude Code** (off by default) writes `<CLAUDE_CONFIG_DIR>/commands/<name>.md` for each Claude account. A manifest at `<data>/command-sync/<account>.json` records what Corral wrote. Corral never touches a file it didn't write, or one you edited after it wrote it. `~/.claude` is used only for default-login accounts, and only while sync is on. Turning sync off removes Corral's files if they are unchanged.
