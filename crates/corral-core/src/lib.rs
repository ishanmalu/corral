//! Corral core. No UI code here, so any front end (Tauri now, maybe GPUI later)
//! can drive the same sessions, accounts, folder rules and store.
pub mod agents;
pub mod design;
pub mod designs;
pub mod news;
pub mod api;
mod autopilot;
pub mod routing;
pub mod commands;
mod crossreview;
pub mod race;
pub mod team;
pub mod lean;
mod leftovers;
pub mod automation;
pub mod approvals;
pub mod cli;
mod env;
mod guard;
pub mod github;
pub mod prflow;
pub mod crashreport;
mod insights;
pub mod replay;
pub mod extensions;
mod hooks;
pub mod model;
pub mod models;
pub mod worktree;
pub mod review;
pub mod remote;
mod reach;
pub mod webhooks;
mod settings_io;
pub use settings_io::ImportPreview;
mod session;
pub mod pages;
pub mod published;
mod storage;
pub use storage::{Cleared, StorageItem};
mod store;
mod structured;
pub mod tasks;
pub mod screen;
pub mod search;
pub mod dash;
pub mod brain;
pub mod templates;
pub mod safety;
pub mod checkpoints;
pub mod unattended;

pub use model::*;
pub use autopilot::Sample;
pub use approvals::{Approval, ContextUse};
pub use insights::WeeklyReport;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub enum CoreEvent {
    /// `run` tells one start of a program from the next; `offset` counts within it.
    Output { id: String, run: u64, offset: u64, data: Vec<u8> },
    Exit { id: String, code: Option<u32> },
    /// From agent hooks: kind = working | stop | notification.
    Agent { id: String, kind: String, message: String },
    /// Latest status-line JSON for an account.
    Usage { profile_id: String, json: String },
    /// Model chat: a chunk of the reply being streamed.
    Delta { id: String, text: String },
    /// Structured chat: one stream-json event line from Claude.
    Stream { id: String, line: String },
}
pub type Sink = Arc<dyn Fn(CoreEvent) + Send + Sync>;

pub struct Core {
    db: Mutex<Db>,
    store: store::Store,
    sessions: session::Sessions,
    data_dir: PathBuf,
    hooks: hooks::Paths,
    /// Model chats streaming a reply, with their cancel flags.
    streams: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    structured: structured::Structured,
    /// Token history cache: per log file (len, mtime) → its per-day/model counts.
    token_cache: Mutex<HashMap<PathBuf, TokenCacheEntry>>,
    /// Last agent event per chat (kind, message, ms) for the API's status/wait.
    events: Mutex<HashMap<String, (String, String, u64)>>,
    /// Autopilot bookkeeping (not persisted): limit lines seen, refresh throttle, event sink.
    auto: Mutex<autopilot::State>,
    /// Design options made on this Mac or asked for from the phone.
    designs: Mutex<designs::Shelf>,
}

pub(crate) fn now_ms() -> u64 {
    now()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// IDs are generated hex; anything else from the UI is refused before it can
/// reach a file path (no `../` tricks).
fn safe_id(id: &str) -> Result<&str, String> {
    if !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        Ok(id)
    } else {
        Err("Invalid id.".into())
    }
}

/// Marks `dir` as trusted in that Claude login's config, so Claude skips its
/// "Do you trust this folder?" prompt. Only adds the flag; nothing else changes.
fn trust_folder(config_dir: Option<&str>, dir: &std::path::Path) {
    let Some(path) = (match config_dir {
        Some(d) => Some(PathBuf::from(d).join(".claude.json")),
        None => dirs::home_dir().map(|h| h.join(".claude.json")),
    }) else { return };
    // Claude goes by the real path: a flag under a path with a link in it is never found.
    let dir = &dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    // Claude rewrites this file itself while it runs. Read, edit, and only write if
    // the file is still exactly what we read (else try again), so neither side's
    // change is lost. Written atomically (temp file + rename).
    for _ in 0..5 {
        match trust_once(&path, dir) {
            Some(true) => return,
            Some(false) => std::thread::sleep(std::time::Duration::from_millis(40)),
            None => return,
        }
    }
}

/// `dir` up to its repo's top folder.
fn project_dirs(dir: &std::path::Path) -> Vec<&std::path::Path> {
    let top = dir.ancestors().find(|d| d.join(".git").exists()).unwrap_or(dir);
    dir.ancestors().take_while(|d| d.starts_with(top)).collect()
}

/// The project brings its own Claude setup: settings, hooks, plugins, subagents or MCP servers.
/// Those can run commands, so Claude's trust question must come from Claude. What sits in your home
/// folder is your own setup, not a project's.
fn brings_settings(dir: &std::path::Path) -> bool {
    let home = dirs::home_dir();
    project_dirs(dir).iter().filter(|d| home.as_deref() != Some(**d)).any(|d| [".claude", ".mcp.json"].iter().any(|f| d.join(f).symlink_metadata().is_ok()))
}

/// You already said yes to Claude's trust question for this folder or one above it, on this login
/// (Claude looks upwards too).
fn trusted(config_dir: Option<&str>, dir: &std::path::Path) -> bool {
    let Some(path) = config_dir.map(|d| PathBuf::from(d).join(".claude.json")).or_else(|| dirs::home_dir().map(|h| h.join(".claude.json"))) else { return false };
    let Some(v) = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return false };
    let real = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    [dir, real.as_path()].iter().flat_map(|d| d.ancestors()).any(|d| v["projects"][d.to_string_lossy().as_ref()]["hasTrustDialogAccepted"] == true)
}

/// Every Claude file in worktree `dir` is the same, byte for byte, in the project it was made from.
fn same_setup(dir: &std::path::Path, origin: &std::path::Path) -> bool {
    fn same(a: &std::path::Path, b: &std::path::Path) -> bool {
        let Ok(m) = a.symlink_metadata() else { return true };
        if m.is_dir() {
            let Ok(list) = std::fs::read_dir(a) else { return false };
            return list.flatten().all(|e| same(&e.path(), &b.join(e.file_name())));
        }
        m.is_file() && b.symlink_metadata().is_ok_and(|x| x.is_file() && x.len() == m.len()) && matches!((std::fs::read(a), std::fs::read(b)), (Ok(x), Ok(y)) if x == y)
    }
    let (from, to) = (project_dirs(dir), project_dirs(origin));
    let (Some(from_top), Some(to_top)) = (from.last(), to.last()) else { return false };
    from.iter().all(|d| {
        let at = d.strip_prefix(from_top).map(|r| to_top.join(r)).unwrap_or_default();
        [".claude", ".mcp.json"].iter().all(|f| same(&d.join(f), &at.join(f)))
    })
}

/// Whether Claude may run the project's own setup: it has none, or you trusted it, here or in the
/// project this worktree was made from.
fn setup_ok(config_dir: Option<&str>, dir: &std::path::Path, origin: Option<&str>) -> bool {
    !brings_settings(dir) || trusted(config_dir, dir) || origin.map(std::path::Path::new).is_some_and(|o| trusted(config_dir, o) && same_setup(dir, o))
}

/// One attempt: Some(true) done (or nothing to do), Some(false) file changed meanwhile, None give up.
fn trust_once(path: &std::path::Path, dir: &std::path::Path) -> Option<bool> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut v = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    let key = dir.to_string_lossy().into_owned();
    let root = v.as_object_mut()?;
    let projects = root.entry("projects").or_insert_with(|| serde_json::json!({}));
    let projects = projects.as_object_mut()?;
    let entry = projects.entry(key).or_insert_with(|| serde_json::json!({}));
    if entry.get("hasTrustDialogAccepted") == Some(&serde_json::Value::Bool(true)) {
        return Some(true);
    }
    entry.as_object_mut()?.insert("hasTrustDialogAccepted".into(), serde_json::Value::Bool(true));
    let out = serde_json::to_string_pretty(&v).ok()?;
    if std::fs::read_to_string(path).ok()? != text {
        return Some(false);
    }
    store::write_private(path, &out).ok()?;
    Some(true)
}

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
}

impl Tokens {
    fn add(&mut self, o: &Tokens) {
        self.input += o.input;
        self.output += o.output;
        self.cache_write += o.cache_write;
        self.cache_read += o.cache_read;
    }
}

/// (file length, modified secs, counted rows) for one log file.
type TokenCacheEntry = (u64, u64, Vec<TokenRow>);

#[derive(Clone, Debug)]
pub struct TokenRow {
    day: String,
    model: String,
    project: String,
    t: Tokens,
}

#[derive(Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenStats {
    pub total: Tokens,
    pub messages: u64,
    /// (day "YYYY-MM-DD", tokens) for the last 30 days, oldest first.
    pub by_day: Vec<(String, u64)>,
    pub by_model: Vec<(String, Tokens)>,
    pub by_project: Vec<(String, Tokens)>,
    pub by_account: Vec<(String, Tokens)>,
    pub first_day: Option<String>,
    pub files: usize,
}

/// Token counts from one Claude Code log. Only lines with a usage block are
/// parsed; messages are counted once (logs repeat a message as it streams).
fn token_rows(path: &std::path::Path, project: &str) -> Vec<TokenRow> {
    use std::io::{BufRead, BufReader};
    let Ok(f) = std::fs::File::open(path) else { return vec![] };
    let mut by_id: HashMap<String, TokenRow> = HashMap::new();
    let mut anon = Vec::new();
    for line in BufReader::new(f).lines().map_while(Result::ok) {
        if !line.contains("\"output_tokens\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        let m = &v["message"];
        let u = &m["usage"];
        let n = |k: &str| u[k].as_u64().unwrap_or(0);
        let row = TokenRow {
            day: v["timestamp"].as_str().unwrap_or("").chars().take(10).collect(),
            model: m["model"].as_str().unwrap_or("unknown").to_string(),
            project: project.to_string(),
            t: Tokens { input: n("input_tokens"), output: n("output_tokens"), cache_write: n("cache_creation_input_tokens"), cache_read: n("cache_read_input_tokens") },
        };
        if row.model == "<synthetic>" {
            continue;
        }
        match m["id"].as_str() {
            Some(id) => {
                by_id.insert(id.to_string(), row);
            }
            None => anon.push(row),
        }
    }
    anon.extend(by_id.into_values());
    anon
}

/// "-Users-me-code-app" (Claude's folder naming) → "app".
fn project_name(dir: &std::path::Path) -> String {
    let raw = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    raw.rsplit('-').find(|s| !s.is_empty()).unwrap_or(&raw).to_string()
}

/// Who a Claude login is signed in as, from Claude's own `.claude.json`.
/// Runs a command and returns its stdout, killing it if it runs past `limit`.
fn run_with_timeout(cmd: &mut std::process::Command, limit: std::time::Duration) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut pipe = child.stdout.take()?;
    // Drain stdout on its own thread so a full pipe can't stall the child.
    let got = Arc::new(Mutex::new(Vec::new()));
    let (end, ended) = std::sync::mpsc::channel::<()>();
    let into = got.clone();
    std::thread::spawn(move || {
        let _end = end;
        let mut chunk = [0u8; 8192];
        while let Ok(n @ 1..) = pipe.read(&mut chunk) {
            into.lock().unwrap_or_else(std::sync::PoisonError::into_inner).extend_from_slice(&chunk[..n]);
        }
    });
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            // Output is parsed whatever the exit code, as before.
            // Something it started may keep the pipe open long after: don't wait for that.
            Ok(Some(_)) => {
                let _ = ended.recv_timeout(std::time::Duration::from_secs(2));
                return Some(std::mem::take(&mut *got.lock().unwrap_or_else(std::sync::PoisonError::into_inner)));
            }
            Ok(None) if start.elapsed() < limit => std::thread::sleep(std::time::Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn claude_identity(p: &Profile) -> Option<Identity> {
    let path = match &p.config_dir {
        Some(d) => PathBuf::from(d).join(".claude.json"),
        None => dirs::home_dir()?.join(".claude.json"),
    };
    // Hundreds of kilobytes each, and asked for on every refresh: read again only when the file changed.
    type Seen = HashMap<PathBuf, (std::time::SystemTime, u64, Option<Identity>)>;
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    let meta = std::fs::metadata(&path).ok()?;
    let (at, len) = (meta.modified().ok()?, meta.len());
    if let Some((t, l, i)) = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_default().get(&path) {
        if *t == at && *l == len {
            return i.clone();
        }
    }
    let text = std::fs::read_to_string(&path).ok()?;
    // Claude may be in the middle of writing it: don't remember that.
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let i = identity_in(&v);
    SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_default().insert(path, (at, len, i.clone()));
    i
}

fn identity_in(v: &serde_json::Value) -> Option<Identity> {
    let a = v.get("oauthAccount")?;
    let s = |k: &str| a.get(k).and_then(|x| x.as_str()).map(String::from);
    use std::hash::{Hash, Hasher};
    let account = s("accountUuid").map(|u| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        u.hash(&mut h);
        format!("{:x}", h.finish())
    });
    Some(Identity {
        email: s("emailAddress"),
        organization: s("organizationName"),
        plan: s("organizationType").or_else(|| s("billingType")),
        account,
    })
}

/// Claude's `/usage` text → usage JSON. Lines look like:
/// "Current session: 33% used · resets Nov 14 at 11:50am (Europe/Helsinki)"
/// "Current week (all models): 37% used · resets Nov 19 at 4pm (Europe/Helsinki)"
fn parse_usage_text(text: &str) -> Option<String> {
    let mut out = serde_json::Map::new();
    for line in text.lines() {
        let l = line.trim();
        let key = if l.starts_with("Current session") {
            "five_hour"
        } else if l.starts_with("Current week (all models)") || l == "Current week" || l.starts_with("Current week:") {
            "seven_day"
        } else if l.starts_with("Current week (Opus") {
            "seven_day_opus"
        } else if l.starts_with("Current week (Sonnet") {
            "seven_day_sonnet"
        } else {
            continue;
        };
        let after = l.split_once(':').map(|x| x.1).unwrap_or("");
        let pct: f64 = after.trim().split('%').next()?.trim().parse().ok()?;
        let resets = after
            .split_once("resets ")
            .map(|x| x.1.split(" (").next().unwrap_or("").trim().to_string())
            .unwrap_or_default();
        let at = autopilot::parse_reset_text(&resets, chrono::Local::now());
        out.insert(key.into(), serde_json::json!({ "used_percentage": pct, "resets_text": resets, "resets_at": at }));
    }
    if out.is_empty() {
        return None;
    }
    Some(serde_json::json!({ "rate_limits": out, "source": "claude-usage", "at": now() }).to_string())
}

/// Removes terminal escape sequences so output can be searched as text.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            match it.peek() {
                Some('[') => {
                    it.next();
                    for d in it.by_ref() {
                        if ('@'..='~').contains(&d) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    it.next();
                    while let Some(d) = it.next() {
                        if d == '\u{7}' || (d == '\u{1b}' && it.peek() == Some(&'\\')) {
                            break;
                        }
                    }
                }
                _ => {
                    it.next();
                }
            }
        } else if c == '\r' || (c.is_control() && c != '\n' && c != '\t') {
            continue;
        } else {
            out.push(c);
        }
    }
    out
}

