//! Permission requests waiting on you, across every chat, with what each one is
//! for (the command, the file and edit, the URL…), so the menu bar panel can list
//! them and answer without opening the chat.
//! Terminal chats: Claude's PreToolUse hook saves the latest tool call, and the
//! permission Notification marks it pending. Structured chats: the `can_use_tool`
//! request itself.
use crate::{now, safe_id, Core, CoreEvent};
use serde::Serialize;

#[derive(Clone, Debug)]
pub struct Pending {
    pub message: String,
    pub since: u64,
    pub tool: String,
    pub detail: String,
    /// Structured chats: (request id, tool input) to answer with.
    pub request: Option<(String, serde_json::Value)>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub chat_id: String,
    pub title: String,
    pub account: String,
    pub color: String,
    pub folder: String,
    pub tool: String,
    pub detail: String,
    pub message: String,
    pub since: u64,
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    s.chars().take(max).collect::<String>() + "…"
}

/// What a tool call does, in a few lines a person can judge.
pub fn describe(tool: &str, input: &serde_json::Value) -> String {
    let s = |k: &str| input.get(k).and_then(|v| v.as_str()).unwrap_or("");
    let lines = |t: &str, n: usize| t.lines().take(n).collect::<Vec<_>>().join("\n");
    let out = match tool {
        "Bash" => s("command").to_string(),
        "Edit" => format!("{}\n- {}\n+ {}", s("file_path"), lines(s("old_string"), 4).replace('\n', "\n- "), lines(s("new_string"), 4).replace('\n', "\n+ ")),
        "MultiEdit" => format!("{} · {} edits", s("file_path"), input.get("edits").and_then(|e| e.as_array()).map(|a| a.len()).unwrap_or(0)),
        "Write" => format!("{}\n{}", s("file_path"), lines(s("content"), 6)),
        "Read" | "NotebookEdit" => s("file_path").to_string(),
        "WebFetch" => s("url").to_string(),
        "WebSearch" => s("query").to_string(),
        "Grep" | "Glob" => s("pattern").to_string(),
        _ => serde_json::to_string(input).unwrap_or_default(),
    };
    clip(out.trim(), 1200)
}

/// The tool call saved by the PreToolUse hook: (tool, input).
fn last_tool(path: &std::path::Path) -> Option<(String, serde_json::Value)> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    Some((v.get("tool_name")?.as_str()?.to_string(), v.get("tool_input").cloned().unwrap_or_default()))
}

pub fn is_approval(msg: &str) -> bool {
    let m = msg.to_lowercase();
    m.contains("permission") || m.contains("approv") || m.contains("allow") || m.contains("confirm")
}

