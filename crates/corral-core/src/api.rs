//! Local API: a Unix socket (owner-only) that scripts, agents and the `corral`
//! command use to list chats, start them, send prompts and wait for replies.
//! One JSON object per line each way.
use crate::{agents, Core, Sink};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join("corral.sock")
}

pub fn serve(core: Arc<Core>, sink: Sink) -> Result<(), String> {
    let path = socket_path(&core.data_dir_path());
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).map_err(|e| format!("API socket: {e}"))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (core, sink) = (core.clone(), sink.clone());
            std::thread::spawn(move || handle(core, sink, stream));
        }
    });
    Ok(())
}

fn handle(core: Arc<Core>, sink: Sink, stream: UnixStream) {
    let mut out = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    for line in BufReader::new(stream).lines().map_while(Result::ok) {
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(req) => run(&core, &sink, &req).unwrap_or_else(|e| json!({ "ok": false, "error": e })),
            Err(_) => json!({ "ok": false, "error": "Send one JSON object per line." }),
        };
        if writeln!(out, "{reply}").is_err() {
            return;
        }
    }
}

/// Finds a chat by id, or by its name (most recent first).
fn find_chat(core: &Core, key: &str) -> Result<crate::Chat, String> {
    let mut chats = core.snapshot().chats;
    chats.sort_by_key(|c| std::cmp::Reverse(c.last_active));
    chats
        .iter()
        .find(|c| c.id == key)
        .or_else(|| chats.iter().find(|c| c.title.eq_ignore_ascii_case(key)))
        .cloned()
        .ok_or_else(|| format!("No chat called {key:?}. Try `corral list`."))
}

fn find_account(core: &Core, key: &str) -> Result<crate::Profile, String> {
    let snap = core.snapshot();
    let k = key.to_lowercase();
    snap.profiles
        .iter()
        .find(|p| p.id == key)
        .or_else(|| snap.profiles.iter().find(|p| p.name.to_lowercase() == k))
        .or_else(|| snap.profiles.iter().find(|p| p.agent == k))
        .cloned()
        .ok_or_else(|| {
            let names: Vec<&str> = snap.profiles.iter().map(|p| p.name.as_str()).collect();
            format!("No account {key:?}. Accounts: {}", names.join(", "))
        })
}

fn str_arg<'a>(req: &'a Value, k: &str) -> Option<&'a str> {
    req.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty())
}

