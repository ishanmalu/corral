//! Project dashboards: per repo, its chats, open worktrees, the latest test
//! result seen in any of its sessions, and token use over the last 7 days.
use crate::{Core, Tokens};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub path: String,
    pub branch: Option<String>,
    /// The Corral chat working in it, if any.
    pub chat_id: Option<String>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dash {
    pub repo: String,
    pub chat_ids: Vec<String>,
    pub worktrees: Vec<WorktreeInfo>,
    pub test: Option<crate::search::TestResult>,
    /// Model → tokens, last 7 days, every session in this repo or its worktrees.
    pub week: Vec<(String, Tokens)>,
    pub sessions_week: u32,
}

/// `git worktree list --porcelain` → (path, branch).
pub fn parse_worktrees(out: &str) -> Vec<(String, Option<String>)> {
    let mut v = Vec::new();
    let mut cur: Option<(String, Option<String>)> = None;
    for l in out.lines() {
        if let Some(p) = l.strip_prefix("worktree ") {
            if let Some(c) = cur.take() {
                v.push(c);
            }
            cur = Some((p.to_string(), None));
        } else if let Some(b) = l.strip_prefix("branch ") {
            if let Some(c) = cur.as_mut() {
                c.1 = Some(b.trim_start_matches("refs/heads/").to_string());
            }
        }
    }
    v.extend(cur);
    v
}

/// True if `path` is `dir` or inside it.
pub fn under(path: &str, dir: &str) -> bool {
    let d = dir.trim_end_matches('/');
    !d.is_empty() && (path == d || path.starts_with(&format!("{d}/")))
}

/// "YYYY-MM-DD" a week ago, local time.
fn week_ago() -> String {
    (chrono::Local::now() - chrono::Duration::days(6)).format("%Y-%m-%d").to_string()
}

impl Core {
    pub fn project_dash(&self, repo: &str) -> Result<Dash, String> {
        let repo = repo.trim_end_matches('/').to_string();
        if !Path::new(&repo).is_absolute() {
            return Err("Pick a project folder.".into());
        }
        let chats = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.clone();
        let mine: Vec<&crate::Chat> = chats.iter().filter(|c| !c.archived && (c.origin.as_deref().map(|o| o.trim_end_matches('/') == repo).unwrap_or(false) || under(&c.cwd, &repo))).collect();
        let out = std::process::Command::new("git").args(["-C", &repo, "worktree", "list", "--porcelain"]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let worktrees: Vec<WorktreeInfo> = parse_worktrees(&out)
            .into_iter()
            .filter(|(p, _)| p.trim_end_matches('/') != repo)
            .map(|(path, branch)| WorktreeInfo { chat_id: chats.iter().find(|c| !c.archived && c.cwd.trim_end_matches('/') == path.trim_end_matches('/')).map(|c| c.id.clone()), path, branch })
            .collect();
        // Folders whose sessions count for this repo: itself, its worktrees, its chats' folders.
        let mut dirs: Vec<String> = vec![repo.clone()];
        dirs.extend(worktrees.iter().map(|w| w.path.clone()));
        dirs.extend(mine.iter().map(|c| c.cwd.clone()));
        let since = week_ago();
        let (test, week, sessions_week) = self.with_sessions(|idx| {
            let mut test: Option<crate::search::TestResult> = None;
            let mut by: HashMap<String, Tokens> = HashMap::new();
            let mut n = 0;
            for f in idx.files.values().filter(|f| dirs.iter().any(|d| under(&f.cwd, d))) {
                if let Some(t) = &f.test {
                    if test.as_ref().map(|x| t.ts > x.ts).unwrap_or(true) {
                        test = Some(t.clone());
                    }
                }
                let mut used = false;
                for (_, model, t) in f.usage().filter(|u| u.0 >= since) {
                    by.entry(model.clone()).or_default().add(t);
                    used = true;
                }
                n += used as u32;
            }
            let mut week: Vec<(String, Tokens)> = by.into_iter().collect();
            week.sort_by(|a, b| a.0.cmp(&b.0));
            (test, week, n)
        });
        Ok(Dash { repo, chat_ids: mine.iter().map(|c| c.id.clone()).collect(), worktrees, test, week, sessions_week })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_list() {
        let out = "worktree /r\nHEAD abc\nbranch refs/heads/main\n\nworktree /r/.wt/a\nHEAD def\nbranch refs/heads/chat/a\n\nworktree /tmp/x\nHEAD 123\ndetached\n";
        let w = parse_worktrees(out);
        assert_eq!(w.len(), 3);
        assert_eq!(w[1], ("/r/.wt/a".into(), Some("chat/a".into())));
        assert_eq!(w[2].1, None);
    }

    #[test]
    fn under_is_by_path_segment() {
        assert!(under("/a/b", "/a/b"));
        assert!(under("/a/b/c", "/a/b/"));
        assert!(!under("/a/bc", "/a/b"));
        assert!(!under("/a", ""));
    }
}
