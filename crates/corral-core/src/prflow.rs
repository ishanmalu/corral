//! From a chat to a pull request: draft a commit message, commit, push (the UI
//! always asks first), open the PR with `gh pr create`, then read its CI
//! checks. Also turns review-mode line comments and failing checks into one
//! prompt for the agent. git and gh always run with arguments, never a shell.

use crate::{env, run_with_timeout, safe_id, Core};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const GH_TIMEOUT: Duration = Duration::from_secs(30);

/// What the PR sheet needs to show before anything is done.
#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrDraft {
    pub branch: String,
    pub base: String,
    /// `git status --porcelain` lines: what a commit would take.
    pub changes: Vec<String>,
    /// Commits on the branch not on the base, newest first.
    pub commits: Vec<String>,
    pub commit_message: String,
    pub title: String,
    pub body: String,
    /// Has the branch been pushed (an upstream exists)?
    pub pushed: bool,
    /// Commits not yet on the remote.
    pub unpushed: u32,
    /// Is `gh` installed?
    pub gh: bool,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    /// pass, fail, pending, skipping or cancel (gh's "bucket").
    pub bucket: String,
    #[serde(default)]
    pub workflow: String,
    #[serde(default)]
    pub link: String,
}

/// One comment from review mode, on a line or a whole hunk.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineComment {
    pub path: String,
    /// First and last line (new side); `None` for a comment on the file.
    pub line: Option<u32>,
    pub end_line: Option<u32>,
    /// The code the comment is about, as shown.
    #[serde(default)]
    pub code: String,
    pub body: String,
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = crate::env::tool("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("git didn't run: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { format!("git {} failed", args.first().unwrap_or(&"")) } else { err })
    }
}

