//! Custom / commands: your own prompts and Corral actions under `/` in the ⌘K
//! palette, optionally written out as real Claude Code commands
//! (`<CLAUDE_CONFIG_DIR>/commands/<name>.md`) for every Claude account.
//!
//! Sync only ever writes files Corral created. A manifest (in Corral's data folder,
//! per account) records what Corral wrote; a file that exists but isn't in it, or
//! that you edited since, is never touched.
use crate::{safe_id, store, Core};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Corral's own palette commands (src/slash.ts); user commands can't take these names.
pub const BUILTIN: [&str; 15] = ["queue", "keepgoing", "until", "review", "reviewall", "continueall", "board", "inbox", "report", "replay", "lean", "compact", "move", "schedule", "template"];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct UserCommand {
    pub id: String,
    /// Without the slash: lowercase letters, digits, - and _.
    pub name: String,
    pub description: String,
    /// Prompt template: {selection} {branch} {folder} and $ARGUMENTS.
    pub prompt: Option<String>,
    /// Or a Corral action: one of BUILTIN, with optional args after a space.
    pub action: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Commands {
    pub list: Vec<UserCommand>,
    /// Write prompt commands into each Claude account's commands folder.
    pub sync: bool,
    /// Starter set added once.
    pub seeded: bool,
}

pub struct Ctx<'a> {
    pub selection: &'a str,
    pub branch: &'a str,
    pub folder: &'a str,
}

/// Fills a prompt template. `$ARGUMENTS` takes the args; without it, args go at the end.
pub fn expand(template: &str, ctx: &Ctx, args: &str) -> String {
    let args = args.trim();
    let mut s = template.replace("{selection}", ctx.selection).replace("{branch}", ctx.branch).replace("{folder}", ctx.folder);
    if s.contains("$ARGUMENTS") {
        s = s.replace("$ARGUMENTS", args);
    } else if !args.is_empty() {
        s = format!("{}\n\n{args}", s.trim_end());
    }
    s.trim().to_string()
}

pub fn valid_name(n: &str) -> Result<(), String> {
    if n.is_empty() || n.len() > 40 || !n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') || n.starts_with('-') {
        return Err("Name: lowercase letters, digits, - and _ (up to 40).".into());
    }
    if BUILTIN.contains(&n) {
        return Err(format!("/{n} is one of Corral's own commands."));
    }
    Ok(())
}

pub fn starters() -> Vec<UserCommand> {
    let c = |name: &str, description: &str, prompt: &str| UserCommand { id: format!("starter-{name}"), name: name.into(), description: description.into(), prompt: Some(prompt.into()), action: None };
    vec![
        c("tests", "Run the tests and fix what fails", "Run this project's test suite. For each failure, find the cause and fix the code (not the test, unless the test is wrong). Re-run until everything passes, then summarise what you changed in a few lines. $ARGUMENTS"),
        c("tidy", "Lean review of the current diff", "Review `git diff` on branch {branch} for bugs, dead code and needless complexity. Report only real problems, at most 8, one line each with file:line. Don't rewrite anything yet. $ARGUMENTS"),
        c("explain", "Explain code in plain words", "Explain this briefly: what it does, why, and anything surprising. Keep it under 15 lines.\n\n{selection}\n\n$ARGUMENTS"),
        c("commit", "Commit the current changes", "Look at `git status` and `git diff`, then make one commit with a short, specific message in this repo's style. Don't push. $ARGUMENTS"),
        c("pr", "Open a pull request for this branch", "Push branch {branch} and open a pull request with `gh pr create`: a clear title and a short description of what changed and how it was tested. $ARGUMENTS"),
    ]
}

/// A Claude Code command file for a prompt command. Corral-only placeholders become
/// things Claude Code understands.
pub fn to_claude_md(c: &UserCommand) -> Option<String> {
    let p = c.prompt.as_ref()?;
    let body = p.replace("{selection}", "$ARGUMENTS").replace("{branch}", "the current git branch").replace("{folder}", "the current folder");
    // Claude Code appends nothing itself; keep a single $ARGUMENTS.
    let body = if body.contains("$ARGUMENTS") { body } else { format!("{body}\n\n$ARGUMENTS") };
    let desc = c.description.replace('\n', " ");
    Some(format!("---\ndescription: {desc}\n---\n<!-- Written by Corral. Edit it in Corral → Settings → Commands; if you edit it here, Corral stops updating it. -->\n{body}\n"))
}

/// File name → the exact content Corral wrote.
pub type Manifest = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub written: Vec<String>,
    pub removed: Vec<String>,
    /// Not touched: a file of yours, or one you edited.
    pub skipped: Vec<String>,
}

