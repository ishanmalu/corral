//! Pages your agents make: Claude's published artifacts (replay.rs), and page files any agent,
//! Codex included, writes into a project. Also which model a chat is on, to name in the window.
use crate::replay::Artifact;
use crate::{Chat, Core, Profile};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const SKIP: [&str; 12] = ["node_modules", "dist", "build", "target", "out", "vendor", "coverage", "venv", "__pycache__", "Pods", "DerivedData", "Library"];
const MAX_LOOKS: usize = 4000;
const MAX_PAGES: usize = 40;

/// Page files under `root` changed since `since` (ms), as (path, changed). A few folders deep, and
/// it gives up on huge ones.
fn page_files(root: &Path, since: u64) -> Vec<(PathBuf, u64)> {
    let mut out = vec![];
    let mut dirs = std::collections::VecDeque::from([(root.to_path_buf(), 0)]);
    let mut looks = 0;
    while let Some((dir, depth)) = dirs.pop_front() {
        // The entry of a web project shows nothing by itself.
        let project = dir.join("package.json").is_file();
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            looks += 1;
            if looks > MAX_LOOKS {
                return out;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(kind) = e.file_type() else { continue };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if depth < 3 && !SKIP.contains(&name.as_str()) {
                    dirs.push_back((e.path(), depth + 1));
                }
            } else if name.to_lowercase().ends_with(".html") && !(project && name == "index.html") {
                let at = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
                if at >= since {
                    out.push((e.path(), at));
                }
            }
        }
    }
    out
}

