//! Full-text search over every chat: Claude Code's session logs (JSONL under each
//! account's config dir) plus Corral's own records (chat names, model-chat
//! transcripts). The index lives in memory and grows incrementally: a log that
//! only got longer is read from where we stopped, an unchanged one is skipped.
//!
//! The same pass also notes per-session token use and the last test summary it
//! saw, which the project dashboards read.
use crate::{safe_id, Core, Tokens};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Longest text kept per message; enough for snippets, bounded memory.
const MAX_TEXT: usize = 4000;

#[derive(Clone, Debug)]
pub struct Doc {
    /// "user" | "assistant" | "tool"
    pub role: String,
    pub text: String,
    lower: String,
    /// ISO timestamp from the log, "" if none.
    pub ts: String,
    /// 1-based line in the log.
    pub line: u32,
}

impl Doc {
    pub fn new(role: &str, text: &str, ts: &str, line: u32) -> Self {
        let text = clip(text.trim(), MAX_TEXT);
        Doc { role: role.into(), lower: text.to_lowercase(), text, ts: ts.into(), line }
    }
}

/// Usage of one assistant message: (day, model, tokens).
pub type Usage = (String, String, Tokens);

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub ok: bool,
    pub summary: String,
    pub ts: String,
}

/// One indexed log file (one Claude session).
#[derive(Default)]
pub struct FileIdx {
    len: u64,
    /// Bytes consumed so far (always just after a newline).
    offset: u64,
    lines: u32,
    pub session: String,
    pub cwd: String,
    pub root: PathBuf,
    pub docs: Vec<Doc>,
    /// Keyed by message id so streamed partial rows count once.
    usage: HashMap<String, Usage>,
    pub test: Option<TestResult>,
    pub last_ts: String,
}

impl FileIdx {
    pub fn usage(&self) -> impl Iterator<Item = &Usage> {
        self.usage.values()
    }
}

#[derive(Default)]
pub struct Index {
    pub files: HashMap<PathBuf, FileIdx>,
}

impl Index {
    /// Brings one log up to date. Returns true if anything new was read.
    pub fn update(&mut self, path: &Path, root: &Path) -> bool {
        let Ok(meta) = std::fs::metadata(path) else {
            return self.files.remove(path).is_some();
        };
        let len = meta.len();
        let entry = self.files.entry(path.to_path_buf()).or_default();
        if len == entry.len {
            return false;
        }
        if len < entry.offset {
            // Rewritten or truncated: start over.
            *entry = FileIdx::default();
        }
        entry.root = root.to_path_buf();
        if entry.session.is_empty() {
            entry.session = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        }
        let Ok(mut f) = std::fs::File::open(path) else { return false };
        if f.seek(SeekFrom::Start(entry.offset)).is_err() {
            return false;
        }
        let mut buf = Vec::new();
        if f.take(len - entry.offset).read_to_end(&mut buf).is_err() {
            return false;
        }
        // Only whole lines; a half-written last line is read next time.
        let Some(end) = buf.iter().rposition(|&b| b == b'\n') else {
            entry.len = len;
            return false;
        };
        for raw in buf[..end].split(|&b| b == b'\n') {
            entry.lines += 1;
            let line = entry.lines;
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(raw) {
                ingest(entry, &v, line);
            }
        }
        entry.offset += end as u64 + 1;
        entry.len = len;
        true
    }

    /// Drops files that were not seen in the last scan.
    pub fn retain(&mut self, seen: &std::collections::HashSet<PathBuf>) {
        self.files.retain(|p, _| seen.contains(p));
    }
}