/// Brings `dir` (a `commands` folder) in line with `cmds`, touching only files in the
/// manifest whose content is still what Corral wrote, or files that don't exist yet.
pub fn sync_dir(dir: &Path, manifest: &Manifest, cmds: &[UserCommand]) -> Result<(Manifest, SyncReport), String> {
    let mut want: BTreeMap<String, String> = BTreeMap::new();
    for c in cmds {
        if valid_name(&c.name).is_ok() {
            if let Some(md) = to_claude_md(c) {
                want.insert(format!("{}.md", c.name), md);
            }
        }
    }
    let mut out = Manifest::new();
    let mut rep = SyncReport::default();
    let ours = |f: &str, p: &Path| -> bool {
        match (manifest.get(f), std::fs::read_to_string(p)) {
            (Some(m), Ok(cur)) => *m == cur,
            (Some(_), Err(_)) => true, // gone: ours to write again
            (None, Ok(_)) => false,    // the user's own file
            (None, Err(_)) => true,
        }
    };
    if !want.is_empty() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    for (f, md) in &want {
        let p = dir.join(f);
        if p.is_symlink() || !ours(f, &p) {
            rep.skipped.push(f.clone());
            continue;
        }
        if std::fs::read_to_string(&p).ok().as_deref() != Some(md.as_str()) {
            std::fs::write(&p, md).map_err(|e| e.to_string())?;
            rep.written.push(f.clone());
        }
        out.insert(f.clone(), md.clone());
    }
    for f in manifest.keys().filter(|f| !want.contains_key(*f)) {
        let p = dir.join(f);
        if !p.exists() {
            continue;
        }
        if !p.is_symlink() && ours(f, &p) {
            std::fs::remove_file(&p).map_err(|e| e.to_string())?;
            rep.removed.push(f.clone());
        } else {
            rep.skipped.push(f.clone());
        }
    }
    Ok((out, rep))
}

impl Core {
    pub fn commands(&self) -> Commands {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !db.commands.seeded {
            db.commands.seeded = true;
            for s in starters() {
                if !db.commands.list.iter().any(|c| c.name == s.name) {
                    db.commands.list.push(s);
                }
            }
            let _ = self.store.save(&db);
        }
        db.commands.clone()
    }

    pub fn command_save(&self, mut c: UserCommand) -> Result<Commands, String> {
        c.name = c.name.trim().trim_start_matches('/').to_ascii_lowercase();
        valid_name(&c.name)?;
        match (c.prompt.as_deref().map(str::trim).filter(|p| !p.is_empty()), c.action.as_deref().map(str::trim).filter(|a| !a.is_empty())) {
            (Some(_), None) => c.action = None,
            (None, Some(a)) => {
                let head = a.trim_start_matches('/').split_whitespace().next().unwrap_or("");
                if !BUILTIN.contains(&head) {
                    return Err(format!("Unknown action /{head}."));
                }
                c.prompt = None;
            }
            _ => return Err("Give it either a prompt or a Corral action.".into()),
        }
        if c.id.is_empty() {
            c.id = crate::new_id();
        }
        {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if db.commands.list.iter().any(|o| o.name == c.name && o.id != c.id) {
                return Err(format!("/{} already exists.", c.name));
            }
            match db.commands.list.iter_mut().find(|o| o.id == c.id) {
                Some(o) => *o = c,
                None => db.commands.list.push(c),
            }
            self.store.save(&db)?;
        }
        self.sync_if_on();
        Ok(self.commands())
    }

    pub fn command_delete(&self, id: &str) -> Result<Commands, String> {
        {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.commands.list.retain(|c| c.id != id);
            self.store.save(&db)?;
        }
        self.sync_if_on();
        Ok(self.commands())
    }

