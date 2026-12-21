//! More phone-page endpoints: live output for one chat, the limits view, queued
//! tasks, and continue-all. A child of `remote`, reached only from `handle` after
//! its Host/Origin checks, rate limit and cookie auth have passed.
//!
//! CSRF: on top of the Origin check and the JSON-only body, every write here also
//! needs an `X-Corral: 1` header. A cross-site page can't send a custom header
//! without a CORS preflight, which this server never approves.
use super::{body, err, header_val, json, lock, tail, Resp};
use crate::{safe_id, Core};
use std::sync::Arc;

/// Short, stable fingerprint of the text so the page only redraws on change.
fn rev(text: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn query<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    url.split_once('?')?.1.split('&').find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

fn csrf_ok(req: &tiny_http::Request) -> bool {
    header_val(req, "X-Corral") == "1"
}

/// Project folders Corral already uses (chat origins and task folders), newest first.
fn known_folders(core: &Core) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    {
        let db = lock(&core.db);
        let mut chats: Vec<_> = db.chats.iter().collect();
        chats.sort_by_key(|c| std::cmp::Reverse(c.last_active));
        for c in chats {
            let f = c.origin.clone().unwrap_or_else(|| c.cwd.clone());
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    for t in core.task_board().tasks {
        if !out.contains(&t.folder) {
            out.push(t.folder);
        }
    }
    out.truncate(40);
    out
}

/// None: not one of these routes (the caller answers 404).
pub(super) fn route(core: &Arc<Core>, req: &mut tiny_http::Request, path: &str) -> Option<Resp> {
    use tiny_http::Method::{Get, Post};
    let method = req.method().clone();
    if matches!(method, Post) && path.starts_with("/api/") && !csrf_ok(req) {
        return Some(err(403, "Missing X-Corral header."));
    }
    Some(match (method, path) {
        (Get, p) if p.starts_with("/api/live/") => {
            let id = &p["/api/live/".len()..];
            if safe_id(id).is_err() {
                return Some(err(400, "Invalid id."));
            }
            let lines = query(req.url(), "lines").and_then(|n| n.parse().ok()).unwrap_or(400usize).clamp(20, 2000);
            let text = tail(core, id, lines);
            let r = rev(&text);
            if query(req.url(), "rev") == Some(r.as_str()) {
                json(200, &serde_json::json!({ "changed": false, "rev": r }))
            } else {
                json(200, &serde_json::json!({ "changed": true, "rev": r, "text": text }))
            }
        }
        (Get, p) if p.starts_with("/api/summary/") => {
            let id = &p["/api/summary/".len()..];
            if safe_id(id).is_err() {
                return Some(err(400, "Invalid id."));
            }
            json(200, &summary(core, id))
        }
        (Post, "/api/answer") => {
            let b = match body(req) {
                Ok(b) => b,
                Err(r) => return Some(r),
            };
            let id = b.get("chat").and_then(|v| v.as_str()).unwrap_or("");
            if safe_id(id).is_err() || core.chat_profile(id).is_none_or(|p| p.agent != "claude") {
                return Some(err(403, "Answers go to Claude chats only."));
            }
            let keys: Vec<&str> = b.get("keys").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|k| k.as_str()).collect()).unwrap_or_default();
            match answer_bytes(&keys) {
                Some(bytes) => match core.write(id, &bytes) {
                    Ok(()) => json(200, &serde_json::json!({ "ok": true })),
                    Err(e) => err(400, &e),
                },
                None => err(400, "Only picker keys are allowed."),
            }
        }
        (Get, "/api/limits") => json(200, &core.limits_view()),
        (Get, "/api/tasks") => json(200, &core.tasks_view()),
        (Post, "/api/tasks/start") => {
            let b = match body(req) {
                Ok(b) => b,
                Err(r) => return Some(r),
            };
            match b.get("id").and_then(|v| v.as_str()) {
                Some(id) => match core.task_start(id) {
                    Ok(t) => json(200, &serde_json::json!({ "ok": true, "started": 1, "title": t.title })),
                    Err(e) => err(400, &e),
                },
                None => {
                    let (n, errors) = core.start_queued_tasks(20);
                    json(200, &serde_json::json!({ "ok": true, "started": n, "errors": errors }))
                }
            }
        }
        (Get, "/api/agents") => {
            let saved: Vec<_> = core.templates().into_iter().map(|t| serde_json::json!({ "id": t.id, "name": t.name, "agent": t.agent, "folder": t.folder, "schedule": t.schedule, "model": t.model })).collect();
            json(200, &serde_json::json!({ "agents": saved, "runs": core.agent_runs().into_iter().take(20).collect::<Vec<_>>() }))
        }
        (Post, "/api/agents/run") => {
            let b = match body(req) {
                Ok(b) => b,
                Err(r) => return Some(r),
            };
            let Some(id) = b.get("id").and_then(|v| v.as_str()).filter(|i| crate::safe_id(i).is_ok()) else { return Some(err(400, "Bad agent id.")) };
            // Only saved agents with a folder: the phone can't name an arbitrary folder.
            match core.templates().into_iter().find(|t| t.id == id) {
                Some(t) if t.folder.is_some() => match core.template_use(id, None) {
                    Ok(c) => json(200, &serde_json::json!({ "ok": true, "chatId": c.id })),
                    Err(e) => err(400, &e),
                },
                Some(_) => err(400, "That agent asks for a folder; start it on your Mac."),
                None => err(404, "No such agent."),
            }
        }
        (Get, "/api/folders") => json(200, &serde_json::json!({ "folders": known_folders(core) })),
        (Get, "/api/activity") => json(200, &serde_json::json!({ "activity": core.brain_activity() })),
        (Post, "/api/tasks/add") => {
            let b = match body(req) {
                Ok(b) => b,
                Err(r) => return Some(r),
            };
            let s = |k: &str| b.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            // Only folders Corral already works in: the phone can't point an agent anywhere new.
            let folder = s("folder");
            if !known_folders(core).iter().any(|f| f == &folder) {
                return Some(err(400, "Pick one of your project folders."));
            }
            let agent = if s("agent").is_empty() { "claude".to_string() } else { s("agent") };
            let input = crate::tasks::TaskInput { id: None, title: s("title"), prompt: s("prompt"), folder, agent, check: None };
            match core.task_save(input) {
                Ok(t) => {
                    let start = b.get("start").and_then(|v| v.as_bool()).unwrap_or(false);
                    let started = start && core.task_start(&t.id).is_ok();
                    json(200, &serde_json::json!({ "ok": true, "id": t.id, "started": started }))
                }
                Err(e) => err(400, &e),
            }
        }
        (Post, "/api/tasks/done") => {
            let b = match body(req) {
                Ok(b) => b,
                Err(r) => return Some(r),
            };
            let id = b.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let merge = b.get("merge").and_then(|v| v.as_bool()).unwrap_or(false);
            match core.task_done(id, merge) {
                Ok(m) => json(200, &serde_json::json!({ "ok": true, "message": m })),
                Err(e) => err(400, &e),
            }
        }
        (Post, "/api/stop") => {
            let b = match body(req) {
                Ok(b) => b,
                Err(r) => return Some(r),
            };
            let id = b.get("chat").and_then(|v| v.as_str()).unwrap_or("");
            if safe_id(id).is_err() {
                return Some(err(400, "Invalid id."));
            }
            core.stop(id);
            core.structured_stop(id);
            json(200, &serde_json::json!({ "ok": true }))
        }
        (Post, "/api/continue-all") => {
            if let Err(r) = body(req) {
                return Some(r);
            }
            // continue_all refreshes usage per account (can take a while): run it off this request.
            let core = core.clone();
            std::thread::spawn(move || core.continue_all());
            json(202, &serde_json::json!({ "ok": true }))
        }
        _ => return None,
    })
}

