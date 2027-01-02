//! Settings › Storage: build folders and git worktrees of the projects you have chats in, with
//! their size, and deleting the ones you pick. Nothing is deleted on its own, and a folder that
//! something uses, or that holds work git doesn't have, is locked.
use crate::{in_use, worktree, Core};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Build,
    Worktree,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageItem {
    pub path: String,
    pub kind: Kind,
    /// The project's main checkout.
    pub project: String,
    /// A build folder's path in its checkout; a worktree's branch, or its folder name.
    pub name: String,
    pub bytes: u64,
    /// The newest change in it (unix seconds).
    pub last_used: u64,
    /// Why it can't be deleted now.
    pub locked: Option<String>,
    /// The worktree that holds this build folder (not set in the main checkout).
    pub inside: Option<String>,
}

#[derive(Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleared {
    pub freed: u64,
    pub failed: Vec<Failed>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failed {
    pub path: String,
    pub reason: String,
}

/// How many folders deep in a checkout to look.
const DEPTH: usize = 6;
/// Never listed, and not searched: they can hold things a build doesn't bring back.
const NOT_SEARCHED: [&str; 6] = [".git", "dist", "build", "out", "venv", ".venv"];

/// The files that show what made a build folder of this name; one must be beside it. None for any other folder.
fn markers(name: &str) -> &'static [&'static str] {
    match name {
        "node_modules" | ".next" | ".nuxt" | ".turbo" | ".svelte-kit" | ".parcel-cache" => &["package.json"],
        "target" => &["Cargo.toml"],
        ".build" => &["Package.swift"],
        ".gradle" => &["build.gradle", "build.gradle.kts", "settings.gradle", "settings.gradle.kts"],
        _ => &[],
    }
}

fn is_checkout(dir: &Path) -> bool {
    dir.join(".git").symlink_metadata().is_ok()
}

/// A real folder that a build makes again: its marker is beside it, and git ignores all of it.
fn is_build(path: &Path) -> bool {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else { return false };
    path.symlink_metadata().is_ok_and(|m| m.is_dir()) && !is_checkout(path) && markers(name).iter().any(|m| dir.join(m).is_file()) && worktree::ignored(dir, name)
}

fn is_home(dir: &Path) -> bool {
    dirs::home_dir().and_then(|h| real(&h)).is_some_and(|h| real(dir) == Some(h))
}

/// The folder a chat works in. When that only holds projects side by side, the repos right in it:
/// not those of your home folder, which is no project.
fn repos_at(dir: &Path) -> Vec<PathBuf> {
    // With your dotfiles in git, every folder seems to be in a repo: the home folder's.
    let only_home = !is_home(dir) && real(dir).is_some_and(|d| d.ancestors().find(|a| is_checkout(a)).is_some_and(is_home));
    if !only_home && worktree::list(dir).is_ok() {
        return vec![dir.to_path_buf()];
    }
    if is_home(dir) {
        return vec![];
    }
    let inside = std::fs::read_dir(dir).into_iter().flatten().flatten();
    inside.filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).filter(|p| is_checkout(p)).collect()
}

fn build_folders(checkout: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut left = vec![(checkout.to_path_buf(), 1)];
    while let Some((dir, depth)) = left.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            // The entry's own type: a symlink to a folder isn't a folder here.
            let (name, path) = (e.file_name(), e.path());
            let Some(name) = name.to_str().filter(|_| e.file_type().is_ok_and(|t| t.is_dir())) else { continue };
            if !markers(name).is_empty() {
                if is_build(&path) {
                    found.push(path);
                }
            } else if depth < DEPTH && !NOT_SEARCHED.contains(&name) && !is_checkout(&path) {
                left.push((path, depth + 1));
            }
        }
    }
    found
}

/// What a folder takes on disk. Hard links are kept apart: their blocks count once.
#[derive(Default)]
struct Size {
    bytes: u64,
    links: HashMap<(u64, u64), u64>,
    newest: u64,
    /// Another git repo in it, whose work the checks on this folder don't see.
    repo: Option<PathBuf>,
}

impl Size {
    fn total(&self) -> u64 {
        self.bytes + self.links.values().sum::<u64>()
    }

    fn add(&mut self, m: &std::fs::Metadata, counted: &Links) {
        let bytes = if counted.contains(&(m.dev(), m.ino())) { 0 } else { m.blocks() * 512 };
        if m.is_dir() || m.nlink() < 2 {
            self.bytes += bytes;
        } else {
            self.links.insert((m.dev(), m.ino()), bytes);
        }
        self.newest = self.newest.max(m.mtime().max(0) as u64);
    }
}

/// Files with more than one name, as (device, file number).
type Links = HashSet<(u64, u64)>;

