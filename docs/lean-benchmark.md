# Lean mode benchmark (2026-11-30)

Which token-saving tools actually reduce Claude Code usage, measured on real runs. This doc informs which tools Corral's "lean mode" enables by default.

## TL;DR

| Lever | Measured effect, vs. the baseline or the stated comparison | Verdict |
|---|---|---|
| **Turn off user plugins, skills and MCP for the chat** | **−73% cost** ($0.76 → $0.20 for 3 tasks), same success | **Ship (default on)** |
| **`--model haiku`** (on top of lean) | **−90% vs lean** ($0.20 → $0.019), 3/3 passed | **Optional toggle** ("cheap model") |
| Short vs long CLAUDE.md | long (~63 KB) costs **+2.2×** vs short ($0.40 vs $0.18) | Ship as a *warning*, not a tool |
| RTK v1.2.1 | **0%**: the hook never rewrote a command | Optional, off by default |
| claude-code-model-router v2.2.0 | **+28% vs lean**, 0 subagent delegations | Skip |
| token-reducer v1.4.0 | **+26% vs lean**, no compression triggered | Skip |
| `/compact` at small context | Costs ~$0.09 up front (compaction plus cache rewrite) to save ~$0.002 per later turn | Ship only as auto-compact at high fill |
| Prompting inside vs outside the 5-minute cache window | **No difference**: CLI subscription traffic uses the **1-hour** cache TTL | Nothing to ship |
| claude-code-router (musistudio) | Not run. It's a proxy that needs provider API keys or an imported login | Skip (ToS / security) |

## Setup

- **Codebase:** `vercel/ms` at commit `4ff48ce` (TypeScript, Jest, 167 tests), cloned into a throwaway scratch repo. A bug was planted in `src/index.ts:122`: hours computed `n * m * 6` instead of `n * h`, which fails 27 tests.
- **Fixed tasks**, identical for every variant, each run in a fresh copy of the repo:
  1. **fix:** "The test suite is failing… find and fix the bug. Don't modify the tests."
  2. **feat:** add a `fortnight` unit (aliases `fortnights`, `fortnight`, `fn`) plus tests. This one runs on a copy with the bug already fixed.
  3. **explain:** explain `src/index.ts` in under 250 words, without editing.
- **Command:** `claude -p "<task>" --output-format json --model sonnet --allowedTools Bash Edit Read Write Glob Grep Task <variant flags>`, with Claude Code 2.1.332 on the user's subscription login. Sonnet resolved to `claude-sonnet-5-5` and Haiku to `claude-haiku-5-5`.
- **Success:** after the run, `npx jest --env node` passes. For fix, no test file was edited; for feat, a fortnight test exists. All diffs were also checked by hand.
- **Recorded:** tokens and `total_cost_usd` from the JSON, plus wall time. `total_cost_usd` is the **API-equivalent** price. On a subscription it is a proxy for plan usage, not a bill.
- **Plan usage:** the 5-hour meter went from 18% to 40% over about 40 runs, well under the 70% stop rule. The weekly meter went from 56% to 58%.
- **Isolation:** the user's `~/.claude/settings.json` and `~/.claude.json` were never edited. Each variant used scratch `--settings`, `--mcp-config` and `--plugin-dir` files, plus per-run `PATH`.

### Variants

All variants other than `base` use the **lean base**: `--setting-sources project,local --strict-mcp-config --mcp-config '{"mcpServers":{}}'`.

| id | Flags on top of `--model sonnet` |
|---|---|
| `base` | none: the user's normal setup (ecc and other plugins, skills, MCP servers, user hooks) |
| `lean` | lean base + `--disable-slash-commands` |
| `rtk` | lean + `--settings rtk.json`, a PreToolUse Bash hook running `rtk hook claude`, plus RTK on `PATH` |
| `mdshort` | lean + a 21-word project `CLAUDE.md` |
| `mdlong` | lean + a 9.5k-word (63 KB) project `CLAUDE.md` |
| `haiku` | lean + `--model haiku` |
| `router` | lean base + `--plugin-dir claude-code-model-router@v2.2.0` (slash commands left on, so its skills load) |
| `reducer` | lean base + `--plugin-dir token-reducer@v1.4.0` (slash commands left on) |

