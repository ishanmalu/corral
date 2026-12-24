//! Chat templates (saved setups for a new chat), and the project each chat
//! belongs to (for the sidebar's "By project" view).
use crate::{new_id, safe_id, Chat, Core};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// Agent id ("claude", "codex", …): opens on that agent's account with the most room.
    pub agent: String,
    #[serde(default)]
    pub worktree: bool,
    /// Claude only: chat view (true) or terminal (false).
    #[serde(default)]
    pub structured: bool,
    /// Chat view's permission mode (manual | acceptEdits | plan | auto).
    #[serde(default)]
    pub mode: Option<String>,
    /// Sent as soon as the chat opens. Empty = nothing.
    #[serde(default)]
    pub prompt: String,
    /// None = ask for a folder each time.
    #[serde(default)]
    pub folder: Option<String>,
    /// Model for this agent (Claude: opus | sonnet | haiku | opusplan). None = the account's default.
    #[serde(default)]
    pub model: Option<String>,
    /// Runs on its own on this cron ("0 9 * * 1-5"); needs a folder. None = only when you start it.
    #[serde(default)]
    pub schedule: Option<String>,
    /// Also runs on a GitHub event in its folder: "issue" (a new issue from the owner, a
    /// member or a collaborator) or "ci" (a failed CI run). Needs `gh` signed in.
    #[serde(default)]
    pub on: Option<String>,
    /// The newest event already handled (issue number / run id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
    /// Always run on this account (e.g. an SSH account on another machine). None = the
    /// account of `agent` with the most room.
    #[serde(default)]
    pub account: Option<String>,
    /// Caps: at most this many runs a day (None = no cap).
    #[serde(default)]
    pub max_per_day: Option<u32>,
    /// Skip a scheduled run when the account has less than this % of its limit left.
    #[serde(default)]
    pub min_room: Option<u32>,
    /// The local minute it last ran on schedule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run: Option<String>,
}

