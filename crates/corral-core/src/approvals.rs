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
    /// Structured chats can ask about several tools at once: the ones behind this.
    pub next: Vec<Pending>,
}

type Waiting = std::collections::HashMap<String, Pending>;

/// Takes one request off the list (`rid`, else the one in front) and brings the next forward.
fn take(map: &mut Waiting, id: &str, rid: Option<&str>) -> Option<Pending> {
    let front = map.get_mut(id)?;
    let is = |p: &Pending| rid.is_none_or(|r| p.request.as_ref().is_some_and(|(x, _)| x == r));
    if !is(front) {
        let i = front.next.iter().position(is)?;
        return Some(front.next.remove(i));
    }
    let mut p = map.remove(id)?;
    let mut rest = std::mem::take(&mut p.next);
    if !rest.is_empty() {
        let mut n = rest.remove(0);
        n.next = rest;
        map.insert(id.into(), n);
    }
    Some(p)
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

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveState {
    pub id: String,
    /// waiting | working | idle
    pub state: &'static str,
    pub message: String,
    pub since: u64,
    /// Chat view's open requests, oldest first.
    pub asks: Vec<LiveAsk>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveAsk {
    pub request_id: String,
    pub input: serde_json::Value,
    pub message: String,
    pub detail: String,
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
        _ if input.is_null() => String::new(),
        _ => serde_json::to_string(input).unwrap_or_default(),
    };
    clip(out.trim(), 1200)
}

/// The tool call saved by the PreToolUse hook: (tool, input).
fn last_tool(path: &std::path::Path) -> Option<(String, serde_json::Value)> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    Some((v.get("tool_name")?.as_str()?.to_string(), v.get("tool_input").cloned().unwrap_or_default()))
}

/// What a terminal chat is asking about. Empty details when it can't be told.
fn asking(hooks: &crate::hooks::Paths, id: &str) -> (String, String) {
    let files = hooks.asks_for(id);
    // Claude before PermissionRequest hooks: the last tool call is the best guess.
    if files.is_empty() {
        return last_tool(&hooks.tool_for(id)).map(|(t, i)| { let d = describe(&t, &i); (t, d) }).unwrap_or_default();
    }
    let all: Option<Vec<(String, String)>> = files.iter().map(|f| last_tool(f).map(|(t, i)| { let d = describe(&t, &i); (t, d) })).collect();
    match all {
        Some(mut v) if v.len() == 1 => v.remove(0),
        Some(v) if v.iter().all(|(_, d)| !d.is_empty()) => ("One of these".into(), v.iter().map(|(t, d)| format!("{t}: {d}")).collect::<Vec<_>>().join("\n")),
        _ => Default::default(),
    }
}

pub fn is_approval(msg: &str) -> bool {
    let m = msg.to_lowercase();
    m.contains("permission") || m.contains("approv") || m.contains("allow") || m.contains("confirm") || m.starts_with("wants to use")
}

