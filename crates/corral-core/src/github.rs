//! A chat's GitHub pull request: its status and the review comments still open,
//! read with the user's own `gh`. `gh` always runs with arguments (never a
//! shell), in the chat's folder, under a timeout.

use crate::{env, run_with_timeout, safe_id, Core};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const GH_TIMEOUT: Duration = Duration::from_secs(20);
/// Longest comment body kept; review bots can post essays.
const MAX_BODY: usize = 4000;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrComment {
    pub id: String,
    pub author: String,
    pub body: String,
    /// File and line for an inline review comment.
    pub path: Option<String>,
    pub line: Option<u64>,
    pub url: Option<String>,
    pub created_at: String,
    /// "thread" (inline, unresolved), "review" (a review's summary) or "comment".
    pub kind: String,
    /// Replies under an inline thread's first comment.
    #[serde(default)]
    pub replies: Vec<String>,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrStatus {
    pub number: u64,
    pub url: String,
    pub title: String,
    /// OPEN, CLOSED or MERGED.
    pub state: String,
    /// APPROVED, CHANGES_REQUESTED, REVIEW_REQUIRED or empty.
    pub review_decision: String,
    pub comments: Vec<PrComment>,
}

const THREADS_QUERY: &str = "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){reviewThreads(first:100){nodes{isResolved isOutdated path line originalLine comments(first:20){nodes{id author{login} body url createdAt}}}}}}}";

fn cap(s: &str) -> String {
    let s = s.trim();
    if s.len() <= MAX_BODY {
        return s.to_string();
    }
    let mut end = MAX_BODY;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

fn gh_json(gh: &Path, dir: &Path, args: &[&str]) -> Option<serde_json::Value> {
    let mut cmd = Command::new(gh);
    cmd.args(args).current_dir(dir).env("GH_PROMPT_DISABLED", "1").env("NO_COLOR", "1");
    let out = run_with_timeout(&mut cmd, GH_TIMEOUT)?;
    serde_json::from_slice(&out).ok()
}

/// `gh pr view --json …` output → status plus top-level comments and review summaries.
pub(crate) fn parse_pr_view(v: &serde_json::Value) -> Option<PrStatus> {
    let number = v["number"].as_u64()?;
    let s = |x: &serde_json::Value| x.as_str().unwrap_or("").to_string();
    let mut comments = Vec::new();
    for c in v["comments"].as_array().into_iter().flatten() {
        let body = cap(c["body"].as_str().unwrap_or(""));
        if body.is_empty() {
            continue;
        }
        comments.push(PrComment {
            id: s(&c["id"]),
            author: s(&c["author"]["login"]),
            body,
            url: c["url"].as_str().map(String::from),
            created_at: s(&c["createdAt"]),
            kind: "comment".into(),
            ..Default::default()
        });
    }
    for r in v["reviews"].as_array().into_iter().flatten() {
        let body = cap(r["body"].as_str().unwrap_or(""));
        // An approval's "LGTM" isn't something to act on.
        if body.is_empty() || r["state"].as_str() == Some("APPROVED") {
            continue;
        }
        comments.push(PrComment {
            id: s(&r["id"]),
            author: s(&r["author"]["login"]),
            body,
            created_at: s(&r["submittedAt"]),
            kind: "review".into(),
            ..Default::default()
        });
    }
    Some(PrStatus { number, url: s(&v["url"]), title: s(&v["title"]), state: s(&v["state"]), review_decision: s(&v["reviewDecision"]), comments })
}

/// GraphQL reviewThreads → one item per unresolved inline thread.
pub(crate) fn parse_threads(v: &serde_json::Value) -> Vec<PrComment> {
    let nodes = &v["data"]["repository"]["pullRequest"]["reviewThreads"]["nodes"];
    let mut out = Vec::new();
    for t in nodes.as_array().into_iter().flatten() {
        if t["isResolved"].as_bool().unwrap_or(false) {
            continue;
        }
        let cs: Vec<&serde_json::Value> = t["comments"]["nodes"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
        let Some(first) = cs.first() else { continue };
        let s = |x: &serde_json::Value| x.as_str().unwrap_or("").to_string();
        out.push(PrComment {
            id: s(&first["id"]),
            author: s(&first["author"]["login"]),
            body: cap(first["body"].as_str().unwrap_or("")),
            path: t["path"].as_str().map(String::from),
            line: t["line"].as_u64().or(t["originalLine"].as_u64()),
            url: first["url"].as_str().map(String::from),
            created_at: s(&first["createdAt"]),
            kind: "thread".into(),
            replies: cs[1..].iter().map(|c| format!("{}: {}", s(&c["author"]["login"]), cap(c["body"].as_str().unwrap_or("")))).collect(),
        });
    }
    out
}

/// The chat's pull request, or None when its branch has none (or `gh` is missing / signed out).
pub fn pr_status(dir: &Path, gh: &Path) -> Option<PrStatus> {
    let v = gh_json(gh, dir, &["pr", "view", "--json", "number,url,title,state,reviewDecision,comments,reviews"])?;
    let mut st = parse_pr_view(&v)?;
    let field = format!("number={}", st.number);
    let query = format!("query={THREADS_QUERY}");
    // gh fills {owner} and {repo} from the folder's remote.
    if let Some(t) = gh_json(gh, dir, &["api", "graphql", "-F", "owner={owner}", "-F", "name={repo}", "-F", &field, "-f", &query]) {
        let mut threads = parse_threads(&t);
        threads.append(&mut st.comments);
        st.comments = threads;
    }
    Some(st)
}

/// Selected comments → one prompt for the agent.
pub fn comments_prompt(number: u64, comments: &[PrComment]) -> String {
    let mut out = format!("Address these review comments on PR #{number}. Fix each one, or say why not if you disagree:\n");
    for (i, c) in comments.iter().enumerate() {
        let at = match (&c.path, c.line) {
            (Some(p), Some(l)) => format!("`{p}` line {l}"),
            (Some(p), None) => format!("`{p}`"),
            _ => "General".to_string(),
        };
        let who = if c.author.is_empty() { String::new() } else { format!(" (@{})", c.author) };
        out.push_str(&format!("\n{}. {at}{who}:\n", i + 1));
        for l in c.body.trim().lines() {
            out.push_str(&format!("   {l}\n"));
        }
        for r in &c.replies {
            out.push_str(&format!("   ↳ {}\n", r.replace('\n', " ")));
        }
    }
    out.trim_end().to_string()
}

impl Core {
    pub fn chat_pr_status(&self, id: &str) -> Result<Option<PrStatus>, String> {
        let (dir, _) = self.chat_dir(id)?;
        let gh = env::which("gh").ok_or("Install GitHub's CLI first: brew install gh, then gh auth login")?;
        Ok(pr_status(&dir, &gh))
    }

    /// Sends the comments to the chat now, or queues them when `queue`.
    pub fn chat_pr_send(&self, id: &str, number: u64, comments: Vec<PrComment>, queue: bool) -> Result<(), String> {
        safe_id(id)?;
        if comments.is_empty() {
            return Err("Pick at least one comment.".into());
        }
        let text = comments_prompt(number, &comments);
        if queue {
            self.queue_prompt(id, &text).map(|_| ())
        } else {
            self.send_prompt(id, &text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_comments_into_one_prompt() {
        let c = vec![
            PrComment { author: "ana".into(), body: "Use `?` here\nnot unwrap".into(), path: Some("src/a.rs".into()), line: Some(12), kind: "thread".into(), replies: vec!["bo: agreed".into()], ..Default::default() },
            PrComment { author: "bo".into(), body: "Needs a test.".into(), kind: "review".into(), ..Default::default() },
        ];
        let p = comments_prompt(7, &c);
        assert!(p.starts_with("Address these review comments on PR #7."));
        assert!(p.contains("1. `src/a.rs` line 12 (@ana):\n   Use `?` here\n   not unwrap\n   ↳ bo: agreed"));
        assert!(p.contains("2. General (@bo):\n   Needs a test."));
    }

    #[test]
    fn parses_view_and_unresolved_threads() {
        let v: serde_json::Value = serde_json::from_str(r#"{"number":42,"url":"u","title":"T","state":"OPEN","reviewDecision":"CHANGES_REQUESTED",
            "comments":[{"id":"c1","author":{"login":"x"},"body":"hi","createdAt":"2026-11-27T10:00:00Z"},{"id":"c2","author":{"login":"x"},"body":"  "}],
            "reviews":[{"id":"r1","author":{"login":"y"},"body":"fix it","state":"CHANGES_REQUESTED"},{"id":"r2","author":{"login":"z"},"body":"lgtm","state":"APPROVED"}]}"#).unwrap();
        let st = parse_pr_view(&v).unwrap();
        assert_eq!(st.number, 42);
        assert_eq!(st.comments.len(), 2);
        let t: serde_json::Value = serde_json::from_str(r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"nodes":[
            {"isResolved":true,"path":"a","line":1,"comments":{"nodes":[{"id":"t0","body":"done"}]}},
            {"isResolved":false,"path":"b.rs","line":null,"originalLine":9,"comments":{"nodes":[{"id":"t1","author":{"login":"q"},"body":"why?"},{"id":"t2","author":{"login":"me"},"body":"because"}]}}]}}}}}"#).unwrap();
        let th = parse_threads(&t);
        assert_eq!(th.len(), 1);
        assert_eq!(th[0].line, Some(9));
        assert_eq!(th[0].replies, vec!["me: because".to_string()]);
    }

    #[test]
    fn caps_long_bodies_on_char_boundary() {
        let s = "é".repeat(MAX_BODY);
        assert!(cap(&s).len() <= MAX_BODY + 4);
    }
}
