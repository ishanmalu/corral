//! More autopilot, on top of the engine in `autopilot.rs`:
//! - Repeat until green: a task run whose stop condition is a shell command.
//! - Schedules: cron times, a new commit in the repo, files matching a glob changing.
//! - Review before commit: a per-worktree git `pre-commit` hook that refuses while
//!   there are changes you haven't reviewed.
//! - Second opinion: a cheaper model reviews each turn's diff, as notes.
//! - Routine models: a cheaper model for queued / scheduled / check-fix prompts
//!   (structured chats only; a terminal can't switch model mid-session).
//! - Spending plan: keep an account under a % of its weekly limit; when it runs
//!   ahead of pace, autopilot leaves it alone.
use crate::autopilot::Sample;
use crate::{env, now, review, safe_id, store, Core};
use chrono::{Datelike, Local, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// How long a check command may run before it counts as failed.
const CHECK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Lines of failing output sent back to the agent.
const TAIL_LINES: usize = 60;
const WEEK_MS: u64 = 7 * 24 * 3_600_000;

// ---- prefs (one field in ClaudePrefs) ----------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationPrefs {
    /// Block agent commits in every worktree chat until its changes are reviewed.
    pub review_gate: bool,
    /// Model for the second-opinion review of each turn's diff (haiku | sonnet). None = off.
    pub second_opinion: Option<String>,
    /// Account that runs the second opinion. None = the chat's own account.
    pub second_opinion_account: Option<String>,
    /// Model per kind of routine prompt. None = the chat's own model.
    pub models: RoutineModels,
    /// Account id → keep under this % of the weekly limit.
    pub plans: HashMap<String, u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RoutineModels {
    pub queued: Option<String>,
    pub scheduled: Option<String>,
    pub check: Option<String>,
    /// Commit / test prompts (e.g. /commit, /tests).
    pub commit: Option<String>,
    /// Planning and hard fixes (lean mode keeps Opus here).
    pub planning: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Queued,
    Scheduled,
    Check,
    Commit,
    Planning,
}

// ---- schedules -------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Trigger {
    /// "m h dom mon dow" (local time). `*`, lists, ranges and `*/n`.
    Cron { expr: String },
    /// A new commit on HEAD of the chat's repo (its origin, for a worktree chat).
    Commit,
    /// Any file matching the glob (relative to the chat's folder) changes.
    Files { glob: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: String,
    pub trigger: Trigger,
    pub prompt: String,
    #[serde(default)]
    pub state: TrigState,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TrigState {
    /// Cron: the local minute ("YYYY-MM-DD HH:MM") it last fired.
    pub last_minute: Option<String>,
    /// Commit: the HEAD last seen.
    pub head: Option<String>,
    /// Files: newest mtime (ms) and count of matching files last seen.
    pub mtime: Option<u64>,
    pub count: Option<usize>,
}

/// A parsed cron field: the allowed values.
fn cron_field(s: &str, lo: u32, hi: u32) -> Result<Vec<u32>, String> {
    let mut out = Vec::new();
    for part in s.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, st)) => (r, st.parse::<u32>().map_err(|_| format!("Bad step in “{part}”"))?.max(1)),
            None => (part, 1),
        };
        let (a, b) = if range == "*" {
            (lo, hi)
        } else if let Some((a, b)) = range.split_once('-') {
            (a.parse().map_err(|_| format!("Bad range “{part}”"))?, b.parse().map_err(|_| format!("Bad range “{part}”"))?)
        } else {
            let v: u32 = range.parse().map_err(|_| format!("“{part}” isn't a number"))?;
            (v, if step > 1 { hi } else { v })
        };
        if a < lo || b > hi || a > b {
            return Err(format!("“{part}” is out of range ({lo}–{hi})"));
        }
        out.extend((a..=b).step_by(step as usize));
    }
    Ok(out)
}

/// Cron expression: minute hour day-of-month month day-of-week (0 or 7 = Sunday).
#[derive(Debug, Clone, PartialEq)]
pub struct Cron {
    min: Vec<u32>,
    hour: Vec<u32>,
    dom: Vec<u32>,
    mon: Vec<u32>,
    dow: Vec<u32>,
    dom_any: bool,
    dow_any: bool,
}

impl Cron {
    pub fn parse(expr: &str) -> Result<Cron, String> {
        let f: Vec<&str> = expr.split_whitespace().collect();
        let f = match f.len() {
            5 => f,
            // "m h dow" shorthand: every day of the month and every month.
            3 => vec![f[0], f[1], "*", "*", f[2]],
            _ => return Err("Use five fields: minute hour day month weekday (e.g. 0 9 * * 1-5).".into()),
        };
        let mut dow = cron_field(f[4], 0, 7)?;
        for d in dow.iter_mut() {
            if *d == 7 {
                *d = 0;
            }
        }
        Ok(Cron { min: cron_field(f[0], 0, 59)?, hour: cron_field(f[1], 0, 23)?, dom: cron_field(f[2], 1, 31)?, mon: cron_field(f[3], 1, 12)?, dow, dom_any: f[2] == "*", dow_any: f[4] == "*" })
    }

    pub fn matches<T: Datelike + Timelike>(&self, t: &T) -> bool {
        let dom = self.dom.contains(&t.day());
        let dow = self.dow.contains(&t.weekday().num_days_from_sunday());
        // Cron's rule: when both day fields are set, either one matching is enough.
        let day = match (self.dom_any, self.dow_any) {
            (true, true) => true,
            (false, true) => dom,
            (true, false) => dow,
            (false, false) => dom || dow,
        };
        day && self.min.contains(&t.minute()) && self.hour.contains(&t.hour()) && self.mon.contains(&t.month())
    }
}

