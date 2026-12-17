//! Session replay: a Claude chat's log as a timeline of prompts, replies, tool
//! calls and results. The log is streamed line by line and every text is capped,
//! so a huge session can't blow up memory or the UI.

use crate::{safe_id, Core, Tokens};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

/// Longest text kept per step.
const MAX_TEXT: usize = 6000;
/// Longest edit side (old or new) kept.
const MAX_EDIT: usize = 40_000;
/// Lines longer than this are skipped unparsed (giant tool results).
const MAX_LINE: usize = 8 * 1024 * 1024;
const MAX_STEPS: usize = 10_000;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEdit {
    pub path: String,
    pub old: String,
    pub new: String,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// ms since the epoch, 0 when the line had no timestamp.
    pub at: u64,
    /// "user", "assistant", "thinking", "tool" or "result".
    pub kind: String,
    pub text: String,
    pub tool: Option<String>,
    /// For a result: bytes of output, and whether it was an error.
    pub size: Option<u64>,
    pub error: bool,
    /// On the first step of each assistant message: its token use.
    pub tokens: Option<Tokens>,
    pub model: Option<String>,
    /// File edits made by this tool call (Edit, MultiEdit, Write).
    pub edits: Vec<FileEdit>,
}

#[derive(Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replay {
    pub steps: Vec<Step>,
    pub truncated: bool,
    pub skipped_lines: usize,
    pub total: Tokens,
}

fn cap(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.to_string();
    }
    let mut end = n;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… [{} more bytes]", &s[..end], s.len() - end)
}

fn ts(v: &serde_json::Value) -> u64 {
    v["timestamp"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|d| d.timestamp_millis().max(0) as u64).unwrap_or(0)
}

/// One line summary of a tool's input.
pub(crate) fn tool_summary(name: &str, input: &serde_json::Value) -> String {
    let s = |k: &str| input[k].as_str().map(String::from);
    let pick = match name {
        "Bash" => s("command"),
        "Read" | "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => s("file_path").or(s("notebook_path")),
        "Grep" | "Glob" => s("pattern"),
        "WebFetch" => s("url"),
        "WebSearch" => s("query"),
        "Task" | "Agent" => s("description"),
        _ => None,
    };
    let text = pick.unwrap_or_else(|| input.to_string());
    cap(text.lines().next().unwrap_or(""), 300)
}

fn tool_edits(name: &str, input: &serde_json::Value) -> Vec<FileEdit> {
    let path = input["file_path"].as_str().unwrap_or("").to_string();
    let e = |o: &serde_json::Value, n: &serde_json::Value| FileEdit { path: path.clone(), old: cap(o.as_str().unwrap_or(""), MAX_EDIT), new: cap(n.as_str().unwrap_or(""), MAX_EDIT) };
    match name {
        "Edit" => vec![e(&input["old_string"], &input["new_string"])],
        "Write" => vec![e(&serde_json::Value::Null, &input["content"])],
        "MultiEdit" => input["edits"].as_array().into_iter().flatten().map(|x| e(&x["old_string"], &x["new_string"])).collect(),
        _ => vec![],
    }
}

