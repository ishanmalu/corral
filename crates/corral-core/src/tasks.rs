//! Task board: tasks move To do → Running → Review → Done. Starting one opens a
//! chat in its own git worktree on the account of its agent with the most room
//! and sends the prompt; when that chat's turn ends with no autopilot work left,
//! the task moves to Review (after its optional done-check command runs).
use crate::{new_id, now, safe_id, Core};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const TODO: &str = "todo";
pub const RUNNING: &str = "running";
pub const REVIEW: &str = "review";
pub const DONE: &str = "done";
const STATUSES: [&str; 4] = [TODO, RUNNING, REVIEW, DONE];
const CHECK_TIMEOUT: Duration = Duration::from_secs(600);
/// The done check that tests the task's pages in Blood Browser. The agent writes the script.
pub const PAGE_CHECK: &str = "sh .corral/page-check.sh";
/// Sent with the prompt of such a task. One line, like every prompt.
const PAGE_CHECK_ASK: &str = "When the work is done, write a test of the pages you changed, in two files (update them if they are there): .corral/page-check.sh and .corral/page-check.js. Keep them out of git: put a * in .corral/.gitignore. Corral runs the first with sh from this folder when your turn ends. It must start this folder's own dev server on a free port (the usual one may serve another copy of the project), stop that server on exit with trap, wait until it answers, put the port in a copy of the .js file (that file can't read the environment), run it with: blood-browser run THE_COPY --allow-private-networks --window-size 1280x800 --download-dir \"$CORRAL_PICTURES\" and exit with its exit code. The .js file is the body of an async function with a page object: await page.goto(url), page.click(selector), page.fill(selector, value), page.wait({ selector, timeoutMs }), page.evaluate(() => ...) and page.screenshot('name.png'). Throw an Error when something is wrong. Click never waits: if another element covers the target, wait and try again. Wait until animations end before a picture. Take at most 4 pictures. Open only local pages. Some WebGL games fail to start there: test the canvas mode if the game has one, else say in your reply that this test can't cover the game. Run it once yourself with CORRAL_PICTURES set to a new temporary folder, and fix what fails.";
/// Largest picture shown on a task's card.
const MAX_PICTURE: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub folder: String,
    /// "claude" | "codex": any account of it.
    pub agent: String,
    /// Shell command run in the chat's folder when a turn ends (exit 0 = passes).
    #[serde(default)]
    pub check: Option<String>,
    pub status: String,
    #[serde(default)]
    pub chat_id: Option<String>,
    #[serde(default)]
    pub check_result: Option<CheckResult>,
    /// Last thing that went wrong (dispatch failed, merge failed…), or where it runs.
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub order: i64,
    pub created_at: u64,
    pub updated_at: u64,
    /// The chat that left this undone (leftovers.rs). None: you added it.
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub from_title: Option<String>,
    /// The step as the agent worded it, to find it again when a turn ends.
    #[serde(default)]
    pub left: Option<String>,
    /// plan | reply
    #[serde(default)]
    pub source: Option<String>,
    /// Only you can do it.
    #[serde(default)]
    pub yours: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub ok: bool,
    /// Last lines of its output.
    pub output: String,
    pub at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    #[serde(default)]
    pub tasks: Vec<Task>,
    /// Start To do tasks on their own, up to `max_running` at once.
    #[serde(default)]
    pub auto_dispatch: bool,
    #[serde(default = "two")]
    pub max_running: u32,
    /// Put what chats leave undone in To do.
    #[serde(default = "yes")]
    pub collect_left: bool,
    /// Collected steps you deleted ("chat|step").
    #[serde(default)]
    pub hidden: Vec<String>,
}

fn yes() -> bool {
    true
}

fn two() -> u32 {
    2
}

