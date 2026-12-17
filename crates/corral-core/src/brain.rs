//! The Brain: one graph of everything Corral knows about, linked up.
//!
//! Accounts, the agents they run (Claude Code, Codex, …), projects, chats, and
//! the Markdown that steers the agents: CLAUDE.md / AGENTS.md rules, memory,
//! skills, commands, subagents and docs, from each project and each account's
//! config folder. Links inside those files (`[[name]]`, `(other.md)`) become
//! edges too, so it reads like an Obsidian graph of your whole setup.
//!
//! Read-only. Bounded: at most `MAX_FILES` files, `MAX_READ` bytes each.
use crate::Core;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 1500;
const MAX_READ: u64 = 64 * 1024;
const MAX_DEPTH: usize = 4;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BrainNode {
    pub id: String,
    /// account | agent | project | chat | rules | memory | skill | command | subagent | doc | plan
    pub kind: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Account id, agent name or project path, for colouring and filtering.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// A chat that is running right now (or a project / account with one).
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    /// Last modified, ms (files) or last active (chats).
    pub at: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BrainEdge {
    pub a: String,
    pub b: String,
    /// runs | in | has | links
    pub kind: String,
}

#[derive(Debug, Default, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    pub status: String,
    pub added: u32,
    pub deleted: u32,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub chat_id: String,
    pub title: String,
    pub project: String,
    pub cwd: String,
    pub state: String,
    pub since: u64,
    pub tool: String,
    pub action: String,
    pub file: Option<String>,
    pub changed: Vec<ChangedFile>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrainGraph {
    pub nodes: Vec<BrainNode>,
    pub edges: Vec<BrainEdge>,
    /// True when the file cap was hit.
    pub truncated: bool,
}

/// What a Markdown file is, from where it sits.
pub fn kind_of(path: &Path) -> &'static str {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    let s = path.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    if s.contains("/memory/") {
        "memory"
    } else if s.contains("/skills/") {
        "skill"
    } else if s.contains("/commands/") || s.contains("/prompts/") {
        "command"
    } else if s.contains("/agents/") {
        "subagent"
    } else if s.contains("/plans/") {
        "plan"
    } else if matches!(name.as_str(), "claude.md" | "agents.md" | "gemini.md" | "claude.local.md" | ".cursorrules" | "copilot-instructions.md") {
        "rules"
    } else {
        "doc"
    }
}