/// Never follows a symlink, and skips what it can't read. Files in `counted` add nothing.
fn measure(root: &Path, counted: &Links) -> Size {
    let mut s = Size::default();
    let Ok(m) = root.symlink_metadata() else { return s };
    s.add(&m, counted);
    let mut left = if m.is_dir() { vec![root.to_path_buf()] } else { vec![] };
    while let Some(dir) = left.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            s.add(&m, counted);
            if m.is_dir() {
                left.push(e.path());
            }
            if e.file_name() == ".git" && dir != root && !swift_checkout(root, &dir) {
                s.repo = Some(dir.clone());
            }
        }
    }
    s.newest = s.newest.min(crate::now() / 1000);
    s
}

/// Swift keeps its packages as git repos in `.build/checkouts` and gets them again.
fn swift_checkout(root: &Path, dir: &Path) -> bool {
    let inside = dir.strip_prefix(root.parent().unwrap_or(root)).unwrap_or(dir);
    let mut parts = inside.iter().skip_while(|p| *p != ".build");
    parts.next().is_some() && parts.any(|p| p == "checkouts")
}

/// A file or working folder that a program has open.
struct InUse {
    path: PathBuf,
    program: String,
    /// The folder the program works in.
    cwd: bool,
}
type Open = Result<Vec<InUse>, String>;

/// A shell that waits in a project builds nothing there.
const SHELLS: [&str; 7] = ["zsh", "bash", "fish", "sh", "dash", "login", "tmux"];

fn open_files(mut lsof: Command) -> Open {
    let fail = || "Corral couldn't check which programs use it".to_string();
    // Opened from the Dock there is no locale, and lsof then writes ä as \xc3\xa4.
    let out = lsof.env("LC_ALL", "en_US.UTF-8").args(["-nPw", "+c", "0", "-F", "pcfn"]).output().map_err(|_| fail())?;
    let us = std::process::id().to_string();
    let (mut all, mut program, mut cwd, mut saw_us) = (Vec::new(), String::new(), false, false);
    for line in out.stdout.split(|b| *b == b'\n') {
        match line.split_first() {
            Some((b'p', pid)) => saw_us |= pid == us.as_bytes(),
            // macOS cuts long names: "Google Chrome Helper (Rende".
            Some((b'c', name)) => program = String::from_utf8_lossy(&unescape(name)).split(" (").next().unwrap_or_default().into(),
            Some((b'f', fd)) => cwd = fd == b"cwd",
            Some((b'n', name)) if name.starts_with(b"/") => {
                let name = unescape(name);
                let name = name.strip_prefix(b"/System/Volumes/Data").filter(|n| n.starts_with(b"/")).unwrap_or(&name);
                all.push(InUse { path: std::ffi::OsString::from_vec(name.to_vec()).into(), program: program.clone(), cwd });
            }
            _ => {}
        }
    }
    // It exits with 1 for small things too. A list that lacks Corral itself isn't whole.
    if saw_us && out.status.code().is_some() { Ok(all) } else { Err(fail()) }
}

/// lsof writes a backslash as `\\`, and a byte it can't print as `\xc3`.
fn unescape(s: &[u8]) -> Vec<u8> {
    let (mut out, mut i) = (Vec::with_capacity(s.len()), 0);
    while i < s.len() {
        let hex = s.get(i + 2..i + 4).filter(|_| s[i..].starts_with(b"\\x")).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        let (byte, used) = match hex {
            Some(b) => (b, 4),
            None if s[i..].starts_with(b"\\\\") => (b'\\', 2),
            None => (s[i], 1),
        };
        out.push(byte);
        i += used;
    }
    out
}

/// A folder that can be deleted, before its size and its locks are known.
struct Found {
    path: PathBuf,
    kind: Kind,
    project: PathBuf,
    /// The checkout it is in, or is.
    checkout: PathBuf,
    name: String,
}

/// The real path, when it is one that JSON and lsof can both give back exactly.
fn real(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok().filter(|p| p.to_str().is_some_and(|s| !s.contains(char::is_control)))
}

/// Runs `f` on all items, a few at a time. The results come in any order.
fn each<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..items.len().min(8) {
            s.spawn(|| {
                while let Some(x) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let r = f(x);
                    out.lock().unwrap_or_else(PoisonError::into_inner).push(r);
                }
            });
        }
    });
    out.into_inner().unwrap_or_else(PoisonError::into_inner)
}

