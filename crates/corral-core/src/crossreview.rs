//! Cross-agent second opinion: the other agent reviews this chat's diff (Codex
//! checks Claude's work and Claude checks Codex's). Chosen per chat; stored in
//! `cross_review.json` in Corral's data folder so the chat model stays untouched.
use crate::{env, safe_id, store, Core, Profile};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// Who reviews a chat's turns.
pub const SAME: &str = "same";
pub const OTHER: &str = "other";

/// The agent that reviews work done by `agent`, if there is one.
pub fn other_agent(agent: &str) -> Option<&'static str> {
    match agent {
        "claude" => Some("codex"),
        "codex" => Some("claude"),
        _ => None,
    }
}

/// The command that reviews a diff, and the text to write on its stdin.
/// Claude gets the ask as `-p` and the diff on stdin; `codex exec -` reads both
/// from stdin. Both run read-only: Codex in its read-only sandbox, Claude in
/// print mode with no tools and none of the project's hooks or MCP servers.
pub fn reviewer(prof: &Profile, model: &str, ask: &str, diff: String) -> Result<(Command, String), String> {
    let (bin, args, stdin): (&str, Vec<String>, String) = match prof.agent.as_str() {
        "claude" => ("claude", vec!["-p".into(), ask.into(), "--model".into(), model.into(), "--output-format".into(), "text".into(), "--no-session-persistence".into(), "--safe-mode".into(), "--strict-mcp-config".into(), "--tools".into(), "".into()], diff),
        "codex" => ("codex", vec!["exec".into(), "--skip-git-repo-check".into(), "--sandbox".into(), "read-only".into(), "--color".into(), "never".into(), "-".into()], format!("{ask}\n\n{diff}")),
        _ => return Err("The second-opinion account must be a Claude or Codex account.".into()),
    };
    let program = env::which(bin).ok_or(format!("{bin} isn't installed."))?;
    let cfg = prof.config_dir.as_ref().map(std::path::PathBuf::from);
    let mut cmd = Command::new(program);
    cmd.args(args).env_clear().envs(env::agent_env(&prof.agent, cfg.as_deref()));
    Ok((cmd, stdin))
}

/// Label for notes: the model for Claude, "codex" for Codex.
pub fn label(prof: &Profile, model: &str) -> String {
    if prof.agent == "codex" {
        "codex".into()
    } else {
        model.into()
    }
}

fn path(dir: &Path) -> std::path::PathBuf {
    dir.join("cross_review.json")
}

fn load(dir: &Path) -> BTreeMap<String, String> {
    crate::store::read_json(&path(dir))
}

impl Core {
    /// This chat's reviewer choice: "same" (the global second opinion) or "other".
    pub fn cross_review(&self, chat_id: &str) -> String {
        load(&self.data_dir).get(chat_id).cloned().unwrap_or_else(|| SAME.into())
    }

    pub fn set_cross_review(&self, chat_id: &str, who: &str) -> Result<String, String> {
        safe_id(chat_id)?;
        if who != SAME && who != OTHER {
            return Err("Pick same or other.".into());
        }
        let mut m = load(&self.data_dir);
        if who == SAME {
            m.remove(chat_id);
        } else {
            let (_, prof) = self.auto_chat(chat_id).ok_or("Chat not found.")?;
            let other = other_agent(&prof.agent).ok_or("Cross review works in Claude and Codex chats.")?;
            self.reviewer_for(other).ok_or(format!("Add a {other} account first."))?;
            m.insert(chat_id.into(), who.into());
        }
        store::write_private(&path(&self.data_dir), &serde_json::to_string(&m).unwrap_or_default())?;
        Ok(who.into())
    }

    /// The first account of `agent` (the cross reviewer).
    fn reviewer_for(&self, agent: &str) -> Option<Profile> {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().find(|p| p.agent == agent).cloned()
    }

    /// The other agent's account when this chat asked for a cross review.
    pub(crate) fn cross_reviewer(&self, chat_id: &str, prof: &Profile) -> Option<Profile> {
        if self.cross_review(chat_id) != OTHER {
            return None;
        }
        self.reviewer_for(other_agent(&prof.agent)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewProfile;

    fn acct(core: &Core, name: &str, agent: &str) -> Profile {
        core.add_profile(NewProfile { name: name.into(), group: "".into(), agent: agent.into(), color: "#fff".into(), isolated: false, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None }).unwrap()
    }

    #[test]
    fn pairs_agents_and_builds_read_only_commands() {
        assert_eq!(other_agent("claude"), Some("codex"));
        assert_eq!(other_agent("codex"), Some("claude"));
        assert_eq!(other_agent("shell"), None);
        let base = std::env::temp_dir().join(format!("corral-cross-{}", std::process::id()));
        let core = Core::open(base.clone()).unwrap();
        let cx = acct(&core, "Cx", "codex");
        let cl = acct(&core, "Cl", "claude");
        assert_eq!(label(&cx, "sonnet"), "codex");
        assert_eq!(label(&cl, "sonnet"), "sonnet");
        // Only when the binary is installed; either way never anything but read-only.
        if let Ok((cmd, stdin)) = reviewer(&cx, "sonnet", "ASK", "DIFF".into()) {
            let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into()).collect();
            assert!(args.windows(2).any(|w| w == ["--sandbox", "read-only"]));
            assert!(stdin.starts_with("ASK") && stdin.ends_with("DIFF"));
        }
        let sh = acct(&core, "Sh", "shell");
        assert!(reviewer(&sh, "x", "a", "d".into()).is_err());

        let dir = std::env::temp_dir().join(format!("corral-cross-dir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let chat = core.create_chat(&cl.id, &dir.to_string_lossy(), false, None).unwrap();
        assert_eq!(core.cross_review(&chat.id), SAME);
        core.set_cross_review(&chat.id, OTHER).unwrap();
        assert_eq!(core.cross_reviewer(&chat.id, &cl).map(|p| p.agent), Some(cx.agent.clone()));
        core.set_cross_review(&chat.id, SAME).unwrap();
        assert!(core.cross_reviewer(&chat.id, &cl).is_none());
        assert!(core.set_cross_review(&chat.id, "bogus").is_err());
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