impl Core {
    /// Keeps the pending list current from agent and stream events.
    pub fn track_approval(&self, e: &CoreEvent) {
        self.unattended_event(e);
        match e {
            CoreEvent::Agent { id, kind, message } if kind == "notification" && is_approval(message) => {
                let (tool, detail) = last_tool(&self.hooks.tool_for(id)).map(|(t, i)| { let d = describe(&t, &i); (t, d) }).unwrap_or_default();
                self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.insert(id.clone(), Pending { message: message.clone(), since: now(), tool, detail, request: None });
            }
            CoreEvent::Agent { id, kind, .. } if kind == "working" || kind == "stop" || kind == "idle" => {
                self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.remove(id);
            }
            CoreEvent::Exit { id, .. } => {
                self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.remove(id);
            }
            CoreEvent::Stream { id, line } if line.contains("\"can_use_tool\"") => {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return };
                let req = &v["request"];
                let tool = req["tool_name"].as_str().unwrap_or("a tool").to_string();
                let input = req["input"].clone();
                let rid = v["request_id"].as_str().unwrap_or("").to_string();
                let label = req["display_name"].as_str().unwrap_or(&tool).to_string();
                self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.insert(
                    id.clone(),
                    Pending { message: format!("Wants to use {label}"), since: now(), detail: describe(&tool, &input), tool, request: Some((rid, input)) },
                );
            }
            CoreEvent::Stream { id, line } if line.contains("\"corral_answer\"") || line.contains("\"type\":\"result\"") => {
                self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.remove(id);
            }
            _ => {}
        }
        self.safety_auto_answer(e);
    }

    /// Claude's "Do you want to …?" permission dialog is in the latest output.
    fn dialog_showing(&self, id: &str) -> bool {
        let (buf, _) = self.sessions.buffer(id);
        let tail = &buf[buf.len().saturating_sub(4000)..];
        // The terminal text loses spaces when stripped, so compare without them.
        let t: String = crate::strip_ansi(&String::from_utf8_lossy(tail)).chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        t.rfind("doyouwant").map(|i| !t[i..].contains("esctointerrupt")).unwrap_or(false)
    }

    /// Every permission request waiting on you, oldest first.
    pub fn approvals(&self) -> Vec<Approval> {
        let pending = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.clone();
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut out: Vec<Approval> = pending
            .into_iter()
            .filter_map(|(id, p)| {
                let c = db.chats.iter().find(|c| c.id == id && !c.archived)?;
                let a = db.profiles.iter().find(|x| x.id == c.profile_id)?;
                let folder = c.origin.as_deref().unwrap_or(&c.cwd);
                Some(Approval {
                    chat_id: id,
                    title: c.title.clone(),
                    account: a.name.clone(),
                    color: a.color.clone(),
                    folder: std::path::Path::new(folder).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
                    tool: p.tool,
                    detail: p.detail,
                    message: p.message,
                    since: p.since,
                })
            })
            .collect();
        out.sort_by_key(|a| a.since);
        out
    }

    /// Allow or deny a chat's pending request, from anywhere (panel, inbox, API).
    pub fn answer_approval(&self, id: &str, allow: bool) -> Result<(), String> {
        safe_id(id)?;
        let p = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.remove(id).ok_or("Nothing is waiting for approval in that chat.")?;
        let sink = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).sink.clone().ok_or("Not ready yet.")?;
        match p.request {
            Some((rid, input)) => self.structured_answer(id, &rid, allow, input, None, sink.clone())?,
            // Claude's permission dialog: "1" = Yes, Esc = No. Only while the dialog is
            // still on screen; if it was answered in the terminal, "1" would be typed
            // into the prompt instead.
            None => {
                if !self.dialog_showing(id) {
                    return Err("Already answered in the chat.".into());
                }
                self.sessions.write(id, if allow { b"1" } else { b"\x1b" })?
            }
        }
        sink(CoreEvent::Agent { id: id.into(), kind: if allow { "working" } else { "idle" }.into(), message: String::new() });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_tool_calls() {
        let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        assert_eq!(describe("Bash", &j(r#"{"command":"rm -rf build"}"#)), "rm -rf build");
        assert_eq!(describe("Edit", &j(r#"{"file_path":"src/a.rs","old_string":"x","new_string":"y"}"#)), "src/a.rs\n- x\n+ y");
        assert_eq!(describe("WebFetch", &j(r#"{"url":"https://example.com"}"#)), "https://example.com");
        assert!(describe("Bash", &j(&format!(r#"{{"command":"{}"}}"#, "a".repeat(2000)))).ends_with('…'));
    }
}

/// How full a chat's context window is, from the last reply in its Claude log:
/// that reply's input + cached tokens is what the model saw.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContextUse {
    pub used: u64,
    pub window: u64,
    pub model: String,
}

/// Reads the last usage line of a session log (from the end, so it's cheap).
pub fn context_from_log(path: &std::path::Path) -> Option<ContextUse> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(256 * 1024);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = String::new();
    f.take(256 * 1024).read_to_string(&mut buf).ok()?;
    for line in buf.lines().rev() {
        if !line.contains("\"input_tokens\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let m = &v["message"];
        let u = &m["usage"];
        if u.is_null() || m["model"].as_str() == Some("<synthetic>") {
            continue;
        }
        let n = |k: &str| u[k].as_u64().unwrap_or(0);
        let used = n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens");
        // 200k unless the conversation is already past it (a 1M-context model).
        let window = if used > 200_000 { 1_000_000 } else { 200_000 };
        return Some(ContextUse { used, window, model: m["model"].as_str().unwrap_or("").to_string() });
    }
    None
}

impl Core {
    /// Context-window use per Claude chat.
    pub fn chat_context(&self, ids: &[String]) -> std::collections::HashMap<String, ContextUse> {
        let mut out = std::collections::HashMap::new();
        for id in ids {
            let found = {
                let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                db.chats.iter().find(|c| &c.id == id).and_then(|c| db.profiles.iter().find(|p| p.id == c.profile_id).map(|p| (c.clone(), p.clone())))
            };
            let Some((c, p)) = found else { continue };
            let Some(session) = c.agent_session.filter(|_| c.has_conversation && p.agent == "claude") else { continue };
            let root = p.config_dir.as_ref().map(std::path::PathBuf::from).unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".claude")).join("projects");
            let Some(log) = std::fs::read_dir(root).ok().and_then(|rd| rd.flatten().map(|d| d.path().join(format!("{session}.jsonl"))).find(|f| f.is_file())) else { continue };
            if let Some(u) = context_from_log(&log) {
                out.insert(id.clone(), u);
            }
        }
        out
    }
}

#[cfg(test)]
mod context_tests {
    use super::*;

    #[test]
    fn reads_last_reply_context() {
        let dir = std::env::temp_dir().join(format!("corral-ctx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("s.jsonl");
        let line = |i: u64, r: u64| format!(r#"{{"type":"assistant","message":{{"model":"claude-opus-5-5","usage":{{"input_tokens":{i},"output_tokens":5,"cache_read_input_tokens":{r},"cache_creation_input_tokens":0}}}}}}"#);
        std::fs::write(&f, format!("{}\n{}\n{{\"type\":\"user\"}}\n", line(10, 1000), line(20, 150_000))).unwrap();
        assert_eq!(context_from_log(&f), Some(ContextUse { used: 150_020, window: 200_000, model: "claude-opus-5-5".into() }));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
