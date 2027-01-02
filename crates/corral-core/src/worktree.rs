//! Optional git worktree per chat, so agents in the same repo never edit over
//! each other. Created from the repo's current HEAD on a new `corral/…` branch.
use std::path::{Path, PathBuf};

pub struct Worktree {
    pub root: PathBuf,
    pub path: PathBuf,
    pub branch: String,
    /// The branch the worktree started from (what "merge" goes back into).
    pub base: String,
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = crate::env::tool("git")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(["-c", "core.quotePath=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| format!("git didn't run: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("git failed").to_string())
    }
}

fn slug(s: &str) -> String {
    let s: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

pub fn create(dir: &Path, base: &Path, title: &str, id: &str) -> Result<Worktree, String> {
    let root = PathBuf::from(
        git(dir, &["rev-parse", "--show-toplevel"]).map_err(|_| "That folder isn't a git repo, so it can't get a worktree.".to_string())?,
    );
    git(&root, &["rev-parse", "--verify", "HEAD"]).map_err(|_| "The repo has no commits yet.".to_string())?;
    std::fs::create_dir_all(base).map_err(|e| e.to_string())?;
    crate::store::private(base);
    let base_branch = git(&root, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_else(|_| "HEAD".into());
    let short = &id[..6.min(id.len())];
    let branch = format!("corral/{}-{short}", slug(title));
    let path = base.join(format!("{}-{short}", slug(title)));
    git(&root, &["worktree", "add", "-b", &branch, &path.to_string_lossy()])?;
    Ok(Worktree { root, path, branch, base: base_branch })
}

// ---- review: what changed, commit, merge back -------------------

#[derive(serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    /// git status code: M, A, D, R, ?? …
    pub status: String,
    pub added: u32,
    pub deleted: u32,
}

#[derive(serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub is_repo: bool,
    pub branch: Option<String>,
    pub base: Option<String>,
    pub files: Vec<FileChange>,
    pub diff: String,
    pub truncated: bool,
    /// Uncommitted edits in the working tree.
    pub dirty: bool,
    /// Commits on this branch not yet in base.
    pub ahead: u32,
}

const MAX_DIFF: usize = 400_000;

/// Everything this chat changed: commits since `base` plus uncommitted edits,
/// plus untracked files. Without a base, just uncommitted edits vs HEAD.
pub fn changes(dir: &Path, base: Option<&str>) -> Result<Changes, String> {
    if git(dir, &["rev-parse", "--is-inside-work-tree"]).is_err() {
        return Ok(Changes::default());
    }
    let branch = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).ok();
    let from = match base {
        Some(b) => git(dir, &["merge-base", b, "HEAD"]).unwrap_or_else(|_| "HEAD".into()),
        None => "HEAD".into(),
    };
    let mut files: Vec<FileChange> = Vec::new();
    for line in git(dir, &["diff", "--numstat", &from])?.lines() {
        let mut it = line.split('\t');
        let (a, d, p) = (it.next().unwrap_or("0"), it.next().unwrap_or("0"), it.next().unwrap_or(""));
        files.push(FileChange { path: p.into(), status: "M".into(), added: a.parse().unwrap_or(0), deleted: d.parse().unwrap_or(0) });
    }
    // The same files in the same order. A renamed one gets its new name instead of "old => new".
    let names = git(dir, &["diff", "--name-status", &from])?;
    let same = names.lines().count() == files.len();
    for (i, line) in names.lines().enumerate() {
        let mut it = line.split('\t');
        let st = it.next().unwrap_or("M").chars().next().unwrap_or('M').to_string();
        if let Some(p) = it.next_back() {
            // A file saved between the two calls: go by name.
            if let Some(f) = if same { files.get_mut(i) } else { files.iter_mut().find(|f| f.path == p) } {
                f.path = p.into();
                f.status = st;
            }
        }
    }
    let status = git(dir, &["status", "--porcelain"])?;
    for line in status.lines().filter(|l| l.starts_with("??")) {
        let p = line[2..].trim().trim_matches('"').to_string();
        files.push(FileChange { path: p, status: "??".into(), added: 0, deleted: 0 });
    }
    let mut diff = git(dir, &["diff", "--no-color", "--no-ext-diff", &from])?;
    let truncated = diff.len() > MAX_DIFF;
    if truncated {
        let mut cut = MAX_DIFF;
        while !diff.is_char_boundary(cut) {
            cut -= 1;
        }
        diff.truncate(cut);
    }
    let ahead = match base {
        Some(b) => git(dir, &["rev-list", "--count", &format!("{b}..HEAD")]).ok().and_then(|n| n.parse().ok()).unwrap_or(0),
        None => 0,
    };
    Ok(Changes { is_repo: true, branch, base: base.map(String::from), files, diff, truncated, dirty: !status.is_empty(), ahead })
}

