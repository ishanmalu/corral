//! Data and actions shared by the ways to reach Corral from outside the window:
//! the phone page (`remote.rs`) and the local socket API (`api.rs`, which the
//! `corral` command and the Raycast extension use).
use crate::{autopilot, Core};
use serde_json::{json, Value};

impl Core {
    /// Every account's 5-hour and weekly windows, whether it's out, and the chats
    /// paused until a reset.
    pub fn limits_view(&self) -> Value {
        let (profiles, chats) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (db.profiles.clone(), db.chats.clone())
        };
        let w = |w: Option<autopilot::Win>| w.map(|w| json!({ "used": w.used.round(), "resetsAt": w.resets_at }));
        let accounts: Vec<Value> = profiles
            .iter()
            .filter(|p| p.agent == "claude" || p.agent == "codex")
            .map(|p| {
                let l = self.account_limits(&p.id);
                let paused: Vec<Value> = chats
                    .iter()
                    .filter(|c| !c.archived && c.profile_id == p.id && c.auto.resume_at.is_some())
                    .map(|c| json!({ "id": c.id, "title": c.title, "resumeAt": c.auto.resume_at }))
                    .collect();
                json!({
                    "id": p.id, "account": p.name, "agent": p.agent, "color": p.color,
                    "session": w(l.session), "weekly": w(l.weekly), "modelWeekly": w(l.model_weekly),
                    "out": l.out().is_some(), "outUntil": l.out().and_then(|w| w.resets_at), "paused": paused,
                })
            })
            .collect();
        let paused = accounts.iter().map(|a| a["paused"].as_array().map_or(0, Vec::len)).sum::<usize>();
        json!({ "accounts": accounts, "paused": paused, "now": crate::now() })
    }

    /// To do tasks (and running ones, for context) for the phone and Raycast.
    pub fn tasks_view(&self) -> Value {
        let b = self.task_board();
        let tasks: Vec<Value> = b
            .tasks
            .iter()
            .filter(|t| t.status == crate::tasks::TODO || t.status == crate::tasks::RUNNING)
            .map(|t| json!({ "id": t.id, "title": t.title, "status": t.status, "agent": t.agent, "note": t.note, "chatId": t.chat_id, "from": t.from, "fromTitle": t.from_title, "yours": t.yours }))
            .collect();
        json!({ "tasks": tasks })
    }

    /// Starts every To do task you added (up to `max`), not what chats left undone. Returns how many started and the errors.
    pub fn start_queued_tasks(&self, max: usize) -> (usize, Vec<String>) {
        let todo: Vec<(String, String)> = self.task_board().tasks.iter().filter(|t| t.status == crate::tasks::TODO && t.from.is_none()).map(|t| (t.id.clone(), t.title.clone())).collect();
        let mut n = 0;
        let mut errs = vec![];
        for (id, title) in todo.into_iter().take(max) {
            match self.task_start(&id) {
                Ok(_) => n += 1,
                Err(e) => errs.push(format!("{title}: {e}")),
            }
        }
        (n, errs)
    }
}

/// Extra commands for the local socket API (`api.rs`): limits, approvals, approve, tasks.
pub fn api_cmd(core: &Core, cmd: &str, req: &Value) -> Option<Result<Value, String>> {
    let s = |k: &str| req.get(k).and_then(|v| v.as_str()).unwrap_or("");
    Some(match cmd {
        "limits" => Ok(json!({ "ok": true, "limits": core.limits_view() })),
        "approvals" => Ok(json!({ "ok": true, "approvals": core.approvals() })),
        "approve" => {
            let chat = s("chat");
            // Like the phone: only the request that was shown, not a newer one.
            match req.get("since").and_then(Value::as_u64) {
                Some(since) if !core.approvals().iter().any(|a| a.chat_id == chat && a.since == since) => Err("That request changed. Have another look.".into()),
                _ => core.answer_approval(chat, req.get("allow").and_then(Value::as_bool).unwrap_or(false)).map(|_| json!({ "ok": true })),
            }
        }
        "tasks" => Ok(json!({ "ok": true, "tasks": core.tasks_view()["tasks"] })),
        "start-tasks" => {
            let (n, errors) = core.start_queued_tasks(20);
            Ok(json!({ "ok": true, "started": n, "errors": errors }))
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_on_empty_core() {
        let dir = std::env::temp_dir().join(format!("corral-reach-{}", std::process::id()));
        let core = Core::open(dir.clone()).unwrap();
        let l = core.limits_view();
        assert!(l["accounts"].is_array());
        assert_eq!(l["paused"], 0);
        assert_eq!(core.start_queued_tasks(5).0, 0);
        assert!(api_cmd(&core, "limits", &json!({})).unwrap().is_ok());
        assert!(api_cmd(&core, "approve", &json!({ "chat": "nope", "allow": true, "since": 1 })).unwrap().is_err());
        assert!(api_cmd(&core, "nothing", &json!({})).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
