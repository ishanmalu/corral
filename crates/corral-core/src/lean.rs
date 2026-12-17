//! Lean mode: cut what each chat spends, one toggle per piece.
//!
//! - Routine models: queued / scheduled / check / commit prompts on a cheaper model,
//!   Opus kept for planning (extends `automation::RoutineModels`, see `lean_model`).
//! - Fewer MCP servers and skills: a lean chat starts with only the servers picked
//!   for it (`--strict-mcp-config`), and optionally `--disable-slash-commands`
//!   (Claude Code's own switch; it hides skills *and* custom commands).
//! - Auto-compact: `/compact` once context passes N% and the chat is idle, and
//!   between autopilot turns.
//! - Cache-aware: warn before an idle chat with queued work lets its ~5 min prompt
//!   cache go cold.
//! - Short autopilot prompts: the full task once, then "continue" plus only the
//!   failing lines of the check output.
//! - Budget per run: stop a run (and hold schedules) past a token or % limit.
//! - CLAUDE.md check: lines of every CLAUDE.md that applies to a chat's folder.
//! - Plug-ins: third-party compressors / routers (RTK, a model router) as env and
//!   PATH wiring, off by default. See docs/lean-mode.md.
use crate::{now, safe_id, Core};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Claude's prompt cache lives about this long after the last turn (src/autopilot.ts CACHE_MS).
pub const CACHE_MS: u64 = 5 * 60_000;
/// Warn this long before the cache goes cold.
pub const COLD_WARN_MS: u64 = 60_000;
/// Failing lines sent back to the agent in a short retry.
pub const FAIL_LINES: usize = 60;
/// Don't compact the same chat again within this long.
const COMPACT_GAP_MS: u64 = 10 * 60_000;
/// An idle chat counts as idle after this long without a "working" event.
const IDLE_MS: u64 = 30_000;

// ---- settings ----------------------------------------------------------------------

/// Lean mode for one account. Every piece has its own switch.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LeanSettings {
    /// Lean mode on for this account's chats (a chat can override it).
    pub enabled: bool,
    /// Routine prompts on cheaper models (when no routine model is set by hand).
    pub routine_models: bool,
    /// Start chats with only the MCP servers picked for that chat.
    pub only_chosen_mcp: bool,
    /// `--setting-sources project,local`: skip your user-level plugins, skills and hooks
    /// (Corral's own hooks still load). The benchmark's biggest win: −73% (docs/lean-benchmark.md).
    #[serde(default = "yes")]
    pub no_user_extras: bool,
    /// `--disable-slash-commands`: no skills (and no custom / commands) in the chat.
    pub no_skills: bool,
    pub auto_compact: bool,
    /// Context % that triggers `/compact`.
    pub compact_at: u32,
    pub cache_aware: bool,
    pub short_prompts: bool,
    /// Enforce per-run / per-schedule budgets.
    pub budgets: bool,
    pub claude_md_check: bool,
    /// Warn above this many CLAUDE.md lines.
    pub claude_md_warn: u32,
    /// Third-party compressors / routers. Off by default.
    pub plugins: Vec<LeanPlugin>,
}

impl Default for LeanSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            routine_models: true,
            only_chosen_mcp: true,
            no_user_extras: true,
            no_skills: false,
            auto_compact: true,
            compact_at: 60,
            cache_aware: true,
            short_prompts: true,
            budgets: true,
            claude_md_check: true,
            claude_md_warn: 200,
            plugins: vec![],
        }
    }
}

/// The plug-in point for third-party token savers (RTK, a model router, a context
/// compressor). Corral does not ship or download any; you point it at what's
/// installed. Each one adds environment variables and/or a folder in front of PATH
/// for the agent it launches. `{data}` in a value is Corral's data folder.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LeanPlugin {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Extra env for the agent, e.g. ANTHROPIC_BASE_URL for a router.
    pub env: HashMap<String, String>,
    /// Put this folder first on PATH (e.g. RTK's shims).
    pub path_prepend: Option<String>,
}