impl Default for Board {
    fn default() -> Self {
        Self { tasks: vec![], auto_dispatch: false, max_running: 2, collect_left: true, hidden: vec![] }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskInput {
    #[serde(default)]
    pub id: Option<String>,
    pub title: String,
    pub prompt: String,
    pub folder: String,
    pub agent: String,
    #[serde(default)]
    pub check: Option<String>,
}

/// One line: typed into a terminal, a newline would send the prompt early.
fn one_line(p: &str) -> String {
    p.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// In the script of a task's page check. Without it, an earlier task's script could pass this one.
fn page_check_mark(id: &str) -> String {
    format!("# corral task {id}")
}

impl Task {
    /// What the agent is told: the prompt, and how to write the page check when the task has one.
    pub(crate) fn ask(&self) -> String {
        let p = one_line(&self.prompt);
        if self.check.as_deref() == Some(PAGE_CHECK) { format!("{p} {PAGE_CHECK_ASK} Put this line in the .sh file, so Corral knows that it tests this task: {}", page_check_mark(&self.id)) } else { p }
    }
}

impl Core {
    fn pictures_dir(&self, id: &str) -> Result<std::path::PathBuf, String> {
        Ok(self.data_dir.join("page-checks").join(safe_id(id)?))
    }

    /// Runs a task's done check in `dir`. A page check gets an empty folder for its pictures.
    fn run_task_check(&self, id: &str, cmd: &str, dir: &str) -> (bool, String) {
        let mut cmd = cmd.to_string();
        if cmd == PAGE_CHECK {
            let Ok(p) = self.pictures_dir(id) else { return (false, "Bad task.".into()) };
            let _ = std::fs::remove_dir_all(&p);
            // Else its files block "Merge & done", or land in the project.
            let ignore = std::path::Path::new(dir).join(".corral/.gitignore");
            if !ignore.exists() {
                let _ = std::fs::write(ignore, "*\n");
            }
            if !std::fs::read_to_string(std::path::Path::new(dir).join(".corral/page-check.sh")).is_ok_and(|s| s.contains(&page_check_mark(id))) {
                return (false, "The agent wrote no page check for this task.".into());
            }
            if let Err(e) = std::fs::create_dir_all(&p) {
                return (false, format!("No folder for the pictures: {e}"));
            }
            cmd = format!("CORRAL_PICTURES='{}' {cmd}", p.to_string_lossy().replace('\'', "'\\''"));
        }
        crate::automation::run_check(&cmd, std::path::Path::new(dir), CHECK_TIMEOUT)
    }

    /// The pictures of a task's last page check, as data addresses. At most 4.
    pub fn task_pictures(&self, id: &str) -> Result<Vec<String>, String> {
        use base64::Engine;
        let Ok(files) = std::fs::read_dir(self.pictures_dir(id)?) else { return Ok(vec![]) };
        // `metadata` of an entry doesn't follow links: only pictures that are really there.
        let mut files: Vec<_> = files.flatten().filter(|f| f.path().extension().is_some_and(|x| x == "png") && f.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_PICTURE)).map(|f| f.path()).collect();
        files.sort();
        Ok(files.iter().take(4).filter_map(|f| std::fs::read(f).ok()).map(|b| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b))).collect())
    }

