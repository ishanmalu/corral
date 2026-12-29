//! Checkpoints: before each turn, the chat's repo is snapshotted into a private
//! ref (`refs/corral/checkpoints/<chat>/<ms>`), without touching your branch,
//! index or files: a throwaway index gets every tracked and untracked
//! (not ignored) file, and that tree becomes a commit only the ref points at.
//! "Undo this turn" puts the files back the way that snapshot had them, after
//! taking one more snapshot so the undo can itself be undone. Commits and what
//! you staged stay as they are.
use crate::{now, safe_id, Core};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;

const ROOT: &str = "refs/corral/checkpoints";
const KEEP: usize = 30;

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Checkpoint {
    pub r#ref: String,
    pub at: u64,
    pub label: String,
    /// Files that differ between this snapshot and the next one (or now).
    pub changed: Vec<String>,
}

fn git(repo: &Path, index: Option<&Path>, args: &[&str], stdin: Option<&[u8]>) -> Result<String, String> {
    let mut c = crate::env::tool("git");
    c.arg("-C").arg(repo).args(["-c", "core.quotepath=off"]).args(args);
    c.env("GIT_AUTHOR_NAME", "Corral").env("GIT_AUTHOR_EMAIL", "corral@localhost").env("GIT_COMMITTER_NAME", "Corral").env("GIT_COMMITTER_EMAIL", "corral@localhost");
    if let Some(i) = index {
        c.env("GIT_INDEX_FILE", i);
    }
    c.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("git: {e}"))?;
    if let (Some(data), Some(mut si)) = (stdin, child.stdin.take()) {
        use std::io::Write;
        si.write_all(data).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.first().unwrap_or(&""), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string())
}

/// The repo's top folder, if `dir` is in one.
pub fn repo_root(dir: &Path) -> Option<PathBuf> {
    git(dir, None, &["rev-parse", "--show-toplevel"], None).ok().map(PathBuf::from)
}

/// A throwaway index file inside `.git` (per worktree), removed on drop.
struct TempIndex(PathBuf);
impl TempIndex {
    fn new(repo: &Path) -> Result<Self, String> {
        let gd = git(repo, None, &["rev-parse", "--absolute-git-dir"], None)?;
        Ok(Self(PathBuf::from(gd).join(format!("corral-index-{}-{}", std::process::id(), crate::new_id()))))
    }
}
impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The tree of every tracked and untracked (not ignored) file as it is now.
pub fn snapshot_tree(repo: &Path) -> Result<String, String> {
    let idx = TempIndex::new(repo)?;
    // Start from the repo's own index: git then only reads files that changed. Same time stamp, or
    // git would trust entries written in the very moment a file changed.
    let real = idx.0.with_file_name("index");
    let seeded = std::fs::copy(&real, &idx.0).is_ok()
        && real.metadata().and_then(|m| m.modified()).and_then(|t| std::fs::File::options().write(true).open(&idx.0)?.set_modified(t)).is_ok();
    if !seeded && git(repo, Some(&idx.0), &["read-tree", "HEAD"], None).is_err() {
        git(repo, Some(&idx.0), &["read-tree", "--empty"], None)?;
    }
    git(repo, Some(&idx.0), &["add", "-A", "--", "."], None)?;
    git(repo, Some(&idx.0), &["write-tree"], None)
}

/// Snapshots `repo` for `chat` under a private ref. Returns the ref.
pub fn create(repo: &Path, chat: &str, label: &str) -> Result<String, String> {
    safe_id(chat)?;
    let tree = snapshot_tree(repo)?;
    let msg = format!("{label}\n\ncorral-checkpoint");
    let mut args = vec!["commit-tree", tree.as_str(), "-m", msg.as_str()];
    let head = git(repo, None, &["rev-parse", "--verify", "-q", "HEAD"], None).ok();
    if let Some(h) = head.as_deref() {
        args.extend(["-p", h]);
    }
    let commit = git(repo, None, &args, None)?;
    // Unique even for two snapshots in the same millisecond.
    let mut at = now();
    let r = loop {
        let r = format!("{ROOT}/{chat}/{at}");
        if git(repo, None, &["rev-parse", "--verify", "-q", &r], None).is_err() {
            break r;
        }
        at += 1;
    };
    git(repo, None, &["update-ref", &r, &commit], None)?;
    prune(repo, chat);
    Ok(r)
}

fn refs(repo: &Path, chat: &str) -> Vec<(String, u64, String)> {
    let out = git(repo, None, &["for-each-ref", "--format=%(refname)%09%(contents:subject)", &format!("{ROOT}/{chat}/")], None).unwrap_or_default();
    let mut v: Vec<(String, u64, String)> = out
        .lines()
        .filter_map(|l| {
            let (r, subj) = l.split_once('\t')?;
            let at = r.rsplit('/').next()?.parse().ok()?;
            Some((r.to_string(), at, subj.to_string()))
        })
        .collect();
    v.sort_by_key(|x| x.1);
    v
}

