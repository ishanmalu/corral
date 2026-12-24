//! Process environment for agents: a login-shell PATH (GUI apps get a bare one),
//! and a scrubbed env so no API keys or tokens leak from one place into an agent.
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

static PATH: OnceLock<String> = OnceLock::new();
const MARK: &str = "__CORRAL__";

pub fn warm() {
    std::thread::spawn(|| {
        let _ = login_path();
    });
}

pub fn login_path() -> &'static str {
    PATH.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            let script = format!("printf '{MARK}%s{MARK}' \"$PATH\"");
            let out = Command::new(&shell)
                .args(["-ilc", &script])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            let _ = tx.send(out.ok().and_then(|o| parse(&String::from_utf8_lossy(&o.stdout))));
        });
        let found = rx.recv_timeout(Duration::from_secs(6)).ok().flatten();
        let base = found.unwrap_or_else(|| std::env::var("PATH").unwrap_or_default());
        let mut parts: Vec<String> =
            base.split(':').filter(|s| !s.is_empty()).map(String::from).collect();
        let mut extra: Vec<String> = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        if let Some(h) = dirs::home_dir() {
            for e in [".local/bin", ".cargo/bin", ".bun/bin", ".claude/local"] {
                extra.push(h.join(e).to_string_lossy().into_owned());
            }
        }
        for e in extra {
            if !parts.contains(&e) {
                parts.push(e);
            }
        }
        parts.join(":")
    })
}

fn parse(s: &str) -> Option<String> {
    let a = s.find(MARK)? + MARK.len();
    let b = s[a..].find(MARK)?;
    Some(s[a..a + b].to_string())
}

/// Tests point agent lookups at a folder of fake agents.
#[cfg(test)]
pub static TEST_BIN: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
/// Held by tests that set TEST_BIN, so they don't swap each other's fakes.
#[cfg(test)]
pub static TEST_BIN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn which(bin: &str) -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(p) = TEST_BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().map(|d| d.join(bin)).filter(|p| p.is_file()) {
        return Some(p);
    }
    login_path().split(':').map(|d| Path::new(d).join(bin)).find(|p| {
        p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    })
}

/// A tool such as git or gh, run with your terminal's PATH. Opened from the Dock, Corral's own PATH
/// is bare: Homebrew's gh isn't found, and git hooks can't find node.
pub fn tool(bin: &str) -> Command {
    let mut c = Command::new(which(bin).unwrap_or_else(|| bin.into()));
    c.env("PATH", login_path());
    c
}

/// `session`: for Claude, the chat's own session UUID — resumed when `resume`, else created.
pub fn command_for(
    agent: &str,
    resume: bool,
    session: Option<&str>,
    hooks: &crate::hooks::Paths,
) -> Result<(PathBuf, Vec<String>), String> {
    use crate::agents::{self, Hooks};
    if agent == agents::SHELL {
        let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        return Ok((PathBuf::from(sh), vec!["-l".into()]));
    }
    let def = agents::find(agent).ok_or_else(|| format!("Unknown agent: {agent}"))?;
    let mut args: Vec<String> = Vec::new();
    match def.hooks {
        Hooks::Claude => {
            args.push("--settings".into());
            args.push(hooks.claude_settings.to_string_lossy().into_owned());
            match (session, resume) {
                (Some(s), true) => args.extend(["--resume".into(), s.into()]),
                (Some(s), false) => args.extend(["--session-id".into(), s.into()]),
                (None, true) => args.push("--continue".into()),
                (None, false) => {}
            }
        }
        Hooks::CodexNotify => {
            if resume {
                args.extend(def.resume.iter().map(|s| s.to_string()));
            }
            let notify = serde_json::json!([hooks.hook.to_string_lossy(), "stop"]);
            args.extend(["-c".into(), format!("notify={notify}")]);
        }
        Hooks::None => {
            if resume {
                args.extend(def.resume.iter().map(|s| s.to_string()));
            }
        }
    }
    let path = which(def.bin)
        .ok_or_else(|| format!("{} isn't installed. Install it with: {}", def.label, def.install))?;
    Ok((path, args))
}

pub fn agent_env(agent: &str, config_dir: Option<&Path>) -> Vec<(String, String)> {
    const KEEP: [&str; 10] = [
        "HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "LC_CTYPE", "TMPDIR",
        "SSH_AUTH_SOCK", "__CF_USER_TEXT_ENCODING",
    ];
    let mut v: Vec<(String, String)> = KEEP
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|val| (k.to_string(), val)))
        .collect();
    if !v.iter().any(|(k, _)| k == "LANG") {
        v.push(("LANG".into(), "en_US.UTF-8".into()));
    }
    v.push(("PATH".into(), login_path().to_string()));
    v.push(("TERM".into(), "xterm-256color".into()));
    v.push(("COLORTERM".into(), "truecolor".into()));
    v.push(("TERM_PROGRAM".into(), "Corral".into()));
    if let Some(d) = config_dir {
        let key = crate::agents::find(agent).and_then(|a| a.config_env);
        if let Some(k) = key {
            v.push((k.into(), d.to_string_lossy().into_owned()));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_marked_path() {
        assert_eq!(parse("junk__CORRAL__/a:/b__CORRAL__more"), Some("/a:/b".into()));
        assert_eq!(parse("nothing"), None);
    }
    #[test]
    fn env_is_scrubbed() {
        std::env::set_var("ANTHROPIC_API_KEY", "sk-test");
        let env = agent_env("claude", Some(Path::new("/tmp/x")));
        assert!(!env.iter().any(|(k, _)| k == "ANTHROPIC_API_KEY"));
        assert!(env.iter().any(|(k, v)| k == "CLAUDE_CONFIG_DIR" && v == "/tmp/x"));
    }
}