impl Core {
    pub fn templates(&self) -> Vec<Template> {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).templates.clone()
    }

    pub fn template_save(&self, mut t: Template) -> Result<Template, String> {
        t.name = t.name.trim().to_string();
        if t.name.is_empty() {
            return Err("Give the template a name.".into());
        }
        if let Some(a) = &t.account {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let p = db.profiles.iter().find(|p| p.id == *a).ok_or("That account is gone.")?;
            if matches!(p.agent.as_str(), "web" | "chat" | "shell") {
                return Err("Pick a coding agent or an SSH account.".into());
            }
            t.agent = p.agent.clone();
        }
        if crate::agents::find(&t.agent).is_none() && t.agent != crate::agents::SSH {
            return Err("Unknown agent.".into());
        }
        t.prompt = t.prompt.trim().to_string();
        t.folder = t.folder.map(|f| f.trim().to_string()).filter(|f| !f.is_empty());
        if t.agent != "claude" {
            t.structured = false;
        }
        if !t.structured {
            t.mode = None;
        }
        t.model = t.model.filter(|m| crate::valid_model(m));
        t.schedule = t.schedule.map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
        t.on = t.on.filter(|o| o == "issue" || o == "ci");
        if t.on.is_some() && t.folder.is_none() {
            return Err("An agent that runs on GitHub events needs a folder.".into());
        }
        if let Some(x) = &t.schedule {
            crate::automation::Cron::parse(x).map_err(|e| format!("Schedule: {e}"))?;
            if t.folder.is_none() {
                return Err("A scheduled agent needs a folder.".into());
            }
        }
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if t.id.is_empty() {
            t.id = new_id();
            db.templates.push(t.clone());
        } else {
            let slot = db.templates.iter_mut().find(|x| x.id == t.id).ok_or("Template not found.")?;
            *slot = t.clone();
        }
        self.store.save(&db)?;
        Ok(t)
    }

    pub fn template_delete(&self, id: &str) -> Result<(), String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        db.templates.retain(|t| t.id != id);
        self.store.save(&db)
    }

    /// A template from how this chat is set up (its agent, worktree, view, mode, folder).
    pub fn template_from_chat(&self, chat_id: &str, name: &str, prompt: &str) -> Result<Template, String> {
        safe_id(chat_id)?;
        let t = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = db.chats.iter().find(|c| c.id == chat_id).ok_or("Chat not found.")?;
            let p = db.profiles.iter().find(|p| p.id == c.profile_id).ok_or("Account not found.")?;
            Template {
                id: String::new(),
                name: name.into(),
                agent: p.agent.clone(),
                worktree: c.branch.is_some(),
                structured: c.structured,
                mode: c.mode.clone(),
                prompt: prompt.into(),
                folder: Some(c.origin.clone().unwrap_or(c.cwd.clone())),
                model: c.agent_model.clone(),
                ..Default::default()
            }
        };
        self.template_save(t)
    }

    /// Opens a chat from a template: on its agent's roomiest account, in `folder`
    /// (or the template's), with its view and mode. Sends the starter prompt.
    pub fn template_use(&self, id: &str, folder: Option<&str>) -> Result<Chat, String> {
        self.template_run(id, folder, false, None)
    }

    fn template_run(&self, id: &str, folder: Option<&str>, scheduled: bool, event: Option<&str>) -> Result<Chat, String> {
        let t = self.templates().into_iter().find(|t| t.id == id).ok_or("Template not found.")?;
        if let Some(max) = t.max_per_day {
            let day = crate::now_ms().saturating_sub(24 * 3600 * 1000);
            let n = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).agent_runs.iter().filter(|r| r.template_id == t.id && r.started_at > day && !r.chat_id.is_empty()).count() as u32;
            if n >= max {
                return Err(format!("{} already ran {n} times today (its cap).", t.name));
            }
        }
        let folder = folder.map(str::trim).filter(|f| !f.is_empty()).map(String::from).or(t.folder.clone()).ok_or("Pick a folder.")?;
        let pid = match &t.account {
            Some(a) => {
                let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let p = db.profiles.iter().find(|p| p.id == *a).ok_or("That agent's account is gone; edit the agent.")?;
                crate::guard::check(&db, p, &folder)?;
                p.id.clone()
            }
            None => self.roomiest_for(&t.agent, &folder).ok_or_else(|| format!("No {} account with room for that folder.", t.agent))?.0,
        };
        if scheduled {
            if let Some(min) = t.min_room {
                let left = self.room_left(&pid);
                if left < min {
                    return Err(format!("Skipped {}: the account has {left}% left (needs {min}%).", t.name));
                }
            }
        }
        let chat = self.create_chat(&pid, &folder, t.worktree, None)?;
        {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.agent_runs.push(AgentRun { id: new_id(), template_id: t.id.clone(), name: t.name.clone(), chat_id: chat.id.clone(), folder: folder.clone(), started_at: crate::now_ms(), scheduled, outcome: None });
            let n = db.agent_runs.len();
            if n > 200 {
                db.agent_runs.drain(0..n - 200);
            }
            let _ = self.store.save(&db);
        }
        if let Some(m) = t.model.as_deref().filter(|m| crate::valid_model(m)) {
            let _ = self.set_chat_options(&chat.id, Some(m.to_string()), None);
        }
        if t.structured {
            self.make_structured(&chat.id)?;
            if let Some(m) = &t.mode {
                self.structured_set_mode(&chat.id, m)?;
            }
        }
        let notes = self.project_notes(&folder);
        let mut full = t.prompt.clone();
        if !notes.trim().is_empty() {
            full = format!("Project notes (shared by every agent here):\n{}\n\n{full}", notes.trim());
        }
        if let Some(e) = event {
            full = format!("{full}\n\n{e}");
        }
        if !full.trim().is_empty() {
            let p = if t.structured { full.clone() } else { full.split_whitespace().collect::<Vec<_>>().join(" ") };
            self.send_prompt(&chat.id, &p)?;
        }
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(db.chats.iter().find(|c| c.id == chat.id).cloned().unwrap_or(chat))
    }

    /// Repository root per chat: its worktree's origin, else the git root of its
    /// folder, else the folder itself.
    pub fn chat_projects(&self) -> HashMap<String, String> {
        let chats: Vec<(String, Option<String>, String)> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.chats.iter().filter(|c| !c.archived).map(|c| (c.id.clone(), c.origin.clone(), c.cwd.clone())).collect()
        };
        chats.into_iter().map(|(id, origin, cwd)| (id, origin.unwrap_or_else(|| git_root(&cwd)))).collect()
    }
}