    /// Fills a user command for a chat. Errors for action commands.
    pub fn command_expand(&self, chat_id: &str, name: &str, args: &str, selection: &str) -> Result<String, String> {
        safe_id(chat_id)?;
        let c = self.commands().list.into_iter().find(|c| c.name == name).ok_or(format!("No /{name}."))?;
        let tpl = c.prompt.ok_or("That command is a Corral action.")?;
        let (folder, branch) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let ch = db.chats.iter().find(|x| x.id == chat_id).ok_or("Chat not found.")?;
            (ch.cwd.clone(), ch.branch.clone())
        };
        let branch = branch.or_else(|| {
            let o = std::process::Command::new("git").args(["-C", &folder, "branch", "--show-current"]).stderr(std::process::Stdio::null()).output().ok()?;
            Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty())
        });
        Ok(expand(&tpl, &Ctx { selection, branch: branch.as_deref().unwrap_or("the current branch"), folder: &folder }, args))
    }

    /// Turn sync on or off. Off removes the files Corral wrote (if unchanged).
    pub fn set_command_sync(&self, on: bool) -> Result<Vec<(String, SyncReport)>, String> {
        {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.commands.sync = on;
            self.store.save(&db)?;
        }
        self.sync_commands(if on { None } else { Some(&[]) })
    }

    fn sync_if_on(&self) {
        if self.commands().sync {
            let _ = self.sync_commands(None);
        }
    }

    /// Writes (or with `Some(&[])`, removes) Corral's command files for every Claude account.
    /// The default login (`~/.claude`) is only touched with sync turned on.
    pub fn sync_commands(&self, only: Option<&[UserCommand]>) -> Result<Vec<(String, SyncReport)>, String> {
        let (profiles, list, on) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (db.profiles.iter().filter(|p| p.agent == "claude").cloned().collect::<Vec<_>>(), db.commands.list.clone(), db.commands.sync)
        };
        let cmds: Vec<UserCommand> = match only {
            Some(o) => o.to_vec(),
            None if on => list,
            None => return Ok(vec![]),
        };
        let mdir = self.data_dir.join("command-sync");
        let mut out = Vec::new();
        for p in profiles {
            let pid = safe_id(&p.id)?.to_string();
            let mpath = mdir.join(format!("{pid}.json"));
            let manifest: Manifest = std::fs::read_to_string(&mpath).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
            if cmds.is_empty() && manifest.is_empty() {
                continue;
            }
            let root = match &p.config_dir {
                Some(d) => PathBuf::from(d),
                None if on => dirs::home_dir().ok_or("No home folder.")?.join(".claude"),
                None => {
                    // Sync is off: only clean up what Corral wrote earlier.
                    if manifest.is_empty() {
                        continue;
                    }
                    dirs::home_dir().ok_or("No home folder.")?.join(".claude")
                }
            };
            let (m, rep) = sync_dir(&root.join("commands"), &manifest, &cmds)?;
            std::fs::create_dir_all(&mdir).map_err(|e| e.to_string())?;
            store::write_private(&mpath, &serde_json::to_string_pretty(&m).unwrap_or_default())?;
            out.push((p.name.clone(), rep));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(name: &str, prompt: &str) -> UserCommand {
        UserCommand { id: name.into(), name: name.into(), description: format!("{name} it"), prompt: Some(prompt.into()), action: None }
    }

    #[test]
    fn expands_templates() {
        let ctx = Ctx { selection: "fn a() {}", branch: "feat/x", folder: "/r" };
        assert_eq!(expand("Explain {selection} on {branch} in {folder}", &ctx, ""), "Explain fn a() {} on feat/x in /r");
        assert_eq!(expand("Fix $ARGUMENTS now", &ctx, " the login bug "), "Fix the login bug now");
        assert_eq!(expand("Fix it", &ctx, "fast"), "Fix it\n\nfast");
        assert_eq!(expand("Fix it $ARGUMENTS", &ctx, ""), "Fix it");
    }

    #[test]
    fn names() {
        assert!(valid_name("tests").is_ok());
        assert!(valid_name("my-cmd_2").is_ok());
        assert!(valid_name("Bad").is_err());
        assert!(valid_name("../x").is_err());
        assert!(valid_name("queue").is_err(), "built-in");
        assert!(starters().iter().all(|c| valid_name(&c.name).is_ok()));
    }

    #[test]
    fn sync_never_overwrites_user_files() {
        let dir = std::env::temp_dir().join(format!("corral-cmdsync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // The user's own command, same name as one of ours.
        std::fs::write(dir.join("tests.md"), "mine").unwrap();
        let cmds = vec![cmd("tests", "run tests"), cmd("tidy", "tidy up")];
        let (m, rep) = sync_dir(&dir, &Manifest::new(), &cmds).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("tests.md")).unwrap(), "mine", "user file untouched");
        assert_eq!(rep.skipped, vec!["tests.md"]);
        assert_eq!(rep.written, vec!["tidy.md"]);
        assert!(m.contains_key("tidy.md") && !m.contains_key("tests.md"));
        assert!(std::fs::read_to_string(dir.join("tidy.md")).unwrap().contains("tidy up"));

        // Ours, updated: rewritten.
        let (m, rep) = sync_dir(&dir, &m, &[cmd("tests", "run tests"), cmd("tidy", "tidy more")]).unwrap();
        assert_eq!(rep.written, vec!["tidy.md"]);
        // The user edits ours: Corral leaves it alone from then on.
        std::fs::write(dir.join("tidy.md"), "edited by me").unwrap();
        let (m2, rep) = sync_dir(&dir, &m, &[cmd("tidy", "tidy again")]).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("tidy.md")).unwrap(), "edited by me");
        assert!(rep.skipped.contains(&"tidy.md".to_string()));
        assert!(!m2.contains_key("tidy.md"));

        // Removal: only unchanged files of ours go.
        let (m3, _) = sync_dir(&dir, &Manifest::new(), &[cmd("explain", "explain")]).unwrap();
        let (_, rep) = sync_dir(&dir, &m3, &[]).unwrap();
        assert_eq!(rep.removed, vec!["explain.md"]);
        assert!(!dir.join("explain.md").exists());
        assert!(dir.join("tests.md").exists() && dir.join("tidy.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_md_form() {
        let md = to_claude_md(&cmd("explain", "Explain {selection} on {branch}")).unwrap();
        assert!(md.starts_with("---\ndescription: explain it\n---\n"));
        assert!(md.contains("Explain $ARGUMENTS on the current git branch"));
        let action = UserCommand { action: Some("board".into()), prompt: None, ..cmd("b", "") };
        assert!(to_claude_md(&action).is_none(), "actions stay in Corral");
    }
}