fn run(core: &Arc<Core>, sink: &Sink, req: &Value) -> Result<Value, String> {
    let snap = core.snapshot();
    let structured = core.structured_running();
    let busy = |id: &str| snap.running.iter().any(|r| r == id) || snap.streaming.iter().any(|r| r == id) || structured.iter().any(|r| r == id);
    match str_arg(req, "cmd").unwrap_or("") {
        "list" => {
            let chats: Vec<Value> = snap
                .chats
                .iter()
                .map(|c| {
                    let p = snap.profiles.iter().find(|p| p.id == c.profile_id);
                    json!({
                        "id": c.id, "title": c.title, "cwd": c.cwd,
                        "account": p.map(|p| p.name.clone()), "agent": p.map(|p| p.agent.clone()),
                        "running": busy(&c.id),
                        "state": core.last_event(&c.id).map(|e| e.0),
                    })
                })
                .collect();
            Ok(json!({ "ok": true, "chats": chats }))
        }
        "accounts" => Ok(json!({
            "ok": true,
            "accounts": snap.profiles.iter().map(|p| json!({ "id": p.id, "name": p.name, "agent": p.agent, "group": p.group })).collect::<Vec<_>>()
        })),
        "new" => {
            let acct = find_account(core, str_arg(req, "account").ok_or("Say which account.")?)?;
            if acct.agent == agents::WEB {
                return Err("Web chats can't be driven from the command line.".into());
            }
            let folder = str_arg(req, "folder").unwrap_or("~");
            let chat = core.create_chat(&acct.id, folder, req["worktree"].as_bool().unwrap_or(false), str_arg(req, "model"))?;
            if req["structured"].as_bool() == Some(true) {
                core.make_structured(&chat.id)?;
            } else if acct.agent != agents::CHAT {
                core.start_chat(&chat.id, 120, 36, false, sink.clone())?;
            }
            sink(crate::CoreEvent::Agent { id: chat.id.clone(), kind: "changed".into(), message: String::new() });
            if let Some(p) = str_arg(req, "prompt") {
                send(core, sink, &chat, p, true)?;
            }
            Ok(json!({ "ok": true, "id": chat.id, "title": chat.title }))
        }
        "send" => {
            let chat = find_chat(core, str_arg(req, "chat").ok_or("Say which chat.")?)?;
            send(core, sink, &chat, str_arg(req, "text").ok_or("Nothing to send.")?, false)?;
            Ok(json!({ "ok": true }))
        }
        "status" => {
            let chat = find_chat(core, str_arg(req, "chat").ok_or("Say which chat.")?)?;
            let ev = core.last_event(&chat.id);
            Ok(json!({ "ok": true, "id": chat.id, "title": chat.title, "running": busy(&chat.id),
                "state": ev.as_ref().map(|e| e.0.clone()), "message": ev.map(|e| e.1) }))
        }
        "wait" => {
            let chat = find_chat(core, str_arg(req, "chat").ok_or("Say which chat.")?)?;
            let timeout = Duration::from_secs(req["timeout"].as_u64().unwrap_or(1800));
            let since = crate::now_ms();
            let start = Instant::now();
            loop {
                if let Some((kind, msg, at)) = core.last_event_full(&chat.id) {
                    if at >= since && matches!(kind.as_str(), "stop" | "error" | "notification") {
                        return Ok(json!({ "ok": true, "state": kind, "message": msg }));
                    }
                }
                let s = core.snapshot();
                let alive = s.running.contains(&chat.id) || s.streaming.contains(&chat.id) || core.structured_running().contains(&chat.id);
                if !alive && chat.model.is_none() {
                    return Ok(json!({ "ok": true, "state": "exited" }));
                }
                if start.elapsed() > timeout {
                    return Ok(json!({ "ok": true, "state": "timeout" }));
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        "queue" => {
            let chat = find_chat(core, str_arg(req, "chat").ok_or("Say which chat.")?)?;
            let a = core.queue_prompt(&chat.id, str_arg(req, "text").ok_or("Nothing to queue.")?)?;
            sink(crate::CoreEvent::Agent { id: chat.id.clone(), kind: "changed".into(), message: String::new() });
            Ok(json!({ "ok": true, "queued": a.queue.len() }))
        }
        "continue-all" => {
            let n = core.continue_all();
            Ok(json!({ "ok": true, "continued": n }))
        }
        "" => Err("Missing \"cmd\".".into()),
        other => crate::reach::api_cmd(core, other, req).unwrap_or_else(|| Err(format!("Unknown command {other:?}. Try list, accounts, new, send, status, wait, queue, continue-all, limits, approvals, approve, tasks, start-tasks."))),
    }
}

/// Model chats take the text directly; terminal agents get it typed in.
/// A just-started agent gets a moment to draw its prompt first.
fn send(core: &Arc<Core>, sink: &Sink, chat: &crate::Chat, text: &str, fresh: bool) -> Result<(), String> {
    if chat.model.is_some() {
        return core.chat_send(&chat.id, text, vec![], sink.clone());
    }
    if core.chat_is_structured(&chat.id) {
        return core.structured_send(&chat.id, text, sink.clone());
    }
    if fresh {
        let start = Instant::now();
        while core.buffer(&chat.id).1 == 0 && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(200));
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
    core.write(&chat.id, text.as_bytes())?;
    std::thread::sleep(Duration::from_millis(80));
    core.write(&chat.id, b"\r")
}