/// Picker keys a phone may send to answer a question: digits, arrows, space, tab and enter. Nothing else.
fn answer_bytes(keys: &[&str]) -> Option<Vec<u8>> {
    if keys.is_empty() || keys.len() > 40 {
        return None;
    }
    let mut out = vec![];
    for k in keys {
        match *k {
            "enter" => out.push(b'\r'),
            "space" => out.push(b' '),
            "tab" => out.push(b'\t'),
            "down" => out.extend_from_slice(b"\x1b[B"),
            "up" => out.extend_from_slice(b"\x1b[A"),
            "right" => out.extend_from_slice(b"\x1b[C"),
            d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => out.push(d.as_bytes()[0]),
            _ => return None,
        }
    }
    Some(out)
}

/// What a chat is doing, in short: its activity, plan, changed files, last reply and any open question.
fn summary(core: &Core, id: &str) -> serde_json::Value {
    let act = core.brain_activity().into_iter().find(|a| a.chat_id == id);
    let ch = core.chat_changes(id).ok();
    let files: Vec<serde_json::Value> = ch.as_ref().map(|c| c.files.iter().take(40).map(|f| serde_json::json!({ "path": f.path, "status": f.status.trim(), "added": f.added, "deleted": f.deleted })).collect()).unwrap_or_default();
    let diff: String = ch.as_ref().map(|c| c.diff.chars().take(12_000).collect()).unwrap_or_default();
    let reply = core.last_reply(id).map(|r| { let r = r.trim(); if r.chars().count() > 900 { format!("{}…", r.chars().take(900).collect::<String>()) } else { r.to_string() } });
    serde_json::json!({
        "doing": act.as_ref().map(|a| a.action.clone()).filter(|s| !s.is_empty()),
        "state": act.as_ref().map(|a| a.state.clone()).unwrap_or_else(|| "idle".into()),
        "todos": core.chat_todos(id),
        "files": files,
        "diff": diff,
        "reply": reply,
        "question": open_question(core, id),
    })
}