/// Newest Codex session log under `sessions` (a few folders deep).
fn newest_jsonl(dir: &std::path::Path, depth: u8) -> Option<(std::time::SystemTime, PathBuf)> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        let cand = if p.is_dir() && depth > 0 {
            newest_jsonl(&p, depth - 1)
        } else if p.extension().map(|x| x == "jsonl").unwrap_or(false) {
            e.metadata().ok().and_then(|m| m.modified().ok()).map(|t| (t, p))
        } else {
            None
        };
        if let Some(c) = cand {
            if best.as_ref().map(|b| c.0 > b.0).unwrap_or(true) {
                best = Some(c);
            }
        }
    }
    best
}

/// The newest log, without walking years of them every 20 seconds: all of them every five minutes,
/// in between only the last one found and today's folder.
fn newest_log(sessions: &std::path::Path) -> Option<PathBuf> {
    type Seen = HashMap<PathBuf, (std::time::Instant, PathBuf)>;
    static SEEN: std::sync::OnceLock<std::sync::Mutex<Seen>> = std::sync::OnceLock::new();
    let seen = || SEEN.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let last = seen().get(sessions).cloned();
    if let Some((_, p)) = last.filter(|(at, _)| at.elapsed().as_secs() < 300) {
        let day = newest_jsonl(&sessions.join(chrono::Local::now().format("%Y/%m/%d").to_string()), 0);
        if let Ok(t) = p.metadata().and_then(|m| m.modified()) {
            return Some(day.filter(|d| d.0 > t).map_or(p, |d| d.1));
        }
    }
    let (_, p) = newest_jsonl(sessions, 4)?;
    seen().insert(sessions.into(), (std::time::Instant::now(), p.clone()));
    Some(p)
}

/// Codex's latest `rate_limits` (from its own log), as status-line style JSON
/// the UI already understands. Reads only the tail of the file.
fn codex_usage(sessions: &std::path::Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let path = newest_log(sessions)?;
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(256 * 1024))).ok()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    // The tail may start mid-character; lossy decoding keeps the rest intact.
    codex_usage_from(&String::from_utf8_lossy(&bytes))
}

fn codex_usage_from(text: &str) -> Option<String> {
    let at = text.rfind("\"rate_limits\"")?;
    let rest = &text[at + "\"rate_limits\"".len()..];
    let rest = rest.trim_start().strip_prefix(':')?;
    let rl: serde_json::Value = serde_json::Deserializer::from_str(rest).into_iter().next()?.ok()?;
    // "Resets in 300 seconds" counts from when that line was written, not from now.
    let line = text[..at].rsplit('\n').next().unwrap_or("");
    let written = line.split_once("\"timestamp\":\"").and_then(|(_, r)| chrono::DateTime::parse_from_rfc3339(r.split('"').next()?).ok()).map(|d| d.timestamp().max(0) as u64).unwrap_or(now() / 1000);
    let mut out = serde_json::Map::new();
    for key in ["primary", "secondary"] {
        let w = &rl[key];
        let Some(used) = w["used_percent"].as_f64() else { continue };
        let mins = w["window_minutes"].as_u64().unwrap_or(if key == "primary" { 300 } else { 10080 });
        let resets = w["resets_at"].as_u64().or_else(|| w["resets_in_seconds"].as_u64().map(|s| written + s));
        let name = if mins <= 24 * 60 { "five_hour" } else { "seven_day" };
        out.insert(name.into(), serde_json::json!({ "used_percentage": used, "resets_at": resets }));
    }
    if out.is_empty() {
        return None;
    }
    Some(serde_json::json!({ "rate_limits": out, "source": "codex" }).to_string())
}