fn prune(repo: &Path, chat: &str) {
    let v = refs(repo, chat);
    for (r, _, _) in v.iter().take(v.len().saturating_sub(KEEP)) {
        let _ = git(repo, None, &["update-ref", "-d", r], None);
    }
}

/// Drops all of a chat's snapshots (the chat was deleted for good).
pub(crate) fn forget(repo: &Path, chat: &str) {
    for (r, _, _) in refs(repo, chat) {
        let _ = git(repo, None, &["update-ref", "-d", &r], None);
    }
}

fn changed(repo: &Path, a: &str, b: &str) -> Vec<String> {
    git(repo, None, &["diff-tree", "-r", "--name-only", "--no-renames", a, b], None).map(|s| s.lines().map(String::from).collect()).unwrap_or_default()
}

/// A chat's checkpoints, newest first, each with what changed after it.
pub fn list(repo: &Path, chat: &str) -> Vec<Checkpoint> {
    let v = refs(repo, chat);
    let live = snapshot_tree(repo).ok();
    let mut out = Vec::new();
    for (i, (r, at, label)) in v.iter().enumerate() {
        let tree = format!("{r}^{{tree}}");
        let next = v.get(i + 1).map(|n| format!("{}^{{tree}}", n.0)).or(live.clone());
        let changed = next.map(|n| changed(repo, &tree, &n)).unwrap_or_default();
        out.push(Checkpoint { r#ref: r.clone(), at: *at, label: label.clone(), changed });
    }
    out.reverse();
    out
}

/// Puts the files back as `r` had them. Snapshots the current state first
/// ("Before undo") and returns how many files changed.
pub fn restore(repo: &Path, chat: &str, r: &str) -> Result<usize, String> {
    safe_id(chat)?;
    if !r.starts_with(&format!("{ROOT}/{chat}/")) || r.contains("..") {
        return Err("That checkpoint isn't this chat's.".into());
    }
    let target = git(repo, None, &["rev-parse", "--verify", &format!("{r}^{{tree}}")], None).map_err(|_| "That checkpoint is gone.".to_string())?;
    create(repo, chat, "Before undo")?;
    let now_tree = snapshot_tree(repo)?;
    let diff = git(repo, None, &["diff-tree", "-r", "-z", "--name-status", "--no-renames", &now_tree, &target], None)?;
    let mut parts = diff.split('\0').filter(|s| !s.is_empty());
    let (mut write, mut delete) = (Vec::new(), Vec::new());
    while let (Some(st), Some(path)) = (parts.next(), parts.next()) {
        if st == "D" { delete.push(path.to_string()) } else { write.push(path.to_string()) }
    }
    for p in &delete {
        let full = repo.join(p);
        if full.starts_with(repo) {
            let _ = std::fs::remove_file(&full);
            // Drop folders the turn made that are now empty.
            let mut d = full.parent();
            while let Some(dir) = d.filter(|x| *x != repo && x.starts_with(repo)) {
                if std::fs::remove_dir(dir).is_err() {
                    break;
                }
                d = dir.parent();
            }
        }
    }
    if !write.is_empty() {
        let idx = TempIndex::new(repo)?;
        git(repo, Some(&idx.0), &["read-tree", &target], None)?;
        let list: Vec<u8> = write.iter().flat_map(|p| p.bytes().chain(std::iter::once(0))).collect();
        git(repo, Some(&idx.0), &["checkout-index", "-f", "-z", "--stdin"], Some(&list))?;
    }
    Ok(write.len() + delete.len())
}

impl Core {
    fn chat_repo(&self, chat: &str) -> Option<PathBuf> {
        let cwd = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == chat).map(|c| c.cwd.clone())?;
        repo_root(Path::new(&cwd))
    }

    /// Snapshot before a turn. Quietly does nothing outside a git repo.
    pub(crate) fn checkpoint_turn(&self, chat: &str) {
        if let Some(repo) = self.chat_repo(chat) {
            let _ = create(&repo, chat, "Before turn");
        }
    }

    pub(crate) fn checkpoint_soon(&self, chat: &str) {
        let cwd = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == chat).map(|c| c.cwd.clone());
        let (Some(cwd), chat) = (cwd, chat.to_string()) else { return };
        std::thread::spawn(move || {
            if let Some(repo) = repo_root(Path::new(&cwd)) {
                let _ = create(&repo, &chat, "Before turn");
            }
        });
    }

    pub fn chat_checkpoints(&self, chat: &str) -> Result<Vec<Checkpoint>, String> {
        safe_id(chat)?;
        Ok(self.chat_repo(chat).map(|r| list(&r, chat)).unwrap_or_default())
    }

    pub fn chat_undo(&self, chat: &str, r: &str) -> Result<usize, String> {
        safe_id(chat)?;
        let repo = self.chat_repo(chat).ok_or("This chat's folder isn't a git repo.")?;
        restore(&repo, chat, r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn repo(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("corral-ckpt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&d).args(a).output().unwrap().status.success(), "{a:?}");
        g(&["init", "-q", "-b", "main"]);
        std::fs::write(d.join("a.txt"), "one\n").unwrap();
        std::fs::write(d.join(".gitignore"), "build/\n").unwrap();
        g(&["add", "."]);
        g(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "init"]);
        d
    }

    fn out(d: &Path, a: &[&str]) -> String {
        String::from_utf8_lossy(&Command::new("git").arg("-C").arg(d).args(a).output().unwrap().stdout).trim().to_string()
    }

    #[test]
    fn snapshot_leaves_branch_index_and_files_alone() {
        let d = repo("alone");
        std::fs::write(d.join("a.txt"), "two\n").unwrap();
        std::fs::write(d.join("new.txt"), "n\n").unwrap();
        let (head, status, stashes) = (out(&d, &["rev-parse", "HEAD"]), out(&d, &["status", "--porcelain"]), out(&d, &["stash", "list"]));
        let r = create(&d, "chat1", "Before turn").unwrap();
        assert_eq!(out(&d, &["rev-parse", "HEAD"]), head);
        assert_eq!(out(&d, &["status", "--porcelain"]), status);
        assert_eq!(out(&d, &["stash", "list"]), stashes);
        assert_eq!(out(&d, &["branch", "--list"]), "* main");
        assert_eq!(out(&d, &["show", &format!("{r}:new.txt")]), "n");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "two\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn undo_restores_edits_new_and_deleted_files() {
        let d = repo("undo");
        std::fs::write(d.join("keep.txt"), "untracked before\n").unwrap();
        std::fs::create_dir_all(d.join("build")).unwrap();
        std::fs::write(d.join("build/out"), "ignored\n").unwrap();
        let r = create(&d, "chat1", "Before turn").unwrap();
        // The "turn": edits, adds in a new folder, deletes, and commits nothing.
        std::fs::write(d.join("a.txt"), "changed\n").unwrap();
        std::fs::create_dir_all(d.join("src/deep")).unwrap();
        std::fs::write(d.join("src/deep/new.rs"), "fn x() {}\n").unwrap();
        std::fs::remove_file(d.join("keep.txt")).unwrap();
        std::fs::write(d.join("build/out"), "rebuilt\n").unwrap();

        let list = list(&d, "chat1");
        assert_eq!(list.len(), 1);
        let mut ch = list[0].changed.clone();
        ch.sort();
        assert_eq!(ch, vec!["a.txt", "keep.txt", "src/deep/new.rs"]);

        assert_eq!(restore(&d, "chat1", &r).unwrap(), 3);
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "one\n");
        assert_eq!(std::fs::read_to_string(d.join("keep.txt")).unwrap(), "untracked before\n");
        assert!(!d.join("src").exists(), "new folders go too");
        // Ignored files aren't the checkpoint's business.
        assert_eq!(std::fs::read_to_string(d.join("build/out")).unwrap(), "rebuilt\n");
        assert_eq!(out(&d, &["branch", "--list"]), "* main");

        // The undo can be undone: "Before undo" is now the newest checkpoint.
        let after = super::list(&d, "chat1");
        assert_eq!(after[0].label, "Before undo");
        restore(&d, "chat1", &after[0].r#ref).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "changed\n");
        assert!(d.join("src/deep/new.rs").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn refuses_other_chats_and_keeps_a_bounded_history() {
        let d = repo("bounds");
        let r = create(&d, "chat1", "x").unwrap();
        assert!(restore(&d, "chat2", &r).is_err());
        assert!(restore(&d, "chat1", "refs/heads/main").is_err());
        assert!(create(&d, "../x", "x").is_err());
        for _ in 0..KEEP + 3 {
            create(&d, "chat1", "x").unwrap();
        }
        assert_eq!(refs(&d, "chat1").len(), KEEP);
        create(&d, "chat2", "x").unwrap();
        forget(&d, "chat1");
        assert_eq!((refs(&d, "chat1").len(), refs(&d, "chat2").len()), (0, 1));
        assert!(repo_root(&std::env::temp_dir().join("surely-not-a-repo-corral")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