fn result_text(c: &serde_json::Value) -> String {
    match c {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(a) => a.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// Parses a Claude log from any reader, line by line.
pub fn parse<R: Read>(r: R) -> Replay {
    let mut out = Replay::default();
    let mut reader = BufReader::new(r);
    let mut buf = Vec::new();
    // Assistant messages stream as several lines sharing an id; tokens are counted once.
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut tool_names: HashMap<String, String> = HashMap::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if buf.len() > MAX_LINE {
            out.skipped_lines += 1;
            continue;
        }
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf) else { continue };
        if out.steps.len() >= MAX_STEPS {
            out.truncated = true;
            break;
        }
        let at = ts(&v);
        let m = &v["message"];
        match v["type"].as_str() {
            Some("user") => {
                if v["isMeta"].as_bool().unwrap_or(false) {
                    continue;
                }
                match &m["content"] {
                    serde_json::Value::String(s) => out.steps.push(Step { at, kind: "user".into(), text: cap(s, MAX_TEXT), ..Default::default() }),
                    serde_json::Value::Array(blocks) => {
                        for b in blocks {
                            match b["type"].as_str() {
                                Some("text") => out.steps.push(Step { at, kind: "user".into(), text: cap(b["text"].as_str().unwrap_or(""), MAX_TEXT), ..Default::default() }),
                                Some("tool_result") => {
                                    let t = result_text(&b["content"]);
                                    let tool = b["tool_use_id"].as_str().and_then(|id| tool_names.get(id)).cloned();
                                    out.steps.push(Step { at, kind: "result".into(), size: Some(t.len() as u64), error: b["is_error"].as_bool().unwrap_or(false), text: cap(&t, 1200), tool, ..Default::default() });
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
            Some("assistant") => {
                let model = m["model"].as_str().filter(|x| *x != "<synthetic>").map(String::from);
                let u = &m["usage"];
                let n = |k: &str| u[k].as_u64().unwrap_or(0);
                let tokens = u.is_object().then(|| Tokens { input: n("input_tokens"), output: n("output_tokens"), cache_write: n("cache_creation_input_tokens"), cache_read: n("cache_read_input_tokens") });
                let first_step = out.steps.len();
                for b in m["content"].as_array().into_iter().flatten() {
                    match b["type"].as_str() {
                        Some("text") => {
                            let t = b["text"].as_str().unwrap_or("");
                            if !t.trim().is_empty() {
                                out.steps.push(Step { at, kind: "assistant".into(), text: cap(t, MAX_TEXT), ..Default::default() });
                            }
                        }
                        Some("thinking") => {
                            let t = b["thinking"].as_str().unwrap_or("");
                            if !t.trim().is_empty() {
                                out.steps.push(Step { at, kind: "thinking".into(), text: cap(t, MAX_TEXT), ..Default::default() });
                            }
                        }
                        Some("tool_use") => {
                            let name = b["name"].as_str().unwrap_or("tool").to_string();
                            if let Some(id) = b["id"].as_str() {
                                tool_names.insert(id.to_string(), name.clone());
                            }
                            out.steps.push(Step { at, kind: "tool".into(), text: tool_summary(&name, &b["input"]), edits: tool_edits(&name, &b["input"]), tool: Some(name), ..Default::default() });
                        }
                        _ => {}
                    }
                }
                let Some(tok) = tokens else { continue };
                match m["id"].as_str() {
                    // A later line of the same message: its usage is the final one.
                    Some(id) if seen.contains_key(id) => {
                        let i = seen[id];
                        if let Some(s) = out.steps.get_mut(i) {
                            s.tokens = Some(tok);
                        }
                    }
                    id => {
                        if first_step < out.steps.len() {
                            if let Some(id) = id {
                                seen.insert(id.to_string(), first_step);
                            }
                            out.steps[first_step].tokens = Some(tok);
                            out.steps[first_step].model = model;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    for s in &out.steps {
        if let Some(t) = &s.tokens {
            out.total.add(t);
        }
    }
    out
}

fn claude_root(p: &crate::Profile) -> PathBuf {
    p.config_dir.as_ref().map(PathBuf::from).unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".claude"))
}

fn find_log(p: &crate::Profile, session: &str) -> Option<PathBuf> {
    safe_id(session).ok()?;
    std::fs::read_dir(claude_root(p).join("projects")).ok()?.flatten().map(|d| d.path().join(format!("{session}.jsonl"))).find(|f| f.is_file())
}

pub fn read(path: &Path) -> Result<Replay, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    Ok(parse(f))
}

impl Core {
    pub fn chat_replay(&self, id: &str) -> Result<Replay, String> {
        safe_id(id)?;
        let (chat, prof) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = db.chats.iter().find(|c| c.id == id).cloned().ok_or("Chat not found.")?;
            let p = db.profiles.iter().find(|p| p.id == c.profile_id).cloned().ok_or("Account not found.")?;
            (c, p)
        };
        if prof.agent != "claude" {
            return Err("Replay works with Claude chats.".into());
        }
        let session = chat.agent_session.filter(|_| chat.has_conversation).ok_or("This chat has no conversation yet.")?;
        let path = find_log(&prof, &session).ok_or("Couldn't find this chat's conversation log.")?;
        read(&path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = r#"{"type":"user","timestamp":"2026-11-27T10:00:00.000Z","message":{"role":"user","content":"fix the bug"}}
{"type":"user","isMeta":true,"message":{"content":"<meta>"}}
{"type":"assistant","timestamp":"2026-11-27T10:00:02.000Z","message":{"id":"m1","model":"claude-opus-5-5","content":[{"type":"text","text":"Looking."}],"usage":{"input_tokens":10,"output_tokens":1}}}
{"type":"assistant","timestamp":"2026-11-27T10:00:03.000Z","message":{"id":"m1","model":"claude-opus-5-5","content":[{"type":"tool_use","id":"t1","name":"Edit","input":{"file_path":"src/a.rs","old_string":"a","new_string":"b"}}],"usage":{"input_tokens":10,"output_tokens":40}}}
{"type":"user","timestamp":"2026-11-27T10:00:04.000Z","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"ok done"}]}}
not json
{"type":"assistant","timestamp":"2026-11-27T10:00:05.000Z","message":{"id":"m2","model":"claude-opus-5-5","content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"cargo test\n--all"}}],"usage":{"input_tokens":5,"output_tokens":2}}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t2","is_error":true,"content":[{"type":"text","text":"boom"}]}]}}
"#;

    #[test]
    fn builds_a_timeline_from_a_log() {
        let r = parse(LOG.as_bytes());
        let kinds: Vec<&str> = r.steps.iter().map(|s| s.kind.as_str()).collect();
        assert_eq!(kinds, ["user", "assistant", "tool", "result", "tool", "result"]);
        assert_eq!(r.steps[0].at, 1795773600000);
        // m1's usage is counted once, with its final numbers, on its first step.
        assert_eq!(r.steps[1].tokens.as_ref().unwrap().output, 40);
        assert!(r.steps[2].tokens.is_none());
        assert_eq!(r.total.output, 42);
        assert_eq!(r.steps[2].edits, vec![FileEdit { path: "src/a.rs".into(), old: "a".into(), new: "b".into() }]);
        assert_eq!(r.steps[3].size, Some(7));
        assert_eq!(r.steps[3].tool.as_deref(), Some("Edit"));
        assert_eq!(r.steps[4].text, "cargo test");
        assert!(r.steps[5].error);
    }

    #[test]
    fn caps_huge_output() {
        let big = "x".repeat(50_000);
        let line = format!(r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"z","content":"{big}"}}]}}}}"#);
        let r = parse(line.as_bytes());
        assert_eq!(r.steps[0].size, Some(50_000));
        assert!(r.steps[0].text.len() < 1300);
    }
}

/// One step of the agent's own plan (Claude Code's TodoWrite list).
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct Todo {
    pub content: String,
    /// pending | in_progress | completed
    pub status: String,
    #[serde(rename = "activeForm")]
    pub active_form: String,
}

/// The newest TodoWrite list in a transcript (Claude's log or a structured chat's stream).
pub fn last_todos(text: &str) -> Vec<Todo> {
    for line in text.lines().rev() {
        if !line.contains("TodoWrite") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let Some(content) = v.pointer("/message/content").and_then(|c| c.as_array()) else { continue };
        for part in content.iter().rev() {
            if part.get("type").and_then(|t| t.as_str()) == Some("tool_use") && part.get("name").and_then(|n| n.as_str()) == Some("TodoWrite") {
                let todos = part.pointer("/input/todos").and_then(|t| t.as_array()).cloned().unwrap_or_default();
                return todos
                    .iter()
                    .map(|t| Todo {
                        content: t.get("content").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                        status: t.get("status").and_then(|x| x.as_str()).unwrap_or("pending").to_string(),
                        active_form: t.get("activeForm").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    })
                    .filter(|t| !t.content.is_empty())
                    .collect();
            }
        }
    }
    vec![]
}

type TodoCache = std::collections::HashMap<PathBuf, (std::time::SystemTime, Vec<Todo>)>;
static TODO_CACHE: std::sync::Mutex<Option<TodoCache>> = std::sync::Mutex::new(None);

impl Core {
    /// The agent's current plan for a chat, newest TodoWrite wins. Empty when it hasn't made one.
    pub fn chat_todos(&self, id: &str) -> Vec<Todo> {
        if safe_id(id).is_err() {
            return vec![];
        }
        let (chat, prof) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(c) = db.chats.iter().find(|c| c.id == id).cloned() else { return vec![] };
            let Some(p) = db.profiles.iter().find(|p| p.id == c.profile_id).cloned() else { return vec![] };
            (c, p)
        };
        if prof.agent != "claude" {
            return vec![];
        }
        let structured = self.data_dir.join("structured").join(format!("{id}.jsonl"));
        let path = if structured.is_file() { Some(structured) } else { chat.agent_session.as_deref().and_then(|s| find_log(&prof, s)) };
        let Some(path) = path else { return vec![] };
        let Ok(mtime) = std::fs::metadata(&path).and_then(|m| m.modified()) else { return vec![] };
        let mut cache = TODO_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let map = cache.get_or_insert_with(Default::default);
        if let Some((t, todos)) = map.get(&path) {
            if *t == mtime {
                return todos.clone();
            }
        }
        let todos = std::fs::read_to_string(&path).map(|t| last_todos(&t)).unwrap_or_default();
        map.insert(path, (mtime, todos.clone()));
        todos
    }
}

#[cfg(test)]
mod todo_tests {
    use super::*;
    #[test]
    fn newest_todowrite_wins() {
        let a = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"TodoWrite","input":{"todos":[{"content":"Old","status":"pending","activeForm":"Doing old"}]}}]}}"#;
        let b = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"ok"},{"type":"tool_use","name":"TodoWrite","input":{"todos":[{"content":"Read code","status":"completed","activeForm":"Reading code"},{"content":"Fix bug","status":"in_progress","activeForm":"Fixing bug"}]}}]}}"#;
        let t = last_todos(&format!("{a}\n{b}\n{{\"type\":\"user\"}}"));
        assert_eq!(t.len(), 2);
        assert_eq!(t[1].status, "in_progress");
        assert_eq!(t[1].active_form, "Fixing bug");
        assert!(last_todos("nothing here").is_empty());
    }
}