/// "chat/fix-login" → "Fix login".
fn humanize(s: &str) -> String {
    let last = s.rsplit('/').next().unwrap_or(s);
    let words = last.replace(['-', '_'], " ");
    let w = words.trim();
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Subject from the chat title (or the files), then the files changed.
pub fn draft_commit_message(title: &str, changes: &[String]) -> String {
    let files: Vec<&str> = changes.iter().filter_map(|l| l.get(3..)).map(|p| p.rsplit(" -> ").next().unwrap_or(p)).collect();
    let all_new = !changes.is_empty() && changes.iter().all(|l| l.starts_with("??") || l.starts_with('A'));
    let verb = if all_new { "Add" } else { "Update" };
    let subject = if !title.trim().is_empty() {
        humanize(title.trim())
    } else {
        match files.len() {
            0 => "Update".into(),
            1 => format!("{verb} {}", files[0].rsplit('/').next().unwrap_or(files[0])),
            n => format!("{verb} {n} files"),
        }
    };
    let mut msg: String = subject.chars().take(72).collect();
    if files.len() > 1 {
        msg.push_str("\n\n");
        for f in files.iter().take(20) {
            msg.push_str(&format!("- {f}\n"));
        }
        if files.len() > 20 {
            msg.push_str(&format!("- …and {} more\n", files.len() - 20));
        }
    }
    msg.trim_end().to_string()
}

/// Title from the only commit, else from the chat; the body lists the commits.
pub fn draft_pr(chat_title: &str, branch: &str, commits: &[String]) -> (String, String) {
    let title = match commits {
        [one] => one.clone(),
        _ if !chat_title.trim().is_empty() => humanize(chat_title.trim()),
        _ => humanize(branch),
    };
    let mut body = String::from("## Summary\n\n");
    if commits.is_empty() {
        body.push_str("- \n");
    }
    for c in commits.iter().rev() {
        body.push_str(&format!("- {c}\n"));
    }
    body.push_str("\n## Testing\n\n- ");
    (title, body)
}

/// `gh pr checks --json name,bucket,workflow,link` → checks.
pub fn parse_checks(v: &serde_json::Value) -> Vec<Check> {
    let s = |x: &serde_json::Value| x.as_str().unwrap_or("").to_string();
    v.as_array()
        .into_iter()
        .flatten()
        .map(|c| Check { name: s(&c["name"]), bucket: s(&c["bucket"]), workflow: s(&c["workflow"]), link: s(&c["link"]) })
        .collect()
}

/// Failing checks → a prompt asking the agent to fix them.
pub fn checks_prompt(number: u64, checks: &[Check]) -> String {
    let mut out = format!("These CI checks are failing on PR #{number}. Read the logs (for example `gh run view --log-failed`), find the cause and fix it:\n");
    for c in checks {
        let wf = if c.workflow.is_empty() { String::new() } else { format!(" ({})", c.workflow) };
        let link = if c.link.is_empty() { String::new() } else { format!(" — {}", c.link) };
        out.push_str(&format!("\n- {}{wf}{link}", c.name));
    }
    out
}

/// Review-mode comments → one structured prompt: file:line, quoted code, comment.
pub fn line_comments_prompt(comments: &[LineComment]) -> String {
    let mut out = String::from("I reviewed your changes and left these comments. Address each one, or say why not if you disagree:\n");
    for (i, c) in comments.iter().enumerate() {
        let at = match (c.line, c.end_line) {
            (Some(a), Some(b)) if b > a => format!("{}:{a}-{b}", c.path),
            (Some(a), _) => format!("{}:{a}", c.path),
            _ => c.path.clone(),
        };
        out.push_str(&format!("\n{}. `{at}`\n", i + 1));
        let code = c.code.trim_end();
        if !code.is_empty() {
            out.push_str("   ```\n");
            for l in code.lines().take(40) {
                out.push_str(&format!("   {l}\n"));
            }
            out.push_str("   ```\n");
        }
        for l in c.body.trim().lines() {
            out.push_str(&format!("   {l}\n"));
        }
    }
    out.trim_end().to_string()
}

fn gh_out(gh: &Path, dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new(gh)
        .args(args)
        .current_dir(dir)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .output()
        .map_err(|e| format!("gh didn't run: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn default_base(dir: &Path) -> String {
    if let Ok(r) = git(dir, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]) {
        if let Some(b) = r.strip_prefix("origin/") {
            return b.to_string();
        }
    }
    for b in ["main", "master"] {
        if git(dir, &["rev-parse", "--verify", "--quiet", b]).is_ok() {
            return b.into();
        }
    }
    "main".into()
}

impl Core {
    pub fn pr_draft(&self, id: &str) -> Result<PrDraft, String> {
        let (dir, chat) = self.chat_dir(id)?;
        let branch = git(&dir, &["rev-parse", "--abbrev-ref", "HEAD"])?;
        let base = chat.base.clone().filter(|b| !b.is_empty()).unwrap_or_else(|| default_base(&dir));
        let changes: Vec<String> = git(&dir, &["status", "--porcelain"])?.lines().map(String::from).collect();
        let commits: Vec<String> =
            git(&dir, &["log", "--format=%s", "-n", "50", &format!("{base}..HEAD")]).unwrap_or_default().lines().map(String::from).collect();
        let pushed = git(&dir, &["rev-parse", "--abbrev-ref", "@{u}"]).is_ok();
        let unpushed = if pushed {
            git(&dir, &["rev-list", "--count", "@{u}..HEAD"]).ok().and_then(|n| n.parse().ok()).unwrap_or(0)
        } else {
            commits.len() as u32
        };
        let commit_message = draft_commit_message(&chat.title, &changes);
        let mut planned = commits.clone();
        if !changes.is_empty() {
            planned.insert(0, commit_message.lines().next().unwrap_or("").to_string());
        }
        let (title, body) = draft_pr(&chat.title, &branch, &planned);
        Ok(PrDraft { branch, base, changes, commits, commit_message, title, body, pushed, unpushed, gh: env::which("gh").is_some() })
    }

    /// Stages everything and commits with the user's message; returns the short hash.
    pub fn pr_commit(&self, id: &str, message: &str) -> Result<String, String> {
        let (dir, _) = self.chat_dir(id)?;
        if message.trim().is_empty() {
            return Err("Write a commit message first.".into());
        }
        git(&dir, &["add", "-A"])?;
        git(&dir, &["commit", "-q", "-m", message.trim()])?;
        git(&dir, &["rev-parse", "--short", "HEAD"])
    }

    /// Pushes the current branch to origin. The UI confirms before calling this.
    pub fn pr_push(&self, id: &str) -> Result<(), String> {
        let (dir, _) = self.chat_dir(id)?;
        let branch = git(&dir, &["rev-parse", "--abbrev-ref", "HEAD"])?;
        if branch == "HEAD" {
            return Err("Not on a branch (detached HEAD).".into());
        }
        git(&dir, &["push", "-u", "origin", &branch]).map(|_| ())
    }

    /// Opens the PR and returns its URL.
    pub fn pr_create(&self, id: &str, title: &str, body: &str, base: &str, draft: bool) -> Result<String, String> {
        let (dir, _) = self.chat_dir(id)?;
        if title.trim().is_empty() {
            return Err("Give the PR a title.".into());
        }
        let gh = env::which("gh").ok_or("Install GitHub's CLI first: brew install gh, then gh auth login")?;
        let mut args = vec!["pr", "create", "--title", title.trim(), "--body", body, "--base", base];
        if draft {
            args.push("--draft");
        }
        let out = gh_out(&gh, &dir, &args)?;
        Ok(out.lines().last().unwrap_or("").to_string())
    }

    pub fn pr_checks(&self, id: &str) -> Result<Vec<Check>, String> {
        let (dir, _) = self.chat_dir(id)?;
        let gh = env::which("gh").ok_or("Install GitHub's CLI first: brew install gh")?;
        let mut cmd = Command::new(gh);
        cmd.args(["pr", "checks", "--json", "name,bucket,workflow,link"]).current_dir(&dir).env("GH_PROMPT_DISABLED", "1");
        // gh exits non-zero while checks fail or are pending, but still prints JSON.
        let out = run_with_timeout(&mut cmd, GH_TIMEOUT).unwrap_or_default();
        Ok(serde_json::from_slice(&out).map(|v| parse_checks(&v)).unwrap_or_default())
    }

    pub fn pr_send_checks(&self, id: &str, number: u64, checks: Vec<Check>, queue: bool) -> Result<(), String> {
        safe_id(id)?;
        if checks.is_empty() {
            return Err("No failing checks to send.".into());
        }
        self.deliver(id, &checks_prompt(number, &checks), queue)
    }

    pub fn review_send_comments(&self, id: &str, comments: Vec<LineComment>, queue: bool) -> Result<(), String> {
        safe_id(id)?;
        if comments.is_empty() {
            return Err("No comments to send.".into());
        }
        self.deliver(id, &line_comments_prompt(&comments), queue)
    }

    fn deliver(&self, id: &str, text: &str, queue: bool) -> Result<(), String> {
        if queue {
            self.queue_prompt(id, text).map(|_| ())
        } else {
            self.send_prompt(id, text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_commit_messages() {
        assert_eq!(draft_commit_message("", &["?? src/new.rs".into()]), "Add new.rs");
        let m = draft_commit_message("fix-login", &[" M a.rs".into(), "R  b.rs -> c.rs".into()]);
        assert_eq!(m, "Fix login\n\n- a.rs\n- c.rs");
        assert_eq!(draft_commit_message("", &[" M a.rs".into(), " M b.rs".into()]).lines().next(), Some("Update 2 files"));
    }

    #[test]
    fn drafts_pr_title_and_body() {
        let (t, b) = draft_pr("chat", "chat/x", &["Only commit".into()]);
        assert_eq!(t, "Only commit");
        assert!(b.contains("- Only commit"));
        let (t, b) = draft_pr("", "chat/rate-limit", &["second".into(), "first".into()]);
        assert_eq!(t, "Rate limit");
        assert!(b.find("first").unwrap() < b.find("second").unwrap());
    }

    #[test]
    fn parses_checks_and_formats_failures() {
        let v = serde_json::json!([{"name":"test","bucket":"fail","workflow":"CI","link":"https://x/1"},{"name":"lint","bucket":"pass"}]);
        let c = parse_checks(&v);
        assert_eq!(c.len(), 2);
        assert_eq!(c[1].bucket, "pass");
        let p = checks_prompt(9, &c[..1]);
        assert!(p.contains("PR #9"));
        assert!(p.contains("- test (CI) — https://x/1"));
    }

    #[test]
    fn line_comments_become_one_prompt() {
        let c = vec![
            LineComment { path: "src/a.rs".into(), line: Some(3), end_line: Some(5), code: "let x = 1;\nlet y = 2;".into(), body: "Name these.".into() },
            LineComment { path: "b.ts".into(), line: Some(7), end_line: None, code: String::new(), body: "Why?".into() },
        ];
        let p = line_comments_prompt(&c);
        assert!(p.contains("1. `src/a.rs:3-5`\n   ```\n   let x = 1;\n   let y = 2;\n   ```\n   Name these."));
        assert!(p.contains("2. `b.ts:7`\n   Why?"));
    }
}