/// Cached: `git rev-parse` per folder costs a process.
fn git_root(dir: &str) -> String {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(r) = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(dir) {
        return r.clone();
    }
    let root = if Path::new(dir).is_dir() {
        crate::env::tool("git")
            .args(["-C", dir, "rev-parse", "--show-toplevel"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| dir.to_string())
    } else {
        dir.to_string()
    };
    cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(dir.into(), root.clone());
    root
}

/// This minute, then each one back to `before` (at most an hour), newest first.
fn minutes_since(before: Option<chrono::DateTime<chrono::Local>>, now: chrono::DateTime<chrono::Local>) -> Vec<chrono::DateTime<chrono::Local>> {
    let back = before.map_or(0, |b| (now.timestamp().div_euclid(60) - b.timestamp().div_euclid(60)).clamp(0, 60));
    (0..=back).map(|m| now - chrono::Duration::minutes(m)).collect()
}

impl Core {
    /// Every tick: start each agent whose schedule came round since the last tick. The Mac may have
    /// been asleep, or a tick slow: up to an hour late still runs, once.
    pub(crate) fn run_agent_schedules(&self) {
        static LAST: std::sync::Mutex<Option<chrono::DateTime<chrono::Local>>> = std::sync::Mutex::new(None);
        let now_l = chrono::Local::now();
        let before = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).replace(now_l);
        let minutes = minutes_since(before, now_l);
        let stamp = |t: &chrono::DateTime<chrono::Local>| t.format("%Y-%m-%d %H:%M").to_string();
        let due: Vec<String> = {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut ids = Vec::new();
            for t in db.templates.iter_mut() {
                let (Some(expr), Some(_)) = (t.schedule.as_deref(), t.folder.as_deref()) else { continue };
                let Ok(c) = crate::automation::Cron::parse(expr) else { continue };
                let Some(minute) = minutes.iter().find(|m| c.matches(*m)).map(stamp) else { continue };
                if t.last_run.as_deref().is_none_or(|l| l < minute.as_str()) {
                    t.last_run = Some(minute);
                    ids.push(t.id.clone());
                }
            }
            if !ids.is_empty() {
                let _ = self.store.save(&db);
            }
            ids
        };
        for id in due {
            if let Err(e) = self.template_run(&id, None, true, None) {
                self.log_skip(&id, &e);
            }
        }
    }

    /// Some agent runs on a schedule: the Mac should stay awake for it.
    pub fn has_scheduled_agents(&self) -> bool {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).templates.iter().any(|t| (t.schedule.is_some() || t.on.is_some()) && t.folder.is_some())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRun {
    pub id: String,
    pub template_id: String,
    pub name: String,
    pub chat_id: String,
    pub folder: String,
    pub started_at: u64,
    #[serde(default)]
    pub scheduled: bool,
    /// "merged" | "discarded" | "skipped: …" once you've acted on it.
    #[serde(default)]
    pub outcome: Option<String>,
}

/// A run as the feed shows it: live state and what it changed.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    #[serde(flatten)]
    pub run: AgentRun,
    pub running: bool,
    pub title: Option<String>,
    pub branch: Option<String>,
    /// "3 files changed, 40 insertions(+), 2 deletions(-)"
    pub changes: Option<String>,
}