/// Claude's AskUserQuestion that hasn't been answered yet, from the chat's transcript.
fn open_question(core: &Core, id: &str) -> Option<serde_json::Value> {
    let raw = std::fs::read_to_string(core.hooks.stop_for(id)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let path = std::path::Path::new(v.get("transcript_path")?.as_str()?);
    if path.extension()? != "jsonl" || !path.components().any(|c| c.as_os_str() == "projects") {
        return None;
    }
    let body = std::fs::read_to_string(path).ok()?;
    let mut ask: Option<(String, serde_json::Value)> = None;
    for line in body.lines() {
        if !line.contains("AskUserQuestion") && !line.contains("tool_result") {
            continue;
        }
        let Ok(e) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        for part in e.pointer("/message/content").and_then(|c| c.as_array()).into_iter().flatten() {
            match part.get("type").and_then(|t| t.as_str()) {
                Some("tool_use") if part.get("name").and_then(|n| n.as_str()) == Some("AskUserQuestion") => {
                    ask = Some((part.get("id")?.as_str()?.to_string(), part.get("input")?.clone()));
                }
                Some("tool_result") if ask.as_ref().is_some_and(|(i, _)| part.get("tool_use_id").and_then(|x| x.as_str()) == Some(i)) => ask = None,
                _ => {}
            }
        }
    }
    let (_, input) = ask?;
    input.get("questions").and_then(|q| q.as_array()).and_then(|q| q.first()).cloned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn answer_keys_only() {
        use super::answer_bytes;
        assert_eq!(answer_bytes(&["2", "enter"]), Some(b"2\r".to_vec()));
        assert_eq!(answer_bytes(&["down", "space"]), Some(b"\x1b[B ".to_vec()));
        assert_eq!(answer_bytes(&["rm -rf"]), None);
        assert_eq!(answer_bytes(&["12"]), None);
        assert_eq!(answer_bytes(&[]), None);
    }

    use super::super::*;

    fn status(r: Result<ureq::Response, ureq::Error>) -> u16 {
        match r {
            Ok(r) => r.status(),
            Err(e) => e.into_response().map(|r| r.status()).unwrap_or(0),
        }
    }

    /// The new endpoints have the same auth, Host/Origin and CSRF checks.
    #[test]
    fn new_endpoints_are_guarded() {
        let _s = super::super::tests::serial();
        let dir = std::env::temp_dir().join(format!("corral-remote-extra-{}", std::process::id()));
        let core = Arc::new(Core::open(dir.clone()).unwrap());
        configure(&core, true, "127.0.0.1", 47_438).unwrap();
        let base = "http://127.0.0.1:47438";
        let code = load(&dir).code;
        let ok = ureq::post(&format!("{base}/api/pair")).set("X-Corral", "1").send_json(serde_json::json!({ "code": code })).unwrap();
        let cookie = ok.header("Set-Cookie").unwrap().split(';').next().unwrap().to_string();
        let gets = ["/api/limits", "/api/tasks", "/api/live/abc", "/api/folders", "/api/agents"];
        let posts = ["/api/continue-all", "/api/tasks/start", "/api/tasks/add", "/api/tasks/done", "/api/stop", "/api/agents/run"];

        // No cookie / wrong cookie.
        for p in gets {
            assert_eq!(status(ureq::get(&format!("{base}{p}")).call()), 401, "{p} needs auth");
            if p != "/api/agents" {
                // (wrong cookies count toward the 5-a-minute lockout; four is enough here)
                assert_eq!(status(ureq::get(&format!("{base}{p}")).set("Cookie", "corral_s=wrong").call()), 401);
            }
        }
        for p in posts {
            assert_eq!(status(ureq::post(&format!("{base}{p}")).set("X-Corral", "1").send_json(serde_json::json!({}))), 401, "{p} needs auth");
        }
        // Authed reads work.
        for p in gets {
            assert_eq!(status(ureq::get(&format!("{base}{p}")).set("Cookie", &cookie).call()), 200, "{p}");
        }
        assert_eq!(status(ureq::get(&format!("{base}/api/activity")).call()), 401, "activity needs auth");
        assert_eq!(status(ureq::get(&format!("{base}/api/activity")).set("Cookie", &cookie).call()), 200);
        assert_eq!(status(ureq::get(&format!("{base}/api/live/..%2Fx")).set("Cookie", &cookie).call()), 400, "ids checked");
        // Unchanged live output isn't resent.
        let first: serde_json::Value = ureq::get(&format!("{base}/api/live/abc")).set("Cookie", &cookie).call().unwrap().into_json().unwrap();
        let rev = first["rev"].as_str().unwrap();
        let again: serde_json::Value = ureq::get(&format!("{base}/api/live/abc?rev={rev}")).set("Cookie", &cookie).call().unwrap().into_json().unwrap();
        assert_eq!(again["changed"], false);
        assert!(again.get("text").is_none());
        // Wrong Host (DNS rebinding) and wrong Origin are refused even with the cookie.
        assert_eq!(status(ureq::get(&format!("{base}/api/limits")).set("Cookie", &cookie).set("Host", "evil.example:47438").call()), 421);
        for p in posts {
            let r = ureq::post(&format!("{base}{p}")).set("Cookie", &cookie).set("X-Corral", "1").set("Origin", "http://evil.example").send_json(serde_json::json!({}));
            assert_eq!(status(r), 403, "{p} origin");
            // CSRF: no custom header, or a form body, is refused.
            assert_eq!(status(ureq::post(&format!("{base}{p}")).set("Cookie", &cookie).send_json(serde_json::json!({}))), 403, "{p} header");
            let form = ureq::post(&format!("{base}{p}")).set("Cookie", &cookie).set("X-Corral", "1").set("Content-Type", "application/x-www-form-urlencoded").send_string("a=1");
            assert_eq!(status(form), 415, "{p} json only");
        }
        // And the real thing goes through.
        assert_eq!(status(ureq::post(&format!("{base}/api/continue-all")).set("Cookie", &cookie).set("X-Corral", "1").send_json(serde_json::json!({}))), 202);
        let started: serde_json::Value = ureq::post(&format!("{base}/api/tasks/start")).set("Cookie", &cookie).set("X-Corral", "1").send_json(serde_json::json!({})).unwrap().into_json().unwrap();
        assert_eq!(started["started"], 0);
        // Wrong cookies count toward the rate limit on the new endpoints too.
        for _ in 0..MAX_FAILS {
            let _ = ureq::get(&format!("{base}/api/limits")).set("Cookie", "corral_s=wrong").call();
        }
        assert_eq!(status(ureq::get(&format!("{base}/api/limits")).set("Cookie", &cookie).call()), 429);
        stop();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