/// Lean overrides for one chat (in `Auto`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ChatLean {
    /// Some(true/false) overrides the account; None follows it.
    pub on: Option<bool>,
    /// MCP server ids this chat starts with in lean mode. None = none of them.
    pub mcp: Option<Vec<String>>,
    pub budget: Option<Budget>,
    /// Where usage stood when the current run / budget started.
    pub start_tokens: Option<u64>,
    pub start_pct: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Budget {
    /// Stop after this many tokens (input + output + cache writes) since the start.
    pub tokens: Option<u64>,
    /// Stop after the account's tightest window moves this many points.
    pub pct: Option<f64>,
}

// ---- pure decisions (tested) -------------------------------------------------------

/// Should Corral send `/compact` now?
pub fn should_compact(used: u64, window: u64, at_pct: u32, idle: bool, last_compact: Option<u64>, now_ms: u64) -> bool {
    if window == 0 || !idle || at_pct == 0 {
        return false;
    }
    if last_compact.is_some_and(|t| now_ms.saturating_sub(t) < COMPACT_GAP_MS) {
        return false;
    }
    used * 100 >= window * at_pct as u64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Cache {
    Warm,
    /// Under a minute left.
    Cooling,
    Cold,
}

pub fn cache_state(since_turn_ms: u64) -> Cache {
    if since_turn_ms >= CACHE_MS {
        Cache::Cold
    } else if since_turn_ms + COLD_WARN_MS >= CACHE_MS {
        Cache::Cooling
    } else {
        Cache::Warm
    }
}

/// The lines of check output worth sending back: errors and their neighbours, else the tail.
pub fn failing_lines(out: &str, cap: usize) -> String {
    let lines: Vec<&str> = out.lines().filter(|l| !l.trim().is_empty()).collect();
    let bad = |l: &str| {
        let l = l.to_ascii_lowercase();
        ["error", "fail", "panic", "assert", "expected", "exception", "traceback", "✗", "✕", "not ok", "warning:"].iter().any(|k| l.contains(k))
    };
    let mut keep = vec![false; lines.len()];
    for (i, l) in lines.iter().enumerate() {
        if bad(l) {
            for k in keep.iter_mut().take((i + 3).min(lines.len())).skip(i.saturating_sub(1)) {
                *k = true;
            }
        }
    }
    let picked: Vec<&str> = if keep.iter().any(|k| *k) { lines.iter().zip(&keep).filter(|(_, k)| **k).map(|(l, _)| *l).collect() } else { lines.clone() };
    let start = picked.len().saturating_sub(cap);
    picked[start..].join("\n")
}

/// Follow-up in a lean until-green run: no task text, just the failures.
pub fn short_retry(cmd: &str, out: &str, one_line: bool) -> String {
    let lines = failing_lines(out, FAIL_LINES);
    if one_line {
        let flat = lines.lines().map(str::trim).collect::<Vec<_>>().join(" ⏎ ");
        format!("continue — `{cmd}` still fails: {flat}")
    } else {
        format!("continue — `{cmd}` still fails:\n```\n{lines}\n```")
    }
}

/// Follow-up in a lean keep-going run (the full task went out with the first turn).
pub fn short_continue(done_mark: &str) -> String {
    format!("continue (end with {done_mark} when finished and verified)")
}

/// Over budget? `tokens` / `pct` are the current totals.
pub fn over_budget(b: &Budget, start_tokens: u64, tokens: u64, start_pct: f64, pct: f64) -> Option<String> {
    let spent = tokens.saturating_sub(start_tokens);
    if let Some(t) = b.tokens.filter(|t| *t > 0 && spent >= *t) {
        return Some(format!("used {spent} tokens (budget {t})"));
    }
    if let Some(p) = b.pct.filter(|p| *p > 0.0 && pct - start_pct >= *p) {
        return Some(format!("used {:.0}% of the account (budget {p:.0}%)", pct - start_pct));
    }
    None
}

/// Cheaper model for a routine job when lean mode picks it.
pub fn lean_model(kind: crate::automation::Kind) -> &'static str {
    use crate::automation::Kind;
    match kind {
        Kind::Scheduled => "haiku",
        Kind::Queued | Kind::Check | Kind::Commit => "sonnet",
        Kind::Planning => "opus",
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MdFile {
    pub path: String,
    pub lines: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MdCheck {
    pub files: Vec<MdFile>,
    pub total: usize,
    pub warn_at: u32,
    pub warn: bool,
}

/// Every CLAUDE.md Claude Code loads for `folder`: the account's own one, then each
/// folder from the top down to `folder` (CLAUDE.md, CLAUDE.local.md, .claude/CLAUDE.md).
pub fn claude_md_files(folder: &Path, config_dir: &Path, stop_above: Option<&Path>) -> Vec<MdFile> {
    let mut out = Vec::new();
    let mut add = |p: PathBuf| {
        if let Ok(s) = std::fs::read_to_string(&p) {
            out.push(MdFile { path: p.to_string_lossy().into_owned(), lines: s.lines().count() });
        }
    };
    add(config_dir.join("CLAUDE.md"));
    let mut chain: Vec<&Path> = folder.ancestors().collect();
    if let Some(stop) = stop_above {
        if let Some(i) = chain.iter().position(|a| *a == stop) {
            chain.truncate(i + 1);
        }
    }
    for d in chain.into_iter().rev() {
        if d.parent().is_none() {
            continue;
        }
        add(d.join("CLAUDE.md"));
        add(d.join("CLAUDE.local.md"));
        add(d.join(".claude").join("CLAUDE.md"));
    }
    out
}

// ---- engine side -------------------------------------------------------------------

#[derive(Default)]
struct Mem {
    compacted: HashMap<String, u64>,
    /// Chats whose next finished turn is the /compact itself.
    compacting: HashSet<String>,
    warned_cold: HashSet<String>,
}

fn mem() -> std::sync::MutexGuard<'static, Mem> {
    static M: OnceLock<Mutex<Mem>> = OnceLock::new();
    M.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Core {
    /// Lean settings for an account (defaults when never set).
    pub fn lean_settings(&self, profile: &str) -> LeanSettings {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).claude.lean.get(profile).cloned().unwrap_or_default()
    }

    pub fn set_lean_settings(&self, profile: &str, s: LeanSettings) -> Result<(), String> {
        safe_id(profile)?;
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !db.profiles.iter().any(|p| p.id == profile) {
            return Err("Account not found.".into());
        }
        let mut s = s;
        s.compact_at = s.compact_at.clamp(10, 95);
        for p in s.plugins.iter_mut() {
            if p.id.is_empty() {
                p.id = crate::new_id();
            }
            p.env.retain(|k, _| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
        }
        db.claude.lean.insert(profile.into(), s);
        self.store.save(&db)
    }

    /// The lean settings in force for a chat, or None when it isn't lean.
    pub fn chat_lean(&self, id: &str) -> Option<LeanSettings> {
        let (on, prof) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = db.chats.iter().find(|c| c.id == id)?;
            (c.auto.lean.on, c.profile_id.clone())
        };
        let s = self.lean_settings(&prof);
        on.unwrap_or(s.enabled).then_some(s)
    }

    /// Per-chat override: Some(true/false), or None to follow the account.
    pub fn set_chat_lean(&self, id: &str, on: Option<bool>, mcp: Option<Vec<String>>) -> Result<crate::Auto, String> {
        safe_id(id)?;
        self.edit_auto(id, |a| {
            a.lean.on = on;
            a.lean.mcp = mcp;
        })
    }

    pub fn set_budget(&self, id: &str, budget: Option<Budget>) -> Result<crate::Auto, String> {
        safe_id(id)?;
        let (tok, pct) = self.usage_now(id);
        self.edit_auto(id, |a| {
            a.lean.budget = budget.filter(|b| b.tokens.is_some() || b.pct.is_some());
            a.lean.start_tokens = Some(tok);
            a.lean.start_pct = Some(pct);
        })
    }

    /// Called when a run starts: its budget counts from here.
    pub(crate) fn lean_run_started(&self, id: &str) {
        let (tok, pct) = self.usage_now(id);
        let _ = self.edit_auto(id, |a| {
            a.lean.start_tokens = Some(tok);
            a.lean.start_pct = Some(pct);
        });
    }

    /// Tokens this chat has used so far, and its account's tightest window %.
    fn usage_now(&self, id: &str) -> (u64, f64) {
        let tok = self.chat_tokens(&[id.to_string()]).remove(id).unwrap_or_default().iter().map(|(_, t)| t.input + t.output + t.cache_write).sum();
        let prof = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == id).map(|c| c.profile_id.clone()).unwrap_or_default();
        (tok, 100.0 - self.room_left(&prof) as f64)
    }

    /// Past its budget? Ends the run and says so. True when it stopped something.
    pub(crate) fn lean_budget_stops(&self, id: &str, chat: &crate::Chat) -> bool {
        let Some(b) = chat.auto.lean.budget.clone() else { return false };
        if !self.chat_lean(id).is_some_and(|s| s.budgets) {
            return false;
        }
        let (tok, pct) = self.usage_now(id);
        let Some(why) = over_budget(&b, chat.auto.lean.start_tokens.unwrap_or(0), tok, chat.auto.lean.start_pct.unwrap_or(pct), pct) else { return false };
        let _ = self.edit_auto(id, |a| {
            a.run = None;
            a.queue.clear();
        });
        self.auto_say(id, &format!("{} · lean budget reached: {why} · run stopped, schedules held", chat.title));
        true
    }

    /// Budget reached for this chat's schedules?
    pub(crate) fn lean_budget_holds(&self, chat: &crate::Chat) -> bool {
        let Some(b) = chat.auto.lean.budget.as_ref() else { return false };
        if !self.chat_lean(&chat.id).is_some_and(|s| s.budgets) {
            return false;
        }
        let (tok, pct) = self.usage_now(&chat.id);
        over_budget(b, chat.auto.lean.start_tokens.unwrap_or(0), tok, chat.auto.lean.start_pct.unwrap_or(pct), pct).is_some()
    }

    /// After a turn: compact first if the context is past the line. True if /compact went out
    /// (the queue / run continues after the compact turn ends).
    pub(crate) fn lean_compact_between(&self, id: &str) -> bool {
        if mem().compacting.remove(id) {
            return false;
        }
        let Some(s) = self.chat_lean(id).filter(|s| s.auto_compact) else { return false };
        let Some(u) = self.chat_context(&[id.to_string()]).remove(id) else { return false };
        let last = mem().compacted.get(id).copied();
        if !should_compact(u.used, u.window, s.compact_at, true, last, now()) {
            return false;
        }
        self.send_compact(id, u.used * 100 / u.window.max(1))
    }

    fn send_compact(&self, id: &str, pct: u64) -> bool {
        if self.send_prompt(id, "/compact").is_err() {
            return false;
        }
        {
            let mut m = mem();
            m.compacted.insert(id.into(), now());
            m.compacting.insert(id.into());
        }
        let title = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == id).map(|c| c.title.clone()).unwrap_or_default();
        self.auto_say(id, &format!("{title} · lean: context at {pct}% · sent /compact"));
        true
    }

    /// `/compact` now, from the palette.
    pub fn compact_now(&self, id: &str) -> Result<(), String> {
        safe_id(id)?;
        self.send_prompt(id, "/compact")?;
        mem().compacted.insert(id.into(), now());
        Ok(())
    }

    /// From auto_tick: idle lean chats past the line get compacted; idle chats with
    /// queued work get a warning before their prompt cache goes cold.
    pub(crate) fn lean_tick(&self) {
        let chats: Vec<crate::Chat> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().filter(|c| !c.archived).cloned().collect();
        for c in chats {
            let Some(s) = self.chat_lean(&c.id) else { continue };
            let running = self.sessions.is_running(&c.id) || self.structured.is_running(&c.id);
            if !running {
                continue;
            }
            let Some((kind, _, at)) = self.last_event_full(&c.id) else { continue };
            let since = now().saturating_sub(at);
            let idle = kind != "working" && since >= IDLE_MS;
            if s.auto_compact && idle && c.auto.resume_at.is_none() {
                if let Some(u) = self.chat_context(std::slice::from_ref(&c.id)).remove(&c.id) {
                    let last = mem().compacted.get(&c.id).copied();
                    if should_compact(u.used, u.window, s.compact_at, idle, last, now()) && self.send_compact(&c.id, u.used * 100 / u.window.max(1)) {
                        continue;
                    }
                }
            }
            if s.cache_aware && kind != "working" && !c.auto.queue.is_empty() {
                match cache_state(since) {
                    Cache::Cooling => {
                        if mem().warned_cold.insert(c.id.clone()) {
                            let n = c.auto.queue.len();
                            self.auto_say(&c.id, &format!("{} · prompt cache goes cold in under a minute · {n} queued prompt{} waiting", c.title, if n == 1 { "" } else { "s" }));
                        }
                    }
                    Cache::Warm => {
                        mem().warned_cold.remove(&c.id);
                    }
                    Cache::Cold => {}
                }
            }
        }
    }

    /// CLAUDE.md files that apply to a chat's folder, with their size.
    pub fn claude_md_check(&self, id: &str) -> Result<MdCheck, String> {
        safe_id(id)?;
        let (cwd, cfg) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = db.chats.iter().find(|c| c.id == id).ok_or("Chat not found.")?;
            let p = db.profiles.iter().find(|p| p.id == c.profile_id).ok_or("Account not found.")?;
            (PathBuf::from(&c.cwd), p.config_dir.as_ref().map(PathBuf::from).unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".claude")))
        };
        let warn_at = self.chat_lean(id).map(|s| s.claude_md_warn).unwrap_or(200);
        let files = claude_md_files(&cwd, &cfg, None);
        let total = files.iter().map(|f| f.lines).sum();
        Ok(MdCheck { files, total, warn_at, warn: total > warn_at as usize })
    }

    /// Extra launch args for a lean chat: the strict MCP set and the skills switch.
    /// Returns (args, which servers to keep) — `None` keeps all of the account's.
    pub(crate) fn lean_launch(&self, id: &str, agent: &str) -> (Vec<String>, Option<Vec<String>>) {
        let Some(s) = self.chat_lean(id).filter(|_| agent == "claude") else { return (vec![], None) };
        let mut args = Vec::new();
        let mut keep = None;
        if s.only_chosen_mcp {
            args.push("--strict-mcp-config".into());
            keep = Some(self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == id).and_then(|c| c.auto.lean.mcp.clone()).unwrap_or_default());
        }
        if s.no_user_extras {
            args.extend(["--setting-sources".into(), "project,local".into()]);
        }
        if s.no_skills {
            args.push("--disable-slash-commands".into());
        }
        (args, keep)
    }

    /// Env from enabled lean plug-ins.
    pub(crate) fn lean_env(&self, id: &str) -> Vec<(String, String)> {
        let Some(s) = self.chat_lean(id) else { return vec![] };
        plugin_env(&s.plugins, &self.data_dir.to_string_lossy(), None)
    }
}