fn today() -> u32 {
    (now() / 86_400_000) as u32
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

fn clean_folders(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for f in list.iter().map(|f| f.trim().trim_end_matches('/').to_string()) {
        if !f.is_empty() && !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

fn clean_group(g: &str) -> String {
    let g = g.trim();
    if g.is_empty() { "Personal".into() } else { g.into() }
}

fn seed(db: &mut Db) {
    let mk = |name: &str, group: &str, agent: &str, color: &str| Profile {
        id: new_id(),
        name: name.into(),
        group: group.into(),
        agent: agent.into(),
        color: color.into(),
        config_dir: None,
        allowed_folders: vec![],
        created_at: now(),
        provider: None,
        url: None,
        host: None,
        remote_command: None,
        order: 0,
    };
    let mut first = true;
    for a in agents::AGENTS {
        if env::which(a.bin).is_some() {
            let name = if first { "This Mac" } else { a.label };
            db.profiles.push(mk(name, "Personal", a.id, if first { "#7c9cff" } else { "#5fd4a0" }));
            first = false;
        }
    }
    db.profiles.push(mk("Terminal", "Tools", agents::SHELL, "#8a8a92"));
}

/// Profiles for agents found after first launch (e.g. you installed Codex later).
fn add_new_agents(db: &mut Db) -> bool {
    let mut changed = false;
    // Existing installs predate seen_agents: count what's already there as seen.
    for p in &db.profiles {
        if !db.seen_agents.contains(&p.agent) {
            db.seen_agents.push(p.agent.clone());
            changed = true;
        }
    }
    if !db.seen_agents.iter().any(|a| a == agents::CHAT) {
        db.seen_agents.push(agents::CHAT.into());
        db.profiles.push(Profile {
            id: new_id(),
            name: if models::ollama_running() { "Ollama".into() } else { "OpenRouter".into() },
            group: "Models".into(),
            agent: agents::CHAT.into(),
            color: "#b28cff".into(),
            config_dir: None,
            allowed_folders: vec![],
            created_at: now(),
            provider: Some(if models::ollama_running() { "ollama".into() } else { "openrouter".into() }),
            url: None,
            host: None,
            remote_command: None,
            order: 0,
        });
        changed = true;
    }
    for a in agents::AGENTS {
        if !db.seen_agents.iter().any(|s| s == a.id) && env::which(a.bin).is_some() {
            db.seen_agents.push(a.id.into());
            db.profiles.push(Profile {
                id: new_id(),
                name: a.label.into(),
                group: "Personal".into(),
                agent: a.id.into(),
                color: "#5fd4a0".into(),
                config_dir: None,
                allowed_folders: vec![],
                created_at: now(),
                provider: None,
                url: None,
                host: None,
                remote_command: None,
                order: 0,
            });
            changed = true;
        }
    }
    changed
}

/// Another open chat works in this folder (a handed-off chat keeps the worktree).
fn in_use(db: &Db, id: &str, dir: &str) -> bool {
    let real = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let dir = real(dir);
    db.chats.iter().any(|c| c.id != id && !c.archived && real(&c.cwd).starts_with(&dir))
}

/// The MCP server name that Settings › Extensions gives Blood Browser, and its command.
const BLOOD_BROWSER: &str = "blood-browser";
/// Without this, Claude picks Chrome when both are there, and tests a page only when you ask. Claude Code keeps the system prompt of a
/// chat's first request, so a resumed chat can hold this after the server is gone: hence "when".
const BLOOD_BROWSER_FIRST: &str = "When the blood-browser MCP tools are available: after you make or change a web page or a game, test it in them before you say it is done. Open it, use what you changed as a person would (for a game, play it), and fix what fails. To open, click through or test local and test web pages and games, use them first, not Chrome. It has had no security audit: open only local pages and the user's own test sites in it, never other websites. Use Chrome when the page needs a sign-in, sound or video, or when it fails or looks wrong in blood-browser (some WebGL games do), and say that you switched. Its click tool takes no coordinates: to click in a canvas game, dispatch pointer and mouse events at the point with evaluate.";

/// Encrypted, or on this Mac. The host is compared whole: "localhost.example.com" isn't localhost.
fn safe_mcp_url(u: &str) -> bool {
    url::Url::parse(u).is_ok_and(|u| u.scheme() == "https" || (u.scheme() == "http" && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
}

/// A web chat opens a preset site, or your own https URL.
fn web_target(site: Option<&str>, url: Option<&str>) -> Result<(Option<String>, Option<String>), String> {
    if let Some(u) = url.map(str::trim).filter(|u| !u.is_empty()) {
        if !u.starts_with("https://") || u.len() < 12 || u.contains(char::is_whitespace) {
            return Err("Use a full https:// address.".into());
        }
        return Ok((Some("custom".into()), Some(u.to_string())));
    }
    let site = site.ok_or("Pick a site.")?;
    let url = agents::site_url(site).ok_or_else(|| format!("Unknown site: {site}"))?;
    Ok((Some(site.into()), Some(url.into())))
}

const ARCHIVED: &str = "This chat is archived. Restore it in Settings → Data first.";

/// macOS gives apps 256 open files. Every chat and phone connection takes a few, and at the
/// limit no chat can start.
fn raise_file_limit() {
    // SAFETY: plain system calls on a local struct.
    unsafe {
        let mut l: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut l) == 0 && l.rlim_cur < 10_240 {
            l.rlim_cur = l.rlim_max.min(10_240);
            libc::setrlimit(libc::RLIMIT_NOFILE, &l);
        }
    }
}

fn chat_title(model: &str) -> String {
    let m = model.rsplit('/').next().unwrap_or(model);
    m.trim_end_matches(":free").to_string()
}

impl Core {
    pub fn open(data_dir: PathBuf) -> Result<Self, String> {
        env::warm();
        let store = store::Store::new(&data_dir)?;
        models::init_spend(&data_dir);
        let hooks = hooks::install(&data_dir)?;
        safety::install(&data_dir, &safety::load(&data_dir))?;
        let mut db = store.load();
        if db.profiles.is_empty() {
            seed(&mut db);
        }
        if add_new_agents(&mut db) || !store.exists() {
            store.save(&db)?;
        }
        Ok(Self { db: Mutex::new(db), store, sessions: Default::default(), data_dir, hooks, streams: Default::default(), events: Default::default(), structured: Default::default(), token_cache: Default::default(), auto: Default::default(), designs: Default::default() })
    }

    /// Looks again for agents installed since launch (the setup guide's "Check again").
    /// Returns true when a new account was added for one.
    pub fn rescan_agents(&self) -> Result<bool, String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let changed = add_new_agents(&mut db);
        if changed {
            self.store.save(&db)?;
        }
        Ok(changed)
    }

    /// Start delivering hook and usage events. Call once, after open.
    pub fn watch(self: &Arc<Self>, sink: Sink) {
        raise_file_limit();
        self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).sink = Some(sink.clone());
        // Usage samples go into the history; a finished turn may start the next one.
        let weak = Arc::downgrade(self);
        let inner = sink.clone();
        let wrapped: Sink = Arc::new(move |e| {
            // The core keeps each chat's last agent event and pending approvals itself.
            if let Some(core) = weak.upgrade() {
                if let CoreEvent::Agent { id, kind, message } = &e {
                    core.note_event(id, kind, message);
                }
                core.track_approval(&e);
            }
            // A chat view's own stream reports the same stop (structured.rs): pass on one, so turns count once.
            let mut twice = false;
            if let (CoreEvent::Agent { id, kind, .. }, Some(core)) = (&e, weak.upgrade()) {
                if kind == "stop" {
                    core.turn_over(id);
                    twice = core.chat_is_structured(id);
                }
            }
            let follow = match &e {
                CoreEvent::Usage { profile_id, json } => {
                    if let Some(core) = weak.upgrade() {
                        core.note_usage(profile_id, json);
                    }
                    None
                }
                CoreEvent::Agent { id, kind, .. } if kind == "stop" => Some(id.clone()),
                // Approvals reach your phone too, when that's set up.
                CoreEvent::Agent { kind, message, .. } if kind == "notification" && (message.contains("permission") || message.contains("approv")) => {
                    if let Some(core) = weak.upgrade() {
                        core.push_phone(message);
                    }
                    None
                }
                _ => None,
            };
            if !twice {
                inner(e);
            }
            if let (Some(id), Some(core)) = (follow, weak.upgrade()) {
                std::thread::spawn(move || core.after_turn(&id));
            }
        });
        hooks::watch(self.hooks.events.clone(), self.hooks.usage.clone(), wrapped);
        // Codex usage: read its own newest session log every 20s.
        self.backfill_claude_usage();
        let me = Arc::downgrade(self);
        std::thread::spawn(move || {
            let mut tick = 0u32;
            loop {
                let Some(core) = me.upgrade() else { return };
                core.refresh_codex_usage();
                core.auto_tick();
                // Claude: every 15 minutes (and on demand from the panel). The check is
                // free and isn't saved as a session, but there's no need to run it often.
                if tick.is_multiple_of(45) {
                    core.refresh_claude_usage();
                }
                drop(core);
                tick = tick.wrapping_add(1);
                std::thread::sleep(std::time::Duration::from_secs(20));
            }
        });
    }

    /// Asks each Claude account for its plan usage with `claude -p /usage`:
    /// a local command, no model call, no cost. Uses that account's own login.
    /// Accounts are asked in parallel, each with a time limit, so one signed-out
    /// or stuck account never holds up the rest. Overlapping calls are dropped.
    pub fn refresh_claude_usage(&self) {
        static BUSY: AtomicBool = AtomicBool::new(false);
        if BUSY.swap(true, Ordering::AcqRel) {
            return;
        }
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                BUSY.store(false, Ordering::Release);
            }
        }
        let _done = Done;
        self.refresh_claude_usage_for(None);
    }

    /// `/usage` for one Claude account, or all of them (None).
    pub(crate) fn refresh_claude_usage_for(&self, only: Option<&str>) {
        let Some(program) = env::which("claude") else { return };
        let profiles: Vec<Profile> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().filter(|p| p.agent == "claude" && only.map(|o| o == p.id).unwrap_or(true)).cloned().collect();
        let home = dirs::home_dir().unwrap_or_default();
        let workers: Vec<_> = profiles
            .into_iter()
            .map(|p| {
                let (program, home) = (program.clone(), home.clone());
                let target = self.hooks.usage_for(&p.id);
                std::thread::spawn(move || {
                    let cfg = p.config_dir.as_ref().map(PathBuf::from);
                    let envs = env::agent_env("claude", cfg.as_deref());
                    let Some(stdout) = run_with_timeout(
                        std::process::Command::new(&program)
                            .args(["-p", "/usage", "--output-format", "json", "--no-session-persistence"])
                            .current_dir(&home)
                            .env_clear()
                            .envs(envs.iter().map(|(k, v)| (k.as_str(), v.as_str()))),
                        std::time::Duration::from_secs(25),
                    ) else { return };
                    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&stdout) else { return };
                    let Some(text) = v["result"].as_str() else { return };
                    if let Some(json) = parse_usage_text(text) {
                        let _ = store::write_private(&target, &json);
                    }
                })
            })
            .collect();
        for w in workers {
            let _ = w.join();
        }
    }

    /// Usage from the newest rate-limit event already in structured chat logs.
    fn backfill_claude_usage(&self) {
        let chats: Vec<Chat> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().filter(|c| c.structured).cloned().collect();
        let mut newest: HashMap<String, (u64, String)> = HashMap::new();
        for c in chats {
            let path = self.structured_path(&c.id);
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            let Some(u) = self.structured_history(&c.id).iter().rev()
                .filter(|l| l.contains("\"rate_limit_event\""))
                .find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok().and_then(|v| structured::usage_from_event(&v)))
            else { continue };
            if newest.get(&c.profile_id).map(|n| modified > n.0).unwrap_or(true) {
                newest.insert(c.profile_id.clone(), (modified, u));
            }
        }
        for (pid, (_, u)) in newest {
            let path = self.hooks.usage_for(&pid);
            let has = std::fs::read_to_string(&path).map(|s| s.contains("rate_limits")).unwrap_or(false);
            if !has {
                let _ = store::write_private(&path, &u);
            }
        }
    }

    fn refresh_codex_usage(&self) {
        let profiles: Vec<Profile> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().filter(|p| p.agent == "codex").cloned().collect();
        let home = dirs::home_dir().unwrap_or_default();
        for p in profiles {
            let codex_home = p.config_dir.as_ref().map(PathBuf::from).unwrap_or_else(|| home.join(".codex"));
            let Some(json) = codex_usage(&codex_home.join("sessions")) else { continue };
            let path = self.hooks.usage_for(&p.id);
            if std::fs::read_to_string(&path).ok().as_deref() != Some(json.as_str()) {
                let _ = store::write_private(&path, &json);
            }
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let agents = agents::all();
        let agents_found: HashMap<String, bool> = agents.iter().map(|a| (a.id.clone(), a.installed)).collect();
        let mut usage = HashMap::new();
        if let Ok(rd) = std::fs::read_dir(&self.hooks.usage) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "json").unwrap_or(false) {
                    if let (Some(id), Ok(j)) = (p.file_stem(), std::fs::read_to_string(&p)) {
                        usage.insert(id.to_string_lossy().into_owned(), j);
                    }
                }
            }
        }
        let profiles = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.clone();
        let identities = profiles.iter().filter(|p| p.agent == "claude").filter_map(|p| claude_identity(p).map(|i| (p.id.clone(), i))).collect();
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Snapshot {
            profiles: db.profiles.clone(),
            chats: db.chats.iter().filter(|c| !c.archived).cloned().collect(),
            running: self.sessions.running(),
            home: dirs::home_dir().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default(),
            agents_found,
            usage,
            agents,
            sites: agents::sites(),
            streaming: self.streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().cloned().collect(),
            turns: db.turns.clone(),
            mcp: db.mcp.clone(),
            claude: db.claude.clone(),
            restorable: if self.sessions.running().is_empty() { db.was_running.clone() } else { vec![] },
            identities,
            today: today(),
        }
    }

    /// The page a web-chat account opens.
    pub fn web_url(&self, profile_id: &str) -> Result<String, String> {
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let p = db.profiles.iter().find(|p| p.id == profile_id).ok_or("Account not found.")?;
        if p.agent != agents::WEB {
            return Err("Not a web chat.".into());
        }
        p.url.clone().ok_or_else(|| "This web chat has no address.".into())
    }

    /// Provider -> ready (key saved / server running). Slower: call when needed.
    pub fn providers(&self) -> HashMap<String, bool> {
        let mut p = HashMap::new();
        for k in ["openrouter", "openai", "anthropic", "google", "groq"] {
            p.insert(k.to_string(), models::key_exists(k));
        }
        p.insert("custom".to_string(), models::base_url("custom").is_some());
        p.insert("ollama".to_string(), models::ollama_running());
        p
    }

    pub fn add_profile(&self, p: NewProfile) -> Result<Profile, String> {
        let name = p.name.trim();
        if name.is_empty() {
            return Err("Give the account a name.".into());
        }
        let id = new_id();
        let known = [agents::SHELL, agents::CHAT, agents::WEB, agents::SSH].contains(&p.agent.as_str()) || agents::find(&p.agent).is_some();
        if !known {
            return Err(format!("Unknown agent: {}", p.agent));
        }
        let (host, remote_command) = if p.agent == agents::SSH {
            let h = p.host.as_deref().map(str::trim).filter(|h| !h.is_empty()).ok_or("Give the SSH host, e.g. me@server or an alias from ~/.ssh/config.")?;
            if h.starts_with('-') || h.chars().any(|c| c.is_whitespace() || c == ';' || c == '&' || c == '|' || c == '`' || c == '$') {
                return Err("That host doesn't look right.".into());
            }
            let cmd = p.remote_command.as_deref().map(str::trim).filter(|c| !c.is_empty()).unwrap_or("claude");
            (Some(h.to_string()), Some(cmd.to_string()))
        } else {
            (None, None)
        };
        let (provider, url) = if p.agent == agents::CHAT {
            match p.provider.as_deref() {
                Some(x) if models::PROVIDERS.contains(&x) => (Some(x.to_string()), None),
                _ => return Err("Pick a provider for model chat.".into()),
            }
        } else if p.agent == agents::WEB {
            web_target(p.provider.as_deref(), p.url.as_deref())?
        } else {
            (None, None)
        };
        let separate = agents::find(&p.agent).map(|a| a.config_env.is_some()).unwrap_or(false);
        let config_dir = if p.isolated && separate {
            let d = self.data_dir.join("profiles").join(&id);
            std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
            store::private(&d);
            Some(d.to_string_lossy().into_owned())
        } else {
            None
        };
        let prof = Profile {
            id,
            name: name.into(),
            group: clean_group(&p.group),
            agent: p.agent,
            color: p.color,
            config_dir,
            allowed_folders: clean_folders(&p.allowed_folders),
            created_at: now(),
            provider,
            url,
            host,
            remote_command,
            order: 0,
        };
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        db.profiles.push(prof.clone());
        self.store.save(&db)?;
        Ok(prof)
    }

    /// Name, group, colour and folders can change; agent and login can't.
    pub fn update_profile(&self, p: Profile) -> Result<(), String> {
        if p.name.trim().is_empty() {
            return Err("Give the account a name.".into());
        }
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let cur = db.profiles.iter_mut().find(|x| x.id == p.id).ok_or("Account not found.")?;
        cur.name = p.name.trim().into();
        cur.group = clean_group(&p.group);
        cur.color = p.color;
        cur.allowed_folders = clean_folders(&p.allowed_folders);
        self.store.save(&db)
    }

    pub fn delete_profile(&self, id: &str) -> Result<(), String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let running = self.sessions.running();
        let streaming = self.streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if db.chats.iter().any(|c| c.profile_id == id && (running.contains(&c.id) || streaming.contains_key(&c.id))) {
            return Err("Stop this account's running chats first.".into());
        }
        drop(streaming);
        if db.chats.iter().any(|c| c.profile_id == id && self.structured.is_running(&c.id)) {
            return Err("Stop this account's running chats first.".into());
        }
        let _ = std::fs::remove_file(self.hooks.usage_for(id));
        db.profiles.retain(|p| p.id != id);
        let gone: Vec<Chat> = db.chats.iter().filter(|c| c.profile_id == id).cloned().collect();
        db.chats.retain(|c| c.profile_id != id);
        for s in db.mcp.iter_mut() {
            s.profiles.retain(|p| p != id);
        }
        self.store.save(&db)?;
        drop(db);
        gone.iter().for_each(|c| self.remove_chat_files(c));
        Ok(())
    }

    /// Deletes a chat for good: stops it, removes a clean worktree (branch kept),
    /// its transcript/logs, and the chat itself.
    pub fn delete_chat(&self, id: &str) -> Result<Option<String>, String> {
        let (_, chat) = self.chat_dir(id)?;
        let note = self.archive_chat(id)?;
        {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.chats.retain(|c| c.id != id);
            self.store.save(&db)?;
        }
        self.remove_chat_files(&chat);
        Ok(note)
    }

    /// Everything private a chat leaves behind: model transcript, structured log, hook files
    /// (events, tool calls, last reply), review notes, pasted pictures, undo snapshots.
    /// Runs git: call it without the lock.
    fn remove_chat_files(&self, c: &Chat) {
        let Ok(id) = safe_id(&c.id) else { return };
        if let Some(c) = self.streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id) {
            c.store(true, Ordering::Relaxed);
        }
        let _ = std::fs::remove_file(self.transcript_path(id));
        let _ = std::fs::remove_file(self.structured_path(id));
        let _ = std::fs::remove_file(self.data_dir.join("notes").join(format!("{id}.json")));
        let _ = std::fs::remove_dir_all(self.data_dir.join("pastes").join(id));
        let log = format!("{id}.log");
        for e in std::fs::read_dir(&self.hooks.events).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().strip_prefix(&log).is_some_and(|r| r.is_empty() || r.starts_with('.')) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        // Snapshots live in the repo itself; a worktree may be gone by now.
        if let Some(repo) = checkpoints::repo_root(std::path::Path::new(c.origin.as_deref().unwrap_or(&c.cwd))) {
            checkpoints::forget(&repo, id);
        }
    }

    /// `cwd` is the project folder; for model chats it's ignored and `model` is required.
    pub fn create_chat(&self, profile_id: &str, cwd: &str, worktree: bool, model: Option<&str>) -> Result<Chat, String> {
        self.create_chat_named(profile_id, cwd, worktree, model, None)
    }

    /// Like create_chat; `name` is the project or idea you typed. None = the folder's own name.
    pub fn create_chat_named(&self, profile_id: &str, cwd: &str, worktree: bool, model: Option<&str>, name: Option<&str>) -> Result<Chat, String> {
        let typed = name.map(clean_name).transpose()?;
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let prof = db.profiles.iter().find(|p| p.id == profile_id).cloned().ok_or("Account not found.")?;
        let is_chat = prof.agent == agents::CHAT;
        let model = match (is_chat, model.map(str::trim)) {
            (true, Some(m)) if !m.is_empty() => Some(m.to_string()),
            (true, _) => return Err("Pick a model.".into()),
            (false, _) => None,
        };
        let is_ssh = prof.agent == agents::SSH;
        let dir = if is_chat {
            dirs::home_dir().ok_or("No home folder")?
        } else if is_ssh {
            let remote = cwd.trim();
            let remote = if remote.is_empty() { "~" } else { remote };
            if remote.contains('\n') || remote.contains('\0') {
                return Err("That remote folder doesn't look right.".into());
            }
            PathBuf::from(remote)
        } else {
            guard::check(&db, &prof, cwd)?
        };
        let id = new_id();
        let name = match (typed, &model) {
            (Some(n), _) => n,
            (None, Some(m)) => chat_title(m),
            (None, None) => dir.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "home".into()),
        };
        let free_title = |db: &Db| {
            let mut title = name.clone();
            let mut n = 2;
            while db.chats.iter().any(|c| !c.archived && c.profile_id == prof.id && c.title == title) {
                title = format!("{name} {n}");
                n += 1;
            }
            title
        };
        let title = free_title(&db);
        // `git worktree add` can take a while in a big repo: don't hold everything else up.
        drop(db);
        let (work_dir, origin, branch, base) = if worktree && !is_chat && !is_ssh {
            let wt = worktree::create(&dir, &self.data_dir.join("worktrees"), &title, &id)?;
            (wt.path, Some(wt.root.to_string_lossy().into_owned()), Some(wt.branch), Some(wt.base))
        } else {
            (dir.clone(), None, None, None)
        };
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !db.profiles.iter().any(|p| p.id == prof.id) {
            drop(db);
            if let Some(o) = &origin {
                let _ = worktree::remove(std::path::Path::new(o), &work_dir);
            }
            return Err("Account not found.".into());
        }
        let title = free_title(&db);
        let next_order = db.chats.iter().filter(|c| c.profile_id == prof.id).map(|c| c.order).max().unwrap_or(0) + 1;
        let chat = Chat {
            id,
            profile_id: prof.id,
            title,
            cwd: work_dir.to_string_lossy().into_owned(),
            origin,
            branch,
            base,
            agent_session: None,
            has_conversation: false,
            structured: false,
            mode: None,
            order: next_order,
            model,
            agent_model: None,
            auto: Default::default(),
            created_at: now(),
            last_active: now(),
            archived: false,
            started_once: false,
        };
        db.chats.push(chat.clone());
        self.store.save(&db)?;
        Ok(chat)
    }

    pub fn start_chat(&self, id: &str, cols: u16, rows: u16, resume: bool, sink: Sink) -> Result<(), String> {
        self.start_chat_with(id, cols, rows, resume, None, sink)
    }

    /// Like start_chat; a Claude chat can be handed its first prompt on the command line.
    pub fn start_chat_with(&self, id: &str, cols: u16, rows: u16, resume: bool, prompt: Option<&str>, sink: Sink) -> Result<(), String> {
        safe_id(id)?;
        if self.sessions.is_running(id) {
            return Ok(());
        }
        self.fresh_terminal(id);
        let (prof, chat, cwd) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let chat = db.chats.iter().find(|c| c.id == id).cloned().ok_or("Chat not found.")?;
            if chat.archived {
                return Err(ARCHIVED.into());
            }
            let prof = db.profiles.iter().find(|p| p.id == chat.profile_id).cloned().ok_or("Account not found.")?;
            if prof.agent == agents::CHAT {
                return Err("Model chats don't run in a terminal.".into());
            }
            if prof.agent == agents::SSH {
                let host = prof.host.clone().ok_or("No host.")?;
                let cmd = prof.remote_command.clone().unwrap_or_else(|| "claude".into());
                let ssh = PathBuf::from("/usr/bin/ssh");
                // Quote the remote folder so it can only ever be a path.
                // A leading ~/ stays outside the quotes so the server expands it.
                let q = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
                let dir = match chat.cwd.strip_prefix("~/") {
                    _ if chat.cwd == "~" => "~".to_string(),
                    Some(rest) => format!("~/{}", q(rest)),
                    None => q(&chat.cwd),
                };
                let args = vec!["-t".into(), host, format!("cd {dir} && {cmd}")];
                let envs = env::agent_env(agents::SHELL, None);
                drop(db);
                let home = dirs::home_dir().unwrap_or_default();
                self.sessions.spawn(id, &ssh, &args, &home, &envs, cols.max(20), rows.max(5), sink)?;
                self.note_started(id);
                return Ok(());
            }
            // A worktree lives in Corral's folder; the folder rule applies to its repo.
            guard::check(&db, &prof, chat.origin.as_deref().unwrap_or(&chat.cwd))?;
            let cwd = PathBuf::from(&chat.cwd);
            if !cwd.is_dir() {
                return Err(format!("Folder is gone: {}", chat.cwd));
            }
            (prof, chat, cwd)
        };
        // Resume only what exists; otherwise start this chat's own fresh session.
        let resume = resume && chat.has_conversation;
        let is_claude = agents::find(&prof.agent).map(|a| a.hooks == agents::Hooks::Claude).unwrap_or(false);
        let session = match (is_claude, resume, &chat.agent_session) {
            (true, true, Some(s)) => Some(s.clone()),
            (true, _, _) => Some(uuid::Uuid::new_v4().to_string()),
            _ => None,
        };
        let (program, mut args) = env::command_for(&prof.agent, resume, session.as_deref(), &self.hooks)?;
        let (lean_args, lean_mcp) = self.lean_launch(id, &prof.agent);
        args.extend(self.mcp_args_for(&prof, &cwd, lean_mcp.as_deref())?);
        args.extend(lean_args);
        if is_claude {
            let prefs = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).claude.clone();
            // This chat's own mode wins over the default in Settings.
            let mode = chat.mode.clone().map(|m| if m == "manual" { "default".to_string() } else { m }).unwrap_or(prefs.permission_mode.clone());
            if mode != "default" {
                args.extend(["--permission-mode".into(), mode]);
            }
            if let Some(m) = chat.agent_model.as_ref().filter(|m| valid_model(m)) {
                args.extend(["--model".into(), m.clone()]);
            }
            if prefs.trust_folders && setup_ok(prof.config_dir.as_deref(), &cwd, chat.origin.as_deref()) {
                trust_folder(prof.config_dir.as_deref(), &cwd);
            }
        }
        let cfg = prof.config_dir.as_ref().map(PathBuf::from);
        if let Some(d) = &cfg {
            let _ = std::fs::create_dir_all(d);
        }
        let mut envs = env::agent_env(&prof.agent, cfg.as_deref());
        envs.push(("CORRAL_CHAT".into(), id.into()));
        envs.push(("CORRAL_EVENTS".into(), self.hooks.events_for(id).to_string_lossy().into_owned()));
        envs.push(("CORRAL_USAGE".into(), self.hooks.usage_for(&prof.id).to_string_lossy().into_owned()));
        envs.extend(self.lean_env(id));
        if prof.agent != agents::SHELL {
            envs.push(("BROWSER".into(), self.hooks.open.to_string_lossy().into_owned()));
        }
        // Last, after "--" so no variadic flag (like --mcp-config) swallows it.
        if let (true, Some(p)) = (is_claude, prompt) {
            args.push("--".into());
            args.push(p.to_string());
        }
        self.sessions.spawn(id, &program, &args, &cwd, &envs, cols.max(20), rows.max(5), sink)?;
        self.note_started(id);
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(c) = db.chats.iter_mut().find(|c| c.id == id) {
            c.started_once = true;
            c.last_active = now();
            if !resume {
                c.has_conversation = false;
            }
            if session.is_some() {
                c.agent_session = session;
            }
        }
        let _ = self.store.save(&db);
        Ok(())
    }

    pub fn note_event(&self, chat_id: &str, kind: &str, message: &str) {
        if matches!(kind, "working" | "stop" | "notification" | "error") {
            self.events.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chat_id.into(), (kind.into(), message.into(), now()));
        }
    }

    pub fn last_event(&self, chat_id: &str) -> Option<(String, String)> {
        self.events.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat_id).map(|e| (e.0.clone(), e.1.clone()))
    }

    pub fn last_event_full(&self, chat_id: &str) -> Option<(String, String, u64)> {
        self.events.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat_id).cloned()
    }

    pub fn data_dir_path(&self) -> PathBuf {
        self.data_dir.clone()
    }

    /// The account a chat belongs to.
    pub fn chat_profile(&self, chat_id: &str) -> Option<Profile> {
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let c = db.chats.iter().find(|c| c.id == chat_id)?;
        db.profiles.iter().find(|p| p.id == c.profile_id).cloned()
    }

    /// Counts a finished turn for the stats on the home screen.
    pub fn record_turn(&self, chat_id: &str) {
        self.log_event(chat_id, "turn");
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(agent) = db
            .chats
            .iter()
            .find(|c| c.id == chat_id)
            .and_then(|c| db.profiles.iter().find(|p| p.id == c.profile_id))
            .map(|p| p.agent.clone())
        else {
            return;
        };
        let day = today();
        match db.turns.iter_mut().find(|t| t.day == day && t.agent == agent) {
            Some(t) => t.n += 1,
            None => db.turns.push(DayTurns { day, agent, n: 1 }),
        }
        db.turns.retain(|t| t.day + 60 > day);
        let _ = self.store.save(&db);
    }

    /// Called when a hook reports a prompt: from now on this chat can be resumed.
    pub fn mark_conversation(&self, id: &str) {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(c) = db.chats.iter_mut().find(|c| c.id == id && !c.has_conversation) {
            c.has_conversation = true;
            c.last_active = now();
            let _ = self.store.save(&db);
        }
    }

    pub fn write(&self, id: &str, data: &[u8]) -> Result<(), String> {
        self.sessions.write(id, data)
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        self.sessions.resize(id, cols, rows)
    }

    pub fn buffer(&self, id: &str) -> (Vec<u8>, u64) {
        self.sessions.buffer(id)
    }

    /// The kept output, where it ends, and which run it belongs to (0 = not running).
    pub fn attach(&self, id: &str) -> (Vec<u8>, u64, u64) {
        self.sessions.attach(id)
    }

    pub fn stop(&self, id: &str) {
        self.sessions.stop(id)
    }

    pub fn stop_all(&self) {
        self.sessions.stop_all();
        self.structured.stop_all();
        // A clean quit: nothing to restore next time.
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        db.was_running.clear();
        let _ = self.store.save(&db);
    }

    fn note_started(&self, id: &str) {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !db.was_running.iter().any(|x| x == id) {
            db.was_running.push(id.into());
            let _ = self.store.save(&db);
        }
    }

    /// A chat's process ended on its own (not a crash): forget it.
    pub fn note_exited(&self, id: &str) {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let n = db.was_running.len();
        db.was_running.retain(|x| x != id);
        if db.was_running.len() != n {
            let _ = self.store.save(&db);
        }
    }

    pub fn clear_restorable(&self) {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        db.was_running.clear();
        let _ = self.store.save(&db);
    }

    /// Drag to reorder: `ids` in their new order (chats, or accounts).
    pub fn reorder(&self, ids: &[String]) -> Result<(), String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for (i, id) in ids.iter().enumerate() {
            if let Some(c) = db.chats.iter_mut().find(|c| &c.id == id) {
                c.order = i as i64;
            } else if let Some(p) = db.profiles.iter_mut().find(|p| &p.id == id) {
                p.order = i as i64;
            }
        }
        self.store.save(&db)
    }

    // ---- structured chats (Claude over stream-json) -----------------------

    fn structured_path(&self, id: &str) -> PathBuf {
        self.data_dir.join("structured").join(format!("{}.jsonl", safe_id(id).unwrap_or("invalid")))
    }

    pub fn set_claude_prefs(&self, prefs: ClaudePrefs) -> Result<(), String> {
        if !["default", "acceptEdits", "auto", "bypassPermissions"].contains(&prefs.permission_mode.as_str()) {
            return Err("Unknown permission mode.".into());
        }
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        db.claude = prefs;
        self.store.save(&db)
    }

    /// Project folders with a name, parent, git badge and recent flag.
    pub fn folder_info(&self, profile_id: &str) -> Vec<FolderInfo> {
        // folder -> (newest activity, chat count) on this account
        let used: HashMap<String, (u64, u32)> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut m: HashMap<String, (u64, u32)> = HashMap::new();
            for c in db.chats.iter().filter(|c| c.profile_id == profile_id) {
                let k = guard::tilde(std::path::Path::new(c.origin.as_deref().unwrap_or(&c.cwd)));
                let e = m.entry(k).or_default();
                e.0 = e.0.max(c.last_active.max(c.created_at));
                e.1 += 1;
            }
            m
        };
        let mut list = self.suggest_folders(profile_id);
        for k in used.keys() {
            if !list.contains(k) {
                list.push(k.clone());
            }
        }
        let mut out: Vec<FolderInfo> = list
            .into_iter()
            .filter(|p| !p.contains("/.corral-worktrees/") && !p.contains("/worktrees/"))
            .map(|p| {
                let full = guard::expand(&p);
                let name = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone());
                let parent = std::path::Path::new(&p).parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
                let (last_used, chats) = used.get(&p).copied().unwrap_or_default();
                FolderInfo { git: full.join(".git").exists(), recent: chats > 0, name, parent, path: p, last_used, chats }
            })
            .collect();
        // Most recently used first, then git projects, then the rest by name.
        out.sort_by(|a, b| b.last_used.cmp(&a.last_used).then(b.git.cmp(&a.git)).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        out
    }

    /// All-time token history from Claude Code's own logs, per account, model,
    /// project and day. Local only; cached per file so repeat calls are quick.
    pub fn token_stats(&self) -> TokenStats {
        let profiles: Vec<Profile> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().filter(|p| p.agent == "claude").cloned().collect();
        let home = dirs::home_dir().unwrap_or_default();
        let mut roots: Vec<(PathBuf, String)> = Vec::new();
        for p in &profiles {
            let root = p.config_dir.as_ref().map(PathBuf::from).unwrap_or_else(|| home.join(".claude")).join("projects");
            if !roots.iter().any(|r| r.0 == root) {
                roots.push((root, p.name.clone()));
            }
        }
        let mut stats = TokenStats::default();
        let mut days: HashMap<String, u64> = HashMap::new();
        let mut models: HashMap<String, Tokens> = HashMap::new();
        let mut projects: HashMap<String, Tokens> = HashMap::new();
        let mut accounts: HashMap<String, Tokens> = HashMap::new();
        for (root, account) in roots {
            let Ok(dirs) = std::fs::read_dir(&root) else { continue };
            for d in dirs.flatten() {
                let dir = d.path();
                let project = project_name(&dir);
                let Ok(files) = std::fs::read_dir(&dir) else { continue };
                for f in files.flatten() {
                    let path = f.path();
                    if path.extension().map(|x| x != "jsonl").unwrap_or(true) {
                        continue;
                    }
                    let Ok(meta) = f.metadata() else { continue };
                    let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                    let cached = self.token_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&path).filter(|c| c.0 == meta.len() && c.1 == mtime).map(|c| c.2.clone());
                    let rows = match cached {
                        Some(r) => r,
                        None => {
                            let r = token_rows(&path, &project);
                            self.token_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(path.clone(), (meta.len(), mtime, r.clone()));
                            r
                        }
                    };
                    stats.files += 1;
                    for r in rows {
                        stats.messages += 1;
                        stats.total.add(&r.t);
                        *days.entry(r.day.clone()).or_default() += r.t.input + r.t.output + r.t.cache_write + r.t.cache_read;
                        models.entry(r.model.clone()).or_default().add(&r.t);
                        projects.entry(r.project.clone()).or_default().add(&r.t);
                        accounts.entry(account.clone()).or_default().add(&r.t);
                        if stats.first_day.as_ref().map(|f| r.day < *f && !r.day.is_empty()).unwrap_or(!r.day.is_empty()) {
                            stats.first_day = Some(r.day.clone());
                        }
                    }
                }
            }
        }
        let weight = |t: &Tokens| t.input + t.output + t.cache_write + t.cache_read;
        let sorted = |m: HashMap<String, Tokens>, n: usize| {
            let mut v: Vec<(String, Tokens)> = m.into_iter().collect();
            v.sort_by_key(|x| std::cmp::Reverse(weight(&x.1)));
            v.truncate(n);
            v
        };
        stats.by_model = sorted(models, 8);
        stats.by_project = sorted(projects, 8);
        stats.by_account = sorted(accounts, 8);
        let mut d: Vec<(String, u64)> = days.into_iter().filter(|x| !x.0.is_empty()).collect();
        d.sort();
        let keep = d.len().saturating_sub(30);
        stats.by_day = d.split_off(keep);
        stats
    }

    /// Switches a Claude chat between terminal and chat view. Same Claude session,
    /// so the conversation carries over; whatever was running in the old view stops.
    pub fn set_view(&self, id: &str, structured: bool) -> Result<(), String> {
        safe_id(id)?;
        self.sessions.stop(id);
        self.structured.stop(id);
        if structured {
            self.make_structured(id)?;
            self.bring_terminal_history(id);
            return Ok(());
        }
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let c = db.chats.iter_mut().find(|c| c.id == id).ok_or("Chat not found.")?;
        c.structured = false;
        self.store.save(&db)
    }

    /// Adds what was said in the terminal since the chat view was last used, from Claude's own log.
    fn bring_terminal_history(&self, id: &str) {
        let session = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == id).and_then(|c| c.agent_session.clone());
        let log = std::fs::read_to_string(self.hooks.stop_for(id))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v["transcript_path"].as_str().map(PathBuf::from));
        let (Some(session), Some(log)) = (session, log) else { return };
        // Only this chat's session, and only ever a Claude log.
        if log.extension().is_none_or(|x| x != "jsonl") || log.file_stem().is_none_or(|x| x != session.as_str()) {
            return;
        }
        let mine = self.structured_path(id);
        let seen = std::fs::metadata(&mine).and_then(|m| m.modified()).ok().map(chrono::DateTime::<chrono::Utc>::from);
        let Some(body) = replay::tail(&log, 8 * 1024 * 1024) else { return };
        let newer = |l: &&str| {
            let Some(seen) = seen else { return true };
            serde_json::from_str::<serde_json::Value>(l)
                .ok()
                .and_then(|v| chrono::DateTime::parse_from_rfc3339(v["timestamp"].as_str()?).ok())
                .is_some_and(|t| t > seen)
        };
        let lines: Vec<String> = body.lines().filter(newer).filter_map(structured::from_session_log).collect();
        // The last stretch is what matters, and it keeps the view quick.
        let lines = &lines[lines.len().saturating_sub(600)..];
        if !lines.is_empty() {
            structured::append(&mine, &lines.join("\n"));
        }
    }

    /// Turns a new, not-yet-started Claude chat into a structured one.
    pub fn make_structured(&self, id: &str) -> Result<(), String> {
        safe_id(id)?;
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let agent = {
            let c = db.chats.iter().find(|c| c.id == id).ok_or("Chat not found.")?;
            db.profiles.iter().find(|p| p.id == c.profile_id).map(|p| p.agent.clone()).unwrap_or_default()
        };
        if agent != "claude" {
            return Err("The structured view is for Claude Code chats.".into());
        }
        let default_mode = match db.claude.permission_mode.as_str() {
            "default" => "manual".to_string(),
            m => m.to_string(),
        };
        let c = db.chats.iter_mut().find(|c| c.id == id).unwrap();
        c.structured = true;
        c.mode.get_or_insert(default_mode);
        self.store.save(&db)
    }

    pub fn structured_history(&self, id: &str) -> Vec<String> {
        if safe_id(id).is_err() {
            return vec![];
        }
        // One cut character (a full disk, a power cut) must not hide the whole conversation.
        std::fs::read(self.structured_path(id)).map(|b| String::from_utf8_lossy(&b).lines().map(String::from).collect()).unwrap_or_default()
    }

    pub fn chat_is_structured(&self, id: &str) -> bool {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().any(|c| c.id == id && c.structured)
    }

    pub fn structured_running(&self) -> Vec<String> {
        self.structured.running()
    }

    pub fn structured_send(&self, id: &str, text: &str, sink: Sink) -> Result<(), String> {
        safe_id(id)?;
        let text = text.trim();
        if text.is_empty() {
            return Err("Nothing to send.".into());
        }
        self.turn_starting(id);
        if !self.structured.is_running(id) {
            let (prof, chat, cwd) = {
                let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let chat = db.chats.iter().find(|c| c.id == id).cloned().ok_or("Chat not found.")?;
                let prof = db.profiles.iter().find(|p| p.id == chat.profile_id).cloned().ok_or("Account not found.")?;
                if chat.archived {
                    return Err(ARCHIVED.into());
                }
                guard::check(&db, &prof, chat.origin.as_deref().unwrap_or(&chat.cwd))?;
                (prof, chat.clone(), PathBuf::from(&chat.cwd))
            };
            // Chat view has no trust question of its own: Claude would run the project's hooks unasked.
            if !setup_ok(prof.config_dir.as_deref(), &cwd, chat.origin.as_deref()) {
                return Err("This project comes with its own Claude setup, which can run commands. Switch this chat to the terminal and answer Claude's trust question once. Then chat view works.".into());
            }
            let resume = chat.has_conversation && chat.agent_session.is_some();
            let session = chat.agent_session.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            let program = env::which("claude").ok_or("Claude Code isn't installed.")?;
            let mode = chat.mode.clone().unwrap_or_else(|| "acceptEdits".into());
            if !structured::MODES.contains(&mode.as_str()) {
                return Err(format!("Unknown mode {mode}"));
            }
            let mut args: Vec<String> = [
                "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
                "--include-partial-messages",
                "--permission-prompt-tool", "stdio", "--permission-mode",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            args.push(mode);
            if let Some(m) = chat.agent_model.as_ref().filter(|m| valid_model(m)) {
                args.extend(["--model".into(), m.clone()]);
            }
            args.push("--settings".into());
            args.push(self.hooks.claude_settings.to_string_lossy().into_owned());
            args.push(if resume { "--resume".into() } else { "--session-id".into() });
            args.push(session.clone());
            let (lean_args, lean_mcp) = self.lean_launch(id, &prof.agent);
            args.extend(self.mcp_args_for(&prof, &cwd, lean_mcp.as_deref())?);
            args.extend(lean_args);
            let cfg = prof.config_dir.as_ref().map(PathBuf::from);
            let mut envs = env::agent_env(&prof.agent, cfg.as_deref());
            envs.extend(self.lean_env(id));
            envs.push(("CORRAL_CHAT".into(), id.into()));
            envs.push(("CORRAL_EVENTS".into(), self.hooks.events_for(id).to_string_lossy().into_owned()));
            envs.push(("BROWSER".into(), self.hooks.open.to_string_lossy().into_owned()));
            let started = self.structured.spawn(id, &program, &args, &cwd, &envs, self.structured_path(id), self.hooks.usage_for(&prof.id), sink.clone())?;
            // Sent from the Mac and the phone at once: only the call that started it knows its session.
            if started {
                let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Some(c) = db.chats.iter_mut().find(|c| c.id == id) {
                    c.agent_session = Some(session);
                    c.started_once = true;
                }
                let _ = self.store.save(&db);
            }
        }
        let mine = serde_json::json!({ "type": "corral_user", "text": text }).to_string();
        structured::append(&self.structured_path(id), &mine);
        sink(CoreEvent::Stream { id: id.into(), line: mine });
        self.structured.write(id, &structured::user_message(text))?;
        self.mark_conversation(id);
        sink(CoreEvent::Agent { id: id.into(), kind: "working".into(), message: String::new() });
        Ok(())
    }

    /// Answers a tool permission request from the structured view.
    /// `always`: Claude's own permission suggestions, applied so it stops asking.
    pub fn structured_answer(&self, id: &str, request_id: &str, allow: bool, input: serde_json::Value, always: Option<serde_json::Value>, sink: Sink) -> Result<(), String> {
        safe_id(id)?;
        let mut reply = structured::permission_reply(request_id, allow, &input);
        if let (true, Some(sugg)) = (allow, always) {
            reply["response"]["response"]["updatedPermissions"] = sugg;
        }
        self.structured.write(id, &reply)?;
        let note = serde_json::json!({ "type": "corral_answer", "request_id": request_id, "allow": allow }).to_string();
        structured::append(&self.structured_path(id), &note);
        sink(CoreEvent::Stream { id: id.into(), line: note });
        Ok(())
    }

    pub fn structured_stop(&self, id: &str) {
        self.structured.stop(id);
    }

    /// Changing the mode restarts Claude on its next message (it resumes the session).
    /// Sets a chat's model and/or permission mode. Structured chats restart on their next message;
    /// a running terminal chat picks up the model at once (the app sends `/model`), the mode on restart.
    pub fn set_chat_options(&self, id: &str, model: Option<String>, mode: Option<String>) -> Result<(), String> {
        safe_id(id)?;
        if let Some(m) = model.as_deref().filter(|m| !m.is_empty()) {
            if !valid_model(m) {
                return Err(format!("Unknown model {m}"));
            }
        }
        if let Some(m) = mode.as_deref() {
            if !structured::MODES.contains(&m) {
                return Err(format!("Unknown mode {m}"));
            }
        }
        let structured = {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = db.chats.iter_mut().find(|c| c.id == id).ok_or("Chat not found.")?;
            if let Some(m) = model { c.agent_model = if m.is_empty() { None } else { Some(m) }; }
            if let Some(m) = mode { c.mode = Some(m); }
            let s = c.structured;
            self.store.save(&db)?;
            s
        };
        if structured {
            self.structured.stop(id);
        }
        Ok(())
    }

    pub fn structured_set_mode(&self, id: &str, mode: &str) -> Result<(), String> {
        if !structured::MODES.contains(&mode) {
            return Err(format!("Unknown mode {mode}"));
        }
        self.structured.stop(id);
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let c = db.chats.iter_mut().find(|c| c.id == id).ok_or("Chat not found.")?;
        c.mode = Some(mode.into());
        self.store.save(&db)
    }

    /// Archives the chat. A worktree is removed only if it has no uncommitted
    /// changes (its branch is always kept); returns a note when it was kept.
    pub fn archive_chat(&self, id: &str) -> Result<Option<String>, String> {
        safe_id(id)?;
        self.sessions.stop(id);
        self.structured.stop(id);
        self.chat_cancel(id);
        // Mark archived first; run git without holding the lock.
        let wt = {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = db.chats.iter_mut().find(|c| c.id == id).ok_or("Chat not found.")?;
            c.archived = true;
            let wt = c.origin.clone().zip(c.branch.clone()).map(|(o, b)| (o, b, c.cwd.clone()));
            self.store.save(&db)?;
            wt.map(|(o, b, cwd)| { let shared = in_use(&db, id, &cwd); (o, b, cwd, shared) })
        };
        let _ = std::fs::remove_file(self.hooks.events_for(id));
        let _ = std::fs::remove_file(self.hooks.tool_for(id));
        Ok(wt.map(|(origin, branch, cwd, shared)| {
            if shared {
                return "Worktree kept: another chat is using it".into();
            }
            match worktree::remove(std::path::Path::new(&origin), std::path::Path::new(&cwd)) {
                Ok(()) => format!("Worktree removed · branch {branch} kept"),
                Err(e) => format!("Worktree kept at {} · {e}", guard::tilde(std::path::Path::new(&cwd))),
            }
        }))
    }

    /// Archived chats, newest first (Settings → Data lists them to restore).
    pub fn archived_chats(&self) -> Vec<Chat> {
        let mut v: Vec<Chat> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().filter(|c| c.archived).cloned().collect();
        v.sort_by_key(|c| std::cmp::Reverse(c.last_active));
        v
    }

    /// Brings an archived chat back. A worktree chat gets its worktree re-created
    /// on the branch archiving kept.
    pub fn restore_chat(&self, id: &str) -> Result<(), String> {
        safe_id(id)?;
        let wt = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = db.chats.iter().find(|c| c.id == id && c.archived).ok_or("Archived chat not found.")?;
            c.origin.clone().zip(c.branch.clone()).map(|(o, b)| (o, b, c.cwd.clone()))
        };
        if let Some((origin, branch, cwd)) = wt {
            worktree::reattach(std::path::Path::new(&origin), std::path::Path::new(&cwd), &branch)
                .map_err(|e| format!("Couldn't restore its worktree: {e}"))?;
        }
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let c = db.chats.iter_mut().find(|c| c.id == id).ok_or("Chat not found.")?;
        c.archived = false;
        c.last_active = now();
        self.store.save(&db)
    }

    // ---- MCP extensions -------------------------------------------------------

    /// Blood Browser is on this Mac, so Settings › Extensions can add it with one click.
    pub fn blood_browser_installed() -> bool {
        env::which(BLOOD_BROWSER).is_some()
    }

    /// Adds or updates a server. `secrets` are env values, stored in the Keychain.
    pub fn mcp_save(&self, mut s: McpServer, secrets: HashMap<String, String>) -> Result<McpServer, String> {
        s.name = s.name.trim().to_string();
        if s.name.is_empty() || !s.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("Name: letters, numbers, - and _ only.".into());
        }
        s.command = s.command.trim().to_string();
        s.url = s.url.map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
        match (&s.url, s.command.is_empty()) {
            (Some(u), _) if !safe_mcp_url(u) => {
                return Err("Remote servers need https:// (or a localhost address).".into())
            }
            (None, true) => return Err("Give a command (local) or a URL (remote).".into()),
            _ => {}
        }
        s.env_keys.retain(|k| !k.trim().is_empty());
        for k in &s.env_keys {
            if !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(format!("Env name {k:?}: letters, numbers and _ only."));
            }
        }
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if s.id.is_empty() {
            s.id = new_id();
        }
        if db.mcp.iter().any(|x| x.name == s.name && x.id != s.id) {
            return Err(format!("There's already a server called {}.", s.name));
        }
        for (k, v) in &secrets {
            if !v.is_empty() {
                models::key_set(&format!("mcp:{}:{k}", s.id), v)?;
            }
        }
        match db.mcp.iter_mut().find(|x| x.id == s.id) {
            Some(x) => *x = s.clone(),
            None => db.mcp.push(s.clone()),
        }
        self.store.save(&db)?;
        Ok(s)
    }

    pub fn mcp_delete(&self, id: &str) -> Result<(), String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(s) = db.mcp.iter().find(|x| x.id == id) {
            for k in &s.env_keys {
                let _ = models::key_delete(&format!("mcp:{}:{k}", s.id));
            }
        }
        db.mcp.retain(|x| x.id != id);
        self.store.save(&db)
    }

    pub fn mcp_toggle(&self, id: &str, profile_id: &str, on: bool) -> Result<(), String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let s = db.mcp.iter_mut().find(|x| x.id == id).ok_or("Server not found.")?;
        s.profiles.retain(|p| p != profile_id);
        if on {
            s.profiles.push(profile_id.to_string());
        }
        self.store.save(&db)
    }

    /// Launch args that hand this account's MCP servers to its agent, limited to `only`
    /// (server ids) when a lean chat picked its servers.
    fn mcp_args_for(&self, prof: &Profile, cwd: &std::path::Path, only: Option<&[String]>) -> Result<Vec<String>, String> {
        let servers: Vec<McpServer> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).mcp.iter().filter(|s| s.profiles.contains(&prof.id) && only.is_none_or(|o| o.contains(&s.id))).cloned().collect();
        if servers.is_empty() {
            return Ok(vec![]);
        }
        let env_of = |s: &McpServer| -> serde_json::Map<String, serde_json::Value> {
            s.env_keys
                .iter()
                .filter_map(|k| models::key_get(&format!("mcp:{}:{k}", s.id)).map(|v| (k.clone(), serde_json::Value::String(v))))
                .collect()
        };
        match prof.agent.as_str() {
            "claude" => {
                let mut map = serde_json::Map::new();
                for s in &servers {
                    let v = match &s.url {
                        Some(u) => serde_json::json!({ "type": "http", "url": u }),
                        None => serde_json::json!({ "command": s.command, "args": s.args, "env": env_of(s) }),
                    };
                    map.insert(s.name.clone(), v);
                }
                let dir = self.data_dir.join("mcp");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                store::private(&dir);
                let path = dir.join(format!("{}.json", safe_id(&prof.id)?));
                store::write_private(&path, &serde_json::json!({ "mcpServers": map }).to_string())?;
                let mut out = vec!["--mcp-config".into(), path.to_string_lossy().into_owned()];
                if servers.iter().any(|s| s.name == BLOOD_BROWSER) {
                    out.extend(["--append-system-prompt".into(), BLOOD_BROWSER_FIRST.into()]);
                }
                Ok(out)
            }
            "codex" => {
                // Codex takes TOML overrides. Env secrets would land in argv, so
                // servers that need them are skipped for Codex.
                let mut out = Vec::new();
                for s in servers.iter().filter(|s| s.url.is_none() && s.env_keys.is_empty()) {
                    out.push("-c".into());
                    out.push(format!("mcp_servers.{}.command={}", s.name, serde_json::to_string(&s.command).unwrap()));
                    out.push("-c".into());
                    out.push(format!("mcp_servers.{}.args={}", s.name, serde_json::to_string(&s.args).unwrap()));
                }
                // This would replace instructions of your own: the account's, or the project's.
                let home = prof.config_dir.as_ref().map(PathBuf::from).or_else(|| dirs::home_dir().map(|h| h.join(".codex")));
                let own = home.into_iter().chain(cwd.ancestors().map(|d| d.join(".codex"))).any(|d| std::fs::read_to_string(d.join("config.toml")).is_ok_and(|t| t.contains("developer_instructions")));
                if !own && servers.iter().any(|s| s.name == BLOOD_BROWSER) {
                    out.extend(["-c".into(), format!("developer_instructions={}", serde_json::to_string(BLOOD_BROWSER_FIRST).unwrap())]);
                }
                Ok(out)
            }
            _ => Ok(vec![]),
        }
    }

    /// Data page: permanently removes archived chats and their transcripts/logs.
    pub fn purge_archived(&self) -> Result<usize, String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let gone: Vec<Chat> = db.chats.iter().filter(|c| c.archived).cloned().collect();
        db.chats.retain(|c| !c.archived);
        self.store.save(&db)?;
        drop(db);
        gone.iter().for_each(|c| self.remove_chat_files(c));
        Ok(gone.len())
    }

    pub fn clear_stats(&self) -> Result<(), String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        db.turns.clear();
        self.store.save(&db)
    }

    pub fn data_dir(&self) -> String {
        self.data_dir.to_string_lossy().into_owned()
    }

    pub fn archived_count(&self) -> usize {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().filter(|c| c.archived).count()
    }

    // ---- review -------------------------------------------------------------

    /// The text of a Claude chat's last reply, from its Stop hook input:
    /// `last_assistant_message` when the CLI sends it, else the transcript's last assistant text.
    pub fn last_reply(&self, id: &str) -> Option<String> {
        let raw = std::fs::read_to_string(self.hooks.stop_for(id)).ok()?;
        let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
        if let Some(t) = v.get("last_assistant_message").and_then(|x| x.as_str()) {
            if !t.trim().is_empty() {
                return Some(t.to_string());
            }
        }
        let path = v.get("transcript_path")?.as_str()?;
        let body = replay::tail(std::path::Path::new(path), 8 * 1024 * 1024)?;
        for line in body.lines().rev() {
            let Ok(e) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            if e.get("type").and_then(|x| x.as_str()) != Some("assistant") {
                continue;
            }
            let text: Vec<&str> = e
                .pointer("/message/content")
                .and_then(|c| c.as_array())
                .map(|a| a.iter().filter(|b| b.get("type").and_then(|t| t.as_str()) == Some("text")).filter_map(|b| b.get("text")?.as_str()).collect())
                .unwrap_or_default();
            if !text.is_empty() {
                return Some(text.join("\n"));
            }
        }
        None
    }

    fn chat_dir(&self, id: &str) -> Result<(PathBuf, Chat), String> {
        safe_id(id)?;
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let chat = db.chats.iter().find(|c| c.id == id).cloned().ok_or("Chat not found.")?;
        Ok((PathBuf::from(&chat.cwd), chat))
    }

    pub fn chat_changes(&self, id: &str) -> Result<worktree::Changes, String> {
        let (dir, chat) = self.chat_dir(id)?;
        worktree::changes(&dir, chat.base.as_deref())
    }

    pub fn chat_commit(&self, id: &str, message: &str) -> Result<String, String> {
        let (dir, _) = self.chat_dir(id)?;
        let r = worktree::commit(&dir, message).map(|h| format!("Committed {h}"));
        if r.is_ok() {
            self.log_event(id, "commit");
        }
        r
    }

    pub fn chat_merge(&self, id: &str) -> Result<String, String> {
        let (dir, chat) = self.chat_dir(id)?;
        match (&chat.origin, &chat.branch, &chat.base) {
            (Some(o), Some(b), Some(base)) => {
                let root = std::path::Path::new(o);
                worktree::ready_to_merge(root, &dir, b, base)?;
                worktree::merge(root, b, base).inspect(|_| self.log_event(id, "merge"))
            }
            _ => Err("Only chats opened in their own worktree (⌥↵) can be merged.".into()),
        }
    }

    // ---- model chat -------------------------------------------------------

    fn transcript_path(&self, id: &str) -> PathBuf {
        // Callers validate with safe_id; keep a hard stop here too.
        let id = safe_id(id).unwrap_or("invalid");
        self.data_dir.join("transcripts").join(format!("{id}.json"))
    }

    pub fn chat_history(&self, id: &str) -> Vec<models::Msg> {
        if safe_id(id).is_err() {
            return vec![];
        }
        std::fs::read_to_string(self.transcript_path(id))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save_history(&self, id: &str, msgs: &[models::Msg]) -> Result<(), String> {
        let p = self.transcript_path(id);
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            store::private(dir);
        }
        store::write_safe(&p, &serde_json::to_string(msgs).map_err(|e| e.to_string())?)
    }

    /// Sends `text` and streams the reply on a background thread. Events:
    /// Agent{working} → Delta… → Agent{stop} (or Agent{error, message}).
    pub fn chat_send(&self, id: &str, text: &str, images: Vec<String>, sink: Sink) -> Result<(), String> {
        safe_id(id)?;
        let text = text.trim();
        if text.is_empty() && images.is_empty() {
            return Err("Nothing to send.".into());
        }
        models::check_images(&images)?;
        // No key: say so before saving the message, so nothing unsent lingers.
        let provider = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.chats
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| db.profiles.iter().find(|p| p.id == c.profile_id))
                .and_then(|p| p.provider.clone())
        };
        if let Some(p) = provider.as_deref().filter(|p| !matches!(*p, "ollama" | "custom")) {
            if !models::key_exists(p) {
                return Err(format!("Add your {} key in Settings → Models first.", models::label(p)));
            }
        }
        let (provider, model) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let chat = db.chats.iter().find(|c| c.id == id).ok_or("Chat not found.")?;
            let prof = db.profiles.iter().find(|p| p.id == chat.profile_id).ok_or("Account not found.")?;
            (
                prof.provider.clone().ok_or("This account has no provider.")?,
                chat.model.clone().ok_or("This chat has no model.")?,
            )
        };
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut streams = self.streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if streams.contains_key(id) {
                return Err("Still answering — stop it first.".into());
            }
            streams.insert(id.to_string(), cancel.clone());
        }
        let mut msgs: Vec<models::Msg> = match store::read_kept(&self.transcript_path(id)) {
            Ok(m) => m,
            Err(e) => {
                self.streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id);
                return Err(e);
            }
        };
        msgs.push(models::Msg { role: "user".into(), content: text.into(), images });
        if let Err(e) = self.save_history(id, &msgs) {
            self.streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id);
            return Err(e);
        }
        self.mark_conversation(id);
        let id = id.to_string();
        let streams = self.streams.clone();
        let path = self.transcript_path(&id);
        std::thread::spawn(move || {
            sink(CoreEvent::Agent { id: id.clone(), kind: "working".into(), message: String::new() });
            let mut so_far = String::new();
            let result = models::stream(&provider, &model, &msgs, &cancel, &mut |t| {
                so_far.push_str(t);
                sink(CoreEvent::Delta { id: id.clone(), text: t.to_string() })
            });
            let (kind, message, reply) = match result {
                Ok(r) => ("stop", String::new(), r),
                // The connection dropped halfway: keep what you were reading.
                Err(e) => ("error", e, so_far),
            };
            let mut streams = streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // Deleting the chat took it off this list: don't bring its text back.
            if !reply.is_empty() && streams.get(&id).is_some_and(|c| Arc::ptr_eq(c, &cancel)) {
                msgs.push(models::Msg { role: "assistant".into(), content: reply, images: vec![] });
                if let Ok(s) = serde_json::to_string(&msgs) {
                    let _ = store::write_safe(&path, &s);
                }
            }
            streams.remove(&id);
            drop(streams);
            sink(CoreEvent::Agent { id, kind: kind.into(), message });
        });
        Ok(())
    }

    pub fn chat_cancel(&self, id: &str) {
        if let Some(c) = self.streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(id) {
            c.store(true, Ordering::Relaxed);
        }
    }

    pub fn rename_chat(&self, id: &str, title: &str) -> Result<(), String> {
        let t = title.trim();
        if t.is_empty() {
            return Err("Name can't be empty.".into());
        }
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(c) = db.chats.iter_mut().find(|c| c.id == id) {
            c.title = t.into();
        }
        self.store.save(&db)
    }

    /// Where a new project folder goes: beside the project this account used last.
    pub fn new_folder_place(&self, profile_id: &str) -> Result<String, String> {
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let prof = db.profiles.iter().find(|p| p.id == profile_id).ok_or("Account not found.")?;
        let home = dirs::home_dir().ok_or("No home folder")?;
        let mut used: Vec<&Chat> = db.chats.iter().filter(|c| c.profile_id == prof.id).collect();
        used.sort_by_key(|c| std::cmp::Reverse(c.last_active));
        used.iter()
            .filter_map(|c| guard::expand(c.origin.as_deref().unwrap_or(&c.cwd)).parent().map(PathBuf::from))
            // A chat in the home folder would put it in /Users.
            .filter(|p| *p == home || !home.starts_with(p))
            // macOS clears temporary folders, so a project must not land there.
            .filter(|p| !is_temp(p))
            .chain(prof.allowed_folders.iter().map(|f| guard::expand(f)))
            .chain(std::iter::once(home.clone()))
            .find_map(|p| guard::check(&db, prof, &p.to_string_lossy()).ok())
            .map(|p| guard::tilde(&p))
            .ok_or_else(|| format!("{} has no folder to put a new project in.", prof.name))
    }

    /// Makes the folder for a new project in `parent` and returns its path.
    pub fn new_folder(&self, profile_id: &str, parent: &str, name: &str) -> Result<String, String> {
        let slug = folder_name(&clean_name(name)?)?;
        let parent = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let prof = db.profiles.iter().find(|p| p.id == profile_id).ok_or("Account not found.")?;
            guard::check(&db, prof, parent)?
        };
        let dir = parent.join(&slug);
        if let Err(e) = std::fs::create_dir(&dir) {
            // An empty one is fine: the chat may have failed to start the first time.
            let empty = std::fs::read_dir(&dir).map(|mut d| d.next().is_none()).unwrap_or(false);
            if !empty {
                return Err(if dir.exists() { format!("{} is already there. Pick another name.", guard::tilde(&dir)) } else { format!("Couldn't make {}: {e}", guard::tilde(&dir)) });
            }
        }
        Ok(dir.to_string_lossy().into_owned())
    }

    /// Project folders this account may open: its own folders' children, or the
    /// usual code roots, plus folders it used before.
    pub fn suggest_folders(&self, profile_id: &str) -> Vec<String> {
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(prof) = db.profiles.iter().find(|p| p.id == profile_id) else { return vec![] };
        let home = dirs::home_dir().unwrap_or_default();
        let roots: Vec<PathBuf> = if prof.allowed_folders.is_empty() {
            ["personal", "work", "code", "Developer", "projects", "src", "dev"]
                .iter()
                .map(|r| home.join(r))
                .collect()
        } else {
            prof.allowed_folders.iter().map(|f| guard::expand(f)).collect()
        };
        let mut out: Vec<PathBuf> = Vec::new();
        for c in db.chats.iter().filter(|c| c.profile_id == prof.id).rev() {
            out.push(PathBuf::from(&c.cwd));
        }
        for r in &roots {
            if !r.is_dir() {
                continue;
            }
            if !prof.allowed_folders.is_empty() {
                out.push(r.clone());
            }
            if let Ok(rd) = std::fs::read_dir(r) {
                let mut kids: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir() && !p.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(true))
                    .collect();
                kids.sort();
                out.extend(kids);
            }
        }
        let mut seen = Vec::new();
        for p in out {
            let s = p.to_string_lossy().into_owned();
            if !seen.contains(&s) && guard::check(&db, prof, &s).is_ok() {
                seen.push(s);
            }
        }
        seen.into_iter().map(|s| guard::tilde(std::path::Path::new(&s))).collect()
    }
}