impl Core {
    /// Keeps the pending list current from agent and stream events.
    pub fn track_approval(&self, e: &CoreEvent) {
        self.unattended_event(e);
        match e {
            CoreEvent::Agent { id, kind, message } if kind == "notification" && is_approval(message) => {
                let (tool, detail) = asking(&self.hooks, id);
                self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.insert(id.clone(), Pending { message: message.clone(), since: now(), tool, detail, request: None, next: vec![] });
            }
            // Chat view: this is the hook of the very call it's asking about, read a moment late.
            // Its own answer (below) takes the request off.
            CoreEvent::Agent { id, kind, .. } if kind == "working" && self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.get(id).is_some_and(|p| p.request.is_some()) => {}
            CoreEvent::Agent { id, kind, .. } if kind == "working" || kind == "stop" || kind == "idle" => {
                self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.remove(id);
                if kind == "stop" {
                    self.hooks.clear_asks(id);
                }
            }
            CoreEvent::Exit { id, .. } => {
                self.hooks.clear_asks(id);
                self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.remove(id);
            }
            CoreEvent::Stream { id, line } if line.contains("\"can_use_tool\"") => {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return };
                let req = &v["request"];
                let tool = req["tool_name"].as_str().unwrap_or("a tool").to_string();
                let input = req["input"].clone();
                let rid = v["request_id"].as_str().unwrap_or("").to_string();
                let label = req["display_name"].as_str().unwrap_or(&tool).to_string();
                let new = Pending { message: format!("Wants to use {label}"), since: now(), detail: describe(&tool, &input), tool, request: Some((rid, input)), next: vec![] };
                let mut auto = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                match auto.pending.get_mut(id).filter(|p| p.request.is_some()) {
                    Some(p) => p.next.push(new),
                    None => { auto.pending.insert(id.clone(), new); }
                }
            }
            CoreEvent::Stream { id, line } if line.contains("\"corral_answer\"") => {
                let rid = serde_json::from_str::<serde_json::Value>(line).ok().and_then(|v| v["request_id"].as_str().map(String::from));
                take(&mut self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending, id, rid.as_deref());
            }
            CoreEvent::Stream { id, line } if line.contains("\"type\":\"result\"") => {
                self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.remove(id);
            }
            _ => {}
        }
        self.safety_auto_answer(e);
    }

    /// Claude's "Do you want to …?" permission dialog is in the latest output.
    pub(crate) fn dialog_showing(&self, id: &str) -> bool {
        let (buf, _) = self.sessions.buffer(id);
        let tail = &buf[buf.len().saturating_sub(4000)..];
        // The terminal text loses spaces when stripped, so compare without them.
        let t: String = crate::strip_ansi(&String::from_utf8_lossy(tail)).chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        t.rfind("doyouwant").map(|i| !t[i..].contains("esctointerrupt")).unwrap_or(false)
    }

    /// Where every chat stands, for a window that has just (re)loaded and heard none of the events.
    pub fn live_states(&self) -> Vec<LiveState> {
        let pending = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.clone();
        let mut ids = self.sessions.running();
        ids.extend(self.structured_running());
        ids.into_iter()
            .filter_map(|id| {
                if let Some(p) = pending.get(&id) {
                    let asks = std::iter::once(p)
                        .chain(&p.next)
                        .filter_map(|p| p.request.as_ref().map(|(rid, input)| LiveAsk { request_id: rid.clone(), input: input.clone(), message: p.message.clone(), detail: p.detail.clone() }))
                        .collect();
                    return Some(LiveState { id, state: "waiting", message: p.message.clone(), since: p.since, asks });
                }
                let (kind, _, since) = self.last_event_full(&id)?;
                Some(LiveState { id, state: if kind == "working" { "working" } else { "idle" }, message: String::new(), since, asks: vec![] })
            })
            .collect()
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

    /// Answers from away (phone, notification): only the request you were shown, and Allow only
    /// when it said what it was for.
    pub fn answer_shown(&self, id: &str, since: u64, allow: bool) -> Result<(), String> {
        {
            let auto = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let p = auto.pending.get(id).filter(|p| p.since == since).ok_or("That request changed. Have another look.")?;
            if allow && p.detail.is_empty() {
                return Err("Corral can't tell what this one is for. Open the chat on your Mac to answer it.".into());
            }
        }
        self.answer_approval(id, allow)
    }

    /// Allow or deny a chat's pending request, from anywhere (panel, inbox, API).
    pub fn answer_approval(&self, id: &str, allow: bool) -> Result<(), String> {
        self.answer_request(id, None, allow)
    }

    /// The same for one request of several (`rid`).
    pub(crate) fn answer_request(&self, id: &str, rid: Option<&str>, allow: bool) -> Result<(), String> {
        safe_id(id)?;
        let p = take(&mut self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending, id, rid).ok_or("Nothing is waiting for approval in that chat.")?;
        let sink = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).sink.clone().ok_or("Not ready yet.")?;
        // Chat view: Claude hears the no and carries on. Esc in a terminal ends the turn.
        let goes_on = allow || p.request.is_some();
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
        sink(CoreEvent::Agent { id: id.into(), kind: if goes_on { "working" } else { "idle" }.into(), message: String::new() });
        // Another request of the same moment is still waiting: say so.
        let next = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending.get(id).map(|p| p.message.clone());
        if let Some(message) = next {
            sink(CoreEvent::Agent { id: id.into(), kind: "notification".into(), message });
        }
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

    #[test]
    fn several_requests_wait_their_turn() {
        let p = |r: &str| Pending { message: r.into(), since: 1, tool: "Bash".into(), detail: r.into(), request: Some((r.into(), serde_json::Value::Null)), next: vec![] };
        let mut m = Waiting::new();
        let mut a = p("a");
        a.next = vec![p("b"), p("c")];
        m.insert("chat".into(), a);
        assert!(take(&mut m, "chat", Some("zz")).is_none());
        assert_eq!(take(&mut m, "chat", Some("b")).unwrap().detail, "b");
        assert_eq!(take(&mut m, "chat", None).unwrap().detail, "a");
        assert_eq!(m["chat"].detail, "c");
        assert_eq!(take(&mut m, "chat", Some("c")).unwrap().detail, "c");
        assert!(m.is_empty());
    }

    #[test]
    fn a_late_hook_keeps_a_chat_views_request() {
        let d = std::env::temp_dir().join(format!("corral-late-{}", crate::new_id()));
        let core = Core::open(d.clone()).unwrap();
        let agent = |kind: &str| core.track_approval(&CoreEvent::Agent { id: "c9".into(), kind: kind.into(), message: String::new() });
        let pending = || core.auto.lock().unwrap().pending.contains_key("c9");
        let ask = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"}}}"#;
        core.track_approval(&CoreEvent::Stream { id: "c9".into(), line: ask.into() });
        agent("working");
        assert!(pending(), "the hook of the call it asks about");
        core.track_approval(&CoreEvent::Stream { id: "c9".into(), line: r#"{"type":"corral_answer","request_id":"r1","allow":true}"#.into() });
        assert!(!pending());
        core.track_approval(&CoreEvent::Stream { id: "c9".into(), line: ask.into() });
        agent("idle");
        assert!(!pending(), "stopped");
        // A terminal's own: working means it was answered there.
        core.track_approval(&CoreEvent::Agent { id: "c9".into(), kind: "notification".into(), message: "Claude needs your permission to use Bash".into() });
        assert!(pending());
        agent("working");
        assert!(!pending());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn shows_exactly_what_claude_asks_about() {
        let d = std::env::temp_dir().join(format!("corral-ask-{}", crate::new_id()));
        let h = crate::hooks::install(&d).unwrap();
        let fire = |ev: &str, cmd: &str| {
            let mut c = std::process::Command::new(&h.hook).arg(ev).env("CORRAL_EVENTS", h.events_for("c1")).stdin(std::process::Stdio::piped()).spawn().unwrap();
            std::io::Write::write_all(c.stdin.as_mut().unwrap(), serde_json::json!({ "tool_name": "Bash", "tool_input": { "command": cmd } }).to_string().as_bytes()).unwrap();
            drop(c.stdin.take());
            c.wait().unwrap();
        };
        fire("permission", &format!("rm -rf build # {}", "x".repeat(9000)));
        fire("pretool", "ls");
        assert!(asking(&h, "c1").1.starts_with("rm -rf build"), "a later tool call doesn't replace it, and long ones still show");
        fire("permission", "git push");
        let (t, all) = asking(&h, "c1");
        assert!(t == "One of these" && all.contains("rm -rf build") && all.contains("git push"));
        h.clear_asks("c1");
        assert_eq!(asking(&h, "c1").1, "ls");
        let _ = std::fs::remove_dir_all(&d);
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
    // Starts anywhere, so maybe inside a letter: never strict UTF-8.
    let mut buf = vec![];
    f.take(256 * 1024).read_to_end(&mut buf).ok()?;
    let buf = String::from_utf8_lossy(&buf);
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