/// The env a set of plug-ins adds (pure, tested). `path`: the PATH to extend.
pub fn plugin_env(plugins: &[LeanPlugin], data: &str, path: Option<&str>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut front: Vec<String> = Vec::new();
    for p in plugins.iter().filter(|p| p.enabled) {
        let mut keys: Vec<&String> = p.env.keys().collect();
        keys.sort();
        for k in keys {
            if k == "PATH" {
                continue;
            }
            out.push((k.clone(), p.env[k].replace("{data}", data)));
        }
        if let Some(d) = p.path_prepend.as_ref().filter(|d| !d.trim().is_empty()) {
            front.push(d.replace("{data}", data));
        }
    }
    if !front.is_empty() {
        let rest = path.map(String::from).unwrap_or_else(|| std::env::var("PATH").unwrap_or_default());
        out.push(("PATH".into(), format!("{}:{rest}", front.join(":"))));
    }
    out
}

fn yes() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_past_the_line_when_idle() {
        let t = 1_000_000_000;
        assert!(should_compact(120_000, 200_000, 60, true, None, t), "60% exactly");
        assert!(!should_compact(110_000, 200_000, 60, true, None, t), "55%");
        assert!(!should_compact(150_000, 200_000, 60, false, None, t), "busy");
        assert!(!should_compact(150_000, 200_000, 60, true, Some(t - 60_000), t), "just compacted");
        assert!(should_compact(150_000, 200_000, 60, true, Some(t - COMPACT_GAP_MS), t), "long ago");
        assert!(!should_compact(150_000, 0, 60, true, None, t), "unknown window");
    }

    #[test]
    fn cache_countdown() {
        assert_eq!(cache_state(0), Cache::Warm);
        assert_eq!(cache_state(CACHE_MS - COLD_WARN_MS - 1), Cache::Warm);
        assert_eq!(cache_state(CACHE_MS - COLD_WARN_MS), Cache::Cooling);
        assert_eq!(cache_state(CACHE_MS), Cache::Cold);
    }

    #[test]
    fn short_prompts_keep_only_failures() {
        let mut out = String::new();
        for i in 0..200 {
            out.push_str(&format!("test ok {i}\n"));
        }
        out.push_str("test it_works ... FAILED\n  left: 1\n  right: 2\nmore ok\nmore ok\n");
        let s = short_retry("cargo test", &out, false);
        assert!(s.starts_with("continue — `cargo test` still fails:"));
        assert!(s.contains("FAILED") && s.contains("left: 1") && s.contains("right: 2"));
        assert!(!s.contains("test ok 5"), "passing lines left out");
        let plain: String = (0..500).map(|i| format!("line {i}\n")).collect();
        let f = failing_lines(&plain, FAIL_LINES);
        assert_eq!(f.lines().count(), FAIL_LINES);
        assert!(f.ends_with("line 499"));
        let errs: String = (0..300).map(|i| format!("error {i}\n")).collect();
        assert_eq!(failing_lines(&errs, FAIL_LINES).lines().count(), FAIL_LINES);
        let one = short_retry("make", "error: x\nerror: y", true);
        assert!(!one.contains('\n'));
        assert!(short_continue("TASK COMPLETE").starts_with("continue"));
    }

    #[test]
    fn budgets() {
        let b = Budget { tokens: Some(1000), pct: None };
        assert!(over_budget(&b, 500, 1400, 0.0, 0.0).is_none());
        assert!(over_budget(&b, 500, 1500, 0.0, 0.0).is_some());
        let p = Budget { tokens: None, pct: Some(5.0) };
        assert!(over_budget(&p, 0, 0, 40.0, 44.0).is_none());
        assert!(over_budget(&p, 0, 0, 40.0, 45.0).is_some());
    }

    #[test]
    fn finds_claude_md_up_the_tree() {
        let root = std::env::temp_dir().join(format!("corral-lean-md-{}", std::process::id()));
        let deep = root.join("a").join("b");
        let cfg = root.join("cfg");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join("CLAUDE.md"), "x\ny\n").unwrap();
        std::fs::write(root.join("a").join("CLAUDE.md"), "1\n2\n3\n").unwrap();
        std::fs::write(deep.join("CLAUDE.local.md"), "z\n").unwrap();
        let f = claude_md_files(&deep, &cfg, Some(&root));
        assert_eq!(f.iter().map(|m| m.lines).collect::<Vec<_>>(), vec![2, 3, 1]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn plugins_are_off_by_default_and_wire_env() {
        assert!(LeanSettings::default().plugins.is_empty());
        let mut p = LeanPlugin { id: "r".into(), name: "router".into(), enabled: false, ..Default::default() };
        p.env.insert("ANTHROPIC_BASE_URL".into(), "http://127.0.0.1:3456".into());
        p.path_prepend = Some("{data}/rtk".into());
        assert!(plugin_env(std::slice::from_ref(&p), "/d", Some("/usr/bin")).is_empty(), "disabled");
        p.enabled = true;
        let e = plugin_env(&[p], "/d", Some("/usr/bin"));
        assert!(e.contains(&("ANTHROPIC_BASE_URL".into(), "http://127.0.0.1:3456".into())));
        assert!(e.contains(&("PATH".into(), "/d/rtk:/usr/bin".into())));
    }
}