/// Claude Code's folder name for a project's per-account data: `/Users/me/x.y` → `-Users-me-x-y`.
pub fn encode_project(p: &str) -> String {
    p.trim_end_matches('/').chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// `[[name]]`, `[[name|alias]]` and `](path.md)` targets in a Markdown file, lower-cased stems.
pub fn link_targets(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("[[") {
        rest = &rest[i + 2..];
        let Some(j) = rest.find("]]") else { break };
        let inner = &rest[..j];
        if !inner.contains('\n') && inner.len() < 120 {
            let t = inner.split('|').next().unwrap_or("").split('#').next().unwrap_or("").trim();
            if !t.is_empty() {
                out.push(stem(t));
            }
            rest = &rest[j + 2..];
        }
    }
    let mut rest = text;
    while let Some(i) = rest.find("](") {
        rest = &rest[i + 2..];
        let Some(j) = rest.find(')') else { break };
        let t = rest[..j].trim();
        if !t.contains("://") && !t.starts_with('#') && t.to_ascii_lowercase().ends_with(".md") && t.len() < 200 {
            out.push(stem(t));
        }
        rest = &rest[j + 1..];
    }
    out.sort();
    out.dedup();
    out
}

fn stem(s: &str) -> String {
    let f = s.rsplit('/').next().unwrap_or(s);
    f.strip_suffix(".md").or_else(|| f.strip_suffix(".MD")).unwrap_or(f).trim().to_ascii_lowercase()
}

/// `name:` from YAML front matter, if any.
fn front_name(text: &str) -> Option<String> {
    let body = text.strip_prefix("---")?;
    let end = body.find("\n---")?;
    body[..end].lines().find_map(|l| l.trim().strip_prefix("name:").map(|v| v.trim().trim_matches('"').to_ascii_lowercase())).filter(|v| !v.is_empty())
}

fn mtime(p: &Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

const SKIP_DIRS: &[&str] = &["node_modules", ".git", "target", "dist", "build", ".next", "vendor", ".venv", "venv", "__pycache__", "worktrees", "Pods", ".turbo", "coverage"];

/// Markdown worth showing in a project: rules at the top, `.claude/**`, `docs/**`, top-level README.
fn project_files(root: &Path, budget: &mut usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for name in ["CLAUDE.md", "CLAUDE.local.md", "AGENTS.md", "GEMINI.md", "README.md", ".cursorrules", ".github/copilot-instructions.md"] {
        let p = root.join(name);
        if p.is_file() && *budget > 0 {
            *budget -= 1;
            out.push(p);
        }
    }
    for sub in [".claude", "docs"] {
        walk_md(&root.join(sub), 0, budget, &mut out);
    }
    out
}

/// Markdown in an account's config folder: its CLAUDE.md / AGENTS.md, skills, commands, agents, plans and per-project memory.
fn account_files(dir: &Path, budget: &mut usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for name in ["CLAUDE.md", "AGENTS.md"] {
        let p = dir.join(name);
        if p.is_file() && *budget > 0 {
            *budget -= 1;
            out.push(p);
        }
    }
    for sub in ["skills", "commands", "agents", "plans", "prompts"] {
        walk_md(&dir.join(sub), 0, budget, &mut out);
    }
    if let Ok(rd) = std::fs::read_dir(dir.join("projects")) {
        let mut ds: Vec<_> = rd.flatten().collect();
        ds.sort_by_key(|e| e.file_name());
        for e in ds {
            walk_md(&e.path().join("memory"), 0, budget, &mut out);
        }
    }
    out
}

fn walk_md(dir: &Path, depth: usize, budget: &mut usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH || *budget == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        if *budget == 0 {
            return;
        }
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if !SKIP_DIRS.contains(&name.as_str()) && !(name.starts_with('.') && depth > 0) {
                walk_md(&p, depth + 1, budget, out);
            }
        } else if name.to_ascii_lowercase().ends_with(".md") {
            *budget -= 1;
            out.push(p);
        }
    }
}