impl Core {
    fn log_skip(&self, template_id: &str, why: &str) {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(t) = db.templates.iter().find(|t| t.id == template_id).cloned() else { return };
        db.agent_runs.push(AgentRun { id: new_id(), template_id: t.id, name: t.name, chat_id: String::new(), folder: t.folder.unwrap_or_default(), started_at: crate::now_ms(), scheduled: true, outcome: Some(format!("skipped: {why}")) });
        let n = db.agent_runs.len();
        db.agent_runs.drain(..n.saturating_sub(200));
        let _ = self.store.save(&db);
    }

    /// Newest first, with what each changed.
    pub fn agent_runs(&self) -> Vec<RunView> {
        let (runs, chats) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (db.agent_runs.clone(), db.chats.clone())
        };
        runs.into_iter()
            .rev()
            .take(60)
            .map(|r| {
                let c = chats.iter().find(|c| c.id == r.chat_id);
                let running = c.is_some_and(|c| self.sessions.is_running(&c.id) || self.structured.is_running(&c.id));
                let changes = c.and_then(|c| {
                    let base = c.base.clone().unwrap_or_else(|| "HEAD".into());
                    let o = crate::env::tool("git").args(["diff", "--shortstat", &base]).current_dir(&c.cwd).output().ok()?;
                    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    (!s.is_empty()).then_some(s)
                });
                RunView { title: c.map(|c| c.title.clone()), branch: c.and_then(|c| c.branch.clone()), running, changes, run: r }
            })
            .collect()
    }

    /// Merge the run's branch back (worktree runs) or just mark it kept.
    pub fn agent_run_keep(&self, run_id: &str) -> Result<String, String> {
        let r = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).agent_runs.iter().find(|r| r.id == run_id).cloned().ok_or("Run not found.")?;
        let has_branch = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().any(|c| c.id == r.chat_id && c.branch.is_some());
        let msg = if has_branch { self.chat_merge(&r.chat_id)? } else { "Kept".into() };
        self.set_run_outcome(run_id, "merged");
        Ok(msg)
    }

    /// Throw the run's work away: deletes its chat (and worktree). Returns what became of the worktree.
    pub fn agent_run_discard(&self, run_id: &str) -> Result<Option<String>, String> {
        let r = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).agent_runs.iter().find(|r| r.id == run_id).cloned().ok_or("Run not found.")?;
        let there = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().any(|c| c.id == r.chat_id);
        let note = if there { self.delete_chat(&r.chat_id)? } else { None };
        self.set_run_outcome(run_id, "discarded");
        Ok(note)
    }

    fn set_run_outcome(&self, run_id: &str, o: &str) {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(r) = db.agent_runs.iter_mut().find(|r| r.id == run_id) {
            r.outcome = Some(o.into());
        }
        let _ = self.store.save(&db);
    }
}

// ---- GitHub triggers and project notes ------------------------------------------------

fn gh(dir: &str, args: &[&str]) -> Option<serde_json::Value> {
    // The tick waits for this: a hung gh must not stop every schedule.
    let out = crate::run_with_timeout(crate::env::tool("gh").args(args).current_dir(dir), std::time::Duration::from_secs(20))?;
    serde_json::from_slice(&out).ok()
}

/// A run of the repo's own code. A stranger's pull request comes from a fork, and its log is theirs to write.
fn own_run(r: &serde_json::Value) -> bool {
    let (head, repo) = (r.pointer("/head_repository/full_name").and_then(|x| x.as_str()), r.pointer("/repository/full_name").and_then(|x| x.as_str()));
    head.is_some() && head == repo
}