## Results

One run per variant per task. Tokens are summed over the whole session: `in` is uncached input, `c.read` is cache reads and `c.write` is cache writes.

| variant | task | in | c.read | c.write | out | cost $ | turns | wall s | success |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| base | fix | 14 | 371,811 | 65,111 | 1,760 | 0.3153 | 9 | 44 | pass |
| base | feat | 12 | 367,344 | 48,254 | 4,297 | 0.2727 | 15 | 55 | pass |
| base | explain | 4 | 84,764 | 38,589 | 919 | 0.1720 | 2 | 18 | ok |
| lean | fix | 10 | 159,998 | 7,919 | 1,219 | 0.0599 | 7 | 22 | pass |
| lean | feat | 6 | 97,470 | 14,504 | 2,309 | 0.0909 | 10 | 22 | pass |
| lean | explain | 4 | 59,084 | 8,535 | 925 | 0.0493 | 2 | 11 | ok (329 words, over the limit) |
| rtk | fix | 10 | 160,208 | 7,939 | 1,068 | 0.0585 | 6 | 21 | pass |
| rtk | feat | 6 | 97,486 | 14,776 | 2,490 | 0.0938 | 10 | 27 | pass |
| rtk | explain | 4 | 59,087 | 8,539 | 806 | 0.0481 | 2 | 11 | ok |
| haiku | fix | 8 | 108,221 | 40,374 | 1,219 | 0.0098 | 5 | 17 | pass |
| haiku | feat | 10 | 181,020 | 16,122 | 2,860 | 0.0065 | 5 | 22 | pass (30 test lines) |
| haiku | explain | 4 | 59,914 | 9,390 | 1,279 | 0.0031 | 2 | 10 | ok (245 words, also flagged the planted bug) |
| router | fix | 14 | 230,238 | 12,083 | 1,271 | 0.0841 | 8 | 22 | pass |
| router | feat | 6 | 96,423 | 18,664 | 2,307 | 0.1074 | 10 | 23 | pass |
| router | explain | 4 | 56,937 | 12,477 | 877 | 0.0644 | 2 | 11 | ok |
| reducer | fix | 12 | 193,125 | 11,705 | 1,079 | 0.0769 | 7 | 20 | pass |
| reducer | feat | 8 | 136,616 | 18,264 | 2,615 | 0.1129 | 10 | 27 | pass |
| reducer | explain | 4 | 56,376 | 11,918 | 861 | 0.0619 | 2 | 17 | ok |

**CLAUDE.md variants.** These were re-run outside `/tmp` (see the gotcha below). The lean control was re-run alongside them.

| variant | task | in | c.read | c.write | out | cost $ | turns | wall s | success |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| lean | fix | 18 | 292,240 | 7,524 | 877 | 0.0681 | 10 | 20 | pass |
| lean | feat | 8 | 137,260 | 13,912 | 2,102 | 0.0904 | 11 | 19 | pass |
| lean | explain | 4 | 58,910 | 8,302 | 825 | 0.0474 | 2 | 11 | ok |
| mdshort | fix | 6 | 95,422 | 9,991 | 521 | 0.0547 | 5 | 14 | pass |
| mdshort | feat | 8 | 132,664 | 11,202 | 1,830 | 0.0764 | 10 | 19 | pass |
| mdshort | explain | 4 | 59,134 | 8,528 | 966 | 0.0497 | 2 | 11 | ok |
| mdlong | fix | 6 | 132,684 | 28,053 | 465 | 0.1301 | 4 | 14 | pass |
| mdlong | feat | 8 | 187,929 | 29,147 | 1,228 | 0.1477 | 5 | 20 | pass |
| mdlong | explain | 4 | 78,120 | 27,514 | 753 | 0.1254 | 2 | 10 | ok |