/// Glob on a relative path: `*` (not `/`), `**` (anything, including `/`), `?`.
pub fn glob_match(pat: &str, path: &str) -> bool {
    fn go(p: &[u8], s: &[u8]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some(b'*') if p.get(1) == Some(&b'*') => {
                let rest = if p.get(2) == Some(&b'/') { &p[3..] } else { &p[2..] };
                (0..=s.len()).any(|i| (i == 0 || s[i - 1] == b'/') && go(rest, &s[i..])) || (0..=s.len()).any(|i| go(&p[2..], &s[i..]))
            }
            Some(b'*') => (0..=s.len()).take_while(|&i| i == 0 || s[i - 1] != b'/').any(|i| go(&p[1..], &s[i..])),
            Some(b'?') => !s.is_empty() && s[0] != b'/' && go(&p[1..], &s[1..]),
            Some(c) => s.first() == Some(c) && go(&p[1..], &s[1..]),
        }
    }
    go(pat.as_bytes(), path.as_bytes())
}

/// Newest mtime (ms) and count of files under `dir` matching `glob`. Skips
/// .git, node_modules, target and other build folders; stops after 20 000 entries.
pub fn scan_glob(dir: &Path, glob: &str) -> (u64, usize) {
    const SKIP: [&str; 6] = [".git", "node_modules", "target", "dist", "build", ".next"];
    let (mut newest, mut count, mut seen) = (0u64, 0usize, 0usize);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 20_000 {
                return (newest, count);
            }
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if !SKIP.contains(&e.file_name().to_string_lossy().as_ref()) {
                    stack.push(p);
                }
                continue;
            }
            let rel = p.strip_prefix(dir).map(|r| r.to_string_lossy().into_owned()).unwrap_or_default();
            if glob_match(glob, &rel) {
                count += 1;
                let m = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
                newest = newest.max(m);
            }
        }
    }
    (newest, count)
}

fn git_out(dir: &Path, args: &[&str]) -> Option<String> {
    let o = crate::env::tool("git").arg("-C").arg(dir).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// Should this schedule fire now? Updates its state either way. The first look at
/// a commit or file trigger only records where things stand.
pub fn due(s: &mut Schedule, dir: &Path, now_l: &chrono::DateTime<Local>) -> bool {
    match &s.trigger {
        Trigger::Cron { expr } => {
            let Ok(c) = Cron::parse(expr) else { return false };
            let fmt = |t: &chrono::DateTime<Local>| t.format("%Y-%m-%d %H:%M").to_string();
            // A slow tick can skip past the exact minute, so also look back a few minutes,
            // but never before the last run (and only the current minute for a new schedule).
            let back = if s.state.last_minute.is_some() { 5 } else { 0 };
            for k in 0..=back {
                let t = *now_l - chrono::Duration::minutes(k);
                let minute = fmt(&t);
                if s.state.last_minute.as_deref().is_some_and(|last| minute.as_str() <= last) {
                    break;
                }
                if c.matches(&t) {
                    s.state.last_minute = Some(fmt(now_l));
                    return true;
                }
            }
            false
        }
        Trigger::Commit => {
            let Some(head) = git_out(dir, &["rev-parse", "HEAD"]) else { return false };
            let fire = s.state.head.as_ref().is_some_and(|h| *h != head);
            s.state.head = Some(head);
            fire
        }
        Trigger::Files { glob } => {
            let (m, n) = scan_glob(dir, glob);
            let fire = s.state.mtime.is_some_and(|old| m > old) || s.state.count.is_some_and(|old| old != n);
            s.state.mtime = Some(m);
            s.state.count = Some(n);
            fire
        }
    }
}

/// "cron 0 9 * * 1-5 run the tests" / "commit review the new commit" / "files src/**/*.rs …"
pub fn parse_schedule(text: &str) -> Result<(Trigger, String), String> {
    let t = text.trim();
    let (head, rest) = t.split_once(char::is_whitespace).ok_or("Start with cron, commit or files, then the prompt.")?;
    let rest = rest.trim();
    let (trig, prompt) = match head.to_lowercase().as_str() {
        "cron" => {
            let f: Vec<&str> = rest.splitn(6, char::is_whitespace).collect();
            if f.len() < 6 {
                return Err("cron needs five fields, then the prompt: cron 0 9 * * 1-5 run the tests".into());
            }
            let expr = f[..5].join(" ");
            Cron::parse(&expr)?;
            (Trigger::Cron { expr }, f[5].to_string())
        }
        "commit" => (Trigger::Commit, rest.to_string()),
        "files" => {
            let (g, p) = rest.split_once(char::is_whitespace).ok_or("files needs a glob, then the prompt: files src/**/*.rs review it")?;
            (Trigger::Files { glob: g.trim_start_matches("./").to_string() }, p.trim().to_string())
        }
        _ => return Err("Start with cron, commit or files.".into()),
    };
    if prompt.trim().is_empty() {
        return Err("Say what to send.".into());
    }
    Ok((trig, prompt.trim().to_string()))
}

// ---- check commands ---------------------------------------------------------------

/// Runs `cmd` with `sh -c` in `dir`. (passed, output). A timeout counts as a failure.
pub fn run_check(cmd: &str, dir: &Path, timeout: Duration) -> (bool, String) {
    let out_path = std::env::temp_dir().join(format!("corral-check-{}", uuid::Uuid::new_v4()));
    let Ok(file) = std::fs::File::create(&out_path) else { return (false, "Couldn't capture output.".into()) };
    let Ok(err) = file.try_clone() else { return (false, "Couldn't capture output.".into()) };
    let spawned = Command::new("/bin/sh").arg("-c").arg(cmd).current_dir(dir).env("PATH", env::login_path()).stdin(Stdio::null()).stdout(file).stderr(err).process_group(0).spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => return (false, format!("Couldn't run the check: {e}")),
    };
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if start.elapsed() > timeout => {
                // The whole group: a test runner's children would go on otherwise.
                let _ = Command::new("kill").args(["-9", &format!("-{}", child.id())]).stderr(Stdio::null()).status();
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break None,
        }
    };
    let mut text = String::new();
    if let Ok(mut f) = std::fs::File::open(&out_path) {
        let mut buf = Vec::new();
        let _ = f.read_to_end(&mut buf);
        text = crate::strip_ansi(&String::from_utf8_lossy(&buf));
    }
    let _ = std::fs::remove_file(&out_path);
    match status {
        Some(s) => (s.success(), text),
        None => (false, format!("{text}\n(timed out after {} s)", timeout.as_secs())),
    }
}