    /// A running task whose chat has a question open says so in its note (not saved).
    pub fn task_board(&self) -> Board {
        let mut b = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).tasks.clone();
        for t in b.tasks.iter_mut().filter(|t| t.status == RUNNING) {
            if t.chat_id.as_deref().is_some_and(|c| self.waiting_on_you(c)) {
                let ask = "Waiting for your answer in its chat";
                t.note = Some(t.note.take().map_or(ask.into(), |n| format!("{n} · {ask}")));
            }
        }
        b
    }

    pub(crate) fn edit_task<T>(&self, id: &str, f: impl FnOnce(&mut Task) -> T) -> Result<T, String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let t = db.tasks.tasks.iter_mut().find(|t| t.id == id).ok_or("Task not found.")?;
        let r = f(t);
        t.updated_at = now();
        self.store.save(&db)?;
        Ok(r)
    }

    pub(crate) fn task(&self, id: &str) -> Result<Task, String> {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).tasks.tasks.iter().find(|t| t.id == id).cloned().ok_or_else(|| "Task not found.".into())
    }

    /// Adds a task (no id) or edits one.
    pub fn task_save(&self, input: TaskInput) -> Result<Task, String> {
        let title = input.title.trim().to_string();
        let prompt = input.prompt.trim().to_string();
        let folder = input.folder.trim().to_string();
        if prompt.is_empty() {
            return Err("Say what the task should do.".into());
        }
        if folder.is_empty() {
            return Err("Pick a folder.".into());
        }
        if input.agent != "claude" && input.agent != "codex" {
            return Err("Tasks run on Claude Code or Codex.".into());
        }
        let title = if title.is_empty() { prompt.chars().take(60).collect() } else { title };
        let check = input.check.map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
        let saved = {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let saved = match input.id.as_deref().filter(|i| !i.is_empty()) {
                Some(id) => {
                    let t = db.tasks.tasks.iter_mut().find(|t| t.id == id).ok_or("Task not found.")?;
                    t.title = title;
                    t.prompt = prompt;
                    t.folder = folder;
                    t.agent = input.agent;
                    t.check = check;
                    if t.status == TODO {
                        t.note = None;
                    }
                    t.updated_at = now();
                    t.clone()
                }
                None => {
                    let order = db.tasks.tasks.iter().filter(|t| t.status == TODO).map(|t| t.order).max().unwrap_or(0) + 1;
                    let t = Task { id: new_id(), title, prompt, folder, agent: input.agent, check, status: TODO.into(), chat_id: None, check_result: None, note: None, order, created_at: now(), updated_at: now(), from: None, from_title: None, left: None, source: None, yours: false };
                    db.tasks.tasks.push(t.clone());
                    t
                }
            };
            self.store.save(&db)?;
            saved
        };
        self.task_auto_dispatch();
        Ok(saved)
    }

    pub fn task_delete(&self, id: &str) -> Result<(), String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Ok(p) = self.pictures_dir(id) {
            let _ = std::fs::remove_dir_all(p);
        }
        crate::leftovers::hide(&mut db.tasks, id);
        db.tasks.tasks.retain(|t| t.id != id);
        self.store.save(&db)
    }

    pub fn task_set_auto(&self, auto_dispatch: bool, max_running: u32) -> Result<Board, String> {
        {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.tasks.auto_dispatch = auto_dispatch;
            db.tasks.max_running = max_running.clamp(1, 10);
            self.store.save(&db)?;
        }
        self.task_auto_dispatch();
        Ok(self.task_board())
    }

    /// Drag between columns (and within one: `before` = the task to land above).
    /// Into Running starts it; into Done just marks it done (no merge).
    pub fn task_move(&self, id: &str, status: &str, before: Option<&str>) -> Result<Task, String> {
        if !STATUSES.contains(&status) {
            return Err("Unknown column.".into());
        }
        let cur = self.task(id)?;
        if status == RUNNING && cur.status != RUNNING {
            return self.task_start(id);
        }
        {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut col: Vec<String> = {
                let mut v: Vec<&Task> = db.tasks.tasks.iter().filter(|t| t.status == status && t.id != id).collect();
                v.sort_by_key(|t| t.order);
                v.into_iter().map(|t| t.id.clone()).collect()
            };
            let at = before.and_then(|b| col.iter().position(|x| x == b)).unwrap_or(col.len());
            col.insert(at, id.to_string());
            for t in db.tasks.tasks.iter_mut() {
                if let Some(i) = col.iter().position(|x| *x == t.id) {
                    t.order = i as i64;
                }
                if t.id == id && t.status != status {
                    t.status = status.into();
                    t.updated_at = now();
                    if status == TODO {
                        // Back to To do: a fresh start next time.
                        t.note = None;
                        t.check_result = None;
                        t.chat_id = None;
                    }
                }
            }
            self.store.save(&db)?;
        }
        if cur.status == RUNNING {
            self.task_auto_dispatch();
        }
        self.task(id)
    }

    /// Picks the account and folder, opens a worktree chat, sends the prompt.
    pub fn task_start(&self, id: &str) -> Result<Task, String> {
        self.task_start_on(id, None)
    }

    /// `profile`: this account instead of the roomiest (task chains).
    pub(crate) fn task_start_on(&self, id: &str, profile: Option<&str>) -> Result<Task, String> {
        let t = self.task(id)?;
        // Left by a chat: that chat goes on with it.
        if let Some(r) = t.from.as_deref().filter(|_| profile.is_none()).and_then(|c| self.continue_left(c, &[id.to_string()])) {
            r?;
            return self.task(id);
        }
        // Taken before the chat is made, so two starts at once can't both go.
        let mine = self.edit_task(id, |x| {
            let free = x.status != RUNNING;
            if free {
                (x.status, x.chat_id, x.note) = (RUNNING.into(), None, None);
            }
            free
        })?;
        if !mine {
            return self.task(id);
        }
        let mut opened = false;
        let result = (|| {
            let (pid, name) = match profile {
                Some(p) => self.chat_profile_by_id(p).ok_or("That account is gone.")?,
                None => self.roomiest_for(&t.agent, &t.folder).map(|x| (x.0, x.1)).ok_or_else(|| format!("No {} account with room left for this folder.", t.agent))?,
            };
            // Its own worktree when the folder is a git repo; otherwise right in the folder.
            let chat = match self.create_chat(&pid, &t.folder, true, None) {
                Ok(c) => c,
                Err(e) if e.contains("isn't a git repo") => self.create_chat(&pid, &t.folder, false, None)?,
                Err(e) => return Err(e),
            };
            let _ = self.rename_chat(&chat.id, &t.title);
            opened = true;
            self.edit_task(id, |x| {
                x.chat_id = Some(chat.id.clone());
                x.note = Some(format!("on {name}"));
                x.check_result = None;
            })?;
            self.send_prompt(&chat.id, &t.ask()).map_err(|e| format!("Chat opened but the prompt didn't go out: {e}"))
        })();
        if let Err(e) = result {
            let _ = self.edit_task(id, |x| {
                if !opened {
                    (x.status, x.chat_id) = (TODO.into(), t.chat_id.clone());
                }
                x.note = Some(e.clone());
            });
            return Err(e);
        }
        self.task(id)
    }

    /// Review → Done. `merge`: merge the chat's branch back first.
    pub fn task_done(&self, id: &str, merge: bool) -> Result<String, String> {
        let t = self.task(id)?;
        let msg = match (merge, &t.chat_id) {
            (true, Some(c)) => match self.chat_merge(c) {
                Ok(m) => m,
                Err(e) => {
                    let _ = self.edit_task(id, |x| x.note = Some(e.clone()));
                    return Err(e);
                }
            },
            _ => "Marked done".into(),
        };
        self.task_move(id, DONE, None)?;
        Ok(msg)
    }

    /// Account of `agent` with the most room that may open `folder` (id, name, % left).
    /// An account with no usage reading yet counts as full room.
    pub fn roomiest_for(&self, agent: &str, folder: &str) -> Option<(String, String, u32)> {
        if self.smart_routing() {
            return self.route(agent, Some(folder), None).into_iter().find(|h| h.left.is_none_or(|l| l > 1)).map(|h| (h.id, h.name, h.left.unwrap_or(100)));
        }
        let ids: Vec<(String, String)> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.profiles.iter().filter(|p| p.agent == agent && crate::guard::check(&db, p, folder).is_ok()).map(|p| (p.id.clone(), p.name.clone())).collect()
        };
        ids.into_iter()
            .filter_map(|(id, name)| {
                let left = self.room_left(&id);
                (left > 1).then_some((id, name, left))
            })
            .max_by_key(|x| x.2)
    }

    /// Called from the autopilot when a chat's turn ends with nothing queued or running.
    pub(crate) fn task_turn_ended(&self, chat_id: &str) {
        if safe_id(chat_id).is_err() {
            return;
        }
        let found: Vec<Task> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).tasks.tasks.iter().filter(|t| t.status == RUNNING && t.chat_id.as_deref() == Some(chat_id)).cloned().collect();
        if found.is_empty() {
            return;
        }
        // More than one when a chat went on with several things it had left.
        for t in found {
            let result = t.check.as_ref().map(|cmd| {
                let dir = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == chat_id).map(|c| c.cwd.clone()).unwrap_or(t.folder.clone());
                let (ok, out) = self.run_task_check(&t.id, cmd, &dir);
                CheckResult { ok, output: crate::automation::tail_lines(&out, 30), at: now() }
            });
            let _ = self.edit_task(&t.id, |x| {
                x.status = REVIEW.into();
                x.check_result = result;
            });
            self.task_finished(&t.id);
        }
        self.task_auto_dispatch();
    }

    /// Running tasks whose chat has gone or stopped (deleted, crashed, Corral quit) go to Review,
    /// so they don't hold a place, or keep the Mac awake, for ever.
    pub(crate) fn tasks_left_behind(&self) {
        let alone: Vec<String> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let going = |id: &str| {
                self.sessions.is_running(id) || self.structured.is_running(id) || db.chats.iter().any(|c| c.id == id && !c.archived && (c.auto.resume_at.is_some() || !c.auto.queue.is_empty()))
            };
            // A little while, so one that's just starting or moving account isn't taken for stopped.
            db.tasks.tasks.iter().filter(|t| t.status == RUNNING && now().saturating_sub(t.updated_at) > 120_000 && !t.chat_id.as_deref().is_some_and(going)).map(|t| t.id.clone()).collect()
        };
        for id in &alone {
            let _ = self.edit_task(id, |t| {
                if t.status == RUNNING {
                    (t.status, t.note) = (REVIEW.into(), Some("Its chat stopped before saying it was done.".into()));
                }
            });
        }
        if !alone.is_empty() {
            self.task_auto_dispatch();
        }
    }

    /// With auto-dispatch on: start To do tasks (top first) until `max_running` run.
    pub(crate) fn task_auto_dispatch(&self) {
        loop {
            let next = {
                let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let b = &db.tasks;
                let running = b.tasks.iter().filter(|t| t.status == RUNNING).count() as u32;
                if !b.auto_dispatch || running >= b.max_running {
                    return;
                }
                // Skip ones that failed to start and ones a chat left (an agent's words): they wait for you.
                let mut todo: Vec<&Task> = b.tasks.iter().filter(|t| t.status == TODO && t.note.is_none() && t.from.is_none()).collect();
                todo.sort_by_key(|t| t.order);
                match todo.first() {
                    Some(t) => t.id.clone(),
                    None => return,
                }
            };
            if self.task_start(&next).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_checks_ask_for_a_script_and_keep_its_pictures() {
        let dir = std::env::temp_dir().join(format!("corral page's check {}", crate::new_id()));
        let work = dir.join("work");
        std::fs::create_dir_all(work.join(".corral")).unwrap();
        let core = Core::open(dir.join("data")).unwrap();
        let save = |check: &str| core.task_save(TaskInput { id: None, title: "".into(), prompt: "fix\nthe page".into(), folder: work.to_str().unwrap().into(), agent: "claude".into(), check: Some(check.into()) }).unwrap();
        assert_eq!(save("cargo test").ask(), "fix the page");
        let t = save(PAGE_CHECK);
        assert!(t.ask().starts_with("fix the page When the work is done, ") && !t.ask().contains('\n'));

        let run = |script: &str| {
            std::fs::write(work.join(".corral/page-check.sh"), format!("{}\n{script}", page_check_mark(&t.id))).unwrap();
            core.run_task_check(&t.id, PAGE_CHECK, work.to_str().unwrap()).0
        };
        assert!(run("for i in 1 2 3 4 5; do printf x > \"$CORRAL_PICTURES/$i.png\"; done; ln -s /etc/hosts \"$CORRAL_PICTURES/0.png\""));
        assert_eq!(core.task_pictures(&t.id).unwrap(), vec!["data:image/png;base64,eA=="; 4]);
        assert!(!run("exit 2"), "a failed script fails the check");
        assert!(core.task_pictures(&t.id).unwrap().is_empty(), "the last run's pictures only");
        assert!(core.task_pictures("../x").is_err());
        assert!(t.ask().ends_with(&page_check_mark(&t.id)));
        assert_eq!(std::fs::read_to_string(work.join(".corral/.gitignore")).unwrap_or_default(), "*\n", "its files don't block a merge or land in the project");
        std::fs::write(work.join(".corral/page-check.sh"), "exit 0").unwrap();
        assert!(!core.run_task_check(&t.id, PAGE_CHECK, work.to_str().unwrap()).0, "an earlier task's script doesn't count");
        core.task_delete(&t.id).unwrap();
        assert!(!dir.join("data/page-checks").join(&t.id).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_db_without_tasks_loads() {
        let b: Board = serde_json::from_str("{}").unwrap();
        assert_eq!(b.max_running, 2);
        assert!(!b.auto_dispatch);
    }

    /// Against the real Claude Code, not signed in, so nothing is spent and your own Claude
    /// settings stay as they are. Never answers the trust question.
    ///   cargo test -p corral-core real_claude_trust -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_claude_trust_in_a_worktree() {
        use std::sync::Arc;
        use std::time::Instant;
        // The tests beside this one put a fake `claude` in its place.
        let _bin = crate::env::TEST_BIN_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("corral-trust-real-{}", new_id()));
        let core = Arc::new(Core::open(dir.join("data")).unwrap());
        let prof = core.add_profile(crate::NewProfile { name: "Real".into(), group: "Test".into(), agent: "claude".into(), color: String::new(), isolated: true, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None }).unwrap();
        core.db.lock().unwrap().profiles.retain(|p| p.id == prof.id);
        core.auto.lock().unwrap().refreshed.insert(prof.id.clone(), now() + 3_600_000);
        let cfg = std::path::PathBuf::from(prof.config_dir.unwrap());
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join(".claude.json"), r#"{"hasCompletedOnboarding":true,"theme":"dark"}"#).unwrap();
        core.watch(Arc::new(|_| {}));
        // `own`: the project brings its own Claude settings.
        let start = |name: &str, own: bool| {
            let repo = dir.join(name);
            std::fs::create_dir_all(repo.join(".claude")).unwrap();
            std::fs::write(repo.join("README"), "hi").unwrap();
            if own {
                std::fs::write(repo.join(".claude/settings.json"), r#"{"permissions":{"allow":["Bash(ls:*)"]}}"#).unwrap();
            }
            for args in [&["init", "-q", "-b", "main"][..], &["add", "."], &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "init"]] {
                assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap().status.success(), "git {args:?}");
            }
            let t = core.task_save(TaskInput { id: None, title: name.into(), prompt: "Say hello".into(), folder: repo.to_str().unwrap().into(), agent: "claude".into(), check: None }).unwrap();
            core.task_start(&t.id).unwrap()
        };
        let screen = |t: &Task| crate::strip_ansi(&String::from_utf8_lossy(&core.sessions.buffer(t.chat_id.as_ref().unwrap()).0)).split_whitespace().collect::<String>();
        let waits = |t: &Task| core.task_board().tasks.iter().any(|x| x.id == t.id && x.note.as_deref().is_some_and(|n| n.contains("Waiting for your answer")));
        let (plain, own) = (start("plain", false), start("own", true));
        let t = Instant::now();
        while !(screen(&plain).contains("ClaudeCodev") && waits(&own)) && t.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(300));
        }
        let (a, b) = (screen(&plain), screen(&own));
        let (plain_waits, own_waits) = (waits(&plain), waits(&own));
        for t in [&plain, &own] {
            core.sessions.stop(t.chat_id.as_ref().unwrap());
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(a.contains("ClaudeCodev") && !a.contains("Itrustthis") && !plain_waits, "a plain project starts: {a}");
        assert!(b.contains("Itrustthis") && own_waits, "one with its own settings asks, and its card says so: {b}");
    }

    /// Against a fake `claude`: a task starts in a worktree on the roomiest account,
    /// moves to Review when the turn ends (check passed), and auto-dispatch keeps
    /// at most `max_running` going, starting the next one when one finishes.
    #[test]
    fn board_flow_with_a_fake_claude() {
        use crate::NewProfile;
        use std::os::unix::fs::PermissionsExt;
        use std::sync::Arc;
        use std::time::Instant;
        let _bin = crate::env::TEST_BIN_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("corral-tasks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake = bin.join("claude");
        std::fs::write(
            &fake,
            r#"#!/bin/sh
if [ "$1" = "-p" ]; then exit 1; fi
first=""; seen=0
for a in "$@"; do [ $seen = 1 ] && first="$a"; [ "$a" = "--" ] && seen=1; done
handle() {
  printf '%s\n' "$1" >> received.txt
  printf 'working\t\n' >> "$CORRAL_EVENTS"
  case "$1" in *slow*) sleep 2 ;; *trust*) printf 'Trust this repository?\n❯ No, exit\n  Yes, I trust this repository\n'; read -r _ ;; esac
  echo "ok: $1"
  printf 'stop\t\n' >> "$CORRAL_EVENTS"
}
[ -n "$first" ] && handle "$first"
while IFS= read -r line; do handle "$line"; done
"#,
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        *crate::env::TEST_BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(bin.clone());

        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap().status.success(), "git {args:?}");
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("README"), "hi").unwrap();
        git(&["add", "."]);
        git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "init"]);

        let core = Arc::new(Core::open(dir.join("data")).unwrap());
        let add = |name: &str| {
            core.add_profile(NewProfile { name: name.into(), group: "Test".into(), agent: "claude".into(), color: String::new(), isolated: true, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None }).unwrap()
        };
        let busy = add("Busy");
        let roomy = add("Roomy");
        // Only the two test accounts (not the automatic one on your real login).
        core.db.lock().unwrap().profiles.retain(|p| p.id == busy.id || p.id == roomy.id);
        let usage = |p: &str, used: u32| std::fs::write(core.hooks.usage_for(p), format!(r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{used}}}}}}}"#)).unwrap();
        std::fs::create_dir_all(&core.hooks.usage).unwrap();
        usage(&busy.id, 80);
        usage(&roomy.id, 20);
        // Don't let a background refresh rewrite those readings.
        for p in [&busy.id, &roomy.id] {
            core.auto.lock().unwrap().refreshed.insert(p.clone(), now() + 3_600_000);
        }
        assert_eq!(core.roomiest_for("claude", repo.to_str().unwrap()).map(|x| x.0), Some(roomy.id.clone()));
        core.watch(Arc::new(|_| {}));

        let wait = |what: &str, ok: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !ok() {
                assert!(t.elapsed() < Duration::from_secs(25), "timed out waiting for {what}: {:?}", core.task_board().tasks);
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        let status = |id: &str| core.task(id).unwrap().status;
        let input = |title: &str, prompt: &str| TaskInput { id: None, title: title.into(), prompt: prompt.into(), folder: repo.to_str().unwrap().into(), agent: "claude".into(), check: Some("grep -q hello received.txt".into()) };

        // To do → Running: a worktree chat on the roomy account, prompt sent.
        let t = core.task_save(input("Say hello", "say hello")).unwrap();
        assert_eq!(t.status, TODO);
        // Pressed twice at once: one chat.
        let before = core.db.lock().unwrap().chats.len();
        std::thread::scope(|s| (0..4).for_each(|_| { s.spawn(|| core.task_start(&t.id).unwrap()); }));
        assert_eq!(core.db.lock().unwrap().chats.len(), before + 1);
        let t = core.task(&t.id).unwrap();
        assert_eq!(t.status, RUNNING);
        let chat = core.db.lock().unwrap().chats.iter().find(|c| Some(&c.id) == t.chat_id.as_ref()).cloned().unwrap();
        assert_eq!(chat.profile_id, roomy.id);
        assert!(chat.branch.is_some(), "runs in its own worktree");
        assert_eq!(chat.title, "Say hello");

        // Running → Review once the turn ends; the check ran in the worktree.
        wait("review", &|| status(&t.id) == REVIEW);
        assert!(core.task(&t.id).unwrap().check_result.unwrap().ok);
        assert_eq!(core.task_done(&t.id, false).unwrap(), "Marked done");
        assert_eq!(status(&t.id), DONE);

        // Auto-dispatch, one at a time: the second starts when the first is in Review.
        core.task_set_auto(true, 1).unwrap();
        let a = core.task_save(input("A", "slow hello a")).unwrap();
        let b = core.task_save(input("B", "hello b")).unwrap();
        assert_eq!(status(&a.id), RUNNING);
        assert_eq!(status(&b.id), TODO);
        wait("B to start after A", &|| status(&a.id) == REVIEW && status(&b.id) != TODO);
        wait("B in review", &|| status(&b.id) == REVIEW);

        // Claude asks something first: the card says so.
        let q = core.task_save(input("Q", "trust hello")).unwrap();
        wait("the card to say it waits", &|| core.task_board().tasks.iter().any(|t| t.id == q.id && t.status == RUNNING && t.note.as_deref() == Some("on Roomy · Waiting for your answer in its chat")));

        // Review → back to To do clears the link.
        let back = core.task_move(&a.id, TODO, None).unwrap();
        assert!(back.chat_id.is_none());

        for c in core.db.lock().unwrap().chats.iter() {
            core.sessions.stop(&c.id);
        }
        *crate::env::TEST_BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