**Totals for the 3 tasks:** base $0.760, lean $0.200 (the re-run gave $0.206), rtk $0.200, mdshort $0.181, mdlong $0.403, haiku $0.019, router $0.256, reducer $0.252. Every one of the 33 task runs succeeded, and every fix diff was the same one-line change.

### Cache window and `/compact`

These tests resumed the finished `lean/feat` session, about 41k tokens of context, with `--resume <id> --fork-session`.

- **Cache window.** A follow-up right away read 40,874 cached tokens and wrote 604. The same follow-up after waiting **6 min 40 s** gave exactly the same numbers: 40,874 read, 604 written. Every cache write in every run was `ephemeral_1h_input_tokens`, with zero `ephemeral_5m`. Claude Code on a subscription already caches for an hour, so a "5-minute window" lever doesn't exist here. The relevant boundary is about one hour idle.
- **`/compact`.** First lesson: `/compact` is unavailable under `--disable-slash-commands`. Without that flag:
  - the compaction itself cost about $0.023;
  - the first turn after it paid a cache rewrite of about $0.07 (16.6k tokens written);
  - later turns read about 33k cached tokens instead of about 41k, saving roughly $0.002 per turn.

  At 20% context fill, compaction doesn't pay back for dozens of turns. A real 60%-of-window test wasn't affordable within the usage budget. Theory says savings scale with the context removed, so compaction only pays off when a lot of context is actually dropped.

## Findings worth knowing

1. **The baseline is expensive because of what loads, not the task.** Base writes 38–65k cache tokens per run, against 8–15k for lean. That gap is the user's plugins (ecc's large skill and agent catalogue), MCP tool schemas and user hooks. It accounts for most of the 73% saving. This is the lean-mode win.
2. **RTK did nothing on this workload.** Sonnet already pipes noisy output itself (`npx jest … 2>&1 | tail -30`), and RTK leaves piped and compound commands alone (`rtk hook check "npx jest --env node 2>&1 | tail -30"` → "No rewrite"). Bare `git status` and `git diff` would have been rewritten, but the model never ran them. RTK may help on chats that run lots of bare `git`, `cargo` or `npm` commands, but we saw 0% here.
3. **The router added overhead and never routed.** Its `UserPromptSubmit` classifier tagged 2 prompts "ambiguous" and 1 "standard". The main model never dispatched a subagent: the dispatch ledger is empty. Cost was +28% from the injected hints and the extra agent and skill definitions. Its config also hard-codes dated model IDs (`claude-sonnet-5`, `claude-opus-4-8`).
4. **token-reducer added overhead and never compressed.** Its hook only acts on prompts over 800 words, and its skill was never invoked. Cost was +26% from the extra skill and agent text.
5. **Gotcha: CLAUDE.md isn't loaded under `/tmp`.** A project `CLAUDE.md` under `/private/tmp/...` is silently ignored, even with default flags. The same file in `~/personal/...` loaded straight away (confirmed with a secret-word probe). Corral users won't hit this, but any test harness must avoid `/tmp`.
6. **Gotcha: `claude -p` started from the desktop app inherits its env.** That includes `CLAUDECODE=1`, `CLAUDE_CODE_CHILD_SESSION=1` and `CLAUDE_EFFORT=low`. All runs here had the same inherited env, so the comparisons are fair, but absolute numbers are at **low effort**. Corral already scrubs env (`env.rs`), which is correct.
7. **Haiku is the biggest single lever after lean.** It passed all 3 tasks, and its explanation was tighter and more correct than Sonnet's. These tasks are easy, though, so quality on hard tasks is unmeasured.

## Recommendations and how Corral turns each on, per chat

### Ship by default in lean mode: no user plugins, skills or MCP

Measured with:

```
claude --setting-sources project,local \
       --strict-mcp-config --mcp-config <corral-data>/lean/empty-mcp.json \
       --disable-slash-commands \
       --settings <per-chat settings file>
```

with `empty-mcp.json` = `{"mcpServers":{}}`.