fn sentence(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

impl Core {
    pub fn storage_scan(&self) -> Result<Vec<StorageItem>, String> {
        let found = self.storage_find();
        let open = open_files(crate::env::tool("lsof"));
        let text = |p: &Path| p.to_string_lossy().into_owned();
        let mut items = each(&found, |f| {
            let size = measure(&f.path, &Links::new());
            StorageItem {
                path: text(&f.path),
                kind: f.kind,
                project: text(&f.project),
                name: f.name.clone(),
                bytes: size.total(),
                last_used: size.newest,
                locked: self.storage_lock(f, &size, &open),
                inside: (f.kind == Kind::Build && f.checkout != f.project).then(|| text(&f.checkout)),
            }
        });
        items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
        Ok(items)
    }

    /// Deletes the picked folders for good. Trusts none of `paths`: each must be one that a new
    /// look finds, and its locks are checked again right before it goes.
    pub fn storage_clear(&self, paths: &[String]) -> Result<Cleared, String> {
        let found = self.storage_find();
        let mut done = Cleared::default();
        let mut picked: Vec<&Found> = Vec::new();
        for path in paths.iter().collect::<BTreeSet<_>>() {
            match found.iter().find(|f| f.path.to_str() == Some(path)) {
                Some(f) => picked.push(f),
                None => done.failed.push(Failed { path: path.clone(), reason: "It isn't a build folder or a worktree of your projects".into() }),
            }
        }
        // Worktrees first: a build folder in one goes, and counts, with it.
        picked.sort_by_key(|f| f.kind == Kind::Build);
        let mut gone: Vec<&Path> = Vec::new();
        // A file in two of them frees its space once. With one name gone it looks like any other file.
        let mut counted = Links::new();
        for f in picked {
            if gone.iter().any(|g| f.path.starts_with(g)) {
                continue;
            }
            let size = measure(&f.path, &counted);
            let result = match self.storage_lock(f, &size, &open_files(crate::env::tool("lsof"))) {
                Some(reason) => Err(reason),
                None if f.kind == Kind::Worktree => worktree::remove(&f.project, &f.path),
                None if real(&f.path).as_ref() != Some(&f.path) || !is_build(&f.path) => Err("it changed just now".into()),
                // Doesn't follow symlinks: a link in it goes, what it points to stays.
                None => std::fs::remove_dir_all(&f.path).map_err(|e| format!("not all of it could be deleted: {e}")),
            };
            match result {
                Ok(()) => {
                    done.freed += size.total();
                    counted.extend(size.links.into_keys());
                    gone.push(&f.path);
                }
                Err(e) => {
                    done.freed += size.total().saturating_sub(measure(&f.path, &counted).total());
                    done.failed.push(Failed { path: f.path.to_string_lossy().into_owned(), reason: sentence(&e) });
                }
            }
        }
        Ok(done)
    }

    pub fn storage_folders(&self) -> Vec<String> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner).storage_folders.clone()
    }

    /// Looks in this folder too from now on: a git project, or a folder with git projects right in it.
    pub fn storage_add_folder(&self, path: &str) -> Result<(), String> {
        let dir = real(Path::new(path)).filter(|d| d.is_dir()).ok_or("Corral can't open this folder.")?;
        if is_home(&dir) {
            return Err("Your home folder is too big to add. Pick a project, or a folder with projects in it.".into());
        }
        if repos_at(&dir).is_empty() {
            return Err("There is no git project in this folder.".into());
        }
        let dir = dir.to_string_lossy().into_owned();
        let mut db = self.db.lock().unwrap_or_else(PoisonError::into_inner);
        if !db.storage_folders.contains(&dir) {
            db.storage_folders.push(dir);
            self.store.save(&db)?;
        }
        Ok(())
    }

    /// Stops looking in an added folder. Nothing in it changes.
    pub fn storage_remove_folder(&self, path: &str) -> Result<(), String> {
        let mut db = self.db.lock().unwrap_or_else(PoisonError::into_inner);
        db.storage_folders.retain(|f| f != path);
        self.store.save(&db)
    }

    /// The build folders and worktrees of every repo that a chat (archived too) works in, and of the folders you added.
    fn storage_find(&self) -> Vec<Found> {
        let dirs: HashSet<PathBuf> = {
            let db = self.db.lock().unwrap_or_else(PoisonError::into_inner);
            db.chats.iter().flat_map(|c| c.origin.iter().chain([&c.cwd])).chain(&db.storage_folders).map(PathBuf::from).collect()
        };
        let mut projects = HashSet::new();
        // (main checkout, this checkout)
        let mut checkouts: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut found = Vec::new();
        for dir in &dirs.iter().filter(|d| d.is_dir()).flat_map(|d| repos_at(d)).collect::<HashSet<_>>() {
            let Ok(list) = worktree::list(dir) else { continue };
            let Some(main) = list.first().and_then(|w| real(&w.path)) else { continue };
            if !projects.insert(main.clone()) {
                continue;
            }
            // A bare repo or a submodule gives a git folder here, which has no files to build.
            // Nor is all of your home folder one project, when its dotfiles are in git.
            if is_checkout(&main) && !is_home(&main) {
                checkouts.push((main.clone(), main.clone()));
            }
            for w in list.iter().skip(1).filter(|w| !w.gone && w.path.symlink_metadata().is_ok_and(|m| m.is_dir())) {
                let Some(path) = real(&w.path).filter(|p| *p != main && is_checkout(p)) else { continue };
                let name = w.branch.clone().unwrap_or_else(|| path.file_name().unwrap_or_default().to_string_lossy().into_owned());
                checkouts.push((main.clone(), path.clone()));
                found.push(Found { kind: Kind::Worktree, project: main.clone(), checkout: path.clone(), name, path });
            }
        }
        let builds = each(&checkouts, |(project, checkout)| {
            let keep = build_folders(checkout).into_iter().filter(|p| real(p).as_ref() == Some(p));
            keep.map(|path| Found { kind: Kind::Build, project: project.clone(), checkout: checkout.clone(), name: path.strip_prefix(checkout).unwrap_or(&path).to_string_lossy().into_owned(), path }).collect::<Vec<_>>()
        });
        found.extend(builds.into_iter().flatten());
        found
    }

    /// Why this folder has to stay now, or None.
    fn storage_lock(&self, f: &Found, size: &Size, open: &Open) -> Option<String> {
        let why = match f.kind {
            Kind::Worktree => self.worktree_lock(f).err(),
            Kind::Build => None,
        };
        let why = why.or_else(|| self.chat_runs_in(&f.checkout).then(|| "a chat is running in this project".into()));
        let why = why.or_else(|| size.repo.as_ref().map(|r| format!("it holds another git repo: {}", r.strip_prefix(&f.path).unwrap_or(r).display())));
        let why = why.or_else(|| match open {
            Ok(all) => all.iter().find(|u| u.path.starts_with(&f.path)).map(|u| format!("open in {}", u.program)).or_else(|| {
                // A server reads its build and closes the files, but still needs them.
                let runs = |u: &&InUse| f.kind == Kind::Build && u.cwd && !SHELLS.contains(&u.program.trim_start_matches('-')) && u.path.starts_with(&f.checkout) && u.path.ancestors().find(|a| is_checkout(a)) == Some(&f.checkout);
                all.iter().find(runs).map(|u| format!("{} is running in this project", u.program))
            }),
            Err(e) => Some(e.clone()),
        });
        why.map(|w| sentence(&w))
    }

    fn worktree_lock(&self, f: &Found) -> Result<(), String> {
        if in_use(&self.db.lock().unwrap_or_else(PoisonError::into_inner), "", &f.path.to_string_lossy()) {
            return Err("an open chat uses it".into());
        }
        let list = worktree::list(&f.project)?;
        let w = list.iter().skip(1).find(|w| real(&w.path).as_ref() == Some(&f.path)).ok_or("git doesn't list it any more")?;
        match &w.locked {
            Some(r) if r.is_empty() => return Err("it is locked with git worktree lock".into()),
            Some(r) => return Err(format!("it is locked with git worktree lock: {r}")),
            None => {}
        }
        if w.detached.as_ref().is_some_and(|c| !worktree::on_a_branch(&f.project, c)) {
            return Err("it has commits that are on no branch".into());
        }
        worktree::nothing_lost(&f.path)
    }

    /// A running chat works in this checkout itself, not in another one further down, or in the
    /// folder right above it that holds its projects side by side.
    fn chat_runs_in(&self, checkout: &Path) -> bool {
        let ids = [self.sessions.running(), self.structured.running()].concat();
        let dirs: Vec<PathBuf> = {
            let db = self.db.lock().unwrap_or_else(PoisonError::into_inner);
            db.chats.iter().filter(|c| ids.contains(&c.id)).map(|c| PathBuf::from(&c.cwd)).collect()
        };
        dirs.iter().any(|d| {
            let d = d.canonicalize().unwrap_or_else(|_| d.clone());
            match d.ancestors().find(|a| is_checkout(a)) {
                Some(c) if !is_home(c) => c == checkout,
                _ => !is_home(&d) && checkout.starts_with(&d),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::sync::Arc;

    /// A core with its own folder, whose name has spaces and letters outside ASCII.
    struct Lab {
        dir: PathBuf,
        core: Core,
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git").arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().into()
    }

    fn put(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    impl Lab {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("corral-storage-{name}-{} Ünï 日本", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let dir = dir.canonicalize().unwrap();
            Lab { core: Core::open(dir.join("data")).unwrap(), dir }
        }

        /// A repo with one commit that ignores node_modules, target and .env, and has a node_modules.
        fn repo(&self, name: &str) -> PathBuf {
            let r = self.dir.join(name);
            put(r.join(".gitignore"), "node_modules\ntarget\n.env\n");
            put(r.join("package.json"), "{}");
            git(&r, &["init", "-q"]);
            git(&r, &["add", "."]);
            git(&r, &["commit", "-qm", "init"]);
            put(r.join("node_modules/a/index.js"), "x");
            r
        }

        fn worktree(&self, repo: &Path, branch: &str) -> PathBuf {
            let p = self.dir.join("wts").join(branch);
            git(repo, &["worktree", "add", "-q", "-b", branch, p.to_str().unwrap()]);
            p
        }

        fn chat(&self, dir: &Path) -> String {
            let shell = self.core.snapshot().profiles.iter().find(|p| p.agent == crate::agents::SHELL).unwrap().id.clone();
            self.core.create_chat(&shell, dir.to_str().unwrap(), false, None).unwrap().id
        }

        fn scan(&self) -> Vec<StorageItem> {
            self.core.storage_scan().unwrap()
        }

        /// Why `path` is locked; fails when it isn't listed.
        fn lock(&self, path: &Path) -> Option<String> {
            self.scan().into_iter().find(|i| Path::new(&i.path) == path).unwrap_or_else(|| panic!("{path:?} isn't listed")).locked
        }

        fn clear(&self, paths: &[&Path]) -> Cleared {
            self.core.storage_clear(&paths.iter().map(|p| p.to_str().unwrap().to_string()).collect::<Vec<_>>()).unwrap()
        }
    }

    #[test]
    fn storage_lists_each_project_once_with_its_worktrees() {
        let lab = Lab::new("projects");
        let (a, b, unseen) = (lab.repo("a"), lab.repo("b"), lab.repo("unseen"));
        let (wt, missing) = (lab.worktree(&a, "feat/one"), lab.worktree(&a, "missing"));
        put(wt.join("node_modules/a/index.js"), "x");
        fs::remove_dir_all(&missing).unwrap();
        symlink(&a, lab.dir.join("link")).unwrap();
        fs::create_dir_all(lab.dir.join("plain")).unwrap();
        fs::create_dir_all(lab.dir.join("later-gone")).unwrap();
        for d in [&a, &lab.dir.join("link"), &wt, &lab.dir.join("plain"), &lab.dir.join("later-gone")] {
            lab.chat(d);
        }
        fs::remove_dir(lab.dir.join("later-gone")).unwrap();
        // An archived chat whose own worktree is gone: only its origin says where the project is.
        let id = lab.chat(&b);
        if let Some(c) = lab.core.db.lock().unwrap().chats.iter_mut().find(|c| c.id == id) {
            (c.archived, c.origin, c.cwd) = (true, Some(b.to_str().unwrap().into()), "/nonexistent/wt".into());
        }

        let all = lab.scan();
        let s = |p: &Path| p.to_str().unwrap().to_string();
        let mut got: Vec<_> = all.iter().map(|i| (i.path.clone(), i.kind == Kind::Worktree, i.project.clone(), i.name.clone(), i.inside.clone())).collect();
        got.sort();
        let mut want = vec![
            (s(&a.join("node_modules")), false, s(&a), "node_modules".to_string(), None),
            (s(&b.join("node_modules")), false, s(&b), "node_modules".into(), None),
            (s(&wt), true, s(&a), "feat/one".into(), None),
            (s(&wt.join("node_modules")), false, s(&a), "node_modules".into(), Some(s(&wt))),
        ];
        want.sort();
        assert_eq!(got, want, "no main checkout, missing worktree, plain folder or {unseen:?}");
        assert!(all.iter().all(|i| i.bytes > 0 && i.last_used.abs_diff(crate::now() / 1000) < 600));
        let json = serde_json::to_value(all.iter().find(|i| i.inside.is_some()).unwrap()).unwrap();
        assert_eq!(json["kind"], "build");
        assert!(json["lastUsed"].is_u64() && json["locked"].is_null());
    }

    #[test]
    fn storage_finds_the_repos_right_in_a_chats_folder() {
        let lab = Lab::new("side-by-side");
        let (web, api) = (lab.repo("all/web"), lab.repo("all/api"));
        lab.repo("all/old/deeper");
        lab.repo("elsewhere");
        symlink(lab.dir.join("elsewhere"), lab.dir.join("all/link")).unwrap();
        let side = lab.dir.join("all/web-side");
        let id = lab.chat(&lab.dir.join("all"));
        let mut got: Vec<_> = lab.scan().into_iter().map(|i| PathBuf::from(i.path)).collect();
        got.sort();
        assert_eq!(got, [api.join("node_modules"), web.join("node_modules")]);

        // A chat that runs in the folder above may be building any of them, or working in a worktree.
        git(&web, &["worktree", "add", "-q", "-b", "side", side.to_str().unwrap()]);
        assert_eq!(lab.lock(&side), None);
        lab.core.sessions.spawn(&id, Path::new("/bin/cat"), &[], &lab.dir.join("all"), &[], 80, 24, Arc::new(|_| {})).unwrap();
        let (lock, side_lock, done) = (lab.lock(&web.join("node_modules")), lab.lock(&side), lab.clear(&[&web.join("node_modules"), &side]));
        lab.core.sessions.stop(&id);
        assert_eq!(lock.as_deref(), Some("A chat is running in this project"));
        assert_eq!(side_lock, lock);
        assert!(done.failed.len() == 2 && side.exists() && web.join("node_modules").exists());
        assert!(!dirs::home_dir().is_some_and(|h| !repos_at(&h).is_empty() && worktree::list(&h).is_err()), "not those of the home folder");
    }

    #[test]
    fn storage_looks_in_the_folders_you_add() {
        let lab = Lab::new("added");
        let (solo, web) = (lab.repo("solo"), lab.repo("all/web"));
        fs::create_dir_all(lab.dir.join("plain")).unwrap();
        symlink(&solo, lab.dir.join("link")).unwrap();
        let add = |p: &Path| lab.core.storage_add_folder(p.to_str().unwrap());
        let paths = || lab.scan().into_iter().map(|i| PathBuf::from(i.path)).collect::<BTreeSet<_>>();
        let nm = [&solo, &web].map(|r| r.join("node_modules"));
        assert!(paths().is_empty());
        assert!(lab.clear(&[&nm[0]]).failed.len() == 1 && nm[0].exists(), "not before you add it");

        assert_eq!(add(&lab.dir.join("plain")).unwrap_err(), "There is no git project in this folder.");
        assert_eq!(add(&lab.dir.join("missing")).unwrap_err(), "Corral can't open this folder.");
        assert!(add(&dirs::home_dir().unwrap()).unwrap_err().starts_with("Your home folder"));
        for p in [&solo, &lab.dir.join("link"), &lab.dir.join("all")] {
            add(p).unwrap();
        }
        let added = [&solo, &lab.dir.join("all")].map(|p| p.to_str().unwrap().to_string());
        assert_eq!(lab.core.storage_folders(), added, "the real folder, once");
        assert_eq!(paths(), BTreeSet::from(nm.clone()));
        assert_eq!(Core::open(lab.dir.join("data")).unwrap().storage_folders(), added, "after a restart too");

        lab.core.storage_remove_folder(&added[1]).unwrap();
        assert!(nm[1].exists() && lab.clear(&[&nm[1]]).failed.len() == 1);
        assert!(lab.clear(&[&nm[0]]).failed.is_empty() && !nm[0].exists() && solo.join("package.json").exists());
    }

    #[test]
    fn storage_finds_projects_when_the_home_folder_is_in_git() {
        let lab = Lab::new("dotfiles");
        git(&lab.dir, &["init", "-q"]);
        // The home folder is the whole process's, so those tests run again in one of their own.
        let out = Command::new(std::env::current_exe().unwrap())
            .args(["storage_finds_the_repos_right_in_a_chats_folder", "storage_looks_in_the_folders_you_add"])
            .env("HOME", &lab.dir)
            .env("TMPDIR", &lab.dir)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && text.contains("2 passed"), "{text}");
    }

    #[test]
    fn storage_finds_only_folders_a_build_makes_again() {
        let lab = Lab::new("builds");
        let r = lab.repo("r");
        put(r.join(".gitignore"), "node_modules\ntarget\n.build\n.gradle\n.next\ndist\nbuild\nout\nvenv\n!/open/node_modules\n");
        let yes = ["node_modules", "rust ä/target", "swift/.build", "jvm/.gradle", ".next", "1/2/3/4/5/node_modules"];
        for d in ["rust ä/Cargo.toml", "swift/Package.swift", "jvm/settings.gradle.kts", "1/2/3/4/5/package.json"] {
            put(r.join(d), "");
        }
        for d in yes {
            put(r.join(d).join("f"), "x");
        }
        // No marker, a tracked file in it, not ignored, too deep, another repo, a name that is never
        // a build folder, and one in such a folder or in another build folder.
        for d in ["bare/target", "kept/target", "open/node_modules", "1/2/3/4/5/6/node_modules", "sub/node_modules", "dist", "build", "out", "venv", "dist/app/node_modules", "node_modules/a/node_modules"] {
            put(r.join(d).join("f"), "x");
        }
        for d in ["kept/Cargo.toml", "open/package.json", "1/2/3/4/5/6/package.json", "sub/package.json", "dist/app/package.json", "node_modules/a/package.json", "linked/package.json"] {
            put(r.join(d), "");
        }
        git(&r, &["add", "-f", "kept/target/f"]);
        git(&r.join("sub"), &["init", "-q"]);
        put(r.join("sub/.gitignore"), "node_modules");
        let outside = lab.dir.join("outside");
        put(outside.join("keep"), "x");
        symlink(&outside, r.join("linked/node_modules")).unwrap();
        lab.chat(&r);

        let mut got: Vec<_> = lab.scan().into_iter().map(|i| i.name).collect();
        got.sort();
        let mut want = yes.to_vec();
        want.sort();
        assert_eq!(got, want);

        // Asked for by path, they still stay. A link in a folder that goes is not followed.
        symlink(&outside, r.join("node_modules/link")).unwrap();
        let refused = ["linked/node_modules", "kept/target", "open/node_modules", "dist"].map(|d| r.join(d));
        let done = lab.clear(&[&refused[0], &refused[1], &refused[2], &refused[3], &r.join("node_modules")]);
        assert_eq!(done.failed.len(), 4, "{done:?}");
        assert!(refused.iter().all(|p| p.symlink_metadata().is_ok()) && outside.join("keep").exists());
        assert!(!r.join("node_modules").exists());
    }

    #[test]
    fn storage_locks_a_worktree_with_something_to_lose() {
        let lab = Lab::new("locks");
        let r = lab.repo("r");
        lab.chat(&r);
        let wt = |n: &str| lab.worktree(&r, n);
        let (free, open, dirty, fresh, secret, held, lost, nested) = (wt("free"), wt("open"), wt("dirty"), wt("fresh"), wt("secret"), wt("held"), wt("lost"), wt("nested"));
        lab.chat(&open);
        put(dirty.join("package.json"), "{ }");
        put(fresh.join("new.txt"), "x");
        git(&r, &["config", "status.showUntrackedFiles", "no"]);
        put(secret.join(".env"), "KEY=1");
        git(&r, &["worktree", "lock", "--reason", "on a disk", held.to_str().unwrap()]);
        git(&lost, &["checkout", "-q", "--detach"]);
        git(&lost, &["commit", "-q", "--allow-empty", "-m", "only here"]);
        // Git's check doesn't look into an ignored folder; work in a repo there would go too.
        fs::create_dir_all(nested.join("node_modules/mine")).unwrap();
        git(&nested.join("node_modules/mine"), &["init", "-q"]);

        // Changes that git's status leaves out.
        let (skipped, assumed, halfway) = (wt("skipped"), wt("assumed"), wt("halfway"));
        for (w, mark) in [(&skipped, "--skip-worktree"), (&assumed, "--assume-unchanged")] {
            // A name that git would write with escapes.
            put(w.join("a\"b\\c.txt"), "");
            git(w, &["add", "."]);
            git(w, &["commit", "-q", "-m", "odd"]);
            git(w, &["update-index", mark, "a\"b\\c.txt"]);
            put(w.join("a\"b\\c.txt"), "edited");
        }
        git(&halfway, &["commit", "-q", "--allow-empty", "-m", "one"]);
        put(halfway.join("package.json"), "{ }");
        git(&halfway, &["-c", "sequence.editor=echo break >", "rebase", "-q", "-i", "--autostash", "HEAD~1"]);
        assert_eq!(git(&halfway, &["status", "--porcelain"]), "", "the change is only in the rebase");

        let all = lab.scan();
        let lock = |p: &Path| all.iter().find(|i| Path::new(&i.path) == p).unwrap().locked.clone().unwrap_or_default();
        assert_eq!(lock(&free), "");
        assert_eq!(lock(&open), "An open chat uses it");
        assert_eq!(lock(&dirty), "It has uncommitted changes");
        assert_eq!(lock(&fresh), "It has uncommitted changes");
        assert_eq!(lock(&secret), "It has a file git doesn't keep: .env");
        assert_eq!(lock(&held), "It is locked with git worktree lock: on a disk");
        assert_eq!(lock(&lost), "It has commits that are on no branch");
        assert_eq!(lock(&nested), "It holds another git repo: node_modules/mine");

        assert_eq!(lock(&skipped), "Git was told not to look for changes in a\"b\\c.txt");
        assert_eq!(lock(&assumed), lock(&skipped));
        assert_eq!(lock(&halfway), "A merge or rebase in it isn't finished");

        let stay = [&open, &dirty, &fresh, &secret, &held, &lost, &nested, &skipped, &assumed, &halfway];
        let done = lab.clear(&[&open, &dirty, &fresh, &secret, &held, &lost, &nested, &skipped, &assumed, &halfway, &free]);
        assert_eq!(done.failed.len(), stay.len(), "{done:?}");
        assert!(stay.iter().all(|p| p.exists()) && !free.exists());
        assert!(!git(&r, &["rev-parse", "--verify", "free"]).is_empty(), "branch kept");

        // A remote branch that has the commit is enough.
        let commit = git(&lost, &["rev-parse", "HEAD"]);
        git(&r, &["update-ref", "refs/remotes/origin/x", &commit]);
        assert_eq!(lab.lock(&lost), None);
    }

    #[test]
    fn storage_locks_what_a_program_or_a_running_chat_uses() {
        let lab = Lab::new("used");
        let r = lab.repo("r");
        let id = lab.chat(&r);
        let wt = lab.worktree(&r, "side");
        put(wt.join("node_modules/a/index.js"), "x");
        let (main_nm, wt_nm) = (r.join("node_modules"), wt.join("node_modules"));

        let mut sleep = Command::new("/bin/sleep").arg("60").current_dir(wt_nm.join("a")).spawn().unwrap();
        let (locks, done) = ([&main_nm, &wt, &wt_nm].map(|p| lab.lock(p)), lab.clear(&[&wt_nm]));
        sleep.kill().unwrap();
        sleep.wait().unwrap();
        assert_eq!(locks, [None, Some("Open in sleep".into()), Some("Open in sleep".into())]);
        assert!(done.failed.len() == 1 && wt_nm.exists());
        let held = fs::File::open(wt_nm.join("a/index.js")).unwrap();
        assert!(lab.lock(&wt_nm).is_some_and(|l| l.starts_with("Open in ")));
        drop(held);

        // A server that has nothing open in its build folder; a shell that waits there is fine.
        for (program, args, want) in [("/bin/sleep", ["60"].as_slice(), Some("Sleep is running in this project")), ("/bin/sh", &["-c", "read x"], None)] {
            let mut p = Command::new(program).args(args).stdin(std::process::Stdio::piped()).current_dir(&r).spawn().unwrap();
            let locks = [&main_nm, &wt_nm].map(|p| lab.lock(p));
            p.kill().unwrap();
            p.wait().unwrap();
            assert_eq!(locks, [want.map(String::from), None], "{program}");
        }

        lab.core.sessions.spawn(&id, Path::new("/bin/cat"), &[], &r, &[], 80, 24, Arc::new(|_| {})).unwrap();
        let (locks, done) = ([&main_nm, &wt_nm].map(|p| lab.lock(p)), lab.clear(&[&main_nm]));
        lab.core.sessions.stop(&id);
        assert_eq!(locks, [Some("A chat is running in this project".into()), None], "only its own checkout");
        assert!(done.failed.len() == 1 && main_nm.exists());

        // No answer from lsof, or a list that isn't whole: everything stays.
        for bad in ["/nonexistent/lsof", "/usr/bin/true"] {
            let open = open_files(Command::new(bad));
            let found = lab.core.storage_find();
            assert_eq!(found.len(), 3);
            assert!(found.iter().all(|f| lab.core.storage_lock(f, &measure(&f.path, &Links::new()), &open).is_some_and(|l| l.contains("couldn't check"))));
        }
    }

    #[test]
    fn storage_reads_names_as_lsof_writes_them() {
        assert_eq!(unescape(br"/a\xc3\xa4 b\\x41/\q"), r"/aä b\x41/\q".as_bytes());
    }

    #[test]
    fn storage_clears_only_what_it_finds_and_counts_it_once() {
        let lab = Lab::new("clear");
        let r = lab.repo("r");
        let other = lab.repo("other");
        lab.chat(&r);
        let wt = lab.worktree(&r, "side");
        put(wt.join("node_modules/a/big"), &"x".repeat(300_000));
        // One file in two build folders frees its blocks once.
        put(r.join("app/package.json"), "{}");
        put(r.join("node_modules/a/shared"), &"x".repeat(200_000));
        fs::create_dir_all(r.join("app/node_modules")).unwrap();
        fs::hard_link(r.join("node_modules/a/shared"), r.join("app/node_modules/shared")).unwrap();

        let (nm, app, wt_nm) = (r.join("node_modules"), r.join("app/node_modules"), wt.join("node_modules"));
        let bytes = |p: &Path| lab.scan().iter().find(|i| Path::new(&i.path) == p).unwrap().bytes;
        let (wt_bytes, nm_bytes, app_bytes) = (bytes(&wt), bytes(&nm), bytes(&app));
        assert!(wt_bytes > bytes(&wt_nm) && bytes(&wt_nm) >= 300_000);

        let slash = PathBuf::from(format!("{}/", nm.display()));
        let bad = [r.join("app/../node_modules"), slash, r.clone(), r.join("app"), other.join("node_modules"), lab.dir.clone(), "/".into(), "".into(), "node_modules".into()];
        let done = lab.clear(&bad.iter().map(PathBuf::as_path).collect::<Vec<_>>());
        assert!(done.freed == 0 && done.failed.len() == bad.len(), "{done:?}");
        assert!(nm.exists() && other.join("node_modules").exists());

        // Good ones go although one is refused, whatever the order.
        let done = lab.clear(&[&wt_nm, &other, &wt, &wt]);
        assert_eq!((done.freed, done.failed.len()), (wt_bytes, 1), "{done:?}");
        assert!(!git(&r, &["worktree", "list"]).contains("side"), "git let go of it too");
        assert!(!wt.exists() && git(&r, &["branch", "--list", "side"]).contains("side"));
        let done = lab.clear(&[&nm, &app]);
        assert!(done.failed.is_empty() && !nm.exists() && !app.exists(), "{done:?}");
        let once = nm_bytes + app_bytes - done.freed;
        assert!((200_000..210_000).contains(&once), "{once}");
        assert!(r.join("app/package.json").exists() && r.join("package.json").exists());
    }

    #[test]
    fn storage_sizes_are_what_the_disk_holds() {
        use std::os::unix::fs::PermissionsExt;
        let lab = Lab::new("sizes");
        let d = lab.dir.join("d");
        put(d.join("one"), &"x".repeat(100_000));
        let one = measure(&d, &Links::new()).total();
        assert!((100_000..120_000).contains(&one), "{one}");
        fs::hard_link(d.join("one"), d.join("two")).unwrap();
        fs::File::create(d.join("sparse")).unwrap().set_len(50_000_000).unwrap();
        put(lab.dir.join("outside/big"), &"x".repeat(900_000));
        symlink(lab.dir.join("outside"), d.join("link")).unwrap();
        put(d.join("shut/f"), "x");
        fs::set_permissions(d.join("shut"), fs::Permissions::from_mode(0o000)).unwrap();
        let all = measure(&d, &Links::new()).total();
        fs::set_permissions(d.join("shut"), fs::Permissions::from_mode(0o755)).unwrap();
        assert!((one..one + 20_000).contains(&all), "{one} {all}");
    }

    #[test]
    fn storage_lets_swift_packages_go() {
        let root = Path::new("/p/.build");
        assert!(swift_checkout(root, Path::new("/p/.build/checkouts/Nio")) && swift_checkout(Path::new("/p"), Path::new("/p/.build/checkouts/Nio")));
        assert!(!swift_checkout(root, Path::new("/p/.build/mine")) && !swift_checkout(Path::new("/q/node_modules"), Path::new("/q/node_modules/checkouts/x")));
    }
}
