//! Structured chats: Claude Code driven over its stream-json protocol instead of
//! a terminal. One long-lived `claude -p` per chat; every event is streamed to
//! the UI and kept in a private transcript. Tool permission requests come to
//! Corral (`--permission-prompt-tool stdio` + initialize) as `can_use_tool`
//! control requests and are answered from the UI.
use crate::{CoreEvent, Sink};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

struct Proc {
    child: Child,
    stdin: ChildStdin,
}

#[derive(Default, Clone)]
pub struct Structured {
    procs: Arc<Mutex<HashMap<String, Proc>>>,
}

pub const MODES: &[&str] = &["manual", "acceptEdits", "plan", "auto", "bypassPermissions"];

/// Appends one line to a private transcript.
pub fn append(path: &Path, line: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
        crate::store::private(dir);
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(mut f) = opts.open(path) {
        let _ = writeln!(f, "{line}");
    }
}

/// One line of Claude's own session log as chat-view lines. None for anything that isn't conversation.
pub fn from_session_log(line: &str) -> Option<String> {
    const LONG: usize = 6000;
    let mut v: serde_json::Value = serde_json::from_str(line).ok()?;
    if v["isMeta"] == true || v["isSidechain"] == true || v["isCompactSummary"] == true {
        return None;
    }
    let kind = v["type"].as_str()?.to_string();
    let mut content = v.get_mut("message")?.get_mut("content")?.take();
    if kind == "user" {
        let said = match &content {
            serde_json::Value::String(s) => s.trim().to_string(),
            serde_json::Value::Array(a) => a.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n").trim().to_string(),
            _ => return None,
        };
        if !said.is_empty() {
            // Tags and caveats are Claude Code talking to itself, not something the user typed.
            let own = said.starts_with('<') || said.starts_with("Caveat:") || said.starts_with("[Request interrupted");
            return (!own).then(|| serde_json::json!({ "type": "corral_user", "text": said }).to_string());
        }
    } else if kind != "assistant" {
        return None;
    }
    let parts = content.as_array_mut()?;
    parts.retain(|b| matches!(b["type"].as_str(), Some("text" | "tool_use" | "tool_result")));
    if parts.is_empty() {
        return None;
    }
    for b in parts.iter_mut().filter(|b| b["type"] == "tool_result") {
        let text = match &b["content"] {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Array(a) => a.iter().filter_map(|x| x["text"].as_str()).collect::<Vec<_>>().join("\n"),
            _ => String::new(),
        };
        b["content"] = text.chars().take(LONG + 1).collect::<String>().into();
    }
    Some(serde_json::json!({ "type": kind, "message": { "content": content } }).to_string())
}

impl Structured {
    pub fn is_running(&self, id: &str) -> bool {
        self.procs.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains_key(id)
    }

    pub fn running(&self) -> Vec<String> {
        self.procs.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().cloned().collect()
    }

    /// True when this call started it, false when it was already running.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        &self,
        id: &str,
        program: &Path,
        args: &[String],
        cwd: &Path,
        env: &[(String, String)],
        transcript: PathBuf,
        usage: PathBuf,
        sink: Sink,
    ) -> Result<bool, String> {
        let mut procs = self.procs.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if procs.contains_key(id) {
            return Ok(false);
        }
        let mut child = Command::new(program)
            .args(args)
            .current_dir(cwd)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Couldn't start Claude: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("No stdin")?;
        let stdout = child.stdout.take().ok_or("No stdout")?;
        // SDK handshake, before anyone else can write: without it, tool permission requests aren't sent to us.
        let hello = serde_json::json!({ "type": "control_request", "request_id": "corral-init", "request": { "subtype": "initialize" } });
        let _ = writeln!(stdin, "{hello}").and_then(|_| stdin.flush());
        let pid = child.id();
        procs.insert(id.to_string(), Proc { child, stdin });
        drop(procs);

        let procs = self.procs.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.trim().is_empty() {
                    continue;
                }
                let parsed = serde_json::from_str::<serde_json::Value>(&line).ok();
                let kind = parsed.as_ref().and_then(|v| v["type"].as_str().map(String::from)).unwrap_or_default();
                // Partial chunks are for live display only; the full message follows.
                if kind != "stream_event" {
                    append(&transcript, &line);
                }
                // Claude reports its 5-hour and weekly windows here: keep them as usage.
                if kind == "rate_limit_event" {
                    if let Some(u) = parsed.as_ref().and_then(usage_from_event) {
                        let _ = crate::store::write_private(&usage, &u);
                    }
                }
                sink(CoreEvent::Stream { id: id.clone(), line });
                if kind == "result" {
                    sink(CoreEvent::Agent { id: id.clone(), kind: "stop".into(), message: String::new() });
                }
            }
            // Only clear our own process: after a mode change the id may already belong to a new one.
            let ours = {
                let mut m = procs.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                match m.get(&id) {
                    Some(p) if p.child.id() == pid => m.remove(&id),
                    Some(_) => return,
                    None => None,
                }
            };
            if let Some(mut p) = ours {
                let _ = p.child.wait();
            }
            sink(CoreEvent::Agent { id, kind: "idle".into(), message: String::new() });
        });
        Ok(true)
    }

    /// Writes one JSON line to the chat's Claude.
    pub fn write(&self, id: &str, value: &serde_json::Value) -> Result<(), String> {
        let mut procs = self.procs.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let p = procs.get_mut(id).ok_or("Not running.")?;
        writeln!(p.stdin, "{value}").and_then(|_| p.stdin.flush()).map_err(|e| e.to_string())
    }

    pub fn stop(&self, id: &str) {
        if let Some(mut p) = self.procs.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id) {
            let _ = p.child.kill();
            std::thread::spawn(move || {
                let _ = p.child.wait();
            });
        }
    }

    pub fn stop_all(&self) {
        for id in self.running() {
            self.stop(&id);
        }
    }
}