/// Stages everything and commits it.
pub fn commit(dir: &Path, message: &str) -> Result<String, String> {
    let message = message.trim();
    if message.is_empty() {
        return Err("Write a commit message.".into());
    }
    git(dir, &["add", "-A"])?;
    git(dir, &["commit", "-q", "-m", message])?;
    git(dir, &["rev-parse", "--short", "HEAD"])
}

/// Refuses a merge that would leave work behind: uncommitted edits, or no commits to merge.
pub fn ready_to_merge(root: &Path, dir: &Path, branch: &str, base: &str) -> Result<(), String> {
    if dir.is_dir() && !git(dir, &["status", "--porcelain"])?.is_empty() {
        return Err("This chat has changes that aren't committed yet. Commit them first, then merge.".into());
    }
    if git(root, &["rev-list", "--count", &format!("{base}..{branch}")])? == "0" {
        return Err(format!("Nothing to merge: {branch} has no commits that {base} doesn't have."));
    }
    Ok(())
}

/// Merges `branch` into `base` in the main checkout. Refuses if that checkout
/// has uncommitted work or isn't on `base`; aborts cleanly on conflicts.
pub fn merge(root: &Path, branch: &str, base: &str) -> Result<String, String> {
    if !git(root, &["status", "--porcelain"])?.is_empty() {
        return Err(format!("{} has uncommitted changes. Commit or stash them first.", root.display()));
    }
    let current = git(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if current != base {
        return Err(format!("{} is on {current}, not {base}. Switch it to {base} first.", root.display()));
    }
    if let Err(e) = git(root, &["merge", "--no-ff", "-m", &format!("Merge {branch}"), branch]) {
        let _ = git(root, &["merge", "--abort"]);
        return Err(format!("Merge conflict, nothing changed: {e}"));
    }
    Ok(format!("Merged {branch} into {base}"))
}

/// Puts a removed worktree back at `path`, on its kept `branch` (restoring a chat).
pub fn reattach(root: &Path, path: &Path, branch: &str) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    let _ = git(root, &["worktree", "prune"]);
    let p = path.to_string_lossy();
    git(root, &["worktree", "add", "--", &p, branch]).map(|_| ())
}

/// Folders and files a build makes again: no loss when a worktree goes.
const REMADE: [&str; 22] = ["node_modules", "target", "dist", "build", "out", "coverage", "__pycache__", "venv", ".venv", ".next", ".nuxt", ".turbo", ".cache", ".parcel-cache", ".svelte-kit", ".gradle", ".pytest_cache", ".mypy_cache", ".ruff_cache", ".tox", "DerivedData", ".DS_Store"];

/// A file git ignores that a build wouldn't bring back, like `.env` or a local database.
fn ignored_work(status: &str) -> Option<&str> {
    status.lines().filter_map(|l| l.strip_prefix("!! ")).map(|p| p.trim_matches('"')).find(|p| !p.split('/').any(|c| REMADE.contains(&c)) && ![".log", ".pyc", ".tsbuildinfo"].iter().any(|e| p.ends_with(e)))
}

