//! Hunk-by-hunk review of what an agent changed in a chat's folder.
//!
//! `review_items` splits the chat's pending changes (same range as
//! `worktree::changes`: since the merge-base with the base branch for worktree
//! chats, else uncommitted work vs HEAD, plus untracked files) into one item per
//! diff hunk. `apply_review` keeps accepted hunks and reverts rejected ones in
//! the working tree; undecided hunks are never touched. A fingerprint taken at
//! load time guards against the files changing in between.
use std::path::Path;
use std::process::Stdio;

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReviewLine {
    /// ' ' context, '+' added, '-' removed
    pub kind: char,
    pub text: String,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
}

#[derive(serde::Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItem {
    /// Stable within one fingerprint: "<file index>:<hunk index>".
    pub id: String,
    pub path: String,
    /// M, A (new), D (deleted), ?? (untracked), B (binary)
    pub status: String,
    pub header: String,
    pub lines: Vec<ReviewLine>,
    pub added: u32,
    pub removed: u32,
    pub summary: String,
    /// The hunk's patch text (without the file header), used to revert it.
    #[serde(skip)]
    patch: String,
    /// The file's patch header (diff --git … +++ …).
    #[serde(skip)]
    file_header: String,
}

#[derive(serde::Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub is_repo: bool,
    pub base: Option<String>,
    pub items: Vec<ReviewItem>,
    /// Pass back to `apply_review`; it refuses if the changes moved on.
    pub fingerprint: String,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub id: String,
    pub accept: bool,
}

#[derive(serde::Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub kept: u32,
    pub reverted: u32,
    pub untouched: u32,
}

fn run(dir: &Path, args: &[&str], ok_codes: &[i32]) -> Result<String, String> {
    let out = crate::env::tool("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.quotePath=false"])
        .args(args)
        .output()
        .map_err(|e| format!("git didn't run: {e}"))?;
    if ok_codes.contains(&out.status.code().unwrap_or(-1)) {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("git failed").to_string())
    }
}

fn base_rev(dir: &Path, base: Option<&str>) -> String {
    match base {
        Some(b) => run(dir, &["merge-base", b, "HEAD"], &[0]).map(|s| s.trim().to_string()).unwrap_or_else(|_| "HEAD".into()),
        None => "HEAD".into(),
    }
}