/// `rate_limit_event.rate_limit_info.unifiedWindows` → usage JSON the UI reads.
pub fn usage_from_event(v: &serde_json::Value) -> Option<String> {
    let w = v.pointer("/rate_limit_info/unifiedWindows")?.as_object()?;
    let mut out = serde_json::Map::new();
    for (k, x) in w {
        let Some(util) = x["utilization"].as_f64() else { continue };
        out.insert(k.clone(), serde_json::json!({ "used_percentage": util * 100.0, "resets_at": x["resetsAt"] }));
    }
    if out.is_empty() {
        return None;
    }
    Some(serde_json::json!({ "rate_limits": out, "source": "claude" }).to_string())
}

/// The message Corral sends for a user turn.
pub fn user_message(text: &str) -> serde_json::Value {
    serde_json::json!({ "type": "user", "message": { "role": "user", "content": text } })
}

/// Reply to a `can_use_tool` permission request.
pub fn permission_reply(request_id: &str, allow: bool, input: &serde_json::Value) -> serde_json::Value {
    let response = if allow {
        serde_json::json!({ "behavior": "allow", "updatedInput": input })
    } else {
        serde_json::json!({ "behavior": "deny", "message": "Denied in Corral." })
    };
    serde_json::json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": request_id, "response": response }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_have_the_sdk_shape() {
        assert_eq!(user_message("hi")["message"]["content"], "hi");
        let a = permission_reply("r1", true, &serde_json::json!({ "command": "ls" }));
        assert_eq!(a["response"]["request_id"], "r1");
        assert_eq!(a["response"]["response"]["behavior"], "allow");
        assert_eq!(a["response"]["response"]["updatedInput"]["command"], "ls");
        let d = permission_reply("r2", false, &serde_json::Value::Null);
        assert_eq!(d["response"]["response"]["behavior"], "deny");
    }

    #[test]
    fn reads_claude_rate_limit_events() {
        let ev = serde_json::json!({ "type": "rate_limit_event", "rate_limit_info": { "unifiedWindows": {
            "five_hour": { "utilization": 0.18, "resetsAt": 1794649800 },
            "seven_day": { "utilization": 0.35, "resetsAt": 1795096800 } } } });
        let u: serde_json::Value = serde_json::from_str(&usage_from_event(&ev).unwrap()).unwrap();
        assert_eq!(u["rate_limits"]["five_hour"]["used_percentage"], 18.0);
        assert_eq!(u["rate_limits"]["seven_day"]["resets_at"], 1795096800);
        assert!(usage_from_event(&serde_json::json!({ "type": "x" })).is_none());
    }

    #[test]
    fn an_old_process_never_removes_the_new_one() {
        let d = std::env::temp_dir().join(format!("corral-st-old-{}", crate::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        let s = Structured::default();
        let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
        let run = |cmd: &str| s.spawn("c", Path::new("/bin/sh"), &["-c".into(), cmd.into()], &d, &env, d.join("t.jsonl"), d.join("u.json"), Arc::new(|_| {})).unwrap();
        // A leftover child keeps the first one's output open for a moment after it's stopped.
        assert!(run("sleep 1 & wait"));
        assert!(!run("sleep 30"), "already running");
        s.stop("c");
        assert!(run("sleep 30"));
        std::thread::sleep(std::time::Duration::from_millis(1800));
        assert!(s.is_running("c"), "the new process is still tracked");
        s.stop("c");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn transcript_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let p = std::env::temp_dir().join(format!("corral-st-{}/t.jsonl", std::process::id()));
        append(&p, "{\"a\":1}");
        append(&p, "{\"b\":2}");
        assert_eq!(std::fs::read_to_string(&p).unwrap().lines().count(), 2);
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}