/// A page or an SVG picture that is really there.
pub(crate) fn is_page(p: &Path) -> bool {
    p.is_absolute() && p.is_file() && p.extension().is_some_and(|x| ["html", "htm", "svg"].iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// The page's own title, else its file name.
fn title(p: &Path) -> String {
    use std::io::Read;
    let mut b = vec![];
    if let Ok(f) = std::fs::File::open(p) {
        let _ = f.take(8192).read_to_end(&mut b);
    }
    let s = String::from_utf8_lossy(&b);
    // Lowercasing only ASCII keeps every position the same.
    let low = s.to_ascii_lowercase();
    let own = low.find("<title>").and_then(|i| low[i..].find("</title>").map(|j| s[i + 7..i + j].split_whitespace().collect::<Vec<_>>().join(" ")));
    own.filter(|t| !t.is_empty() && t.chars().count() <= 120).unwrap_or_else(|| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

/// "claude-opus-5-6" → "Opus 5.6"; names of other makers stay as they are.
pub fn model_name(id: &str) -> String {
    let id = id.split('[').next().unwrap_or(id);
    let Some(rest) = id.strip_prefix("claude-") else { return id.rsplit('/').next().unwrap_or(id).to_string() };
    let (mut words, mut nums) = (vec![], vec![]);
    for p in rest.split('-') {
        match p.parse::<u32>() {
            Ok(n) if n < 1000 => nums.push(n.to_string()),
            Ok(_) => {} // a date
            Err(_) => words.push(p[..1].to_uppercase() + &p[1..]),
        }
    }
    format!("{} {}", words.join(" "), nums.join(".")).trim().to_string()
}

/// The model Codex last used in `cwd`, from the end of one of its session logs.
fn codex_model(log: &str, cwd: &str) -> Option<String> {
    log.lines().rev().filter(|l| l.contains("\"turn_context\"")).find_map(|l| {
        let v: serde_json::Value = serde_json::from_str(l).ok()?;
        let p = &v["payload"];
        (v["type"] == "turn_context" && p["cwd"] == cwd).then(|| p["model"].as_str().map(String::from))?
    })
}

/// This account's newest Codex logs, newest first. Its folders are named by date.
fn codex_logs(sessions: &Path) -> Vec<PathBuf> {
    let mut level = vec![sessions.to_path_buf()];
    for _ in 0..3 {
        let mut next: Vec<PathBuf> = level.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
        next.sort_by(|a, b| b.cmp(a));
        next.truncate(4);
        level = next;
    }
    let mut files: Vec<PathBuf> = level.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")).collect();
    files.sort_by_key(|p| std::cmp::Reverse(std::fs::metadata(p).and_then(|m| m.modified()).ok()));
    files.truncate(8);
    files
}

impl Core {
    /// The model a chat is on, as you'd say it. None when its agent doesn't tell.
    pub fn chat_model_name(&self, id: &str) -> Option<String> {
        let (chat, prof) = self.auto_chat(id)?;
        self.model_of(&chat, &prof)
    }

    fn model_of(&self, chat: &Chat, prof: &Profile) -> Option<String> {
        let found = match prof.agent.as_str() {
            // What its last answer really came from, before what was picked.
            "claude" => self.claude_log(chat, prof).and_then(|p| crate::approvals::context_from_log(&p)).map(|c| c.model).filter(|m| !m.is_empty()),
            "codex" => {
                let home = prof.config_dir.as_ref().map(PathBuf::from).or_else(|| Some(dirs::home_dir()?.join(".codex")))?;
                codex_logs(&home.join("sessions")).iter().find_map(|p| codex_model(&crate::replay::tail(p, 512 * 1024)?, &chat.cwd))
            }
            _ => None,
        };
        found.or_else(|| chat.agent_model.clone()).or_else(|| chat.model.clone()).map(|m| model_name(&m))
    }

    pub(crate) fn claude_log(&self, chat: &Chat, prof: &Profile) -> Option<PathBuf> {
        let own = self.data_dir.join("structured").join(format!("{}.jsonl", chat.id));
        if own.is_file() { Some(own) } else { chat.agent_session.as_deref().and_then(|s| crate::replay::find_log(prof, s)) }
    }

    /// Published artifacts and page files from your open chats.
    pub fn pages(&self) -> Vec<Artifact> {
        let mut out = self.artifacts();
        let kept = self.kept();
        for a in &mut out {
            a.model = self.chat_model_name(&a.chat_id);
            if let Some(k) = kept.iter().find(|k| k.url == a.url) {
                (a.kept, a.screens, a.live, a.title) = (Some(k.key.clone()), k.boards.len(), k.live, k.title.clone());
            }
        }
        let chats: Vec<(Chat, Profile)> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let by = |id: &str| db.profiles.iter().find(|p| p.id == id && !matches!(p.agent.as_str(), "shell" | "ssh" | "web" | "chat")).cloned();
            db.chats.iter().filter(|c| !c.archived).filter_map(|c| Some((c.clone(), by(&c.profile_id)?))).collect()
        };
        let home = dirs::home_dir().unwrap_or_default();
        let mut folders: Vec<&str> = chats.iter().map(|(c, _)| c.cwd.as_str()).collect();
        folders.sort_unstable();
        folders.dedup();
        let mut found = vec![];
        for f in folders {
            let dir = Path::new(f);
            // Your whole home folder is too much to look through, and macOS would ask you about it.
            if home.starts_with(dir) {
                continue;
            }
            let here: Vec<&(Chat, Profile)> = chats.iter().filter(|(c, _)| c.cwd == f).collect();
            let since = here.iter().map(|(c, _)| c.created_at).min().unwrap_or(0);
            for (path, at) in page_files(dir, since) {
                let could: Vec<_> = here.iter().filter(|(c, _)| c.created_at <= at).collect();
                let Some((c, p)) = could.iter().max_by_key(|(c, _)| c.last_active).copied() else { continue };
                // Several chats share this folder: which one wrote it can't be told, so don't guess.
                let sure = could.len() == 1;
                let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                found.push((at, Artifact {
                    url: path.to_string_lossy().into_owned(),
                    title: title(&path),
                    chat_id: c.id.clone(),
                    profile_id: if sure { p.id.clone() } else { String::new() },
                    chat: if sure { c.title.clone() } else { folder },
                    model: if sure { self.model_of(c, p) } else { None },
                    file: true,
                    source: None,
                    kept: None,
                    screens: 0,
                    live: false,
                }));
            }
        }
        found.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        found.dedup_by(|a, b| a.1.url == b.1.url);
        // The file behind a published artifact is that artifact, not one more.
        let behind = self.published_from();
        found.retain(|(_, f)| !behind.contains(&f.url) && !out.iter().any(|a| a.source.as_ref() == Some(&f.url)));
        out.extend(found.into_iter().take(MAX_PAGES).map(|(_, a)| a));
        out
    }

    /// A page file a chat named: (its full path, its title, account and model of the chat).
    pub fn page_file(&self, chat_id: &str, path: &str) -> Result<(PathBuf, String, Vec<String>), String> {
        let (chat, prof) = self.auto_chat(chat_id).ok_or("Chat not found.")?;
        if prof.agent == "ssh" {
            return Err("That file is on the other computer.".into());
        }
        let p = match path.strip_prefix("~/") {
            Some(rest) => dirs::home_dir().ok_or("No home folder")?.join(rest),
            None => Path::new(&chat.cwd).join(path),
        };
        let full = p.canonicalize().map_err(|_| format!("{path} isn't there"))?;
        if !is_page(&full) {
            return Err("Only pages and SVG pictures open here.".into());
        }
        let name = if full.extension().is_some_and(|x| x.eq_ignore_ascii_case("svg")) { full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() } else { title(&full) };
        let by = std::iter::once(prof.name.clone()).chain(self.model_of(&chat, &prof)).collect();
        Ok((full, name, by))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_models() {
        for (id, name) in [("claude-opus-5-6", "Opus 5.6"), ("claude-opus-5-6[1m]", "Opus 5.6"), ("claude-haiku-4-5-20251001", "Haiku 4.5"), ("claude-3-5-sonnet-20241022", "Sonnet 3.5"), ("gpt-5-codex", "gpt-5-codex"), ("openai/gpt-5", "gpt-5")] {
            assert_eq!(model_name(id), name);
        }
    }

    #[test]
    fn codex_model_is_the_one_of_this_folder() {
        let log = r#"{"type":"turn_context","payload":{"cwd":"/a","model":"gpt-old"}}
{"type":"turn_context","payload":{"cwd":"/a","model":"gpt-new"}}
{"type":"turn_context","payload":{"cwd":"/b","model":"gpt-b"}}
{"type":"response_item","payload":{"text":"\"turn_context\""}}"#;
        assert_eq!(codex_model(log, "/a").as_deref(), Some("gpt-new"));
        assert_eq!(codex_model(log, "/b").as_deref(), Some("gpt-b"));
        assert_eq!(codex_model(log, "/c"), None);
    }

    #[test]
    fn finds_pages_an_agent_made() {
        let d = std::env::temp_dir().canonicalize().unwrap().join(format!("corral-pages-{}", crate::new_id()));
        let work = d.join("work");
        std::fs::create_dir_all(work.join("docs")).unwrap();
        std::fs::create_dir_all(work.join("node_modules/x")).unwrap();
        for (f, t) in [("docs/plan.html", "<!doctype html><TITLE>Launch\n plan é</TITLE>"), ("raw.html", "<p>hi"), ("index.html", "<title>App</title>"), ("package.json", "{}"), ("node_modules/x/a.html", ""), (".hidden.html", "")] {
            std::fs::write(work.join(f), t).unwrap();
        }
        let core = Core::open(d.join("data")).unwrap();
        let codex = {
            let mut db = core.db.lock().unwrap();
            let mut p = db.profiles[0].clone();
            (p.id, p.name, p.agent, p.config_dir) = ("cx".into(), "Codex".into(), "codex".into(), Some(d.join("codex").to_string_lossy().into_owned()));
            db.profiles.push(p);
            "cx"
        };
        let day = d.join("codex/sessions/2026/12/25");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(day.join("rollout.jsonl"), format!("{}\n", serde_json::json!({ "type": "turn_context", "payload": { "cwd": work, "model": "gpt-5-codex" } }))).unwrap();
        let c = core.create_chat(codex, work.to_str().unwrap(), false, None).unwrap();
        core.db.lock().unwrap().chats[0].created_at = 1;
        let mut got: Vec<_> = core.pages().into_iter().map(|a| (a.title, a.chat, a.model, a.file)).collect();
        got.sort();
        let m = Some("gpt-5-codex".to_string());
        assert_eq!(got, vec![("Launch plan é".to_string(), c.title.clone(), m.clone(), true), ("raw.html".to_string(), c.title.clone(), m, true)]);
        let (p, t, by) = core.page_file(&c.id, "docs/plan.html").unwrap();
        assert_eq!((p, t.as_str(), by.join(" · ").as_str()), (work.join("docs/plan.html"), "Launch plan é", "Codex · gpt-5-codex"));
        assert!(core.page_file(&c.id, "package.json").is_err());
        assert!(core.page_file(&c.id, "gone.html").is_err());
        // A second chat in the same folder: no guessing whose page it is.
        core.create_chat(codex, work.to_str().unwrap(), false, None).unwrap();
        core.db.lock().unwrap().chats.iter_mut().for_each(|c| c.created_at = 1);
        assert!(core.pages().iter().all(|a| a.model.is_none() && a.profile_id.is_empty() && a.chat == "work"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