/// FNV-1a, stable across builds (DefaultHasher isn't).
fn fnv(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn strip_prefix_path(s: &str) -> String {
    let s = s.trim_end_matches('\t').trim();
    s.strip_prefix("a/").or_else(|| s.strip_prefix("b/")).unwrap_or(s).to_string()
}

/// A short "what is this" for a hunk: function/selector context from the @@
/// line, else the first changed line that looks like a declaration.
fn context_name(header: &str, lines: &[ReviewLine]) -> Option<String> {
    let after = header.splitn(3, "@@").nth(2).map(str::trim).unwrap_or("");
    let pick = |s: &str| -> String { s.trim().trim_end_matches('{').trim().chars().take(48).collect() };
    if !after.is_empty() {
        return Some(pick(after));
    }
    lines
        .iter()
        .filter(|l| l.kind != ' ')
        .map(|l| l.text.trim())
        .find(|t| {
            t.ends_with('{')
                || t.starts_with("fn ")
                || t.starts_with("pub ")
                || t.starts_with("function ")
                || t.starts_with("export ")
                || t.starts_with("const ")
                || t.starts_with('.')
                || t.starts_with('#')
        })
        .map(pick)
        .filter(|s| !s.is_empty())
}

fn plural(n: u32) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

fn summarize(path: &str, status: &str, header: &str, lines: &[ReviewLine], added: u32, removed: u32) -> String {
    let what = match status {
        "??" | "A" => return format!("{path}: new file, {added} line{}", plural(added)),
        "D" => return format!("{path}: deleted ({removed} line{})", plural(removed)),
        "B" => return format!("{path}: binary file changed"),
        _ if removed == 0 => format!("{added} line{} added", plural(added)),
        _ if added == 0 => format!("{removed} line{} removed", plural(removed)),
        _ => {
            let c = added.max(removed);
            format!("{c} line{} changed", plural(c))
        }
    };
    match context_name(header, lines) {
        Some(c) => format!("{path}: {what} in `{c}`"),
        None => format!("{path}: {what}"),
    }
}

/// Splits `git diff` output into per-hunk items.
fn parse_diff(diff: &str, file_offset: usize, force_status: Option<&str>) -> Vec<ReviewItem> {
    let mut items = Vec::new();
    let mut sections: Vec<&str> = Vec::new();
    let mut start: Option<usize> = None;
    let mut pos = 0;
    for line in diff.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            if let Some(s) = start {
                sections.push(&diff[s..pos]);
            }
            start = Some(pos);
        }
        pos += line.len();
    }
    if let Some(s) = start {
        sections.push(&diff[s..]);
    }

    for (fi, sec) in sections.iter().enumerate() {
        let mut header = String::new();
        let mut hunks: Vec<String> = Vec::new();
        let (mut old_path, mut new_path) = (String::new(), String::new());
        let mut status = "M".to_string();
        let mut binary = false;
        for line in sec.split_inclusive('\n') {
            if line.starts_with("@@") {
                hunks.push(line.to_string());
                continue;
            }
            if let Some(h) = hunks.last_mut() {
                h.push_str(line);
                continue;
            }
            header.push_str(line);
            let l = line.trim_end_matches('\n');
            if let Some(p) = l.strip_prefix("--- ") {
                old_path = strip_prefix_path(p);
            } else if let Some(p) = l.strip_prefix("+++ ") {
                new_path = strip_prefix_path(p);
            } else if l.starts_with("new file mode") {
                status = "A".into();
            } else if l.starts_with("deleted file mode") {
                status = "D".into();
            } else if l.starts_with("Binary files") || l.starts_with("GIT binary patch") {
                binary = true;
            } else if let Some(rest) = l.strip_prefix("diff --git ") {
                // "a/X b/X": renames are off, so both halves name the same file.
                let half = rest.len() / 2;
                if rest.is_char_boundary(half) && rest.len() > half {
                    old_path = strip_prefix_path(&rest[..half]);
                    new_path = strip_prefix_path(&rest[half + 1..]);
                }
            }
        }
        if let Some(s) = force_status {
            status = s.to_string();
        }
        let path = if new_path == "/dev/null" || new_path.is_empty() { old_path.clone() } else { new_path.clone() };
        if binary || hunks.is_empty() {
            let st = if force_status.is_some() || status != "M" { status.clone() } else { "B".to_string() };
            items.push(ReviewItem {
                id: format!("{}:0", file_offset + fi),
                summary: summarize(&path, if binary { "B" } else { &st }, "", &[], 0, 0),
                path,
                status: st,
                header: if binary { "binary".into() } else { "mode change".into() },
                patch: String::new(),
                file_header: sec.to_string(),
                ..Default::default()
            });
            continue;
        }
        for (hi, h) in hunks.iter().enumerate() {
            let mut it = h.split_inclusive('\n');
            let hh = it.next().unwrap_or("").trim_end().to_string();
            let (mut o, mut n) = parse_starts(&hh);
            let mut lines = Vec::new();
            let (mut added, mut removed) = (0, 0);
            for raw in it {
                let l = raw.trim_end_matches('\n');
                let mut chars = l.chars();
                let kind = chars.next().unwrap_or(' ');
                let text: String = chars.collect();
                match kind {
                    '+' => {
                        added += 1;
                        lines.push(ReviewLine { kind, text, old_no: None, new_no: Some(n) });
                        n += 1;
                    }
                    '-' => {
                        removed += 1;
                        lines.push(ReviewLine { kind, text, old_no: Some(o), new_no: None });
                        o += 1;
                    }
                    ' ' => {
                        lines.push(ReviewLine { kind, text, old_no: Some(o), new_no: Some(n) });
                        o += 1;
                        n += 1;
                    }
                    _ => {} // "\ No newline at end of file"
                }
            }
            items.push(ReviewItem {
                id: format!("{}:{hi}", file_offset + fi),
                summary: summarize(&path, &status, &hh, &lines, added, removed),
                path: path.clone(),
                status: status.clone(),
                header: hh,
                lines,
                added,
                removed,
                patch: h.clone(),
                file_header: header.clone(),
            });
        }
    }
    items
}