/// Newest trusted event for `on` in `dir`: (marker, text handed to the agent).
fn newest_event(dir: &str, on: &str) -> Option<(String, String)> {
    match on {
        "issue" => {
            // Only people with a stake in the repo: issue text goes straight into an agent's prompt.
            let v = gh(dir, &["api", "repos/{owner}/{repo}/issues?state=open&sort=created&direction=desc&per_page=10"])?;
            let i = v.as_array()?.iter().find(|i| i.get("pull_request").is_none() && matches!(i["author_association"].as_str(), Some("OWNER" | "MEMBER" | "COLLABORATOR")))?;
            let n = i["number"].as_u64()?;
            let body: String = i["body"].as_str().unwrap_or("").chars().take(4000).collect();
            Some((n.to_string(), format!("GitHub issue #{n}: {}\n\n{body}", i["title"].as_str().unwrap_or(""))))
        }
        "ci" => {
            let v = gh(dir, &["api", "repos/{owner}/{repo}/actions/runs?status=failure&per_page=20"])?;
            let r = v["workflow_runs"].as_array()?.iter().find(|r| own_run(r))?;
            let id = r["id"].as_u64()?;
            Some((id.to_string(), format!("CI failed: “{}” on branch {} (run {id}). See why with `gh run view {id} --log-failed`, then fix it.", r["name"].as_str().unwrap_or("workflow"), r["head_branch"].as_str().unwrap_or("?"))))
        }
        _ => None,
    }
}

impl Core {
    /// Every 3 minutes: GitHub events for agents that watch them. The first look only
    /// records the newest event, so turning a trigger on doesn't replay old ones.
    pub(crate) fn run_agent_triggers(&self) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static LAST: AtomicU64 = AtomicU64::new(0);
        let now = crate::now_ms();
        if now.saturating_sub(LAST.load(Ordering::Relaxed)) < 180_000 {
            return;
        }
        LAST.store(now, Ordering::Relaxed);
        let watch: Vec<(String, String, String, Option<String>)> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.templates.iter().filter_map(|t| Some((t.id.clone(), t.on.clone()?, t.folder.clone()?, t.seen.clone()))).collect()
        };
        for (id, on, folder, seen) in watch {
            let Some((marker, text)) = newest_event(&folder, &on) else { continue };
            if seen.as_deref() == Some(marker.as_str()) {
                continue;
            }
            {
                let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Some(t) = db.templates.iter_mut().find(|t| t.id == id) {
                    t.seen = Some(marker);
                }
                let _ = self.store.save(&db);
            }
            if seen.is_some() {
                if let Err(e) = self.template_run(&id, None, true, Some(&text)) {
                    self.log_skip(&id, &e);
                }
            }
        }
    }

    fn notes_path(&self, folder: &str) -> std::path::PathBuf {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        folder.trim_end_matches('/').hash(&mut h);
        self.data_dir.join("notes").join(format!("{:016x}.md", h.finish()))
    }

    /// Shared notes for a project: decisions, conventions, "don't touch X".
    pub fn project_notes(&self, folder: &str) -> String {
        std::fs::read_to_string(self.notes_path(folder)).unwrap_or_default()
    }

    pub fn set_project_notes(&self, folder: &str, text: &str) -> Result<(), String> {
        if text.len() > 20_000 {
            return Err("Keep project notes under 20,000 characters.".into());
        }
        let p = self.notes_path(folder);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(p, text).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod trigger_tests {
    #[test]
    fn a_schedule_missed_while_asleep_still_comes_round() {
        let now = chrono::Local::now();
        assert_eq!(super::minutes_since(None, now).len(), 1);
        assert_eq!(super::minutes_since(Some(now), now), vec![now]);
        assert_eq!(super::minutes_since(Some(now - chrono::Duration::minutes(5)), now).len(), 6);
        assert_eq!(super::minutes_since(Some(now - chrono::Duration::days(2)), now).len(), 61);
    }

    #[test]
    fn ci_runs_from_forks_dont_count() {
        let r = |head: serde_json::Value| serde_json::json!({ "head_repository": head, "repository": { "full_name": "me/app" } });
        assert!(super::own_run(&r(serde_json::json!({ "full_name": "me/app" }))));
        assert!(!super::own_run(&r(serde_json::json!({ "full_name": "them/app" }))) && !super::own_run(&r(serde_json::Value::Null)));
    }
}
