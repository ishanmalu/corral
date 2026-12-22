//! Race mode: the same task on two agents or accounts, each in its own git
//! worktree chat. Compare them side by side (diff size, check passed, tokens),
//! keep one (merged into the branch the race started from) and discard the other.
//! Races live in `races.json` in Corral's data folder.
use crate::{now, safe_id, store, Core, Tokens};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Lane {
    pub chat_id: String,
    pub profile_id: String,
    /// Check result once run: passed, and the last lines of its output.
    #[serde(default)]
    pub check: Option<(bool, String)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Race {
    pub id: String,
    pub task: String,
    /// Shell command that says if a lane's work is good ("cargo test"…). Optional.
    #[serde(default)]
    pub check: String,
    pub created_at: u64,
    pub lanes: Vec<Lane>,
    /// Index of the lane kept, once decided.
    #[serde(default)]
    pub kept: Option<usize>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaneView {
    pub chat_id: String,
    pub title: String,
    pub account: String,
    pub agent: String,
    pub color: String,
    pub branch: Option<String>,
    pub files: usize,
    pub added: u32,
    pub deleted: u32,
    pub check: Option<(bool, String)>,
    /// From Claude's own logs; None for agents whose logs Corral can't read.
    pub tokens: Option<u64>,
    pub running: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RaceView {
    pub id: String,
    pub task: String,
    pub check: String,
    pub created_at: u64,
    pub kept: Option<usize>,
    pub lanes: Vec<LaneView>,
}

fn file(dir: &Path) -> PathBuf {
    dir.join("races.json")
}

fn load(dir: &Path) -> Vec<Race> {
    store::read_json(&file(dir))
}

/// Changes the saved list as it is now (checks and merges take minutes; you may have decided meanwhile).
fn edit<T>(dir: &Path, f: impl FnOnce(&mut Vec<Race>) -> T) -> Result<T, String> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut all = load(dir);
    let r = f(&mut all);
    store::write_private(&file(dir), &serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?)?;
    Ok(r)
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("git failed").to_string())
    }
}