/// The last `n` non-empty lines.
pub fn tail_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// First prompt of a check run.
fn check_prompt(p: &str, cmd: &str) -> String {
    let p = p.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{p} — keep working on this across turns. After each of your turns Corral runs `{cmd}`; the task is done when it exits 0.")
}

/// Follow-up after a failing check. One line for a terminal (a newline would send early).
fn retry_prompt(p: &str, cmd: &str, out: &str, one_line: bool) -> String {
    let tail = tail_lines(out, TAIL_LINES);
    let p = p.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line {
        let flat = tail.lines().map(str::trim).collect::<Vec<_>>().join(" ⏎ ");
        format!("`{cmd}` still fails. Keep going on: {p}. Last output: {flat}")
    } else {
        format!("`{cmd}` still fails. Keep going on: {p}\n\nLast output:\n```\n{tail}\n```")
    }
}

// ---- spending plan ----------------------------------------------------------------

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlanStatus {
    pub target: u32,
    /// Weekly % used now.
    pub used: f64,
    /// Where an even pace to the target would be by now.
    pub pace: f64,
    /// Projected weekly % at the reset, at the recent rate.
    pub projected: f64,
    /// Ahead of the even pace and on course to pass the target (or past it).
    pub over: bool,
}

/// Plan for one account from its weekly window and usage history.
pub fn plan(target: u32, used: f64, resets_at: Option<u64>, hist: &[Sample], now_ms: u64) -> PlanStatus {
    let t = target as f64;
    let remaining = resets_at.map(|r| r.saturating_sub(now_ms).min(WEEK_MS)).unwrap_or(WEEK_MS / 2);
    let elapsed = WEEK_MS - remaining;
    let pace = t * elapsed as f64 / WEEK_MS as f64;
    let start = now_ms.saturating_sub(elapsed);
    // Recent rate: from the oldest sample in the last 24 h of this window.
    let since = now_ms.saturating_sub(24 * 3_600_000).max(start);
    let recent = hist.iter().filter(|s| s.at >= since && s.w.is_some()).min_by_key(|s| s.at);
    let rate = match recent {
        Some(s) if now_ms.saturating_sub(s.at) >= 3_600_000 && used >= s.w.unwrap_or(0.0) => (used - s.w.unwrap_or(0.0)) / (now_ms - s.at) as f64,
        _ if elapsed > 0 => used / elapsed as f64,
        _ => 0.0,
    };
    let projected = (used + rate * remaining as f64).min(100.0);
    PlanStatus { target, used, pace, projected, over: used >= t || (used > pace && projected > t) }
}

// ---- second opinion ---------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub file: String,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub severity: Option<String>,
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notes {
    pub at: u64,
    pub model: String,
    pub findings: Vec<Finding>,
}

/// Findings from the reviewer's reply: the first JSON array in it.
pub fn parse_findings(reply: &str) -> Vec<Finding> {
    let (Some(a), Some(b)) = (reply.find('['), reply.rfind(']')) else { return vec![] };
    if b <= a {
        return vec![];
    }
    let v: Vec<serde_json::Value> = serde_json::from_str(&reply[a..=b]).unwrap_or_default();
    v.into_iter()
        .filter_map(|x| {
            let file = x.get("file").and_then(|f| f.as_str())?.to_string();
            let note = x.get("note").or(x.get("message")).or(x.get("finding")).and_then(|n| n.as_str())?.to_string();
            let line = x.get("line").and_then(|l| l.as_u64()).map(|l| l as u32);
            let severity = x.get("severity").and_then(|s| s.as_str()).map(String::from);
            Some(Finding { file, line, severity, note })
        })
        .take(30)
        .collect()
}

const REVIEW_ASK: &str = "Review the git diff on stdin for real bugs, security problems and broken edge cases. Skip style. Reply with only a JSON array, at most 10 items, each {\"file\": path as in the diff, \"line\": new line number or null, \"severity\": \"high\"|\"medium\"|\"low\", \"note\": one short sentence}. Reply [] if nothing is wrong.";

// ---- review gate ------------------------------------------------------------------

const HOOK: &str = r#"#!/bin/sh
# Installed by Corral (review before commit) for this worktree only.
gd=$(git rev-parse --git-dir)
if [ -f "$gd/corral-review-pending" ]; then
  echo "Corral: this chat's changes haven't been reviewed yet. Open Review changes (⌘⇧R) in Corral, apply it, then commit." >&2
  exit 1
fi
orig="$(git rev-parse --git-common-dir)/hooks/pre-commit"
if [ -x "$orig" ]; then exec "$orig" "$@"; fi
exit 0
"#;

