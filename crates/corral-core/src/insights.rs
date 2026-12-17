//! The weekly report: what your agents did over the last 7 days. Built from a
//! small capped event history (turns, limits, continues, commits, merges),
//! Claude's own token logs and git history in the chats' worktrees.

use crate::{now, run_with_timeout, token_rows, project_name, Core, DayTurns, TokenRow, Tokens};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

const WEEK_MS: u64 = 7 * 86_400_000;
const MAX_EVENTS: usize = 5000;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Event {
    pub at: u64,
    /// "turn", "limit", "continue", "commit" or "merge".
    pub kind: String,
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub chat: String,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Count {
    pub key: String,
    pub n: u64,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatCommits {
    pub chat: String,
    pub title: String,
    pub commits: u64,
}

#[derive(Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeeklyReport {
    pub from: u64,
    pub to: u64,
    /// Turns per account name (from the event history).
    pub turns_by_account: Vec<Count>,
    /// Turns per agent (Corral's own daily counts).
    pub turns_by_agent: Vec<Count>,
    pub turns: u64,
    /// Turns per day, oldest first, 7 entries ("YYYY-MM-DD" UTC).
    pub by_day: Vec<Count>,
    pub tokens: Tokens,
    pub by_model: Vec<(String, Tokens)>,
    pub by_project: Vec<(String, Tokens)>,
    pub by_account: Vec<(String, Tokens)>,
    pub commits: u64,
    pub commits_by_chat: Vec<ChatCommits>,
    pub merges: u64,
    pub limits: u64,
    pub limits_by_account: Vec<Count>,
    pub continues: u64,
    /// Turns by local hour of day, 24 entries.
    pub hours: Vec<u64>,
    /// Tokens per project split by model, so the app can price each project.
    #[serde(default)]
    pub project_models: Vec<(String, Vec<(String, Tokens)>)>,
    /// Minutes agents spent working this week: each 10-minute slot with a finished turn counts once per chat.
    #[serde(default)]
    pub active_minutes: u64,
    /// Working minutes per project folder name.
    #[serde(default)]
    pub minutes_by_project: Vec<Count>,
}

pub(crate) fn events_path(dir: &Path) -> PathBuf {
    dir.join("insights.jsonl")
}

/// Appends one event, keeping the newest MAX_EVENTS.
pub(crate) fn append(path: &Path, e: &Event) {
    let Ok(line) = serde_json::to_string(e) else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
    // Trim now and then, not on every write.
    if std::fs::metadata(path).map(|m| m.len() > (MAX_EVENTS as u64) * 100).unwrap_or(false) {
        let all = read_events(path);
        if all.len() > MAX_EVENTS * 3 / 4 {
            let keep = &all[all.len() - MAX_EVENTS * 3 / 4..];
            let text: String = keep.iter().filter_map(|e| serde_json::to_string(e).ok()).map(|l| l + "\n").collect();
            let _ = crate::store::write_private(path, &text);
        }
    }
}

pub(crate) fn read_events(path: &Path) -> Vec<Event> {
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn day_str(ms: u64) -> String {
    chrono::DateTime::<chrono::Utc>::from(UNIX_EPOCH + Duration::from_millis(ms)).format("%Y-%m-%d").to_string()
}

fn counts(m: HashMap<String, u64>) -> Vec<Count> {
    let mut v: Vec<Count> = m.into_iter().map(|(key, n)| Count { key, n }).collect();
    v.sort_by(|a, b| b.n.cmp(&a.n).then(a.key.cmp(&b.key)));
    v
}

fn by_tokens(m: HashMap<String, Tokens>) -> Vec<(String, Tokens)> {
    let w = |t: &Tokens| t.input + t.output + t.cache_write + t.cache_read;
    let mut v: Vec<(String, Tokens)> = m.into_iter().collect();
    v.sort_by(|a, b| w(&b.1).cmp(&w(&a.1)).then(a.0.cmp(&b.0)));
    v
}

/// Inputs for one report, gathered by the caller so this stays pure.
pub(crate) struct Inputs<'a> {
    /// Chat id → project folder name, for time per project.
    pub chat_project: &'a HashMap<String, String>,
    pub now: u64,
    /// Seconds east of UTC, for the busiest hours.
    pub tz_offset: i64,
    pub events: &'a [Event],
    /// Account id → name.
    pub names: &'a HashMap<String, String>,
    pub day_turns: &'a [DayTurns],
    /// (account name, token row).
    pub rows: &'a [(String, TokenRow)],
    pub commits: Vec<ChatCommits>,
}

pub(crate) fn aggregate(i: Inputs) -> WeeklyReport {
    let from = i.now.saturating_sub(WEEK_MS);
    let mut r = WeeklyReport { from, to: i.now, hours: vec![0; 24], ..Default::default() };
    let first_day = day_str(from + 86_400_000);
    let days: Vec<String> = (0..7).map(|k| day_str(i.now - (6 - k) * 86_400_000)).collect();
    let mut per_day: HashMap<String, u64> = HashMap::new();
    let mut acct: HashMap<String, u64> = HashMap::new();
    let mut limits: HashMap<String, u64> = HashMap::new();
    let name = |p: &str| i.names.get(p).cloned().unwrap_or_else(|| if p.is_empty() { "unknown".into() } else { p.to_string() });
    let mut slots: std::collections::HashSet<(String, u64)> = std::collections::HashSet::new();
    for e in i.events.iter().filter(|e| e.at > from && e.at <= i.now) {
        match e.kind.as_str() {
            "turn" => {
                slots.insert((e.chat.clone(), e.at / 600_000));
                *acct.entry(name(&e.profile)).or_default() += 1;
                *per_day.entry(day_str(e.at)).or_default() += 1;
                let local = (e.at as i64 / 1000 + i.tz_offset).rem_euclid(86_400);
                r.hours[(local / 3600) as usize] += 1;
            }
            "limit" => {
                r.limits += 1;
                *limits.entry(name(&e.profile)).or_default() += 1;
            }
            "continue" => r.continues += 1,
            "merge" => r.merges += 1,
            _ => {}
        }
    }
    // Corral's daily turn counts are the source of truth for totals (they predate the event log).
    let today = (i.now / 86_400_000) as u32;
    let mut agents: HashMap<String, u64> = HashMap::new();
    for t in i.day_turns.iter().filter(|t| t.day + 7 > today && t.day <= today) {
        *agents.entry(t.agent.clone()).or_default() += t.n as u64;
        r.turns += t.n as u64;
        let d = day_str(t.day as u64 * 86_400_000);
        let e = per_day.entry(d).or_default();
        // Fill days the event log didn't see.
        *e = (*e).max(t.n as u64);
    }
    r.turns_by_agent = counts(agents);
    r.turns_by_account = counts(acct);
    r.limits_by_account = counts(limits);
    r.by_day = days.into_iter().map(|d| Count { n: per_day.get(&d).copied().unwrap_or(0), key: d }).collect();
    r.active_minutes = slots.len() as u64 * 10;
    let mut mins: HashMap<String, u64> = HashMap::new();
    for (chat, _) in &slots {
        *mins.entry(i.chat_project.get(chat).cloned().unwrap_or_else(|| "other".into())).or_default() += 10;
    }
    r.minutes_by_project = counts(mins);
    let mut pm: HashMap<String, HashMap<String, Tokens>> = HashMap::new();
    let (mut models, mut projects, mut accounts) = (HashMap::new(), HashMap::new(), HashMap::new());
    for (a, row) in i.rows.iter().filter(|(_, row)| row.day >= first_day) {
        pm.entry(row.project.clone()).or_default().entry(row.model.clone()).or_insert_with(Tokens::default).add(&row.t);
        r.tokens.add(&row.t);
        models.entry(row.model.clone()).or_insert_with(Tokens::default).add(&row.t);
        projects.entry(row.project.clone()).or_insert_with(Tokens::default).add(&row.t);
        accounts.entry(a.clone()).or_insert_with(Tokens::default).add(&row.t);
    }
    r.by_model = by_tokens(models);
    r.by_project = by_tokens(projects);
    r.project_models = r.by_project.iter().map(|(p, _)| (p.clone(), by_tokens(pm.remove(p).unwrap_or_default()))).collect();
    r.by_account = by_tokens(accounts);
    let mut commits = i.commits;
    commits.retain(|c| c.commits > 0);
    commits.sort_by_key(|c| std::cmp::Reverse(c.commits));
    r.commits = commits.iter().map(|c| c.commits).sum();
    r.commits_by_chat = commits;
    r
}

/// Commits in the last week on a chat's branch that aren't on its base.
fn branch_commits(dir: &Path, base: &str, since_secs: u64) -> u64 {
    if base.starts_with('-') {
        return 0;
    }
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(dir).args(["log", "--no-merges", "--format=%ct", &format!("--since={since_secs}"), &format!("{base}..HEAD"), "--"]);
    run_with_timeout(&mut cmd, Duration::from_secs(5)).map(|o| String::from_utf8_lossy(&o).lines().filter(|l| !l.trim().is_empty()).count() as u64).unwrap_or(0)
}

impl Core {
    /// Notes something for the weekly report. Never fails the caller.
    pub(crate) fn log_event(&self, chat_id: &str, kind: &str) {
        let (profile, agent) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let p = db.chats.iter().find(|c| c.id == chat_id).and_then(|c| db.profiles.iter().find(|p| p.id == c.profile_id));
            (p.map(|p| p.id.clone()).unwrap_or_default(), p.map(|p| p.agent.clone()).unwrap_or_default())
        };
        append(&events_path(&self.data_dir), &Event { at: now(), kind: kind.into(), profile, agent, chat: chat_id.into() });
    }

    /// Every token row from Claude logs, with its account name (uses the token cache).
    fn all_token_rows(&self) -> Vec<(String, TokenRow)> {
        let profiles: Vec<crate::Profile> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().filter(|p| p.agent == "claude").cloned().collect();
        let home = dirs::home_dir().unwrap_or_default();
        let mut roots: Vec<(PathBuf, String)> = Vec::new();
        for p in &profiles {
            let root = p.config_dir.as_ref().map(PathBuf::from).unwrap_or_else(|| home.join(".claude")).join("projects");
            if !roots.iter().any(|r| r.0 == root) {
                roots.push((root, p.name.clone()));
            }
        }
        let cutoff = std::time::SystemTime::now() - Duration::from_millis(WEEK_MS + 86_400_000);
        let mut out = Vec::new();
        for (root, account) in roots {
            let Ok(dirs) = std::fs::read_dir(&root) else { continue };
            for d in dirs.flatten() {
                let dir = d.path();
                let project = project_name(&dir);
                let Ok(files) = std::fs::read_dir(&dir) else { continue };
                for f in files.flatten() {
                    let path = f.path();
                    if path.extension().map(|x| x != "jsonl").unwrap_or(true) {
                        continue;
                    }
                    let Ok(meta) = f.metadata() else { continue };
                    // Untouched for over a week: nothing in it is recent.
                    if meta.modified().map(|m| m < cutoff).unwrap_or(false) {
                        continue;
                    }
                    let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                    let cached = self.token_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&path).filter(|c| c.0 == meta.len() && c.1 == mtime).map(|c| c.2.clone());
                    let rows = cached.unwrap_or_else(|| {
                        let r = token_rows(&path, &project);
                        self.token_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(path.clone(), (meta.len(), mtime, r.clone()));
                        r
                    });
                    out.extend(rows.into_iter().map(|r| (account.clone(), r)));
                }
            }
        }
        out
    }

    pub fn weekly_report(&self) -> WeeklyReport {
        let now_ms = now();
        let (names, day_turns, chats, chat_project) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let names: HashMap<String, String> = db.profiles.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
            let chats: Vec<(String, String, String, String)> = db.chats.iter().filter_map(|c| Some((c.id.clone(), c.title.clone(), c.cwd.clone(), c.base.clone().filter(|_| c.branch.is_some())?))).collect();
            let chat_project: HashMap<String, String> = db.chats.iter().map(|c| (c.id.clone(), std::path::Path::new(c.origin.as_deref().unwrap_or(&c.cwd)).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default())).collect();
            (names, db.turns.clone(), chats, chat_project)
        };
        let since = (now_ms.saturating_sub(WEEK_MS)) / 1000;
        let commits = chats
            .into_iter()
            .filter(|(_, _, cwd, _)| Path::new(cwd).is_dir())
            .map(|(chat, title, cwd, base)| ChatCommits { commits: branch_commits(Path::new(&cwd), &base, since), chat, title })
            .collect();
        let events = read_events(&events_path(&self.data_dir));
        let rows = self.all_token_rows();
        let tz_offset = chrono::Local::now().offset().local_minus_utc() as i64;
        aggregate(Inputs { chat_project: &chat_project, now: now_ms, tz_offset, events: &events, names: &names, day_turns: &day_turns, rows: &rows, commits })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(day: &str, model: &str, project: &str, out: u64) -> TokenRow {
        TokenRow { day: day.into(), model: model.into(), project: project.into(), t: Tokens { output: out, ..Default::default() } }
    }

    #[test]
    fn aggregates_a_week() {
        // 2026-11-28T12:00:00Z
        let now = 1_795_867_200_000u64;
        let h = 3_600_000;
        let ev = |ago: u64, kind: &str, p: &str| Event { at: now - ago, kind: kind.into(), profile: p.into(), agent: "claude".into(), chat: "c".into() };
        let events = vec![ev(h, "turn", "p1"), ev(2 * h, "turn", "p1"), ev(25 * h, "turn", "p2"), ev(9 * 24 * h, "turn", "p1"), ev(h, "limit", "p2"), ev(h / 2, "continue", "p2"), ev(h, "merge", "p1")];
        let names = HashMap::from([("p1".to_string(), "Max".to_string()), ("p2".to_string(), "Acme".to_string())]);
        let today = (now / 86_400_000) as u32;
        let day_turns = vec![DayTurns { day: today, agent: "claude".into(), n: 5 }, DayTurns { day: today - 1, agent: "codex".into(), n: 3 }, DayTurns { day: today - 10, agent: "claude".into(), n: 99 }];
        let rows = vec![("Max".to_string(), row("2026-11-27", "opus", "kulku", 100)), ("Max".to_string(), row("2026-11-27", "sonnet", "api", 50)), ("Acme".to_string(), row("2026-11-10", "opus", "old", 999))];
        let commits = vec![ChatCommits { chat: "c1".into(), title: "a".into(), commits: 3 }, ChatCommits { chat: "c2".into(), title: "b".into(), commits: 0 }];
        let cp = HashMap::from([("c".to_string(), "kulku".to_string())]);
        let r = aggregate(Inputs { chat_project: &cp, now, tz_offset: 0, events: &events, names: &names, day_turns: &day_turns, rows: &rows, commits });
        assert_eq!(r.turns, 8);
        assert_eq!(r.turns_by_agent[0].key, "claude");
        assert_eq!(r.turns_by_account[0].key, "Max");
        assert_eq!(r.turns_by_account[0].n, 2);
        assert_eq!(r.by_day.len(), 7);
        assert_eq!(r.by_day[6].key, "2026-11-28");
        assert_eq!(r.by_day[6].n, 5);
        assert_eq!(r.tokens.output, 150);
        assert_eq!(r.by_model[0].0, "opus");
        assert_eq!(r.by_project.len(), 2);
        assert_eq!((r.limits, r.continues, r.merges, r.commits), (1, 1, 1, 3));
        assert_eq!(r.commits_by_chat.len(), 1);
        assert_eq!(r.hours[11], 2);
        assert_eq!(r.hours[10], 1);
        // Three turns in the week, in three different 10-minute slots.
        assert_eq!(r.active_minutes, 30);
        assert_eq!(r.minutes_by_project[0].key, "kulku");
        assert_eq!(r.project_models.iter().find(|p| p.0 == "kulku").unwrap().1[0].0, "opus");
    }

    #[test]
    fn event_log_is_capped() {
        let dir = std::env::temp_dir().join(format!("corral-insights-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = events_path(&dir);
        let _ = std::fs::remove_file(&p);
        for k in 0..(2 * MAX_EVENTS) {
            append(&p, &Event { at: k as u64, kind: "turn".into(), profile: "p1".into(), agent: "claude".into(), chat: "c1".into() });
        }
        let all = read_events(&p);
        assert!(all.len() < 2 * MAX_EVENTS && all.len() >= MAX_EVENTS / 2, "{}", all.len());
        assert_eq!(all.last().unwrap().at, (2 * MAX_EVENTS - 1) as u64);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