/// Claude Code's log folder name for a project folder.
fn claude_project(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// Tokens a Claude account spent in `cwd` (input + output + cache writes; cache reads are cheap).
pub fn claude_tokens(config_dir: &Path, cwd: &str) -> u64 {
    let dir = config_dir.join("projects").join(claude_project(cwd));
    let Ok(rd) = std::fs::read_dir(&dir) else { return 0 };
    let mut t = Tokens::default();
    for e in rd.flatten() {
        if e.path().extension().is_some_and(|x| x == "jsonl") {
            for r in crate::token_rows(&e.path(), "") {
                t.add(&r.t);
            }
        }
    }
    t.input + t.output + t.cache_write
}

impl Core {
    pub fn races(&self) -> Vec<RaceView> {
        let mut v: Vec<RaceView> = load(&self.data_dir).iter().map(|r| self.race_view(r)).collect();
        v.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        v
    }

    fn race_view(&self, r: &Race) -> RaceView {
        let (chats, profiles) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (db.chats.clone(), db.profiles.clone())
        };
        let lanes = r
            .lanes
            .iter()
            .map(|l| {
                let chat = chats.iter().find(|c| c.id == l.chat_id);
                let prof = profiles.iter().find(|p| p.id == l.profile_id);
                let mut v = LaneView { chat_id: l.chat_id.clone(), check: l.check.clone(), running: self.sessions.is_running(&l.chat_id), ..Default::default() };
                if let Some(p) = prof {
                    v.account = p.name.clone();
                    v.agent = p.agent.clone();
                    v.color = p.color.clone();
                }
                if let Some(c) = chat {
                    v.title = c.title.clone();
                    v.branch = c.branch.clone();
                    if !c.archived {
                        if let Ok(ch) = crate::worktree::changes(Path::new(&c.cwd), c.base.as_deref()) {
                            v.files = ch.files.len();
                            v.added = ch.files.iter().map(|f| f.added).sum();
                            v.deleted = ch.files.iter().map(|f| f.deleted).sum();
                        }
                    }
                    if v.agent == "claude" {
                        let cfg = prof.and_then(|p| p.config_dir.clone()).map(PathBuf::from).or_else(|| dirs::home_dir().map(|h| h.join(".claude")));
                        v.tokens = cfg.map(|d| claude_tokens(&d, &c.cwd));
                    }
                }
                v
            })
            .collect();
        RaceView { id: r.id.clone(), task: r.task.clone(), check: r.check.clone(), created_at: r.created_at, kept: r.kept, lanes }
    }

    /// Two worktree chats on `profiles`, both sent `task`. Returns the race.
    pub fn start_race(&self, profiles: &[String], cwd: &str, task: &str, check: &str) -> Result<RaceView, String> {
        let task = task.trim();
        if task.is_empty() {
            return Err("Write the task both agents get.".into());
        }
        if !(2..=4).contains(&profiles.len()) {
            return Err("Pick 2 to 4 lanes.".into());
        }
        let mut lanes = vec![];
        for p in profiles {
            let chat = self.create_chat(p, cwd, true, None)?;
            if chat.origin.is_none() {
                return Err("Races need a git repo (each lane gets its own worktree).".into());
            }
            lanes.push(Lane { chat_id: chat.id, profile_id: p.clone(), check: None });
        }
        let race = Race { id: crate::new_id(), task: task.into(), check: check.trim().into(), created_at: now(), lanes, kept: None };
        edit(&self.data_dir, |all| all.push(race.clone()))?;
        for l in &race.lanes {
            // Fails only before the app's ready; the chat opens and you send it yourself.
            let _ = self.send_prompt(&l.chat_id, task);
        }
        Ok(self.race_view(&race))
    }

    fn race(&self, id: &str) -> Result<Race, String> {
        safe_id(id)?;
        load(&self.data_dir).into_iter().find(|r| r.id == id).ok_or("Race not found.".into())
    }

    /// Saves a change to one race and returns it. An error when it was forgotten meanwhile.
    fn edit_race(&self, id: &str, f: impl FnOnce(&mut Race)) -> Result<Race, String> {
        edit(&self.data_dir, |all| {
            let r = all.iter_mut().find(|r| r.id == id)?;
            f(r);
            Some(r.clone())
        })?
        .ok_or("Race not found.".into())
    }

    /// Runs the race's check in each lane's worktree. Blocks (up to 10 min per lane).
    pub fn race_check(&self, id: &str) -> Result<RaceView, String> {
        let race = self.race(id)?;
        if race.check.is_empty() {
            return Err("This race has no check command.".into());
        }
        let mut done = vec![];
        for l in &race.lanes {
            let (dir, _) = self.chat_dir(&l.chat_id)?;
            let (ok, out) = crate::automation::run_check(&race.check, &dir, Duration::from_secs(600));
            done.push((ok, crate::automation::tail_lines(&out, 12)));
        }
        let race = self.edit_race(id, |r| {
            for (l, c) in r.lanes.iter_mut().zip(done) {
                l.check = Some(c);
            }
        })?;
        Ok(self.race_view(&race))
    }

    /// Keeps lane `keep`: commits its work, merges its branch into the branch the
    /// race started from, then throws the other lane's worktree and branch away.
    pub fn race_keep(&self, id: &str, keep: usize) -> Result<String, String> {
        let race = self.race(id)?;
        if race.kept.is_some() {
            return Err("This race is already decided.".into());
        }
        let win = race.lanes.get(keep).ok_or("No such lane.")?.clone();
        let (dir, chat) = self.chat_dir(&win.chat_id)?;
        let (origin, branch, base) = match (&chat.origin, &chat.branch, &chat.base) {
            (Some(o), Some(b), Some(base)) => (PathBuf::from(o), b.clone(), base.clone()),
            _ => return Err("That lane isn't a worktree chat.".into()),
        };
        self.sessions.stop(&win.chat_id);
        if !git(&dir, &["status", "--porcelain"])?.is_empty() {
            let msg: String = format!("Race: {}", race.task).chars().take(72).collect();
            crate::worktree::commit(&dir, &msg)?;
        }
        let merged = crate::worktree::merge(&origin, &branch, &base)?;
        for (i, l) in race.lanes.iter().enumerate() {
            if i != keep {
                self.discard_lane(l);
            }
        }
        self.edit_race(id, |r| r.kept = Some(keep))?;
        Ok(merged)
    }

    /// Stops a lane's chat, archives it, force-removes its worktree and deletes its branch.
    fn discard_lane(&self, l: &Lane) {
        let Ok((dir, chat)) = self.chat_dir(&l.chat_id) else { return };
        let _ = self.archive_chat(&l.chat_id);
        // A chat that picked this lane's work up still needs the folder.
        if crate::in_use(&self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner), &chat.id, &chat.cwd) {
            return;
        }
        if let (Some(o), Some(b)) = (&chat.origin, &chat.branch) {
            let root = Path::new(o);
            let _ = git(root, &["worktree", "remove", "--force", &dir.to_string_lossy()]);
            let _ = git(root, &["worktree", "prune"]);
            // Only ever a branch Corral made for this lane.
            if b.starts_with("corral/") {
                let _ = git(root, &["branch", "-D", b]);
            }
        }
    }

    /// Drops a race from the list; both chats stay as they are.
    pub fn race_forget(&self, id: &str) -> Result<(), String> {
        safe_id(id)?;
        edit(&self.data_dir, |all| all.retain(|r| r.id != id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewProfile;

    fn sh(repo: &Path, args: &[&str]) {
        git(repo, args).unwrap();
    }

    #[test]
    fn races_two_lanes_and_keeps_one() {
        let tmp = std::env::temp_dir().join(format!("corral-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let repo = tmp.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        sh(&repo, &["init", "-q", "-b", "main"]);
        sh(&repo, &["config", "user.name", "t"]);
        sh(&repo, &["config", "user.email", "t@t"]);
        std::fs::write(repo.join("a.txt"), "a\n").unwrap();
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-qm", "init"]);

        let core = Core::open(tmp.join("data")).unwrap();
        let mk = |n: &str| core.add_profile(NewProfile { name: n.into(), group: "".into(), agent: "shell".into(), color: "#fff".into(), isolated: false, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None }).unwrap().id;
        let (a, b) = (mk("A"), mk("B"));
        assert!(core.start_race(std::slice::from_ref(&a), &repo.to_string_lossy(), "x", "").is_err(), "needs two");
        assert!(core.start_race(&[a.clone(), b.clone()], &repo.to_string_lossy(), " ", "").is_err(), "needs a task");
        let r = core.start_race(&[a, b], &repo.to_string_lossy(), "add b", "test -f b.txt").unwrap();
        assert_eq!(r.lanes.len(), 2);

        // Lane 0 does the task; lane 1 does something else.
        let dirs: Vec<PathBuf> = r.lanes.iter().map(|l| core.chat_dir(&l.chat_id).unwrap().0).collect();
        std::fs::write(dirs[0].join("b.txt"), "b\n").unwrap();
        std::fs::write(dirs[1].join("c.txt"), "c\nc\n").unwrap();
        let v = core.race_check(&r.id).unwrap();
        assert_eq!(v.lanes[0].check.as_ref().map(|c| c.0), Some(true));
        assert_eq!(v.lanes[1].check.as_ref().map(|c| c.0), Some(false));
        assert_eq!(v.lanes[0].files, 1);
        assert_eq!(v.lanes[0].tokens, None, "shell lanes have no token logs");

        // Keep and Forget pressed while a check runs: the check saves only its own result.
        let slow = Race { id: "slow1".into(), check: "sleep 1".into(), lanes: r.lanes.iter().map(|l| Lane { chat_id: l.chat_id.clone(), ..Default::default() }).collect(), ..Default::default() };
        edit(&core.data_dir, |all| all.push(slow)).unwrap();
        std::thread::scope(|s| {
            let check = s.spawn(|| core.race_check("slow1"));
            std::thread::sleep(Duration::from_millis(300));
            core.edit_race("slow1", |r| r.kept = Some(1)).unwrap();
            let v = check.join().unwrap().unwrap();
            assert!(v.kept == Some(1) && v.lanes[0].check.is_some());
            let check = s.spawn(|| core.race_check("slow1"));
            std::thread::sleep(Duration::from_millis(300));
            core.race_forget("slow1").unwrap();
            assert!(check.join().unwrap().is_err());
        });
        assert_eq!(core.races().len(), 1, "a forgotten race stays forgotten");

        let loser_branch = v.lanes[1].branch.clone().unwrap();
        for d in &dirs {
            sh(d, &["config", "user.name", "t"]);
            sh(d, &["config", "user.email", "t@t"]);
        }
        core.race_keep(&r.id, 0).unwrap();
        assert!(repo.join("b.txt").exists(), "winner merged into main");
        assert!(!repo.join("c.txt").exists());
        assert!(!dirs[1].exists(), "loser worktree removed");
        assert!(git(&repo, &["rev-parse", "--verify", &loser_branch]).is_err(), "loser branch deleted");
        assert!(core.race_keep(&r.id, 1).is_err(), "decided once");
        assert_eq!(core.races()[0].kept, Some(0));
        core.race_forget(&r.id).unwrap();
        assert!(core.races().is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn counts_claude_tokens_for_a_folder() {
        let tmp = std::env::temp_dir().join(format!("corral-race-tok-{}", std::process::id()));
        let d = tmp.join("projects").join(claude_project("/x/y.z"));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("s.jsonl"), r#"{"type":"assistant","message":{"id":"m1","model":"m","usage":{"input_tokens":10,"output_tokens":5,"cache_creation_input_tokens":2,"cache_read_input_tokens":100}}}"#).unwrap();
        assert_eq!(claude_tokens(&tmp, "/x/y.z"), 17);
        assert_eq!(claude_tokens(&tmp, "/nope"), 0);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