- `--setting-sources project,local` drops `~/.claude/settings.json`. That disables user-enabled plugins and their skills, agents and hooks, along with user hooks. It also drops the user's permission rules, model preference and env from that file, so Corral must re-supply anything it relies on through its own `--settings` file. `--settings` is still honoured, as the RTK variant showed.
- `--disable-slash-commands` also disables `/compact` and every other skill. If lean mode should keep `/compact`, drop that flag: the saving comes mainly from the other two flags.
- **Keep** Corral's own hooks in the per-chat `--settings` file. They still load.

### Optional: cheap model

Pass `--model haiku`, and optionally `--effort low`. Offer it as a per-chat "cheap" toggle, or as the default for explain and search chats, not for all chats. It cut cost a further 90% on easy tasks, with untested quality on hard ones.

### Ship as a lint, not a tool: CLAUDE.md size

A 63 KB CLAUDE.md made every run cost about 2.2× more: roughly 20k extra cache-write tokens per session, paid again every time the cache goes cold. Corral could show the project's CLAUDE.md token count and warn above about 2k tokens. A short CLAUDE.md was slightly cheaper than none ($0.18 vs $0.21), mostly because the fix took fewer turns. Treat that as noise.

### Optional, off by default: RTK

- Install the pinned official release binary: `gh release download v1.2.1 -R rtk-ai/rtk -p rtk-aarch64-apple-darwin.tar.gz`, verified against `checksums.txt`. Corral could bundle it.
- Per chat, put it on `PATH` and add to the chat's `--settings`:
  ```json
  {"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"<path>/rtk hook claude"}]}]}}
  ```
- **Don't** run `rtk init -g`. It patches `~/.claude/settings.json`, edits `~/.claude/CLAUDE.md` and writes `RTK.md`.

### Skip

- **claude-code-model-router.** It cost more and never routed (+28%). Its classifier would call the API directly with `curl` if `ANTHROPIC_API_KEY` were set. If Corral wants routing, set `--model` per chat itself.
- **token-reducer.** It cost more (+26%). Its `.mcp.json` launches `npx -y @upstash/context7-mcp` **unpinned**, a supply-chain risk on every start. Its prompt hook silently truncates and rewrites prompts over 800 words.
- **claude-code-router.** It's a local gateway set through `ANTHROPIC_BASE_URL`, configured with provider API keys and "local login import". Using a Claude subscription through it would mean giving a third-party proxy the user's OAuth credentials, which is a ToS and security problem. The README also carries an affiliate referral link to a reseller. It wasn't run.
- **inference-optimizer** (zhubert): the repo returns 404 and couldn't be tested.

## ToS and security notes

- Every tool was vetted before running. I read the README, the hooks and the scripts that make network calls, and pinned each one to a tag. RTK telemetry is off by default and opt-in only.
- **RTK writes outside the chat:** `~/Library/Application Support/rtk/history.db`, which it creates on first use.
- The router writes `~/.claude/router/*.jsonl` by default. In this benchmark its config was pointed at scratch.
- Anything that proxies subscription traffic (claude-code-router, the RTK "proxy" pipelines) is out of bounds for subscription accounts.

## Leftovers on this machine

- `~/Library/Application Support/rtk/history.db`, created by RTK during the benchmark.
- `~/personal/.lean-bench-runs/`, 12 throwaway repo copies.

A safety hook blocked this session from deleting either one, so remove both by hand:

```
rm -rf ~/personal/.lean-bench-runs "$HOME/Library/Application Support/rtk"
```

The sessions created by benchmark runs also live under `~/.claude/projects/` (the folders for the scratch and `.lean-bench-runs` paths). Nothing global was installed: no brew, npm -g or plugin installs.

## Caveats

- n = 1 per cell, so differences under about 15% (rtk vs lean, mdshort vs lean) are noise. The lean control varied 3% between its two runs.
- The tasks are small and easy. Savings on long, tool-heavy chats will differ. Lean mode's saving is mostly fixed per session, so it shrinks in relative terms as chats grow.
- All runs inherited `CLAUDE_EFFORT=low`.