fn is_temp(p: &std::path::Path) -> bool {
    ["/tmp", "/private/tmp", "/var/folders", "/private/var/folders"].iter().any(|t| p.starts_with(t))
}

/// A name you typed for a chat or project: one line, not empty, not endless.
fn clean_name(name: &str) -> Result<String, String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    match n.chars().count() {
        0 => Err("Name can't be empty.".into()),
        1..=80 => Ok(n),
        _ => Err("Keep the name under 80 characters.".into()),
    }
}

/// "My Idea!" -> "my-idea": safe as a folder in any shell, and never a path.
fn folder_name(name: &str) -> Result<String, String> {
    let s: String = name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { Err("Use at least one letter or number.".into()) } else { Ok(s) }
}

#[cfg(test)]
mod new_project_tests {
    use super::*;

    #[test]
    fn a_new_project_gets_its_name_and_folder() {
        let tmp = std::env::temp_dir().join(format!("corral-new-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let work = tmp.join("work");
        std::fs::create_dir_all(work.join("old")).unwrap();
        let core = Core::open(tmp.join("data")).unwrap();
        let mut p = core.snapshot().profiles[0].clone();
        p.allowed_folders = vec![work.to_string_lossy().into_owned()];
        core.update_profile(p.clone()).unwrap();
        let work = work.canonicalize().unwrap();
        let w = work.to_str().unwrap();

        // Used the top folder itself: its parent is off limits, so stay inside.
        core.create_chat(&p.id, w, false, None).unwrap();
        assert_eq!(guard::expand(&core.new_folder_place(&p.id).unwrap()), work);

        // A project in a temporary folder doesn't pull new ones in beside it.
        core.create_chat(&p.id, work.join("old").to_str().unwrap(), false, None).unwrap();
        p.allowed_folders = vec![];
        core.update_profile(p.clone()).unwrap();
        assert!(!is_temp(&guard::expand(&core.new_folder_place(&p.id).unwrap())));
        p.allowed_folders = vec![w.into()];
        core.update_profile(p.clone()).unwrap();

        let dir = core.new_folder(&p.id, w, " ../My  Idea! ").unwrap();
        assert_eq!(dir, work.join("my-idea").to_string_lossy());
        assert_eq!(core.new_folder(&p.id, w, "My idea").unwrap(), dir, "an empty one is reused");
        let c = core.create_chat_named(&p.id, &dir, false, None, Some(" My Idea! ")).unwrap();
        assert_eq!((c.title.as_str(), c.cwd.as_str()), ("My Idea!", dir.as_str()));
        assert_eq!(core.create_chat_named(&p.id, &dir, false, None, Some("My Idea!")).unwrap().title, "My Idea! 2");

        std::fs::write(work.join("old/a.txt"), "x").unwrap();
        assert!(core.new_folder(&p.id, w, "old").unwrap_err().contains("already there"));
        assert!(core.new_folder(&p.id, tmp.to_str().unwrap(), "out").is_err(), "outside its folders");
        assert!(core.new_folder(&p.id, w, "..").is_err());
        assert!(core.create_chat_named(&p.id, &dir, false, None, Some("  ")).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

/// Model names a chat may start with: Claude aliases or full ids, letters, digits, dots and dashes only.
pub fn valid_model(m: &str) -> bool {
    !m.is_empty() && m.len() <= 64 && !m.starts_with('-') && m.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '[' | ']' | '_'))
}

impl Core {
    /// Skills and plugins across every Claude account, with Corral's on/off choice.
    pub fn extensions(&self) -> Vec<extensions::Extension> {
        let roots: Vec<(String, PathBuf)> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let home = dirs::home_dir().unwrap_or_default().join(".claude");
            let mut r: Vec<(String, PathBuf)> = db.profiles.iter().filter(|p| p.agent == "claude").map(|p| (p.name.clone(), p.config_dir.as_ref().map(PathBuf::from).unwrap_or_else(|| home.clone()))).collect();
            if r.is_empty() { r.push(("Claude".into(), home)); }
            r
        };
        extensions::list(&roots, &extensions::load_off(&self.data_dir))
    }
    /// Turns one on or off for chats started from now on.
    pub fn set_extension(&self, kind: &str, name: &str, on: bool) -> Result<(), String> {
        // One at a time, from reading the list to writing the settings made from it.
        static ONE: Mutex<()> = Mutex::new(());
        let _g = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        extensions::set(&self.data_dir, kind, name, on)?;
        hooks::install(&self.data_dir).map(|_| ())
    }
}

#[cfg(test)]
mod steady_tests {
    use super::*;

    #[test]
    fn a_leftover_child_cannot_hold_up_a_check() {
        let t = std::time::Instant::now();
        // The command ends at once; what it started keeps the pipe open.
        let out = run_with_timeout(std::process::Command::new("/bin/sh").args(["-c", "echo hi; sleep 20 &"]), std::time::Duration::from_secs(10));
        assert_eq!(out.unwrap(), b"hi\n");
        assert!(t.elapsed().as_secs() < 6);
    }

    #[test]
    fn archived_chats_do_not_start() {
        let d = std::env::temp_dir().join(format!("corral-arch-{}", new_id()));
        let core = Core::open(d.clone()).unwrap();
        let shell = core.snapshot().profiles.iter().find(|p| p.agent == agents::SHELL).unwrap().id.clone();
        let c = core.create_chat(&shell, dirs::home_dir().unwrap().to_str().unwrap(), false, None).unwrap();
        core.archive_chat(&c.id).unwrap();
        assert_eq!(core.start_chat_with(&c.id, 80, 24, false, None, Arc::new(|_| {})), Err(ARCHIVED.into()));
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_servers_are_encrypted_or_local() {
        assert!(["https://x.dev/mcp", "http://localhost:3000/mcp", "http://127.0.0.1/", "http://[::1]:9/"].iter().all(|u| safe_mcp_url(u)));
        assert!(["http://localhost.evil.dev/", "http://127.0.0.1@evil.dev/", "http://x.dev", "ftp://localhost", "x"].iter().all(|u| !safe_mcp_url(u)));
    }

    #[test]
    fn mcp_servers_reach_only_their_accounts() {
        let dir = std::env::temp_dir().join(format!("corral-mcp-{}", std::process::id()));
        let core = Core::open(dir.clone()).unwrap();
        let claude = core
            .add_profile(NewProfile { name: "A".into(), group: "P".into(), agent: "claude".into(), color: String::new(), isolated: false, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None })
            .unwrap();
        let other = core
            .add_profile(NewProfile { name: "B".into(), group: "P".into(), agent: "claude".into(), color: String::new(), isolated: false, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None })
            .unwrap();
        assert!(core.mcp_save(McpServer { name: "bad name".into(), command: "x".into(), ..Default::default() }, HashMap::new()).is_err());
        assert!(core.mcp_save(McpServer { name: "r".into(), url: Some("http://evil.example".into()), ..Default::default() }, HashMap::new()).is_err());
        let s = core
            .mcp_save(McpServer { name: "files".into(), command: "npx".into(), args: vec!["-y".into(), "srv".into()], ..Default::default() }, HashMap::new())
            .unwrap();
        assert!(core.mcp_args_for(&claude, &dir, None).unwrap().is_empty(), "off by default");
        core.mcp_toggle(&s.id, &claude.id, true).unwrap();
        let args = core.mcp_args_for(&claude, &dir, None).unwrap();
        assert_eq!(args[0], "--mcp-config");
        let cfg = std::fs::read_to_string(&args[1]).unwrap();
        assert!(cfg.contains("\"files\"") && cfg.contains("\"npx\""));
        assert!(core.mcp_args_for(&other, &dir, None).unwrap().is_empty(), "other account untouched");
        assert!(!args.contains(&"--append-system-prompt".to_string()));
        // Blood Browser also tells the agent to use it before Chrome, only where it's on.
        let b = core.mcp_save(McpServer { name: BLOOD_BROWSER.into(), command: BLOOD_BROWSER.into(), ..Default::default() }, HashMap::new()).unwrap();
        assert_eq!(core.mcp_args_for(&claude, &dir, None).unwrap(), args);
        core.mcp_toggle(&b.id, &claude.id, true).unwrap();
        assert_eq!(core.mcp_args_for(&claude, &dir, None).unwrap()[2..], ["--append-system-prompt", BLOOD_BROWSER_FIRST]);
        assert_eq!(core.mcp_args_for(&claude, &dir, Some(&[s.id.clone()])).unwrap(), args, "a lean chat without it");
        assert!(BLOOD_BROWSER_FIRST.contains("make or change a web page or a game, test it"));
        // Codex gets the same words, unless its own settings already hold such instructions: these would replace them.
        let home = dir.join("codex");
        std::fs::create_dir_all(&home).unwrap();
        let mut codex = other.clone();
        (codex.agent, codex.config_dir) = ("codex".into(), Some(home.to_string_lossy().into_owned()));
        core.mcp_toggle(&b.id, &codex.id, true).unwrap();
        let says = || core.mcp_args_for(&codex, &dir.join("app"), None).unwrap().iter().any(|a| a.starts_with("developer_instructions=") && a.contains("not Chrome"));
        assert!(says());
        std::fs::write(home.join("config.toml"), "developer_instructions = \"mine\"\n").unwrap();
        assert!(!says());
        // A project's own settings count too.
        std::fs::remove_file(home.join("config.toml")).unwrap();
        assert!(says());
        std::fs::create_dir_all(dir.join(".codex")).unwrap();
        std::fs::write(dir.join(".codex/config.toml"), "developer_instructions = \"ours\"\n").unwrap();
        assert!(!says());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Work and Personal Claude accounts running at the same time: each process gets
    /// its own login folder and its own project, shell secrets never leak in, and
    /// neither account can open the other's folders.
    #[test]
    fn work_and_personal_accounts_run_side_by_side() {
        let dir = std::env::temp_dir().join(format!("corral-iso-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (work_dir, home_dir) = (dir.join("code/work/api"), dir.join("code/personal/app"));
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::create_dir_all(&home_dir).unwrap();
        let core = Core::open(dir.join("data")).unwrap();
        let acct = |name: &str, group: &str, folders: Vec<String>| {
            core.add_profile(NewProfile { name: name.into(), group: group.into(), agent: "claude".into(), color: String::new(), isolated: true, allowed_folders: folders, provider: None, url: None, host: None, remote_command: None }).unwrap()
        };
        let work = acct("Acme", "Work", vec![dir.join("code/work").to_string_lossy().into_owned()]);
        let personal = acct("Me", "Personal", vec![]);

        // Separate, private login folders inside Corral's data folder.
        let (wc, pc) = (work.config_dir.clone().unwrap(), personal.config_dir.clone().unwrap());
        assert_ne!(wc, pc);
        assert!(wc.starts_with(dir.join("data").to_str().unwrap()) && pc.starts_with(dir.join("data").to_str().unwrap()));

        // Folder walls, both ways.
        assert!(core.create_chat(&work.id, home_dir.to_str().unwrap(), false, None).is_err(), "work can't open personal code");
        assert!(core.create_chat(&personal.id, work_dir.to_str().unwrap(), false, None).is_err(), "personal can't open work code");
        let wchat = core.create_chat(&work.id, work_dir.to_str().unwrap(), false, None).unwrap();
        let pchat = core.create_chat(&personal.id, home_dir.to_str().unwrap(), false, None).unwrap();

        // Run both at once with each account's real environment and report what the process sees.
        std::env::set_var("ANTHROPIC_API_KEY", "sk-should-not-leak");
        let sink: Sink = Arc::new(|_| {});
        let probe = PathBuf::from("/bin/sh");
        let args = vec!["-c".to_string(), "echo \"CFG=$CLAUDE_CONFIG_DIR PWD=$(pwd -P) KEY=${ANTHROPIC_API_KEY:-none}\"; sleep 1".to_string()];
        for (chat, prof) in [(&wchat, &work), (&pchat, &personal)] {
            let envs = env::agent_env("claude", prof.config_dir.as_deref().map(std::path::Path::new));
            core.sessions.spawn(&chat.id, &probe, &args, std::path::Path::new(&chat.cwd), &envs, 80, 24, sink.clone()).unwrap();
        }
        assert_eq!(core.sessions.running().len(), 2, "both accounts running together");
        let seen = |id: &str| {
            let start = std::time::Instant::now();
            loop {
                let s = String::from_utf8_lossy(&core.buffer(id).0).into_owned();
                if s.contains("KEY=") || start.elapsed().as_secs() > 5 {
                    return s;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        };
        let (w, p) = (seen(&wchat.id), seen(&pchat.id));
        assert!(w.contains(&format!("CFG={wc}")) && p.contains(&format!("CFG={pc}")), "{w} / {p}");
        assert!(w.contains("/code/work/api") && p.contains("/code/personal/app"), "{w} / {p}");
        assert!(w.contains("KEY=none") && p.contains("KEY=none"), "shell secrets stay out");
        // Each account keeps its own usage file.
        assert_ne!(core.hooks.usage_for(&work.id), core.hooks.usage_for(&personal.id));
        core.sessions.stop(&wchat.id);
        core.sessions.stop(&pchat.id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_codex_rate_limits() {
        let log = r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":42.0,"window_minutes":300,"resets_at":1794700000},"secondary":{"used_percent":17.5,"window_minutes":10080,"resets_at":1795000000}}}}"#;
        let j: serde_json::Value = serde_json::from_str(&codex_usage_from(&format!("older\n{log}\n")).unwrap()).unwrap();
        assert_eq!(j["rate_limits"]["five_hour"]["used_percentage"], 42.0);
        assert_eq!(j["rate_limits"]["seven_day"]["used_percentage"], 17.5);
        assert_eq!(j["rate_limits"]["seven_day"]["resets_at"], 1795000000);
        assert!(codex_usage_from("no limits here").is_none());
    }

    #[test]
    fn parses_claude_usage_text() {
        let t = "You are currently using your subscription\n\nCurrent session: 33% used · resets Nov 14 at 11:50am (Europe/Helsinki)\nCurrent week (all models): 37% used · resets Nov 19 at 4pm (Europe/Helsinki)\nCurrent week (Fable): 9% used · resets Nov 19 at 4pm (Europe/Helsinki)";
        let v: serde_json::Value = serde_json::from_str(&parse_usage_text(t).unwrap()).unwrap();
        assert_eq!(v["rate_limits"]["five_hour"]["used_percentage"], 33.0);
        assert_eq!(v["rate_limits"]["five_hour"]["resets_text"], "Nov 14 at 11:50am");
        assert_eq!(v["rate_limits"]["seven_day"]["used_percentage"], 37.0);
        assert!(parse_usage_text("nothing useful").is_none());
    }

    #[test]
    fn strips_terminal_codes() {
        let raw = "\u{1b}[1;32mhello\u{1b}[0m world\r\n\u{1b}]0;title\u{7}done";
        assert_eq!(strip_ansi(raw), "hello world\ndone");
    }

    #[test]
    fn counts_tokens_once_per_message() {
        let dir = std::env::temp_dir().join(format!("corral-tok-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("s.jsonl");
        let line = |id: &str, out: u64| format!(r#"{{"type":"assistant","timestamp":"2026-11-14T10:00:00Z","message":{{"id":"{id}","model":"claude-opus-5-5","usage":{{"input_tokens":10,"output_tokens":{out},"cache_creation_input_tokens":5,"cache_read_input_tokens":100}}}}}}"#);
        std::fs::write(&f, format!("{}\n{}\n{}\n{{\"type\":\"user\"}}\n", line("a", 1), line("a", 7), line("b", 3))).unwrap();
        let rows = token_rows(&f, "app");
        assert_eq!(rows.len(), 2, "message a counted once");
        let out: u64 = rows.iter().map(|r| r.t.output).sum();
        assert_eq!(out, 10, "last chunk of a (7) + b (3)");
        assert_eq!(rows[0].day, "2026-11-14");
        assert_eq!(project_name(std::path::Path::new("/x/-Users-me-code-app")), "app");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trusting_a_folder_only_adds_the_flag() {
        let dir = std::env::temp_dir().join(format!("corral-trust-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".claude.json"), r#"{"oauthAccount":{"x":1},"projects":{"/a":{"allowedTools":["Bash"]}}}"#).unwrap();
        trust_folder(Some(dir.to_str().unwrap()), std::path::Path::new("/b"));
        trust_folder(Some(dir.to_str().unwrap()), std::path::Path::new("/a"));
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(".claude.json")).unwrap()).unwrap();
        assert_eq!(v["projects"]["/b"]["hasTrustDialogAccepted"], true);
        assert_eq!(v["projects"]["/a"]["hasTrustDialogAccepted"], true);
        assert_eq!(v["projects"]["/a"]["allowedTools"][0], "Bash", "existing settings kept");
        assert_eq!(v["oauthAccount"]["x"], 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Claude looks a folder up by its real path; a worktree's path can go through a link
    /// (a temporary folder on macOS, a home folder on another disk).
    #[test]
    fn trust_is_saved_under_the_real_path() {
        let top = std::env::temp_dir().join(format!("corral-link-{}", new_id()));
        std::fs::create_dir_all(top.join("real/tree")).unwrap();
        std::os::unix::fs::symlink(top.join("real"), top.join("link")).unwrap();
        std::fs::write(top.join(".claude.json"), "{}").unwrap();
        trust_folder(top.to_str(), &top.join("link/tree"));
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(top.join(".claude.json")).unwrap()).unwrap();
        let real = top.join("real/tree").canonicalize().unwrap();
        assert_eq!(v["projects"][real.to_str().unwrap()]["hasTrustDialogAccepted"], true, "{v}");
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn projects_with_their_own_settings_are_never_trusted_for_you() {
        let top = std::env::temp_dir().join(format!("corral-brings-{}", new_id()));
        let sub = top.join("repo/app");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(top.join("repo/.git")).unwrap();
        // Outside the repo: not this project's.
        std::fs::write(top.join(".mcp.json"), "{}").unwrap();
        assert!(!brings_settings(&sub));
        for f in [".claude/settings.json", ".claude/skills/x/SKILL.md", ".claude/agents/a.md", ".mcp.json"] {
            for d in [sub.clone(), top.join("repo")] {
                let p = d.join(f);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, "{}").unwrap();
                assert!(brings_settings(&sub), "{}", p.display());
                let _ = std::fs::remove_dir_all(d.join(".claude"));
                let _ = std::fs::remove_file(d.join(".mcp.json"));
            }
        }
        assert!(!brings_settings(&sub));
        // Trust you gave carries to a worktree only while its setup is the same.
        let (repo, tree, cfg) = (top.join("repo"), top.join("tree"), top.join("cfg"));
        for d in [&repo, &tree] {
            std::fs::create_dir_all(d.join(".claude")).unwrap();
            std::fs::write(d.join(".claude/settings.json"), "{}").unwrap();
        }
        std::fs::write(tree.join(".git"), "gitdir: x").unwrap();
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join(".claude.json"), "{}").unwrap();
        let (c, o) = (cfg.to_str(), repo.to_str());
        assert!(!setup_ok(c, &repo, None), "never asked");
        assert!(!setup_ok(c, &tree, o));
        trust_folder(c, &repo);
        assert!(setup_ok(c, &repo, None));
        assert!(setup_ok(c, &sub, None), "a folder inside the trusted repo");
        assert!(setup_ok(c, &tree, o));
        std::fs::write(tree.join(".claude/settings.json"), r#"{"hooks":{}}"#).unwrap();
        assert!(!setup_ok(c, &tree, o), "the branch changed the setup");
        let _ = std::fs::remove_dir_all(&top);
    }

    fn claude_account(core: &Core, name: &str, folders: Vec<String>) -> Profile {
        core.add_profile(NewProfile { name: name.into(), group: "T".into(), agent: "claude".into(), color: String::new(), isolated: true, allowed_folders: folders, provider: None, url: None, host: None, remote_command: None }).unwrap()
    }

    /// A handed-off chat shares the worktree: archiving the old chat leaves it alone, and deleting
    /// a chat for good takes everything private with it.
    #[test]
    fn handed_off_worktrees_stay_and_deleted_chats_leave_nothing() {
        let dir = std::env::temp_dir().join(format!("corral-hand-{}", new_id()));
        let repo = dir.join("code/app");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).output().unwrap().status.success(), "git {args:?}");
        git(&["init", "-q", "-b", "main"]);
        git(&["commit", "-q", "--allow-empty", "-m", "init"]);
        let core = Core::open(dir.join("data")).unwrap();
        // Only allowed in this repo: its worktree (in Corral's folder) still counts as that.
        let p = claude_account(&core, "A", vec![repo.to_string_lossy().into_owned()]);
        let old = core.create_chat(&p.id, repo.to_str().unwrap(), true, None).unwrap();
        // Not watching yet, so the summary itself can't be sent; the chat is there.
        assert!(core.handoff_chat(&old.id, None).is_err());
        let new = core.db.lock().unwrap().chats.last().cloned().unwrap();
        assert_ne!(new.id, old.id);
        assert_eq!((&new.cwd, &new.origin, &new.branch, &new.base), (&old.cwd, &old.origin, &old.branch, &old.base));

        let wt = PathBuf::from(&old.cwd);
        checkpoints::create(&wt, &old.id, "x").unwrap();
        checkpoints::create(&wt, &new.id, "x").unwrap();
        let refs = |id: &str| core.chat_checkpoints(id).unwrap().len();
        let paste = core.data_dir.join("pastes").join(&old.id);
        std::fs::create_dir_all(&paste).unwrap();
        std::fs::write(paste.join("p.png"), "x").unwrap();
        let notes = core.data_dir.join("notes").join(format!("{}.json", old.id));
        std::fs::create_dir_all(notes.parent().unwrap()).unwrap();
        for f in [notes.clone(), core.hooks.events_for(&old.id), core.hooks.tool_for(&old.id), core.hooks.stop_for(&old.id), core.hooks.stop_for(&new.id)] {
            std::fs::write(f, "x").unwrap();
        }

        assert!(core.delete_chat(&old.id).unwrap().unwrap().contains("another chat is using it"));
        assert!(wt.is_dir(), "the new chat still works there");
        let left: Vec<String> = std::fs::read_dir(&core.hooks.events).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(!left.iter().any(|f| f.starts_with(&old.id)), "{left:?}");
        assert!(core.hooks.stop_for(&new.id).exists() && !notes.exists() && !paste.exists());
        assert_eq!(refs(&new.id), 1);
        assert_eq!(checkpoints::list(&repo, &old.id).len(), 0);

        assert!(core.archive_chat(&new.id).unwrap().unwrap().contains("removed"));
        assert!(!wt.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn making_a_worktree_holds_nothing_up() {
        let dir = std::env::temp_dir().join(format!("corral-slowwt-{}", new_id()));
        let repo = dir.join("app");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).output().unwrap().status.success(), "git {args:?}");
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "init"]);
        // Stands in for a big repository: `git worktree add` runs this hook.
        let hook = repo.join(".git/hooks/post-checkout");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\nsleep 2\n").unwrap();
        std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let core = Core::open(dir.join("data")).unwrap();
        let p = claude_account(&core, "A", vec![]);
        std::thread::scope(|s| {
            let make = || core.create_chat(&p.id, repo.to_str().unwrap(), true, None).unwrap();
            let (a, b) = (s.spawn(make), s.spawn(make));
            std::thread::sleep(std::time::Duration::from_millis(700));
            assert_eq!(core.archived_count(), 0);
            assert!(!a.is_finished(), "answered while git was still at it");
            let (a, b) = (a.join().unwrap(), b.join().unwrap());
            assert!(a.title != b.title && a.cwd != b.cwd, "two at once still get their own names");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Switching a chat to the chat view shows what was said in the terminal, once, and only its own.
    #[test]
    fn chat_view_shows_the_terminal_conversation() {
        let dir = std::env::temp_dir().join(format!("corral-carry-{}", new_id()));
        let work = dir.join("proj");
        std::fs::create_dir_all(&work).unwrap();
        let core = Core::open(dir.join("data")).unwrap();
        let p = claude_account(&core, "A", vec![]);
        let c = core.create_chat(&p.id, work.to_str().unwrap(), false, None).unwrap();
        let log = dir.join("projects/x/sess-1.jsonl");
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        let say = |at: &str, kind: &str, content: serde_json::Value| serde_json::json!({ "type": kind, "timestamp": at, "message": { "content": content } }).to_string();
        let old = "2020-01-01T00:00:00Z";
        let first = [
            say(old, "user", "Fix the login".into()),
            say(old, "user", "<command-name>/clear</command-name>".into()),
            say(old, "assistant", serde_json::json!([{ "type": "thinking", "thinking": "hm" }])),
            say(old, "assistant", serde_json::json!([{ "type": "text", "text": "On it" }, { "type": "tool_use", "id": "t1", "name": "Bash", "input": { "command": "ls" } }])),
            say(old, "user", serde_json::json!([{ "type": "tool_result", "tool_use_id": "t1", "content": "x".repeat(20_000) }])),
            r#"{"type":"permission-mode"}"#.to_string(),
        ];
        std::fs::write(&log, first.join("\n") + "\n").unwrap();
        let stop = core.hooks.stop_for(&c.id);
        std::fs::create_dir_all(stop.parent().unwrap()).unwrap();
        std::fs::write(&stop, serde_json::json!({ "transcript_path": log }).to_string()).unwrap();

        core.db.lock().unwrap().chats.iter_mut().find(|x| x.id == c.id).unwrap().agent_session = Some("another".into());
        core.set_view(&c.id, true).unwrap();
        assert!(core.structured_history(&c.id).is_empty(), "never another session's words");

        core.db.lock().unwrap().chats.iter_mut().find(|x| x.id == c.id).unwrap().agent_session = Some("sess-1".into());
        core.set_view(&c.id, true).unwrap();
        let h = core.structured_history(&c.id);
        assert_eq!(h.len(), 3, "{h:?}");
        assert!(h[0].contains("corral_user") && h[0].contains("Fix the login"));
        assert!(h[2].len() < 7000, "long output is cut");

        // Back to the terminal and over again: nothing twice, only what's new.
        core.set_view(&c.id, false).unwrap();
        core.set_view(&c.id, true).unwrap();
        assert_eq!(core.structured_history(&c.id).len(), 3);
        structured::append(&log, &say("2999-01-01T00:00:00Z", "user", "One more thing".into()));
        core.set_view(&c.id, true).unwrap();
        let h = core.structured_history(&c.id);
        assert!(h.len() == 4 && h[3].contains("One more thing"), "{h:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Chat view: started from two places at once it keeps the session that really runs, and a
    /// finished turn is reported once (Claude's Stop hook says it too).
    #[test]
    fn chat_view_starts_once_and_counts_once() {
        let _bin = env::TEST_BIN_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("corral-once-{}", new_id()));
        let (bin, work) = (dir.join("bin"), dir.join("proj"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let fake = bin.join("claude");
        std::fs::write(&fake, r#"#!/bin/sh
case "$*" in *stream-json*) ;; *) exit 1 ;; esac
prev=""
for a in "$@"; do [ "$prev" = "--session-id" ] && echo "$a" >> sessions.txt; prev="$a"; done
while IFS= read -r line; do
  printf '%s\n' "$line" >> stdin.txt
  case "$line" in *finish*) printf 'stop\t\n' >> "$CORRAL_EVENTS"; echo '{"type":"result","subtype":"success"}' ;; esac
done
"#).unwrap();
        std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        *env::TEST_BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(bin.clone());

        let core = Arc::new(Core::open(dir.join("data")).unwrap());
        let p = claude_account(&core, "A", vec![]);
        let stops = Arc::new(Mutex::new(0));
        let count = stops.clone();
        let sink: Sink = Arc::new(move |e| {
            if matches!(&e, CoreEvent::Agent { kind, .. } if kind == "stop") {
                *count.lock().unwrap() += 1;
            }
        });
        core.watch(sink.clone());
        let c = core.create_chat(&p.id, work.to_str().unwrap(), false, None).unwrap();
        core.make_structured(&c.id).unwrap();
        std::thread::scope(|s| (0..6).for_each(|i| { let (core, c, sink) = (&core, &c, sink.clone()); s.spawn(move || core.structured_send(&c.id, &format!("hi {i}"), sink).unwrap()); }));
        let read = |f: &str| std::fs::read_to_string(work.join(f)).unwrap_or_default();
        let wait = |ok: &dyn Fn() -> bool| {
            let t = std::time::Instant::now();
            while !ok() {
                assert!(t.elapsed().as_secs() < 15, "{} / {}", read("sessions.txt"), read("stdin.txt"));
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        };
        wait(&|| read("stdin.txt").lines().count() == 7);
        assert!(read("stdin.txt").lines().next().unwrap().contains("initialize"), "the handshake goes first");
        assert_eq!(read("sessions.txt").trim(), core.chat_dir(&c.id).unwrap().1.agent_session.unwrap());

        core.structured_send(&c.id, "finish", sink).unwrap();
        wait(&|| *stops.lock().unwrap() > 0);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert_eq!(*stops.lock().unwrap(), 1);
        core.structured_stop(&c.id);
        *env::TEST_BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_cannot_escape_the_data_folder() {
        assert!(safe_id("a1b2c3d4e5f6").is_ok());
        assert!(safe_id("e179e0fe-3eab-48b5-897e-da3b5d27b11e").is_ok());
        for bad in ["", "../x", "a/b", "a.json", "..", "x y", &"a".repeat(65)] {
            assert!(safe_id(bad).is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn web_targets_are_https_only() {
        assert_eq!(web_target(Some("kimi"), None).unwrap().1.as_deref(), Some("https://www.kimi.com/"));
        assert_eq!(web_target(None, Some("https://chat.example.com")).unwrap().0.as_deref(), Some("custom"));
        assert!(web_target(None, Some("http://insecure.example.com")).is_err());
        assert!(web_target(None, Some("javascript:alert(1)")).is_err());
        assert!(web_target(Some("nope"), None).is_err());
        assert!(web_target(None, None).is_err());
    }
}