fn read_capped(p: &Path) -> String {
    use std::io::Read;
    let mut bytes = Vec::new();
    if let Ok(f) = std::fs::File::open(p) {
        let _ = f.take(MAX_READ).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn default_config(agent: &str) -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    match agent {
        "claude" => Some(home.join(".claude")),
        "codex" => Some(home.join(".codex")),
        _ => None,
    }
}

fn agent_label(a: &str) -> String {
    match a {
        "claude" => "Claude Code".into(),
        "codex" => "Codex".into(),
        "copilot" => "Copilot".into(),
        "gemini" => "Gemini".into(),
        "terminal" => "Terminal".into(),
        "model" => "Models".into(),
        "web" => "Web".into(),
        o => o.to_string(),
    }
}

impl Core {
    /// The whole graph. Scans files, so call it off the UI thread.
    pub fn brain_graph(&self) -> BrainGraph {
        let (profiles, chats) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (db.profiles.clone(), db.chats.clone())
        };
        let running: HashSet<String> = chats.iter().filter(|c| self.sessions.is_running(&c.id) || self.structured.is_running(&c.id)).map(|c| c.id.clone()).collect();
        let home = dirs::home_dir().unwrap_or_default();

        let mut g = Graph::default();
        for p in &profiles {
            let agent = p.agent.to_string();
            g.node(BrainNode { id: format!("agent:{agent}"), kind: "agent".into(), label: agent_label(&agent), path: None, group: Some(agent.clone()), active: false, chat_id: None, at: 0 });
            g.node(BrainNode { id: format!("acct:{}", p.id), kind: "account".into(), label: format!("{} · {}", p.group, p.name), path: p.config_dir.clone(), group: Some(p.id.clone()), active: false, chat_id: None, at: p.created_at });
            g.edge(&format!("agent:{agent}"), &format!("acct:{}", p.id), "runs");
        }

        let mut roots: HashMap<String, String> = HashMap::new();
        let mut projects: Vec<String> = Vec::new();
        for c in chats.iter().filter(|c| !c.archived) {
            let active = running.contains(&c.id);
            g.node(BrainNode { id: format!("chat:{}", c.id), kind: "chat".into(), label: c.title.clone(), path: Some(c.cwd.clone()), group: Some(c.profile_id.clone()), active, chat_id: Some(c.id.clone()), at: c.last_active });
            g.edge(&format!("acct:{}", c.profile_id), &format!("chat:{}", c.id), "runs");
            if active {
                g.activate(&format!("acct:{}", c.profile_id));
                if let Some(p) = profiles.iter().find(|p| p.id == c.profile_id) {
                    g.activate(&format!("agent:{}", p.agent));
                }
            }
            if !c.cwd.starts_with('/') || Path::new(&c.cwd) == home {
                continue;
            }
            let proj = match c.origin.as_deref() {
                Some(o) => o.trim_end_matches('/').to_string(),
                None => roots
                    .entry(c.cwd.clone())
                    .or_insert_with(|| crate::checkpoints::repo_root(Path::new(&c.cwd)).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| c.cwd.trim_end_matches('/').to_string()))
                    .clone(),
            };
            let pid = format!("proj:{proj}");
            if !projects.contains(&proj) {
                projects.push(proj.clone());
                let label = Path::new(&proj).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| proj.clone());
                g.node(BrainNode { id: pid.clone(), kind: "project".into(), label, path: Some(proj.clone()), group: Some(proj.clone()), active: false, chat_id: None, at: 0 });
            }
            g.edge(&format!("chat:{}", c.id), &pid, "in");
            if active {
                g.activate(&pid);
            }
        }

        let mut budget = MAX_FILES;
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        for proj in &projects {
            for f in project_files(Path::new(proj), &mut budget) {
                files.push((f, format!("proj:{proj}")));
            }
        }
        let mut seen_cfg: HashSet<PathBuf> = HashSet::new();
        for p in &profiles {
            let Some(dir) = p.config_dir.as_ref().map(PathBuf::from).or_else(|| default_config(&p.agent.to_string())) else { continue };
            if !seen_cfg.insert(dir.clone()) {
                continue;
            }
            for f in account_files(&dir, &mut budget) {
                files.push((f, format!("acct:{}", p.id)));
            }
        }

        let by_encoded: HashMap<String, String> = projects.iter().map(|p| (encode_project(p), format!("proj:{p}"))).collect();
        let mut by_stem: HashMap<String, Vec<String>> = HashMap::new();
        let mut texts: Vec<(String, String)> = Vec::new();
        for (path, owner) in &files {
            let ps = path.to_string_lossy().to_string();
            let id = format!("file:{ps}");
            let kind = kind_of(path).to_string();
            let text = read_capped(path);
            let parent = path.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let fname = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let is_skill = fname.eq_ignore_ascii_case("SKILL.md");
            let label = if is_skill { parent.clone() } else { fname.clone() };
            g.node(BrainNode { id: id.clone(), kind: kind.clone(), label, path: Some(ps.clone()), group: Some(owner.clone()), active: false, chat_id: None, at: mtime(path) });
            g.edge(owner, &id, "has");
            if kind == "memory" {
                if let Some(enc) = path.parent().and_then(|m| m.parent()).and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()) {
                    if let Some(pid) = by_encoded.get(&enc) {
                        g.edge(pid, &id, "has");
                    }
                }
            }
            let key = if is_skill { parent.to_ascii_lowercase() } else { stem(&fname) };
            by_stem.entry(key).or_default().push(id.clone());
            if let Some(n) = front_name(&text) {
                by_stem.entry(n).or_default().push(id.clone());
            }
            texts.push((id, text));
        }
        for (id, text) in &texts {
            for t in link_targets(text) {
                if let Some(targets) = by_stem.get(&t) {
                    for to in targets.iter().take(3) {
                        if to != id {
                            g.edge(id, to, "links");
                        }
                    }
                }
            }
        }
        BrainGraph { nodes: g.nodes, edges: g.edges, truncated: budget == 0 }
    }

    /// The start of one file the Brain shows, for its side panel. Only Markdown inside a
    /// folder the Brain scans: a chat's project, or an account's config folder.
    /// What each live chat is doing right now: its project, the tool it's running
    /// (from the PreToolUse hook), and the files it has changed (git status).
    pub fn brain_activity(&self) -> Vec<Activity> {
        let mut running: HashSet<String> = self.sessions.running().into_iter().collect();
        running.extend(self.structured_running());
        let waiting: HashSet<String> = self.approvals().into_iter().map(|a| a.chat_id).collect();
        let chats: Vec<_> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.chats.iter().filter(|c| !c.archived).cloned().collect()
        };
        let mut out = Vec::new();
        for c in chats {
            let last = self.last_event_full(&c.id);
            // Only chats with a live process count; a dead one's last "working" event is stale.
            if !running.contains(&c.id) {
                continue;
            }
            let state = if waiting.contains(&c.id) {
                "waiting"
            } else if last.as_ref().map(|e| e.0.as_str()) == Some("working") {
                "working"
            } else {
                "idle"
            };
            let (tool, action, file) = std::fs::read_to_string(self.hooks.tool_for(&c.id))
                .ok()
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                .map(|v| {
                    let name = v["tool_name"].as_str().unwrap_or("").to_string();
                    let input = &v["tool_input"];
                    let file = input["file_path"].as_str().or(input["notebook_path"].as_str()).map(str::to_string);
                    let action = crate::replay::tool_summary(&name, input);
                    (name, action, file)
                })
                .unwrap_or_default();
            let stamp = last.as_ref().map(|e| e.2).unwrap_or(0);
            let changed = self.changed_cached(&c.id, stamp);
            out.push(Activity {
                chat_id: c.id.clone(),
                title: c.title.clone(),
                project: c.origin.clone().unwrap_or_else(|| c.cwd.clone()),
                cwd: c.cwd.clone(),
                state: state.into(),
                since: last.map(|e| e.2).unwrap_or(0),
                tool,
                action,
                file,
                changed,
            });
        }
        out
    }

    /// Changed files for a chat, cached for 8 s (or until its next event) so polling
    /// from the Brain and the phone doesn't spawn git over and over.
    fn changed_cached(&self, id: &str, stamp: u64) -> Vec<ChangedFile> {
        use std::sync::{Mutex, OnceLock};
        use std::time::{Duration, Instant};
        type Changed = HashMap<String, (Instant, u64, Vec<ChangedFile>)>;
        static CACHE: OnceLock<Mutex<Changed>> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some((at, st, v)) = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(id) {
            if *st == stamp && at.elapsed() < Duration::from_secs(8) {
                return v.clone();
            }
        }
        let v: Vec<ChangedFile> = self
            .chat_changes(id)
            .map(|ch| ch.files.into_iter().take(60).map(|f| ChangedFile { path: f.path, status: f.status, added: f.added, deleted: f.deleted }).collect())
            .unwrap_or_default();
        cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(id.to_string(), (Instant::now(), stamp, v.clone()));
        v
    }

    pub fn brain_file(&self, path: &str) -> Result<String, String> {
        let lower = path.to_ascii_lowercase();
        if !Path::new(path).is_absolute() || !(lower.ends_with(".md") || lower.ends_with(".cursorrules")) {
            return Err("Not a file the Brain shows.".into());
        }
        let (profiles, chats) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (db.profiles.clone(), db.chats.clone())
        };
        let mut roots: Vec<PathBuf> = profiles.iter().filter_map(|p| p.config_dir.as_ref().map(PathBuf::from).or_else(|| default_config(&p.agent.to_string()))).collect();
        let home = dirs::home_dir().unwrap_or_default();
        for c in chats.iter().filter(|c| !c.archived && c.cwd.starts_with('/') && Path::new(&c.cwd) != home) {
            roots.push(c.origin.as_deref().map(PathBuf::from).or_else(|| crate::checkpoints::repo_root(Path::new(&c.cwd))).unwrap_or_else(|| PathBuf::from(&c.cwd)));
        }
        // canonicalize resolves `..` and symlinks, so the prefix check can't be walked out of
        let real = std::fs::canonicalize(path).map_err(|_| "File not found.".to_string())?;
        if !roots.iter().filter_map(|r| std::fs::canonicalize(r).ok()).any(|r| real.starts_with(&r)) {
            return Err("Not a file the Brain shows.".into());
        }
        Ok(read_capped(&real).chars().take(6000).collect())
    }
}