/// Puts the gate's hook into this worktree (and only it), via a per-worktree
/// `core.hooksPath`. Refuses a folder that isn't a linked worktree.
pub fn install_gate(dir: &Path) -> Result<(), String> {
    let gd = git_out(dir, &["rev-parse", "--absolute-git-dir"]).ok_or("Not a git repo.")?;
    let common = git_out(dir, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok_or("Not a git repo.")?;
    if Path::new(&gd) == Path::new(&common) {
        return Err("Review before commit only goes into Corral's own worktrees, not your main checkout.".into());
    }
    let hooks = PathBuf::from(&gd).join("corral-hooks");
    std::fs::create_dir_all(&hooks).map_err(|e| e.to_string())?;
    let hook = hooks.join("pre-commit");
    std::fs::write(&hook, HOOK).map_err(|e| e.to_string())?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    // Per-worktree config needs this extension; it changes nothing else.
    git_out(dir, &["config", "extensions.worktreeConfig", "true"]).ok_or("Couldn't turn on per-worktree git config.")?;
    git_out(dir, &["config", "--worktree", "core.hooksPath", &hooks.to_string_lossy()]).ok_or("Couldn't set the worktree's hooks folder.")?;
    Ok(())
}

pub fn remove_gate(dir: &Path) {
    let _ = git_out(dir, &["config", "--worktree", "--unset", "core.hooksPath"]);
    set_pending(dir, false);
}

fn marker(dir: &Path) -> Option<PathBuf> {
    git_out(dir, &["rev-parse", "--absolute-git-dir"]).map(|g| PathBuf::from(g).join("corral-review-pending"))
}

pub fn set_pending(dir: &Path, on: bool) {
    if let Some(m) = marker(dir) {
        if on {
            let _ = std::fs::write(m, "");
        } else {
            let _ = std::fs::remove_file(m);
        }
    }
}

#[cfg(test)]
fn is_pending(dir: &Path) -> bool {
    marker(dir).is_some_and(|m| m.exists())
}

// ---- in-memory bookkeeping --------------------------------------------------------

#[derive(Default)]
struct Mem {
    /// Chats whose queued work is paused by a spending plan (notice already given).
    held: HashSet<String>,
    /// Structured chats switched to a routine model for this turn.
    switched: HashSet<String>,
    /// Second opinions running.
    reviewing: HashSet<String>,
    last_tick: u64,
}

fn mem() -> std::sync::MutexGuard<'static, Mem> {
    static M: OnceLock<Mutex<Mem>> = OnceLock::new();
    M.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---- the engine side --------------------------------------------------------------

impl Core {
    fn prefs_auto(&self) -> AutomationPrefs {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).claude.automation.clone()
    }

    /// Spending plan for every account that has one (and a known weekly window).
    pub fn plan_status(&self) -> HashMap<String, PlanStatus> {
        let plans = self.prefs_auto().plans;
        let hist = self.usage_history();
        plans
            .into_iter()
            .filter(|(_, t)| *t > 0 && *t < 100)
            .filter_map(|(pid, t)| {
                let w = self.account_limits(&pid).weekly?;
                Some((pid.clone(), plan(t, w.used, w.resets_at, hist.get(&pid).map(Vec::as_slice).unwrap_or(&[]), now())))
            })
            .collect()
    }

    pub(crate) fn over_plan(&self, profile: &str) -> bool {
        self.plan_status().get(profile).is_some_and(|p| p.over)
    }

    /// Queued work on an over-plan account waits. True if it's held (says so once).
    pub(crate) fn plan_holds(&self, id: &str, profile: &str) -> bool {
        let Some(p) = self.plan_status().remove(profile).filter(|p| p.over) else {
            mem().held.remove(id);
            return false;
        };
        let first = mem().held.insert(id.to_string());
        if first {
            let (name, title) = {
                let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                (db.profiles.iter().find(|x| x.id == profile).map(|x| x.name.clone()).unwrap_or_default(), db.chats.iter().find(|c| c.id == id).map(|c| c.title.clone()).unwrap_or_default())
            };
            self.auto_say(id, &format!("{title} · autopilot paused: {name} is ahead of its spending plan ({:.0}% used, heading for {:.0}%, plan {}%)", p.used, p.projected, p.target));
        }
        true
    }

    /// Sends a routine prompt, on the routine model where the chat can switch.
    pub(crate) fn send_routine(&self, id: &str, kind: Kind, text: &str) -> Result<(), String> {
        let models = self.prefs_auto().models;
        let model = match kind {
            Kind::Queued => models.queued,
            Kind::Scheduled => models.scheduled,
            Kind::Check => models.check,
            Kind::Commit => models.commit,
            Kind::Planning => models.planning,
        };
        // Lean mode: no model set by hand → the cheaper one for this kind of job.
        let model = model.filter(|m| !m.trim().is_empty()).or_else(|| self.chat_lean(id).filter(|s| s.routine_models).map(|_| crate::lean::lean_model(kind).to_string()));
        if let Some(m) = model {
            if self.chat_is_structured(id) && self.structured.is_running(id) && self.set_structured_model(id, Some(&m)).is_ok() {
                mem().switched.insert(id.to_string());
            }
        }
        self.send_prompt(id, text)
    }

    fn set_structured_model(&self, id: &str, model: Option<&str>) -> Result<(), String> {
        let req = serde_json::json!({ "type": "control_request", "request_id": uuid::Uuid::new_v4().to_string(), "request": { "subtype": "set_model", "model": model } });
        self.structured.write(id, &req)
    }

    /// Runs on every finished turn: routine model back, review gate, second opinion.
    pub(crate) fn automation_after_turn(&self, id: &str, chat: &crate::Chat, prof: &crate::Profile) {
        if mem().switched.remove(id) {
            let _ = self.set_structured_model(id, None);
        }
        let prefs = self.prefs_auto();
        let dir = PathBuf::from(&chat.cwd);
        let gate = self.gate_on(chat);
        let cross = self.cross_reviewer(id, prof);
        if !gate && prefs.second_opinion.is_none() && cross.is_none() {
            return;
        }
        let hunks = review::count_hunks(&dir, chat.base.as_deref());
        if gate && hunks > 0 {
            if prefs.review_gate && !chat.auto.review_gate {
                // Global setting: put the hook in on first use.
                let _ = install_gate(&dir);
            }
            set_pending(&dir, true);
        }
        let model = prefs.second_opinion.clone().filter(|m| !m.is_empty()).or_else(|| cross.as_ref().map(|_| "sonnet".to_string()));
        let Some(model) = model.filter(|_| hunks > 0) else { return };
        if !mem().reviewing.insert(id.to_string()) {
            return;
        }
        let acct = cross.map(|p| p.id).or(prefs.second_opinion_account.clone()).unwrap_or(prof.id.clone());
        let r = self.second_opinion(id, chat, &acct, &model);
        mem().reviewing.remove(id);
        let t = &chat.title;
        match r {
            Ok(0) => self.auto_say(id, &format!("{t} · second opinion ({model}): nothing found")),
            Ok(n) => self.auto_say(id, &format!("{t} · second opinion ({model}): {n} finding{} · see Review changes", if n == 1 { "" } else { "s" })),
            Err(e) => self.auto_say(id, &format!("{t} · second opinion failed: {e}")),
        }
    }

    fn gate_on(&self, chat: &crate::Chat) -> bool {
        chat.origin.is_some() && (chat.auto.review_gate || self.prefs_auto().review_gate)
    }

    /// Review before commit for one chat (worktree chats only).
    pub fn set_review_gate(&self, id: &str, on: bool) -> Result<crate::Auto, String> {
        let (dir, chat) = self.chat_dir(id)?;
        if chat.origin.is_none() {
            return Err("Review before commit works in worktree chats (New chat → in a worktree).".into());
        }
        if on {
            install_gate(&dir)?;
            if review::count_hunks(&dir, chat.base.as_deref()) > 0 {
                set_pending(&dir, true);
            }
        } else if !self.prefs_auto().review_gate {
            remove_gate(&dir);
        }
        self.edit_auto(id, |a| a.review_gate = on)
    }

    /// Called after a review is applied: commits are allowed again.
    pub fn clear_review_gate(&self, id: &str) {
        if let Ok((dir, _)) = self.chat_dir(id) {
            set_pending(&dir, false);
        }
    }

    /// The diff → `claude -p --model …` → findings saved for the review screen. Blocks.
    fn second_opinion(&self, id: &str, chat: &crate::Chat, account: &str, model: &str) -> Result<usize, String> {
        let dir = PathBuf::from(&chat.cwd);
        let base = chat.base.as_deref().and_then(|b| git_out(&dir, &["merge-base", b, "HEAD"])).unwrap_or_else(|| "HEAD".into());
        let mut diff = git_out(&dir, &["diff", "--no-ext-diff", "--no-textconv", &base]).unwrap_or_default();
        if diff.trim().is_empty() {
            return Ok(0);
        }
        if let Some((i, _)) = diff.char_indices().nth(200_000) {
            diff.truncate(i);
        }
        let prof = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().find(|p| p.id == account).cloned().ok_or("The second-opinion account is gone.")?;
        // Claude or Codex (cross review): crossreview.rs builds the read-only command.
        let (mut cmd, diff) = crate::crossreview::reviewer(&prof, model, REVIEW_ASK, diff)?;
        let model = &crate::crossreview::label(&prof, model);
        let mut child = cmd
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        if let Some(mut si) = child.stdin.take() {
            std::thread::spawn(move || {
                use std::io::Write;
                let _ = si.write_all(diff.as_bytes());
            });
        }
        let mut so = child.stdout.take().ok_or("No output.")?;
        let reader = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = so.read_to_string(&mut s);
            s
        });
        let start = std::time::Instant::now();
        while child.try_wait().map_err(|e| e.to_string())?.is_none() {
            if start.elapsed() > Duration::from_secs(180) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("timed out".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let findings = parse_findings(&reader.join().unwrap_or_default());
        let n = findings.len();
        let notes = Notes { at: now(), model: model.into(), findings };
        let path = self.data_dir.join("notes").join(format!("{id}.json"));
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        store::write_private(&path, &serde_json::to_string(&notes).unwrap_or_default())?;
        Ok(n)
    }

    /// The latest second-opinion notes for a chat, if any.
    pub fn review_notes(&self, id: &str) -> Option<Notes> {
        safe_id(id).ok()?;
        let s = std::fs::read_to_string(self.data_dir.join("notes").join(format!("{id}.json"))).ok()?;
        serde_json::from_str(&s).ok()
    }

    /// Task run whose stop condition is `check` passing. Sends the first prompt now.
    pub fn start_run_until(&self, id: &str, prompt: &str, max: u32, check: &str) -> Result<crate::Auto, String> {
        safe_id(id)?;
        let (prompt, check) = (prompt.trim(), check.trim());
        if prompt.is_empty() || check.is_empty() {
            return Err("Say what to work on and which command must pass.".into());
        }
        self.auto_chat(id).ok_or("Task runs work with Claude and Codex chats.")?;
        self.can_type(id)?;
        self.mark_sent(id);
        let a = self.edit_auto(id, |a| a.run = Some(crate::TaskRun { prompt: prompt.into(), max: max.clamp(1, 50), done: 0, check: Some(check.into()) }))?;
        self.lean_run_started(id);
        self.send_routine(id, Kind::Check, &check_prompt(prompt, check))?;
        Ok(a)
    }

    /// After a turn of a check run: run the command; green ends the run, red sends the output back.
    pub(crate) fn after_check_turn(&self, id: &str, chat: &crate::Chat, run: &crate::TaskRun) {
        let Some(cmd) = run.check.clone() else { return };
        let (ok, out) = run_check(&cmd, Path::new(&chat.cwd), CHECK_TIMEOUT);
        // Stopped or replaced while the check ran: that stands.
        match self.auto_chat(id).and_then(|(c, _)| c.auto.run) {
            Some(r) if r.prompt == run.prompt && r.check == run.check && r.done == run.done => {}
            Some(_) => return,
            None => return self.task_turn_ended(id),
        }
        if ok {
            let _ = self.edit_auto(id, |a| a.run = None);
            let n = run.done + 1;
            self.auto_say(id, &format!("{} · `{cmd}` passes · task run finished after {n} turn{}", chat.title, if n == 1 { "" } else { "s" }));
            return self.task_turn_ended(id);
        }
        if run.done + 1 >= run.max {
            let _ = self.edit_auto(id, |a| a.run = None);
            self.auto_say(id, &format!("{} · `{cmd}` still fails after {} turns · stopped", chat.title, run.max));
            return self.task_turn_ended(id);
        }
        let _ = self.edit_auto(id, |a| {
            if let Some(r) = a.run.as_mut() {
                r.done += 1;
            }
        });
        let text = if self.chat_lean(id).is_some_and(|s| s.short_prompts) { crate::lean::short_retry(&cmd, &out, !chat.structured) } else { retry_prompt(&run.prompt, &cmd, &out, !chat.structured) };
        if let Err(e) = self.send_routine(id, Kind::Check, &text) {
            self.auto_say(id, &e);
        }
    }

    pub fn set_schedules(&self, id: &str, schedules: Vec<Schedule>) -> Result<crate::Auto, String> {
        safe_id(id)?;
        self.auto_chat(id).ok_or("Schedules work with Claude and Codex chats.")?;
        for s in &schedules {
            if let Trigger::Cron { expr } = &s.trigger {
                Cron::parse(expr)?;
            }
        }
        self.edit_auto(id, |a| a.schedules = schedules)
    }

    /// "cron 0 9 * * 1-5 …" / "commit …" / "files glob …" → added to the chat.
    pub fn add_schedule(&self, id: &str, text: &str) -> Result<crate::Auto, String> {
        let (trigger, prompt) = parse_schedule(text)?;
        let (dir, chat) = self.chat_dir(id)?;
        let mut s = Schedule { id: crate::new_id(), trigger, prompt, state: TrigState::default() };
        // Record where things stand, so it fires on the next change, not now.
        let watch = chat.origin.as_deref().map(PathBuf::from).unwrap_or(dir);
        due(&mut s, &watch, &Local::now());
        let mut all = chat.auto.schedules.clone();
        all.push(s);
        self.set_schedules(id, all)
    }

    /// From auto_tick (every 20 s): fire due schedules, and send held queues whose plan has room again.
    pub(crate) fn run_schedules(&self) {
        {
            let mut m = mem();
            if now().saturating_sub(m.last_tick) < 15_000 {
                return;
            }
            m.last_tick = now();
        }
        let now_l = Local::now();
        let chats: Vec<crate::Chat> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().filter(|c| !c.archived && !c.auto.schedules.is_empty()).cloned().collect();
        for c in chats {
            let watch = c.origin.as_deref().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(&c.cwd));
            let mut list = c.auto.schedules.clone();
            // Files changing under a chat in its own folder during its turn are its own edits.
            let own = c.origin.is_none() && (self.mid_turn(&c.id) || self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).settling.contains(&c.id));
            let fired: Vec<String> = list.iter_mut().filter(|s| !(own && matches!(s.trigger, Trigger::Files { .. }))).filter_map(|s| due(s, &watch, &now_l).then(|| s.prompt.clone())).collect();
            self.save_states(&c, &list);
            for prompt in fired {
                self.dispatch_scheduled(&c, &prompt);
            }
        }
        // Held queues: send the next one once the account is back within its plan.
        let held: Vec<String> = mem().held.iter().cloned().collect();
        for id in held {
            let Some((chat, prof)) = self.auto_chat(&id) else {
                mem().held.remove(&id);
                continue;
            };
            if self.over_plan(&prof.id) || self.last_event_full(&id).map(|e| e.0 == "working").unwrap_or(false) {
                continue;
            }
            if self.waiting_on_you(&id) {
                continue;
            }
            mem().held.remove(&id);
            if let Some(Ok(())) = self.send_next_queued(&id) {
                self.auto_say(&id, &format!("{} · back within the spending plan · sent the next queued prompt", chat.title));
            }
        }
    }

    /// Keeps where each trigger stands. Edits made meanwhile win; only the ones still there are updated.
    fn save_states(&self, c: &crate::Chat, list: &[Schedule]) {
        if list == c.auto.schedules.as_slice() {
            return;
        }
        let _ = self.edit_auto(&c.id, |a| {
            for s in a.schedules.iter_mut() {
                if let Some(n) = list.iter().find(|n| n.id == s.id) {
                    s.state = n.state.clone();
                }
            }
        });
    }

    /// After a chat's own turn: its edits aren't news to its own "files" schedules.
    /// (A worktree chat edits its copy; its schedules watch the main folder.)
    pub(crate) fn rebase_files(&self, id: &str) {
        let chat = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == id).cloned();
        if let Some(c) = chat.filter(|c| c.origin.is_none()) {
            let mut list = c.auto.schedules.clone();
            for s in list.iter_mut().filter(|s| matches!(s.trigger, Trigger::Files { .. })) {
                due(s, Path::new(&c.cwd), &Local::now());
            }
            self.save_states(&c, &list);
        }
        self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).settling.remove(id);
    }

    fn dispatch_scheduled(&self, c: &crate::Chat, prompt: &str) {
        if self.lean_budget_holds(c) {
            self.auto_say(&c.id, &format!("{} · scheduled prompt skipped (lean budget reached)", c.title));
            return;
        }
        let busy = self.mid_turn(&c.id) || self.waiting_on_you(&c.id);
        let over = self.over_plan(&c.profile_id);
        if busy || over {
            let mut new = false;
            let _ = self.edit_auto(&c.id, |a| {
                new = !a.queue.iter().any(|q| q == prompt);
                if new {
                    a.queue.push(prompt.to_string());
                }
            });
            if over {
                mem().held.insert(c.id.clone());
            }
            if !new {
                return;
            }
            let why = if busy { "it's busy" } else { "the account is ahead of its spending plan" };
            self.auto_say(&c.id, &format!("{} · scheduled prompt queued ({why})", c.title));
            return;
        }
        match self.send_routine(&c.id, Kind::Scheduled, prompt) {
            Ok(()) => self.auto_say(&c.id, &format!("{} · scheduled prompt sent", c.title)),
            Err(e) => self.auto_say(&c.id, &format!("{} · scheduled prompt failed: {e}", c.title)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn cron_parses_and_matches() {
        let c = Cron::parse("*/15 9-17 * * 1-5").unwrap();
        let mon_930 = Local.with_ymd_and_hms(2026, 11, 30, 9, 30, 0).unwrap();
        let mon_931 = Local.with_ymd_and_hms(2026, 11, 30, 9, 31, 0).unwrap();
        let sun_930 = Local.with_ymd_and_hms(2026, 11, 29, 9, 30, 0).unwrap();
        assert!(c.matches(&mon_930));
        assert!(!c.matches(&mon_931));
        assert!(!c.matches(&sun_930));
        // 7 is Sunday too; three-field shorthand.
        assert!(Cron::parse("30 9 7").unwrap().matches(&sun_930));
        assert!(Cron::parse("0 9,18 * * *").unwrap().matches(&Local.with_ymd_and_hms(2026, 1, 1, 18, 0, 0).unwrap()));
        assert!(Cron::parse("61 * * * *").is_err());
        assert!(Cron::parse("* *").is_err());
        assert!(Cron::parse("a * * * *").is_err());
    }

    #[test]
    fn cron_fires_once_per_minute() {
        let mut s = Schedule { id: "s".into(), trigger: Trigger::Cron { expr: "30 9 * * *".into() }, prompt: "p".into(), state: Default::default() };
        let t = Local.with_ymd_and_hms(2026, 11, 30, 9, 30, 5).unwrap();
        let dir = std::env::temp_dir();
        assert!(due(&mut s, &dir, &t));
        assert!(!due(&mut s, &dir, &(t + chrono::Duration::seconds(20))));
        assert!(due(&mut s, &dir, &(t + chrono::Duration::days(1))));
        // A tick that lands a few minutes late still fires, once.
        let late = t + chrono::Duration::days(2) + chrono::Duration::minutes(3);
        assert!(due(&mut s, &dir, &late));
        assert!(!due(&mut s, &dir, &(late + chrono::Duration::minutes(1))));
        // A brand-new schedule doesn't fire for a minute that already passed.
        let mut n = Schedule { id: "n".into(), trigger: Trigger::Cron { expr: "30 9 * * *".into() }, prompt: "p".into(), state: Default::default() };
        assert!(!due(&mut n, &dir, &late));
    }

    #[test]
    fn parses_schedule_text() {
        assert_eq!(parse_schedule("cron 0 9 * * 1-5 run the tests").unwrap(), (Trigger::Cron { expr: "0 9 * * 1-5".into() }, "run the tests".into()));
        assert_eq!(parse_schedule("commit review the new commit").unwrap(), (Trigger::Commit, "review the new commit".into()));
        assert_eq!(parse_schedule("files ./src/**/*.rs check it").unwrap(), (Trigger::Files { glob: "src/**/*.rs".into() }, "check it".into()));
        assert!(parse_schedule("cron 0 9 run").is_err());
        assert!(parse_schedule("weekly do it").is_err());
    }

    #[test]
    fn globs() {
        assert!(glob_match("src/**/*.rs", "src/a/b/c.rs"));
        assert!(glob_match("src/**/*.rs", "src/c.rs"));
        assert!(glob_match("*.md", "README.md"));
        assert!(!glob_match("*.md", "docs/README.md"));
        assert!(glob_match("**/*.md", "docs/README.md"));
        assert!(glob_match("a?c", "abc"));
        assert!(!glob_match("src/*.rs", "src/a/b.rs"));
    }

    #[test]
    fn commit_and_file_triggers() {
        let d = std::env::temp_dir().join(format!("corral-trig-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(d.join("src")).unwrap();
        let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&d).args(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "commit.gpgsign=false"]).args(a).output().unwrap().status.success(), "{a:?}");
        g(&["init", "-q"]);
        g(&["commit", "-q", "--allow-empty", "-m", "one"]);
        let now_l = Local::now();
        let mut c = Schedule { id: "c".into(), trigger: Trigger::Commit, prompt: "p".into(), state: Default::default() };
        assert!(!due(&mut c, &d, &now_l), "first look only records HEAD");
        assert!(!due(&mut c, &d, &now_l));
        g(&["commit", "-q", "--allow-empty", "-m", "two"]);
        assert!(due(&mut c, &d, &now_l));
        assert!(!due(&mut c, &d, &now_l));

        let mut f = Schedule { id: "f".into(), trigger: Trigger::Files { glob: "src/**/*.rs".into() }, prompt: "p".into(), state: Default::default() };
        std::fs::write(d.join("src/a.rs"), "1").unwrap();
        assert!(!due(&mut f, &d, &now_l));
        std::fs::write(d.join("notes.txt"), "x").unwrap();
        assert!(!due(&mut f, &d, &now_l), "non-matching file");
        std::fs::write(d.join("src/b.rs"), "2").unwrap();
        assert!(due(&mut f, &d, &now_l), "new matching file");
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(d.join("src/a.rs"), "changed").unwrap();
        assert!(due(&mut f, &d, &now_l), "edited matching file");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A chat working in its own folder: its edits don't trigger its own files schedule, yours do,
    /// and the same prompt is never queued twice.
    #[test]
    fn files_schedule_ignores_the_chats_own_turn() {
        let d = std::env::temp_dir().join(format!("corral-self-{}", uuid::Uuid::new_v4()));
        let work = d.join("proj");
        std::fs::create_dir_all(&work).unwrap();
        let core = Core::open(d.join("data")).unwrap();
        let p = core.add_profile(crate::NewProfile { name: "A".into(), group: "T".into(), agent: "claude".into(), color: String::new(), isolated: true, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None }).unwrap();
        let c = core.create_chat(&p.id, work.to_str().unwrap(), false, None).unwrap();
        core.add_schedule(&c.id, "files *.rs fix lint").unwrap();
        // Stands in for Claude, busy in a turn.
        core.sessions.spawn(&c.id, Path::new("/bin/sh"), &["-c".into(), "sleep 20".into()], &work, &[], 80, 24, std::sync::Arc::new(|_| {})).unwrap();
        core.note_event(&c.id, "working", "");
        let tick = || {
            mem().last_tick = 0;
            core.run_schedules();
            core.auto_chat(&c.id).unwrap().0.auto.queue
        };
        std::fs::write(work.join("a.rs"), "1").unwrap();
        assert!(tick().is_empty(), "its own edit");
        core.turn_over(&c.id);
        core.note_event(&c.id, "stop", "");
        assert!(tick().is_empty(), "still its own edit until the turn is dealt with");
        core.rebase_files(&c.id);
        assert!(tick().is_empty());
        let chat = core.auto_chat(&c.id).unwrap().0;
        core.note_event(&c.id, "working", "");
        core.dispatch_scheduled(&chat, "fix lint");
        core.dispatch_scheduled(&chat, "fix lint");
        assert_eq!(core.auto_chat(&c.id).unwrap().0.auto.queue, vec!["fix lint"]);
        // Your edit between turns still counts.
        let mut s = core.auto_chat(&c.id).unwrap().0.auto.schedules[0].clone();
        std::fs::write(work.join("b.rs"), "2").unwrap();
        assert!(due(&mut s, &work, &Local::now()));
        core.sessions.stop(&c.id);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn spending_plan_decision() {
        let now_ms = 10 * WEEK_MS;
        let h = 3_600_000;
        // Half the week gone, 30% used, plan 70%: pace 35, on course for ~60 → fine.
        let reset = now_ms + WEEK_MS / 2;
        let p = plan(70, 30.0, Some(reset), &[], now_ms);
        assert!((p.pace - 35.0).abs() < 0.01);
        assert!(!p.over, "{p:?}");
        // Same point, 45% used: ahead of pace and heading for 90 → over.
        assert!(plan(70, 45.0, Some(reset), &[], now_ms).over);
        // 40% used (ahead of 35) but the last day was flat → projected stays 40 → fine.
        let flat = [Sample { at: now_ms - 20 * h, s: None, w: Some(40.0) }];
        let p = plan(70, 40.0, Some(reset), &flat, now_ms);
        assert!(!p.over, "{p:?}");
        // Burning fast lately but still under the even pace: not over yet.
        let fast = [Sample { at: now_ms - 2 * h, s: None, w: Some(10.0) }];
        assert!(!plan(70, 20.0, Some(reset), &fast, now_ms).over);
        // Past the target outright → over.
        assert!(plan(70, 71.0, Some(now_ms + WEEK_MS - h), &[], now_ms).over);
    }

    #[test]
    fn check_runs_and_tails() {
        let d = std::env::temp_dir();
        assert!(run_check("exit 0", &d, Duration::from_secs(5)).0);
        let (ok, out) = run_check("for i in $(seq 1 100); do echo line$i; done; exit 3", &d, Duration::from_secs(5));
        assert!(!ok);
        let t = tail_lines(&out, TAIL_LINES);
        assert_eq!(t.lines().count(), 60);
        assert!(t.starts_with("line41") && t.ends_with("line100"));
        let (ok, out) = run_check("sleep 5", &d, Duration::from_millis(300));
        assert!(!ok && out.contains("timed out"));
        assert!(!retry_prompt("fix", "bun test", "a\nb", true).contains('\n'));
    }

    #[test]
    fn findings_from_reply() {
        let r = "Here you go:\n```json\n[{\"file\":\"src/a.rs\",\"line\":12,\"severity\":\"high\",\"note\":\"unwrap on None\"},{\"file\":\"b.ts\",\"note\":\"off by one\"},{\"bad\":1}]\n```";
        let f = parse_findings(r);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0], Finding { file: "src/a.rs".into(), line: Some(12), severity: Some("high".into()), note: "unwrap on None".into() });
        assert!(parse_findings("nothing").is_empty());
        assert!(parse_findings("[]").is_empty());
    }

    #[test]
    fn gate_refuses_then_allows() {
        let d = std::env::temp_dir().join(format!("corral-gate-{}", uuid::Uuid::new_v4()));
        let repo = d.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let g = |dir: &Path, a: &[&str]| Command::new("git").arg("-C").arg(dir).args(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "commit.gpgsign=false"]).args(a).output().unwrap().status.success();
        assert!(g(&repo, &["init", "-q", "-b", "main"]));
        std::fs::write(repo.join("a.txt"), "1\n").unwrap();
        assert!(g(&repo, &["add", "."]) && g(&repo, &["commit", "-q", "-m", "init"]));
        // The main checkout is refused.
        assert!(install_gate(&repo).is_err());
        let wt = crate::worktree::create(&repo, &d.join("wts"), "t", "abc123").unwrap();
        install_gate(&wt.path).unwrap();
        std::fs::write(wt.path.join("a.txt"), "2\n").unwrap();
        set_pending(&wt.path, true);
        assert!(is_pending(&wt.path));
        assert!(!g(&wt.path, &["commit", "-qam", "agent commit"]), "refused while unreviewed");
        // Reviewing clears the marker; the commit goes through.
        set_pending(&wt.path, false);
        assert!(g(&wt.path, &["commit", "-qam", "agent commit"]), "allowed after review");
        // The main repo's own commits aren't gated.
        std::fs::write(repo.join("a.txt"), "3\n").unwrap();
        set_pending(&wt.path, true);
        assert!(g(&repo, &["commit", "-qam", "mine"]));
        let _ = std::fs::remove_dir_all(&d);
    }
}
