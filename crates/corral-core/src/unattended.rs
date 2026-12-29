//! Safe unattended work: keep the Mac awake while there is work, task chains
//! ("when A finishes, start B"), and the "While you were away" summary.
//! Checkpoints (checkpoints.rs) and safe-command lists (safety.rs) are wired in
//! from here too, through [`Core::unattended_event`].
//!
//! Saved in `unattended.json`: { keepAwake, chains: { taskA: { next, profileId } },
//! lastActive (ms), notifiedAt (ms), log: [{ at, kind, chatId, title, detail }] }.
use crate::{now, safe_id, Core, CoreEvent};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// Gone this long without touching Corral counts as away.
pub const AWAY_AFTER: u64 = 10 * 60 * 1000;
const LOG_MAX: usize = 300;
/// A pending approval keeps the Mac awake (so the phone can answer it) this long.
const APPROVAL_AWAKE: u64 = 2 * 3600 * 1000;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Chain {
    pub next: String,
    /// Start the next task on this account instead of the roomiest one.
    #[serde(default)]
    pub profile_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AwayItem {
    pub at: u64,
    /// finished | failed | needs
    pub kind: String,
    pub chat_id: String,
    pub title: String,
    #[serde(default)]
    pub detail: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    #[serde(default)]
    pub keep_awake: bool,
    #[serde(default)]
    pub chains: BTreeMap<String, Chain>,
    #[serde(default)]
    pub last_active: u64,
    #[serde(default)]
    pub notified_at: u64,
    #[serde(default)]
    pub log: Vec<AwayItem>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AwaySummary {
    pub since: u64,
    pub finished: Vec<AwayItem>,
    pub failed: Vec<AwayItem>,
    pub needs: Vec<AwayItem>,
}

impl AwaySummary {
    pub fn is_empty(&self) -> bool {
        self.finished.is_empty() && self.failed.is_empty() && self.needs.is_empty()
    }
    pub fn line(&self) -> String {
        let mut parts = vec![];
        for (n, w) in [(self.finished.len(), "finished"), (self.failed.len(), "failed"), (self.needs.len(), "need you")] {
            if n > 0 {
                parts.push(format!("{n} {w}"));
            }
        }
        format!("While you were away: {}", parts.join(", "))
    }
}

/// What happened after `since`: the latest outcome per chat, plus what's waiting now.
pub fn summarize(log: &[AwayItem], since: u64, needs_now: Vec<AwayItem>) -> AwaySummary {
    let mut s = AwaySummary { since, needs: needs_now, ..Default::default() };
    let mut seen = HashSet::new();
    for it in log.iter().rev().filter(|i| i.at > since) {
        if it.kind == "needs" || !seen.insert((it.chat_id.clone(), it.title.clone())) {
            continue;
        }
        match it.kind.as_str() {
            "finished" => s.finished.push(it.clone()),
            "failed" => s.failed.push(it.clone()),
            _ => {}
        }
    }
    s
}

#[derive(Default)]
struct Live {
    /// Chats in a turn (working since their last stop).
    in_turn: HashSet<String>,
    awake: Option<std::process::Child>,
    was_busy: bool,
}

fn live() -> &'static Mutex<Live> {
    static L: OnceLock<Mutex<Live>> = OnceLock::new();
    L.get_or_init(Default::default)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One writer at a time for unattended.json.
static FILE: Mutex<()> = Mutex::new(());

fn path(data: &Path) -> PathBuf {
    data.join("unattended.json")
}

fn load(data: &Path) -> Saved {
    crate::store::read_json(&path(data))
}

fn edit<T>(data: &Path, f: impl FnOnce(&mut Saved) -> T) -> Result<T, String> {
    let _g = lock(&FILE);
    let mut s: Saved = crate::store::read_kept(&path(data))?;
    let r = f(&mut s);
    crate::store::write_safe(&path(data), &serde_json::to_string(&s).map_err(|e| e.to_string())?)?;
    Ok(r)
}

impl Core {
    fn chat_title(&self, id: &str) -> String {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == id).map(|c| c.title.clone()).unwrap_or_else(|| "A chat".into())
    }

    pub(crate) fn away_log(&self, kind: &str, chat_id: &str, title: &str, detail: &str) {
        let item = AwayItem { at: now(), kind: kind.into(), chat_id: chat_id.into(), title: title.into(), detail: detail.into() };
        let _ = edit(&self.data_dir, |s| {
            s.log.push(item);
            let n = s.log.len();
            if n > LOG_MAX {
                s.log.drain(..n - LOG_MAX);
            }
        });
    }

    /// A turn is starting in `id`: checkpoint first (once per turn).
    pub(crate) fn turn_starting(&self, id: &str) {
        if lock(live()).in_turn.insert(id.to_string()) {
            self.checkpoint_turn(id);
        }
    }

    /// Every core event passes here (from track_approval).
    pub(crate) fn unattended_event(&self, e: &CoreEvent) {
        match e {
            CoreEvent::Agent { id, kind, message } if kind == "working" => {
                // Chat view took its checkpoint when it sent the prompt.
                if message == "prompt" && !self.chat_is_structured(id) {
                    lock(live()).in_turn.remove(id);
                }
                // On its own thread: a big folder takes git a while, and every chat's events wait here.
                if lock(live()).in_turn.insert(id.to_string()) {
                    self.checkpoint_soon(id);
                }
            }
            CoreEvent::Agent { id, kind, .. } if kind == "stop" => {
                if lock(live()).in_turn.remove(id) {
                    self.away_log("finished", id, &self.chat_title(id), "");
                }
            }
            CoreEvent::Agent { id, kind, message } if kind == "error" => {
                lock(live()).in_turn.remove(id);
                self.away_log("failed", id, &self.chat_title(id), message);
            }
            CoreEvent::Agent { id, kind, .. } if kind == "idle" => {
                lock(live()).in_turn.remove(id);
            }
            CoreEvent::Exit { id, code } => {
                let was = lock(live()).in_turn.remove(id);
                if let Some(c) = code.filter(|c| *c != 0) {
                    self.away_log("failed", id, &self.chat_title(id), &format!("stopped with exit code {c}"));
                } else if was {
                    self.away_log("finished", id, &self.chat_title(id), "");
                }
            }
            CoreEvent::Stream { id, line } if line.contains("\"type\":\"result\"") => {
                lock(live()).in_turn.remove(id);
                let failed = line.contains("\"is_error\":true");
                self.away_log(if failed { "failed" } else { "finished" }, id, &self.chat_title(id), if failed { "the turn ended with an error" } else { "" });
            }
            _ => {}
        }
    }

    /// After track_approval added a structured chat's request: answer it if the
    /// safe-command list allows it.
    pub(crate) fn safety_auto_answer(&self, e: &CoreEvent) {
        let CoreEvent::Stream { id, line } = e else { return };
        if !line.contains("\"can_use_tool\"") {
            return;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return };
        let tool = v["request"]["tool_name"].as_str().unwrap_or("");
        if self.safety_decide(id, tool, &v["request"]["input"]) == crate::safety::Decision::Allow {
            let _ = self.answer_request(id, v["request_id"].as_str(), true);
        }
    }

    // ---- Keep awake ----

    pub fn keep_awake(&self) -> bool {
        load(&self.data_dir).keep_awake
    }

    pub fn set_keep_awake(&self, on: bool) -> Result<(), String> {
        edit(&self.data_dir, |s| s.keep_awake = on)?;
        self.awake_tick();
        Ok(())
    }

    /// Why the Mac should stay awake right now, if anything.
    pub fn busy_reason(&self) -> Option<String> {
        let turns: Vec<String> = lock(live()).in_turn.iter().cloned().collect();
        let running = turns.iter().filter(|id| self.sessions.is_running(id) || self.structured.is_running(id)).count();
        if running > 0 {
            return Some(format!("{running} chat{} working", if running == 1 { "" } else { "s" }));
        }
        {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let queued = db.chats.iter().filter(|c| !c.archived && (!c.auto.queue.is_empty() || c.auto.resume_at.is_some() || c.auto.run.is_some())).count();
            if queued > 0 {
                return Some(format!("autopilot has work for {queued} chat{}", if queued == 1 { "" } else { "s" }));
            }
            if db.tasks.tasks.iter().any(|t| t.status == crate::tasks::RUNNING) {
                return Some("a task is running".into());
            }
        }
        if self.has_scheduled_agents() {
            return Some("an agent runs on a schedule".into());
        }
        let fresh = self.approvals().iter().any(|a| now().saturating_sub(a.since) < APPROVAL_AWAKE);
        fresh.then(|| "an approval is waiting".into())
    }

    /// Holds or lets go of the power assertion; on busy → idle, sends the away summary.
    pub fn awake_tick(&self) {
        let want_awake = self.keep_awake();
        let busy = self.busy_reason().is_some();
        let mut l = lock(live());
        if let Some(c) = l.awake.as_mut() {
            if c.try_wait().ok().flatten().is_some() {
                l.awake = None;
            }
        }
        match (want_awake && busy, l.awake.is_some()) {
            (true, false) => {
                // -i: no idle sleep; -w: lets go if Corral itself goes away.
                l.awake = std::process::Command::new("/usr/bin/caffeinate").args(["-i", "-w", &std::process::id().to_string()]).stdin(std::process::Stdio::null()).spawn().ok();
            }
            (false, true) => {
                if let Some(mut c) = l.awake.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
            _ => {}
        }
        let went_idle = l.was_busy && !busy;
        l.was_busy = busy;
        drop(l);
        if went_idle {
            self.notify_away();
        }
    }

    /// Whether the power assertion is held right now.
    pub fn awake_held(&self) -> bool {
        lock(live()).awake.is_some()
    }

    /// Ticks every 20 s. Call once at startup.
    pub fn start_keep_awake(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        std::thread::spawn(move || loop {
            match weak.upgrade() {
                Some(c) => c.awake_tick(),
                None => return,
            }
            std::thread::sleep(Duration::from_secs(20));
        });
    }

    // ---- While you were away ----

    fn needs_now(&self) -> Vec<AwayItem> {
        self.approvals().into_iter().map(|a| AwayItem { at: a.since, kind: "needs".into(), chat_id: a.chat_id, title: a.title, detail: format!("{}: {}", a.tool, a.detail.lines().next().unwrap_or("")) }).collect()
    }

    /// What happened since you were last active (without marking you active).
    pub fn away_summary(&self) -> AwaySummary {
        let s = load(&self.data_dir);
        summarize(&s.log, s.last_active, self.needs_now())
    }

    /// You're here. Returns the summary when you'd been away long enough and
    /// something happened, and marks you active.
    pub fn away_ping(&self) -> Result<Option<AwaySummary>, String> {
        let s = load(&self.data_dir);
        let t = now();
        let out = (s.last_active > 0 && t.saturating_sub(s.last_active) >= AWAY_AFTER).then(|| summarize(&s.log, s.last_active, self.needs_now())).filter(|x| !x.is_empty());
        edit(&self.data_dir, |s| s.last_active = t)?;
        Ok(out)
    }

    /// Once per away stretch, when everything has gone quiet: one notification.
    fn notify_away(&self) {
        let s = load(&self.data_dir);
        let t = now();
        if s.last_active == 0 || t.saturating_sub(s.last_active) < AWAY_AFTER || s.notified_at > s.last_active {
            return;
        }
        let sum = summarize(&s.log, s.last_active, self.needs_now());
        if sum.is_empty() {
            return;
        }
        let _ = edit(&self.data_dir, |s| s.notified_at = t);
        let id = sum.needs.first().or(sum.failed.first()).or(sum.finished.first()).map(|i| i.chat_id.clone()).unwrap_or_default();
        let sink = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).sink.clone();
        if let Some(sink) = sink {
            sink(CoreEvent::Agent { id, kind: "auto".into(), message: sum.line() });
        }
        self.push_phone(&sum.line());
    }

    // ---- Task chains ----

    /// (id, name) of an account.
    pub(crate) fn chat_profile_by_id(&self, id: &str) -> Option<(String, String)> {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().find(|p| p.id == id).map(|p| (p.id.clone(), p.name.clone()))
    }

    pub fn task_chains(&self) -> BTreeMap<String, Chain> {
        load(&self.data_dir).chains
    }

    /// When `task` finishes, start `next` (None removes the link), optionally on an account.
    pub fn task_chain_set(&self, task: &str, next: Option<String>, profile_id: Option<String>) -> Result<BTreeMap<String, Chain>, String> {
        safe_id(task)?;
        let ids: HashSet<String> = self.task_board().tasks.iter().map(|t| t.id.clone()).collect();
        if !ids.contains(task) {
            return Err("Task not found.".into());
        }
        if let Some(n) = next.as_deref() {
            safe_id(n)?;
            if !ids.contains(n) {
                return Err("The next task isn't on the board.".into());
            }
        }
        if let Some(p) = profile_id.as_deref() {
            let ok = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().any(|x| x.id == p);
            if !ok {
                return Err("Account not found.".into());
            }
        }
        edit(&self.data_dir, |s| {
            match next {
                Some(n) => {
                    let mut probe = n.clone();
                    let mut hops = 0;
                    while probe != task {
                        match s.chains.get(&probe) {
                            Some(c) if hops < 100 => {
                                probe = c.next.clone();
                                hops += 1;
                            }
                            _ => break,
                        }
                    }
                    if probe == task {
                        return Err("That would make a loop.".to_string());
                    }
                    s.chains.insert(task.into(), Chain { next: n, profile_id });
                }
                None => {
                    s.chains.remove(task);
                }
            }
            s.chains.retain(|k, c| ids.contains(k) && ids.contains(&c.next));
            Ok(s.chains.clone())
        })?
    }

    /// A task's turn ended and it moved to Review: log it, start what's chained to it.
    pub(crate) fn task_finished(&self, task_id: &str) {
        let Ok(t) = self.task(task_id) else { return };
        let passed = t.check_result.as_ref().map(|c| c.ok).unwrap_or(true);
        let chat = t.chat_id.clone().unwrap_or_default();
        if passed {
            self.away_log("finished", &chat, &t.title, "task ready for review");
        } else {
            self.away_log("failed", &chat, &t.title, "task's check failed");
        }
        let Some(chain) = self.task_chains().get(task_id).cloned() else { return };
        let Ok(next) = self.task(&chain.next) else { return };
        if !passed {
            let _ = self.edit_task(&next.id, |x| x.note = Some(format!("Not started: “{}” failed its check.", t.title)));
            return;
        }
        if next.status != crate::tasks::TODO {
            return;
        }
        if let Err(e) = self.task_start_on(&next.id, chain.profile_id.as_deref()) {
            self.away_log("failed", "", &next.title, &format!("chained task didn't start: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(at: u64, kind: &str, chat: &str) -> AwayItem {
        AwayItem { at, kind: kind.into(), chat_id: chat.into(), title: chat.into(), detail: String::new() }
    }

    #[test]
    fn summary_keeps_latest_outcome_per_chat_since_you_left() {
        let log = vec![item(5, "finished", "old"), item(20, "failed", "a"), item(30, "finished", "a"), item(40, "failed", "b"), item(41, "finished", "c")];
        let s = summarize(&log, 10, vec![item(50, "needs", "d")]);
        assert_eq!(s.finished.iter().map(|i| i.chat_id.as_str()).collect::<Vec<_>>(), vec!["c", "a"]);
        assert_eq!(s.failed.iter().map(|i| i.chat_id.as_str()).collect::<Vec<_>>(), vec!["b"]);
        assert_eq!(s.needs.len(), 1);
        assert_eq!(s.line(), "While you were away: 2 finished, 1 failed, 1 need you");
        assert!(summarize(&log, 100, vec![]).is_empty());
    }

    #[test]
    fn saved_file_round_trips_and_old_files_load() {
        let s: Saved = serde_json::from_str("{}").unwrap();
        assert!(!s.keep_awake && s.chains.is_empty());
        let dir = std::env::temp_dir().join(format!("corral-unatt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        edit(&dir, |s| {
            s.keep_awake = true;
            s.chains.insert("a".into(), Chain { next: "b".into(), profile_id: None });
        })
        .unwrap();
        let back = load(&dir);
        assert!(back.keep_awake);
        assert_eq!(back.chains["a"].next, "b");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Against a fake `claude`: A → B chained onto a chosen account (not the
    /// roomiest), a loop is refused, and a failed check holds the next task.
    #[test]
    fn chains_start_the_next_task_on_the_chosen_account() {
        use crate::tasks::{TaskInput, REVIEW, RUNNING, TODO};
        use crate::NewProfile;
        use std::os::unix::fs::PermissionsExt;
        use std::time::Instant;
        let _bin = crate::env::TEST_BIN_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("corral-chain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(
            bin.join("claude"),
            "#!/bin/sh\nif [ \"$1\" = \"-p\" ]; then exit 1; fi\nhandle() { printf 'working\\t\\n' >> \"$CORRAL_EVENTS\"; echo \"ok: $1\"; printf 'stop\\t\\n' >> \"$CORRAL_EVENTS\"; }\nfirst=\"\"; seen=0\nfor a in \"$@\"; do [ $seen = 1 ] && first=\"$a\"; [ \"$a\" = \"--\" ] && seen=1; done\n[ -n \"$first\" ] && handle \"$first\"\nwhile IFS= read -r line; do handle \"$line\"; done\n",
        )
        .unwrap();
        std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
        *crate::env::TEST_BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(bin.clone());
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap().status.success());
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("README"), "hi").unwrap();
        git(&["add", "."]);
        git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "init"]);

        let core = Arc::new(Core::open(dir.join("data")).unwrap());
        let add = |name: &str| core.add_profile(NewProfile { name: name.into(), group: "Test".into(), agent: "claude".into(), color: String::new(), isolated: true, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None }).unwrap();
        let busy = add("Busy");
        let roomy = add("Roomy");
        core.db.lock().unwrap().profiles.retain(|p| p.id == busy.id || p.id == roomy.id);
        std::fs::create_dir_all(&core.hooks.usage).unwrap();
        for (p, used) in [(&busy.id, 80), (&roomy.id, 20)] {
            std::fs::write(core.hooks.usage_for(p), format!(r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{used}}}}}}}"#)).unwrap();
            core.auto.lock().unwrap().refreshed.insert(p.clone(), now() + 3_600_000);
        }
        core.watch(Arc::new(|_| {}));
        let input = |t: &str, check: &str| TaskInput { id: None, title: t.into(), prompt: format!("do {t}"), folder: repo.to_str().unwrap().into(), agent: "claude".into(), check: Some(check.into()) };
        let a = core.task_save(input("A", "true")).unwrap();
        let b = core.task_save(input("B", "true")).unwrap();
        let c = core.task_save(input("C", "false")).unwrap();
        let d = core.task_save(input("D", "true")).unwrap();
        core.task_chain_set(&a.id, Some(b.id.clone()), Some(busy.id.clone())).unwrap();
        core.task_chain_set(&b.id, Some(c.id.clone()), None).unwrap();
        assert!(core.task_chain_set(&c.id, Some(a.id.clone()), None).is_err(), "loop");
        core.task_chain_set(&c.id, Some(d.id.clone()), None).unwrap();

        let status = |id: &str| core.task(id).unwrap().status;
        let wait = |what: &str, ok: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !ok() {
                assert!(t.elapsed() < Duration::from_secs(25), "timed out: {what}: {:?}", core.task_board().tasks);
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        core.task_start(&a.id).unwrap();
        // A done → B on Busy (chosen) → C (its check fails) → D held.
        wait("C in review and D held", &|| status(&c.id) == REVIEW && core.task(&d.id).unwrap().note.is_some());
        let bt = core.task(&b.id).unwrap();
        let bchat = core.db.lock().unwrap().chats.iter().find(|x| Some(&x.id) == bt.chat_id.as_ref()).cloned().unwrap();
        assert_eq!(bchat.profile_id, busy.id);
        assert_eq!(status(&d.id), TODO);
        assert!(core.task(&d.id).unwrap().note.unwrap_or_default().contains("failed its check"), "{:?}", core.task_board().tasks);
        assert_ne!(status(&a.id), RUNNING);
        let sum = summarize(&load(&core.data_dir).log, 0, vec![]);
        assert!(sum.failed.iter().any(|i| i.title == "C"));
        assert!(sum.finished.iter().any(|i| i.title == "A"));

        for x in core.db.lock().unwrap().chats.iter() {
            core.sessions.stop(&x.id);
        }
        *crate::env::TEST_BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