/// A merge, rebase or the like that waits halfway. A rebase can hold uncommitted changes that only it knows.
const HALFWAY: [&str; 6] = ["rebase-merge", "rebase-apply", "MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "BISECT_LOG"];

/// Says what would be lost if this worktree's folder went: uncommitted changes, or a file git doesn't keep.
pub(crate) fn nothing_lost(path: &Path) -> Result<(), String> {
    // Asked for by name: `status.showUntrackedFiles=no` would hide new files.
    let status = git(path, &["status", "--porcelain", "--ignored", "--untracked-files=normal"])?;
    if status.lines().any(|l| !l.starts_with("!! ")) {
        return Err("it has uncommitted changes".into());
    }
    let own = PathBuf::from(git(path, &["rev-parse", "--absolute-git-dir"])?);
    if HALFWAY.iter().any(|f| own.join(f).exists()) {
        return Err("a merge or rebase in it isn't finished".into());
    }
    // Marked skip-worktree (S) or assume-unchanged (small letters), a file's changes stay out of the status.
    // A sparse checkout marks files that aren't there.
    let marked = git(path, &["ls-files", "-v", "-z"])?;
    if let Some(f) = marked.split('\0').filter(|l| l.starts_with(|c: char| c == 'S' || c.is_ascii_lowercase())).filter_map(|l| l.get(2..)).find(|f| path.join(f).symlink_metadata().is_ok()) {
        return Err(format!("git was told not to look for changes in {f}"));
    }
    match ignored_work(&status) {
        Some(f) => Err(format!("it has a file git doesn't keep: {f}")),
        None => Ok(()),
    }
}

/// Removes the worktree only when nothing in it would be lost; the branch stays.
pub fn remove(root: &Path, path: &Path) -> Result<(), String> {
    if !path.exists() {
        let _ = git(root, &["worktree", "prune"]);
        return Ok(());
    }
    nothing_lost(path)?;
    git(root, &["worktree", "remove", &path.to_string_lossy()]).map(|_| ())
}

// ---- what Settings › Storage asks git ---------------------------

/// One checkout in `git worktree list`.
#[derive(Default)]
pub(crate) struct Listed {
    pub path: PathBuf,
    pub branch: Option<String>,
    /// The commit of a checkout that is on no branch.
    pub detached: Option<String>,
    /// `git worktree lock`, with its reason (may be empty).
    pub locked: Option<String>,
    /// Git says the folder is missing.
    pub gone: bool,
}

/// Every checkout of the repo `dir` is in. The first is the main one.
pub(crate) fn list(dir: &Path) -> Result<Vec<Listed>, String> {
    let out = git(dir, &["worktree", "list", "--porcelain"])?;
    let mut all: Vec<Listed> = Vec::new();
    let mut head = "";
    for line in out.lines() {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            all.push(Listed { path: value.into(), ..Default::default() });
            continue;
        }
        let Some(w) = all.last_mut() else { continue };
        match key {
            "HEAD" => head = value,
            "branch" => w.branch = Some(value.trim_start_matches("refs/heads/").into()),
            "detached" => w.detached = Some(head.into()),
            "locked" => w.locked = Some(value.into()),
            "prunable" => w.gone = true,
            _ => {}
        }
    }
    Ok(all)
}

/// A branch or a remote branch has this commit, so it stays when its checkout goes.
pub(crate) fn on_a_branch(dir: &Path, commit: &str) -> bool {
    git(dir, &["for-each-ref", "--count=1", "--contains", commit, "refs/heads", "refs/remotes"]).is_ok_and(|o| !o.is_empty())
}