#[derive(Default)]
struct Graph {
    nodes: Vec<BrainNode>,
    edges: Vec<BrainEdge>,
    ids: HashMap<String, usize>,
    pairs: HashSet<(String, String)>,
}
impl Graph {
    fn node(&mut self, n: BrainNode) {
        if !self.ids.contains_key(&n.id) {
            self.ids.insert(n.id.clone(), self.nodes.len());
            self.nodes.push(n);
        }
    }
    fn activate(&mut self, id: &str) {
        if let Some(&i) = self.ids.get(id) {
            self.nodes[i].active = true;
        }
    }
    fn edge(&mut self, a: &str, b: &str, kind: &str) {
        if a == b || !self.ids.contains_key(a) || !self.ids.contains_key(b) {
            return;
        }
        let key = if a < b { (a.to_string(), b.to_string()) } else { (b.to_string(), a.to_string()) };
        if self.pairs.insert(key) {
            self.edges.push(BrainEdge { a: a.into(), b: b.into(), kind: kind.into() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_found() {
        let t = "See [[corral-accounts]] and [[Sites|the sites]], plus [notes](docs/Notes.md) and [web](https://x.dev/a.md).";
        assert_eq!(link_targets(t), vec!["corral-accounts", "notes", "sites"]);
    }

    #[test]
    fn broken_wiki_link_does_not_hang() {
        assert_eq!(link_targets("[[bad\nlink]] then [[ok]]"), vec!["ok"]);
    }

    #[test]
    fn kinds_from_paths() {
        assert_eq!(kind_of(Path::new("/r/CLAUDE.md")), "rules");
        assert_eq!(kind_of(Path::new("/c/projects/-r/memory/x.md")), "memory");
        assert_eq!(kind_of(Path::new("/c/skills/deploy/SKILL.md")), "skill");
        assert_eq!(kind_of(Path::new("/r/.claude/commands/tests.md")), "command");
        assert_eq!(kind_of(Path::new("/r/.claude/agents/review.md")), "subagent");
        assert_eq!(kind_of(Path::new("/r/docs/lean.md")), "doc");
    }

    #[test]
    fn encodes_like_claude_code() {
        assert_eq!(encode_project("/Users/me/personal/corral"), "-Users-me-personal-corral");
        assert_eq!(encode_project("/Users/me/x.y/"), "-Users-me-x-y");
    }

    #[test]
    fn front_matter_name() {
        assert_eq!(front_name("---\nname: corral-sites\ndescription: x\n---\nbody").as_deref(), Some("corral-sites"));
        assert_eq!(front_name("no front matter"), None);
    }

    #[test]
    fn walks_a_project_and_skips_noise() {
        let d = std::env::temp_dir().join(format!("brain-{}", crate::new_id()));
        std::fs::create_dir_all(d.join(".claude/commands")).unwrap();
        std::fs::create_dir_all(d.join("docs/deep")).unwrap();
        std::fs::create_dir_all(d.join("node_modules/pkg")).unwrap();
        std::fs::write(d.join("CLAUDE.md"), "rules [[tests]]").unwrap();
        std::fs::write(d.join(".claude/commands/tests.md"), "run").unwrap();
        std::fs::write(d.join("docs/deep/a.md"), "a").unwrap();
        std::fs::write(d.join("node_modules/pkg/README.md"), "x").unwrap();
        let mut budget = 100;
        let mut got: Vec<String> = project_files(&d, &mut budget).iter().map(|p| p.strip_prefix(&d).unwrap().to_string_lossy().to_string()).collect();
        got.sort();
        assert_eq!(got, vec![".claude/commands/tests.md", "CLAUDE.md", "docs/deep/a.md"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