fn parse_starts(h: &str) -> (u32, u32) {
    let (mut o, mut n) = (1, 1);
    for part in h.split_whitespace() {
        if let Some(x) = part.strip_prefix('-') {
            o = x.split(',').next().and_then(|v| v.parse().ok()).unwrap_or(1);
        } else if let Some(x) = part.strip_prefix('+') {
            n = x.split(',').next().and_then(|v| v.parse().ok()).unwrap_or(1);
        }
    }
    (o.max(1), n.max(1))
}

fn collect(dir: &Path, base: Option<&str>) -> Result<(Vec<ReviewItem>, String), String> {
    let from = base_rev(dir, base);
    let diff = run(dir, &["diff", "--no-color", "--no-ext-diff", "--no-renames", "--binary", "-U3", &from], &[0])?;
    let mut items = parse_diff(&diff, 0, None);
    let mut fp = diff.clone();
    let untracked = run(dir, &["ls-files", "--others", "--exclude-standard", "-z"], &[0])?;
    // Untracked ids start at 10 000, apart from tracked ones.
    for (offset, p) in (10_000..).zip(untracked.split('\0').filter(|p| !p.is_empty())) {
        // exit code 1 = "differences found" for --no-index
        let d = run(dir, &["diff", "--no-color", "--no-ext-diff", "--binary", "--no-index", "--", "/dev/null", p], &[0, 1]).unwrap_or_default();
        fp.push_str(p);
        fp.push_str(&d);
        let mut its = parse_diff(&d, offset, Some("??"));
        for it in its.iter_mut() {
            it.path = p.to_string();
            it.summary = summarize(p, "??", "", &[], it.added, 0);
        }
        if its.is_empty() {
            its.push(ReviewItem {
                id: format!("{offset}:0"),
                path: p.into(),
                status: "??".into(),
                header: "new empty file".into(),
                summary: format!("{p}: new empty file"),
                ..Default::default()
            });
        }
        items.extend(its);
    }
    Ok((items, fnv(fp.as_bytes())))
}

pub fn review_items(dir: &Path, base: Option<&str>) -> Result<Review, String> {
    if run(dir, &["rev-parse", "--is-inside-work-tree"], &[0]).is_err() {
        return Ok(Review::default());
    }
    let (items, fingerprint) = collect(dir, base)?;
    Ok(Review { is_repo: true, base: base.map(String::from), items, fingerprint })
}

/// Number of reviewable hunks, for the "N changes to review" trigger.
pub fn count_hunks(dir: &Path, base: Option<&str>) -> usize {
    review_items(dir, base).map(|r| r.items.len()).unwrap_or(0)
}

/// Reverts the rejected hunks; accepted and undecided ones stay as they are.
pub fn apply_review(dir: &Path, base: Option<&str>, fingerprint: &str, decisions: &[Decision]) -> Result<ApplyResult, String> {
    let (items, fp) = collect(dir, base)?;
    if fp != fingerprint {
        return Err("The files changed since this review was opened (is the agent still working?). Reload the review and try again.".into());
    }
    if let Some(bad) = decisions.iter().find(|d| !items.iter().any(|i| i.id == d.id)) {
        return Err(format!("Unknown change {}. Reload the review.", bad.id));
    }
    let rejected: std::collections::HashSet<&str> = decisions.iter().filter(|d| !d.accept).map(|d| d.id.as_str()).collect();
    let decided: std::collections::HashSet<&str> = decisions.iter().map(|d| d.id.as_str()).collect();
    let mut result = ApplyResult {
        kept: decisions.iter().filter(|d| d.accept).count() as u32,
        reverted: 0,
        untouched: items.iter().filter(|i| !decided.contains(i.id.as_str())).count() as u32,
    };

    // Tracked hunks go into one reverse patch, checked as a whole before anything
    // changes. Untracked files are removed only after that patch applied.
    let mut patch = String::new();
    let mut current_header: Option<&str> = None;
    let mut remove: Vec<&str> = Vec::new();
    for it in items.iter().filter(|i| rejected.contains(i.id.as_str())) {
        result.reverted += 1;
        if it.status == "??" {
            if it.path.split('/').any(|c| c == "..") || Path::new(&it.path).is_absolute() {
                return Err(format!("Refusing to delete {}", it.path));
            }
            remove.push(&it.path);
        } else if it.patch.is_empty() {
            patch.push_str(&it.file_header); // binary / mode-only: whole section
            current_header = None;
        } else {
            if current_header != Some(it.file_header.as_str()) {
                patch.push_str(&it.file_header);
                current_header = Some(it.file_header.as_str());
            }
            patch.push_str(&it.patch);
        }
    }
    if !patch.is_empty() {
        apply_reverse(dir, &patch)?;
    }
    for p in remove {
        std::fs::remove_file(dir.join(p)).map_err(|e| format!("Couldn't remove {p}: {e}"))?;
    }
    Ok(result)
}