fn ingest(f: &mut FileIdx, v: &serde_json::Value, line: u32) {
    let ts = v["timestamp"].as_str().unwrap_or("");
    if !ts.is_empty() {
        f.last_ts = ts.to_string();
    }
    if f.cwd.is_empty() {
        if let Some(c) = v["cwd"].as_str() {
            f.cwd = c.to_string();
        }
    }
    let kind = v["type"].as_str().unwrap_or("");
    if kind != "user" && kind != "assistant" {
        return;
    }
    if v["isMeta"].as_bool() == Some(true) {
        return;
    }
    let m = &v["message"];
    if kind == "assistant" {
        let u = &m["usage"];
        let model = m["model"].as_str().unwrap_or("unknown");
        if u.is_object() && model != "<synthetic>" {
            let n = |k: &str| u[k].as_u64().unwrap_or(0);
            let t = Tokens { input: n("input_tokens"), output: n("output_tokens"), cache_write: n("cache_creation_input_tokens"), cache_read: n("cache_read_input_tokens") };
            let key = m["id"].as_str().map(String::from).unwrap_or_else(|| format!("line{line}"));
            f.usage.insert(key, (ts.chars().take(10).collect(), model.to_string(), t));
        }
    }
    match &m["content"] {
        serde_json::Value::String(s) => push(f, kind, s, ts, line),
        serde_json::Value::Array(parts) => {
            for p in parts {
                match p["type"].as_str() {
                    Some("text") => push(f, kind, p["text"].as_str().unwrap_or(""), ts, line),
                    Some("tool_use") => {
                        let input = &p["input"];
                        let what = input["command"].as_str().or(input["file_path"].as_str()).or(input["pattern"].as_str()).or(input["description"].as_str()).unwrap_or("");
                        if !what.is_empty() {
                            push(f, "tool", &format!("{}: {what}", p["name"].as_str().unwrap_or("tool")), ts, line);
                        }
                    }
                    Some("tool_result") => {
                        let text = match &p["content"] {
                            serde_json::Value::String(s) => s.clone(),
                            serde_json::Value::Array(a) => a.iter().filter_map(|x| x["text"].as_str()).collect::<Vec<_>>().join("\n"),
                            _ => String::new(),
                        };
                        if let Some((ok, summary)) = test_summary(&text) {
                            f.test = Some(TestResult { ok, summary, ts: ts.to_string() });
                        }
                        push(f, "tool", &text, ts, line);
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn push(f: &mut FileIdx, role: &str, text: &str, ts: &str, line: u32) {
    // Claude's own wrappers (command echoes, reminders) aren't what you'd search for.
    let t = text.trim();
    if t.is_empty() || t.starts_with("<command-") || t.starts_with("<local-command") || t.starts_with("<system-reminder>") {
        return;
    }
    f.docs.push(Doc::new(role, t, ts, line));
}

fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// Recognizes the summary line of common test runners in tool output.
/// Returns (passed, one-line summary).
pub fn test_summary(out: &str) -> Option<(bool, String)> {
    let mut found: Option<(bool, String)> = None;
    for line in out.lines() {
        let l = line.trim();
        let low = l.to_lowercase();
        // cargo: "test result: ok. 12 passed; 0 failed; ..."
        if let Some(rest) = low.strip_prefix("test result: ") {
            let ok = rest.starts_with("ok");
            found = Some(merge(found, ok, l));
            continue;
        }
        // jest/vitest: "Tests:  1 failed, 11 passed, 12 total" / "Tests  12 passed (12)"
        // pytest: "=== 3 passed, 1 failed in 0.1s ==="; bun: " 12 pass" + " 0 fail"
        let starts_tests = low.starts_with("tests:") || low.starts_with("tests ");
        let pytest = low.starts_with('=') && (low.contains(" passed") || low.contains(" failed")) && low.contains(" in ");
        if (starts_tests && (low.contains("passed") || low.contains("failed"))) || pytest {
            let ok = !has_nonzero(&low, "failed") && !has_nonzero(&low, "error");
            found = Some(merge(found, ok, l.trim_matches('=').trim()));
            continue;
        }
        if low.ends_with(" fail") {
            if let Some(n) = count_before(&low, " fail") {
                found = Some(merge(found, n == 0, l));
            }
        }
    }
    found
}

/// Several runs in one output (cargo per crate): a failure wins, summaries join.
fn merge(prev: Option<(bool, String)>, ok: bool, line: &str) -> (bool, String) {
    match prev {
        Some((pok, s)) if s.len() < 200 => (pok && ok, format!("{s} · {line}")),
        Some((pok, s)) => (pok && ok, s),
        None => (ok, line.to_string()),
    }
}

fn has_nonzero(low: &str, word: &str) -> bool {
    let mut rest = low;
    while let Some(i) = rest.find(word) {
        if let Some(n) = count_before(&rest[..i + word.len()], word) {
            if n > 0 {
                return true;
            }
        }
        rest = &rest[i + word.len()..];
    }
    false
}

/// The number right before the last `word` in `low`.
fn count_before(low: &str, word: &str) -> Option<u64> {
    let i = low.rfind(word)?;
    let digits: String = low[..i].trim_end().chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    digits.chars().rev().collect::<String>().parse().ok()
}

// ---- querying ---------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionHit {
    /// The Corral chat that owns this session, if any.
    pub chat_id: Option<String>,
    /// Claude session id (log file name); None for Corral-only records.
    pub session: Option<String>,
    pub profile_id: Option<String>,
    pub cwd: String,
    pub title: String,
    pub snippet: String,
    /// The matched message (clipped), for "open at this point".
    pub at: String,
    pub role: String,
    pub ts: String,
    pub line: u32,
    /// "claude" | "corral"
    pub source: String,
    /// More matches in the same session.
    pub more: u32,
}

/// Every word of the query must appear; matching is case-insensitive.
pub fn terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(|t| t.to_lowercase()).collect()
}

pub fn matches(doc_lower: &str, terms: &[String]) -> bool {
    !terms.is_empty() && terms.iter().all(|t| doc_lower.contains(t.as_str()))
}

/// ~140 chars around the first term, on one line.
pub fn snippet_around(text: &str, lower: &str, term: &str) -> String {
    let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some(i) = lower.find(term) else { return flat(&clip(text, 140)) };
    // Lowercasing can change byte lengths; map the position by chars.
    let ci = lower[..i].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let start = ci.saturating_sub(50).min(chars.len());
    let end = (ci + 90).min(chars.len());
    let mut s = flat(&chars[start..end].iter().collect::<String>());
    if start > 0 {
        s = format!("…{s}");
    }
    if end < chars.len() {
        s.push('…');
    }
    s
}

/// Best match per session (path, doc index, other matches), newest first.
pub fn query_index(idx: &Index, query: &str, limit: usize) -> Vec<(PathBuf, usize, u32)> {
    let ts = terms(query);
    if ts.iter().map(|t| t.chars().count()).sum::<usize>() < 2 {
        return vec![];
    }
    let mut out: Vec<(PathBuf, usize, u32, String)> = Vec::new();
    for (path, f) in &idx.files {
        let mut best: Option<usize> = None;
        let mut n = 0u32;
        for (i, d) in f.docs.iter().enumerate() {
            if matches(&d.lower, &ts) {
                n += 1;
                // Prefer your own words, then the latest.
                best = match best {
                    Some(b) if f.docs[b].role == "user" && d.role != "user" => Some(b),
                    _ => Some(i),
                };
            }
        }
        if let Some(b) = best {
            out.push((path.clone(), b, n - 1, f.docs[b].ts.clone()));
        }
    }
    out.sort_by(|a, b| b.3.cmp(&a.3));
    out.truncate(limit);
    out.into_iter().map(|(p, i, n, _)| (p, i, n)).collect()
}

// ---- Core glue --------------------------------------------------------------

fn index() -> &'static Mutex<Index> {
    static IDX: OnceLock<Mutex<Index>> = OnceLock::new();
    IDX.get_or_init(Default::default)
}

/// Claude config dirs' `projects` folders → the first account using each.
pub(crate) fn claude_roots(profiles: &[crate::Profile]) -> Vec<(PathBuf, String)> {
    let home = dirs::home_dir().unwrap_or_default();
    let mut roots: Vec<(PathBuf, String)> = Vec::new();
    for p in profiles.iter().filter(|p| p.agent == "claude") {
        let root = p.config_dir.as_ref().map(PathBuf::from).unwrap_or_else(|| home.join(".claude")).join("projects");
        if !roots.iter().any(|r| r.0 == root) {
            roots.push((root, p.id.clone()));
        }
    }
    roots
}

/// Walks every account's logs and updates the index. Cheap when nothing
/// changed: one stat per file.
pub fn refresh_roots(idx: &mut Index, roots: &[(PathBuf, String)]) {
    let mut seen = std::collections::HashSet::new();
    for (root, _) in roots {
        let Ok(dirs) = std::fs::read_dir(root) else { continue };
        for d in dirs.flatten() {
            let Ok(files) = std::fs::read_dir(d.path()) else { continue };
            for f in files.flatten() {
                let path = f.path();
                if path.extension().map(|x| x == "jsonl").unwrap_or(false) {
                    idx.update(&path, root);
                    seen.insert(path);
                }
            }
        }
    }
    idx.retain(&seen);
}

impl Core {
    fn search_refresh(&self) -> Vec<(PathBuf, String)> {
        let profiles = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.clone();
        let roots = claude_roots(&profiles);
        refresh_roots(&mut index().lock().unwrap_or_else(std::sync::PoisonError::into_inner), &roots);
        roots
    }

    /// Full-text search across every account's Claude sessions and Corral's own
    /// records. Each session appears once, at its best match.
    pub fn session_search(&self, query: &str, limit: usize) -> Vec<SessionHit> {
        let roots = self.search_refresh();
        let chats = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.clone();
        let by_session: HashMap<&str, &crate::Chat> = chats.iter().filter_map(|c| c.agent_session.as_deref().map(|s| (s, c))).collect();
        let ts = terms(query);
        let first = ts.first().cloned().unwrap_or_default();
        let mut hits = Vec::new();
        // Corral's own: chat names and model-chat transcripts.
        for c in chats.iter().filter(|c| !c.archived) {
            if matches(&c.title.to_lowercase(), &ts) {
                hits.push(SessionHit { chat_id: Some(c.id.clone()), session: c.agent_session.clone(), profile_id: Some(c.profile_id.clone()), cwd: c.cwd.clone(), title: c.title.clone(), snippet: String::new(), at: String::new(), role: "name".into(), ts: String::new(), line: 0, source: "corral".into(), more: 0 });
                continue;
            }
            if c.model.is_some() {
                let msgs = self.chat_history(&c.id);
                let found: Vec<&crate::models::Msg> = msgs.iter().filter(|m| matches(&m.content.to_lowercase(), &ts)).collect();
                if let Some(m) = found.last() {
                    hits.push(SessionHit { chat_id: Some(c.id.clone()), session: None, profile_id: Some(c.profile_id.clone()), cwd: c.cwd.clone(), title: c.title.clone(), snippet: snippet_around(&m.content, &m.content.to_lowercase(), &first), at: clip(&m.content, 200), role: m.role.clone(), ts: String::new(), line: 0, source: "corral".into(), more: found.len() as u32 - 1 });
                }
            }
        }
        let idx = index().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for (path, i, more) in query_index(&idx, query, limit) {
            let f = &idx.files[&path];
            let d = &f.docs[i];
            let chat = by_session.get(f.session.as_str());
            if chat.is_some_and(|c| hits.iter().any(|h| h.chat_id.as_deref() == Some(&c.id))) {
                continue;
            }
            let profile = chat.map(|c| c.profile_id.clone()).or_else(|| roots.iter().find(|r| r.0 == f.root).map(|r| r.1.clone()));
            let title = chat.map(|c| c.title.clone()).unwrap_or_else(|| session_title(f));
            hits.push(SessionHit {
                chat_id: chat.map(|c| c.id.clone()),
                session: Some(f.session.clone()),
                profile_id: profile,
                cwd: f.cwd.clone(),
                title,
                snippet: snippet_around(&d.text, &d.lower, &first),
                at: clip(&d.text, 200),
                role: d.role.clone(),
                ts: d.ts.clone(),
                line: d.line,
                source: "claude".into(),
                more,
            });
        }
        hits.truncate(limit);
        hits
    }

    /// Opens a search hit: the chat that owns the session, or a new chat that
    /// resumes it (same account, same folder).
    pub fn open_session(&self, profile_id: &str, session: &str, cwd: &str, title: &str) -> Result<String, String> {
        safe_id(session)?;
        {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(c) = db.chats.iter().find(|c| c.agent_session.as_deref() == Some(session)) {
                return Ok(c.id.clone());
            }
        }
        let chat = self.create_chat(profile_id, cwd, false, None)?;
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(c) = db.chats.iter_mut().find(|c| c.id == chat.id) {
            c.agent_session = Some(session.to_string());
            c.has_conversation = true;
            let t = clip(title.trim(), 48);
            if !t.is_empty() {
                c.title = t;
            }
        }
        self.store.save(&db)?;
        Ok(chat.id)
    }

    /// Runs `f` over the session index, refreshed first (project dashboards).
    pub fn with_sessions<R>(&self, f: impl FnOnce(&Index) -> R) -> R {
        self.search_refresh();
        let idx = index().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&idx)
    }
}

/// A session with no Corral chat is named after its first prompt.
fn session_title(f: &FileIdx) -> String {
    let first = f.docs.iter().find(|d| d.role == "user").map(|d| d.text.as_str()).unwrap_or("");
    let one = first.lines().next().unwrap_or("").trim();
    if one.is_empty() {
        Path::new(&f.cwd).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Claude session".into())
    } else {
        let t = clip(one, 60);
        if t.len() < one.len() { format!("{t}…") } else { t }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("corral-search-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(d.join("projects").join("-Users-me-app")).unwrap();
        d
    }

    fn line(kind: &str, content: serde_json::Value, ts: &str) -> String {
        serde_json::json!({ "type": kind, "cwd": "/Users/me/app", "timestamp": ts, "message": { "role": kind, "content": content } }).to_string() + "\n"
    }

    fn write(path: &Path, s: &str, append: bool) {
        let mut f = std::fs::OpenOptions::new().create(true).append(append).write(true).truncate(!append).open(path).unwrap();
        f.write_all(s.as_bytes()).unwrap();
    }

    #[test]
    fn indexes_and_finds_across_messages() {
        let d = tmp();
        let root = d.join("projects");
        let log = root.join("-Users-me-app").join("s1.jsonl");
        write(&log, &(line("user", "Make the server read its PORT from env".into(), "2026-11-01T10:00:00Z")
            + &line("assistant", serde_json::json!([{ "type": "text", "text": "I'll edit server.ts" }, { "type": "tool_use", "name": "Bash", "input": { "command": "npm test" } }]), "2026-11-01T10:00:05Z")), false);
        let mut idx = Index::default();
        refresh_roots(&mut idx, &[(root.clone(), "p1".into())]);
        let f = &idx.files[&log];
        assert_eq!(f.session, "s1");
        assert_eq!(f.cwd, "/Users/me/app");
        assert_eq!(f.docs.len(), 3);
        // All terms must match, any case.
        let r = query_index(&idx, "port ENV", 10);
        assert_eq!(r.len(), 1);
        assert_eq!(idx.files[&r[0].0].docs[r[0].1].role, "user");
        assert!(query_index(&idx, "port banana", 10).is_empty());
        // Tool calls are searchable.
        assert_eq!(query_index(&idx, "npm test", 10).len(), 1);
        // Too short a query finds nothing.
        assert!(query_index(&idx, "p", 10).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn incremental_reads_only_new_lines() {
        let d = tmp();
        let root = d.join("projects");
        let log = root.join("-Users-me-app").join("s2.jsonl");
        write(&log, &line("user", "first message alpha".into(), "2026-11-01T10:00:00Z"), false);
        let mut idx = Index::default();
        assert!(idx.update(&log, &root));
        // Unchanged: nothing read.
        assert!(!idx.update(&log, &root));
        // Half-written line: waits for the newline.
        write(&log, "{\"type\":\"user\",\"message\":{\"content\":\"beta", true);
        idx.update(&log, &root);
        assert_eq!(idx.files[&log].docs.len(), 1);
        write(&log, " gamma\"}}\n", true);
        assert!(idx.update(&log, &root));
        assert_eq!(idx.files[&log].docs.len(), 2);
        assert_eq!(query_index(&idx, "beta gamma", 5).len(), 1);
        // Rewritten shorter: starts over, no stale docs.
        write(&log, &line("user", "fresh".into(), "2026-11-02T00:00:00Z"), false);
        idx.update(&log, &root);
        assert_eq!(idx.files[&log].docs.len(), 1);
        assert!(query_index(&idx, "alpha", 5).is_empty());
        // Deleted files leave the index on the next scan.
        std::fs::remove_file(&log).unwrap();
        refresh_roots(&mut idx, &[(root, "p1".into())]);
        assert!(idx.files.is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn newest_session_first_and_one_hit_per_session() {
        let d = tmp();
        let root = d.join("projects");
        let dir = root.join("-Users-me-app");
        write(&dir.join("old.jsonl"), &line("user", "refactor the parser".into(), "2026-10-01T00:00:00Z"), false);
        write(&dir.join("new.jsonl"), &(line("user", "parser bug".into(), "2026-11-20T00:00:00Z") + &line("assistant", "fixed the parser".into(), "2026-11-20T00:01:00Z")), false);
        let mut idx = Index::default();
        refresh_roots(&mut idx, &[(root, "p1".into())]);
        let r = query_index(&idx, "parser", 10);
        assert_eq!(r.len(), 2);
        assert_eq!(idx.files[&r[0].0].session, "new");
        // Your own words win over the reply; the other match is counted.
        assert_eq!(idx.files[&r[0].0].docs[r[0].1].role, "user");
        assert_eq!(r[0].2, 1);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn usage_counts_once_per_message_and_tests_are_noticed() {
        let d = tmp();
        let root = d.join("projects");
        let log = root.join("-Users-me-app").join("s3.jsonl");
        let a = |out: u64| serde_json::json!({ "type": "assistant", "timestamp": "2026-11-28T09:00:00Z", "message": { "id": "m1", "model": "claude-opus-5-5", "content": [], "usage": { "input_tokens": 10, "output_tokens": out } } }).to_string() + "\n";
        let result = serde_json::json!({ "type": "user", "timestamp": "2026-11-28T09:01:00Z", "message": { "content": [{ "type": "tool_result", "content": "running 3 tests\ntest result: FAILED. 2 passed; 1 failed; 0 ignored" }] } }).to_string() + "\n";
        write(&log, &(a(5) + &a(50) + &result), false);
        let mut idx = Index::default();
        idx.update(&log, &root);
        let f = &idx.files[&log];
        let u: Vec<_> = f.usage().collect();
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].2.output, 50);
        assert_eq!(u[0].0, "2026-11-28");
        let t = f.test.clone().unwrap();
        assert!(!t.ok);
        assert!(t.summary.contains("2 passed"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn test_summaries() {
        assert_eq!(test_summary("test result: ok. 12 passed; 0 failed").map(|x| x.0), Some(true));
        assert_eq!(test_summary("Tests:       1 failed, 11 passed, 12 total").map(|x| x.0), Some(false));
        assert_eq!(test_summary("Tests  12 passed (12)").map(|x| x.0), Some(true));
        assert_eq!(test_summary("===== 3 passed in 0.12s =====").map(|x| x.0), Some(true));
        assert_eq!(test_summary("==== 1 failed, 3 passed in 0.5s ====").map(|x| x.0), Some(false));
        assert_eq!(test_summary(" 12 pass\n 0 fail\nRan 12 tests").map(|x| x.0), Some(true));
        assert_eq!(test_summary(" 11 pass\n 1 fail").map(|x| x.0), Some(false));
        assert_eq!(test_summary("just some output"), None);
        // Several crates: any failure fails the whole run.
        assert_eq!(test_summary("test result: ok. 3 passed\ntest result: FAILED. 1 passed; 1 failed").map(|x| x.0), Some(false));
    }

    #[test]
    fn snippets_center_on_the_match() {
        let text = format!("{} needle {}", "a ".repeat(100), "b ".repeat(100));
        let s = snippet_around(&text, &text.to_lowercase(), "needle");
        assert!(s.contains("needle"));
        assert!(s.starts_with('…') && s.ends_with('…'));
        assert!(s.chars().count() < 160);
        // Non-ASCII stays on char boundaries.
        let t = "ünïcødé ".repeat(40) + "Zielwort";
        assert!(snippet_around(&t, &t.to_lowercase(), "zielwort").contains("Zielwort"));
    }
}