/// Git ignores the folder `name` in `dir`, and keeps no file in it.
pub(crate) fn ignored(dir: &Path, name: &str) -> bool {
    git(dir, &["check-ignore", "-q", "--", name]).is_ok() && git(dir, &["ls-files", "--", name]).is_ok_and(|o| o.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_git_ignores_keep_the_worktree() {
        assert_eq!(ignored_work("!! node_modules/\n!! app/target/\n!! x.log"), None);
        assert_eq!(ignored_work("!! node_modules/\n!! .env"), Some(".env"));
        assert_eq!(ignored_work("!! \"my data.sqlite\""), Some("my data.sqlite"));
    }

    #[test]
    fn creates_and_removes_a_worktree() {
        let tmp = std::env::temp_dir().join(format!("corral-wt-{}", std::process::id()));
        let repo = tmp.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q"]).unwrap();
        std::fs::write(repo.join("a.txt"), "a").unwrap();
        git(&repo, &["add", "."]).unwrap();
        git(&repo, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "init"]).unwrap();

        let wt = create(&repo, &tmp.join("wts"), "My App", "abcdef123").unwrap();
        assert!(wt.path.join("a.txt").exists());
        assert_eq!(wt.branch, "corral/my-app-abcdef");

        // Review flow: change, see it, commit, merge back.
        let ready = || ready_to_merge(&repo, &wt.path, &wt.branch, &wt.base);
        assert!(ready().unwrap_err().contains("Nothing to merge"));
        std::fs::write(wt.path.join("a.txt"), "a\nb\n").unwrap();
        std::fs::write(wt.path.join("new.txt"), "n").unwrap();
        std::fs::write(wt.path.join("ä b.txt"), "n").unwrap();
        let ch = changes(&wt.path, Some(&wt.base)).unwrap();
        assert!(ch.is_repo && ch.dirty);
        assert!(ch.files.iter().any(|f| f.path == "a.txt" && f.added >= 1));
        assert!(ch.files.iter().any(|f| f.path == "new.txt" && f.status == "??"));
        // A rename keeps to itself, also next to a file whose name ends the same.
        let r = tmp.join("ren");
        std::fs::create_dir_all(r.join("a")).unwrap();
        git(&r, &["init", "-q"]).unwrap();
        std::fs::write(r.join("a/b.ts"), "one\n").unwrap();
        std::fs::write(r.join("old.ts"), "some words that stay the same\nand more\n").unwrap();
        git(&r, &["add", "."]).unwrap();
        git(&r, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "init"]).unwrap();
        std::fs::write(r.join("a/b.ts"), "two\n").unwrap();
        git(&r, &["mv", "old.ts", "b.ts"]).unwrap();
        let mut got: Vec<_> = changes(&r, None).unwrap().files.into_iter().map(|f| (f.path, f.status)).collect();
        got.sort();
        assert_eq!(got, [("a/b.ts".to_string(), "M".to_string()), ("b.ts".into(), "R".into())]);

        assert!(ch.files.iter().any(|f| f.path == "ä b.txt"), "{:?}", ch.files.iter().map(|f| &f.path).collect::<Vec<_>>());
        assert!(ch.diff.contains("+b"));
        assert!(commit(&wt.path, "  ").is_err());
        assert!(ready().unwrap_err().contains("aren't committed"));
        git(&wt.path, &["config", "user.name", "t"]).unwrap();
        git(&wt.path, &["config", "user.email", "t@t"]).unwrap();
        git(&repo, &["config", "user.name", "t"]).unwrap();
        git(&repo, &["config", "user.email", "t@t"]).unwrap();
        commit(&wt.path, "work").unwrap();
        let ch = changes(&wt.path, Some(&wt.base)).unwrap();
        assert!(!ch.dirty && ch.ahead == 1 && ch.files.iter().any(|f| f.path == "new.txt"));
        ready().unwrap();
        merge(&repo, &wt.branch, &wt.base).unwrap();
        assert!(repo.join("new.txt").exists(), "merged into base");

        std::fs::write(wt.path.join("b.txt"), "b").unwrap();
        // (merge above already proved the clean path; now prove the dirty guard)
        assert!(remove(&wt.root, &wt.path).is_err(), "dirty worktree must be kept");
        git(&repo, &["config", "status.showUntrackedFiles", "no"]).unwrap();
        assert!(remove(&wt.root, &wt.path).is_err(), "also when git is set to hide new files");
        std::fs::remove_file(wt.path.join("b.txt")).unwrap();
        remove(&wt.root, &wt.path).unwrap();
        assert!(!wt.path.exists());
        assert!(git(&repo, &["rev-parse", "--verify", "corral/my-app-abcdef"]).is_ok(), "branch kept");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