fn apply_reverse(dir: &Path, patch: &str) -> Result<(), String> {
    use std::io::Write;
    // The diff covers the whole repo; from a subfolder `git apply` quietly skips what's outside it.
    let top = run(dir, &["rev-parse", "--show-toplevel"], &[0])?;
    let top = Path::new(top.trim_end_matches('\n'));
    for check in [true, false] {
        let mut args = vec!["apply", "-R", "--whitespace=nowarn"];
        if check {
            args.push("--check");
        }
        let mut child = crate::env::tool("git")
            .arg("-C")
            .arg(top)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("git didn't run: {e}"))?;
        child.stdin.take().ok_or("no stdin")?.write_all(patch.as_bytes()).map_err(|e| e.to_string())?;
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("Couldn't revert the rejected changes: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
    }
    Ok(())
}

impl crate::Core {
    pub fn chat_review(&self, id: &str) -> Result<Review, String> {
        let (dir, chat) = self.chat_dir(id)?;
        review_items(&dir, chat.base.as_deref())
    }

    pub fn chat_apply_review(&self, id: &str, fingerprint: &str, decisions: &[Decision]) -> Result<ApplyResult, String> {
        let (dir, chat) = self.chat_dir(id)?;
        let r = apply_review(&dir, chat.base.as_deref(), fingerprint, decisions)?;
        // Reviewed: the review-before-commit gate lets commits through again.
        self.clear_review_gate(id);
        Ok(r)
    }

    /// Hunks waiting for review in this chat's folder (0 if not a repo).
    pub fn chat_review_count(&self, id: &str) -> usize {
        self.chat_dir(id).map(|(dir, chat)| count_hunks(&dir, chat.base.as_deref())).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::fs;

    fn g(dir: &Path, args: &[&str]) {
        let ok = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap().status.success();
        assert!(ok, "git {args:?}");
    }

    fn repo() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("corral-review-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        g(&d, &["init", "-q", "-b", "main"]);
        g(&d, &["config", "user.email", "t@t"]);
        g(&d, &["config", "user.name", "t"]);
        g(&d, &["config", "commit.gpgsign", "false"]);
        let a: String = (1..=30).map(|i| format!("a{i}\n")).collect();
        fs::write(d.join("a.txt"), a).unwrap();
        fs::write(d.join("b.txt"), "b1\nb2\nb3\n").unwrap();
        fs::write(d.join("gone.txt"), "bye\n").unwrap();
        g(&d, &["add", "."]);
        g(&d, &["commit", "-qm", "init"]);
        d
    }

    /// A chat opened in a subfolder can reject a change made elsewhere in the repo.
    #[test]
    fn reject_reaches_files_outside_the_chats_folder() {
        let d = repo();
        fs::create_dir_all(d.join("sub")).unwrap();
        fs::write(d.join("b.txt"), "b1\nB2\nb3\n").unwrap();
        let r = review_items(&d.join("sub"), None).unwrap();
        let dec = vec![Decision { id: r.items[0].id.clone(), accept: false }];
        assert_eq!(apply_review(&d.join("sub"), None, &r.fingerprint, &dec).unwrap().reverted, 1);
        assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "b1\nb2\nb3\n");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn review_reject_one_of_three_hunks() {
        let d = repo();
        let a: String = (1..=30)
            .map(|i| match i {
                2 => "A2\n".to_string(),
                28 => "A28\n".to_string(),
                _ => format!("a{i}\n"),
            })
            .collect();
        fs::write(d.join("a.txt"), &a).unwrap();
        fs::write(d.join("b.txt"), "b1\nB2\nb3\n").unwrap();
        let r = review_items(&d, None).unwrap();
        assert_eq!(r.items.len(), 3, "{:#?}", r.items);
        assert!(r.items[0].summary.starts_with("a.txt: 1 line changed"), "{}", r.items[0].summary);
        let dec = vec![
            Decision { id: r.items[0].id.clone(), accept: true },
            Decision { id: r.items[1].id.clone(), accept: false },
            Decision { id: r.items[2].id.clone(), accept: true },
        ];
        let res = apply_review(&d, None, &r.fingerprint, &dec).unwrap();
        assert_eq!((res.kept, res.reverted, res.untouched), (2, 1, 0));
        let now = fs::read_to_string(d.join("a.txt")).unwrap();
        assert!(now.contains("A2\n") && now.contains("a28\n") && !now.contains("A28"), "{now}");
        assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "b1\nB2\nb3\n");
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn review_new_deleted_untracked_and_undecided() {
        let d = repo();
        fs::write(d.join("new.txt"), "hello\n").unwrap();
        fs::write(d.join("staged.txt"), "s\n").unwrap();
        g(&d, &["add", "staged.txt"]);
        fs::remove_file(d.join("gone.txt")).unwrap();
        fs::write(d.join("b.txt"), "b1\nB2\nb3\n").unwrap(); // left undecided
        let r = review_items(&d, None).unwrap();
        let find = |p: &str| r.items.iter().find(|i| i.path == p).unwrap_or_else(|| panic!("{p}: {:#?}", r.items)).clone();
        assert_eq!(find("new.txt").status, "??");
        assert_eq!(find("staged.txt").status, "A");
        assert_eq!(find("gone.txt").status, "D");
        let dec: Vec<Decision> = ["new.txt", "staged.txt", "gone.txt"].iter().map(|p| Decision { id: find(p).id, accept: false }).collect();
        let res = apply_review(&d, None, &r.fingerprint, &dec).unwrap();
        assert_eq!((res.reverted, res.untouched), (3, 1));
        assert!(!d.join("new.txt").exists());
        assert!(!d.join("staged.txt").exists());
        assert_eq!(fs::read_to_string(d.join("gone.txt")).unwrap(), "bye\n");
        assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "b1\nB2\nb3\n");
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn review_refuses_when_files_moved_on() {
        let d = repo();
        fs::write(d.join("b.txt"), "b1\nB2\nb3\n").unwrap();
        let r = review_items(&d, None).unwrap();
        fs::write(d.join("b.txt"), "b1\nB2\nB3\n").unwrap();
        let dec = vec![Decision { id: r.items[0].id.clone(), accept: false }];
        let e = apply_review(&d, None, &r.fingerprint, &dec).unwrap_err();
        assert!(e.contains("changed since"));
        assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "b1\nB2\nB3\n");
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn review_worktree_base_includes_commits() {
        let d = repo();
        g(&d, &["checkout", "-qb", "feature"]);
        fs::write(d.join("b.txt"), "b1\nB2\nb3\n").unwrap();
        g(&d, &["commit", "-qam", "agent"]);
        let r = review_items(&d, Some("main")).unwrap();
        assert_eq!(r.items.len(), 1);
        let dec = vec![Decision { id: r.items[0].id.clone(), accept: false }];
        apply_review(&d, Some("main"), &r.fingerprint, &dec).unwrap();
        assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "b1\nb2\nb3\n");
        fs::remove_dir_all(&d).ok();
    }
}
