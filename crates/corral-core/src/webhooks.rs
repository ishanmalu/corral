//! Slack and Discord webhooks: an alternative (or addition) to ntfy for the same
//! alerts (run finished, needs approval, limit hit, reset continued).
//!
//! - The URLs live only in `webhooks.json` in the app data dir (owner-only file).
//!   They are not part of the main database, so settings export never contains
//!   them and settings import can never set them.
//! - Only real Slack / Discord webhook hosts are accepted (no SSRF to anything else).
//! - The URLs are never logged or returned to the UI in full: see [`redact`].
use crate::{store, Core};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default)]
    pub slack: String,
    #[serde(default)]
    pub discord: String,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config").field("slack", &redact(&self.slack)).field("discord", &redact(&self.discord)).finish()
    }
}

/// What the UI sees: whether each is set and a redacted hint, never the URL.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub slack: Option<String>,
    pub discord: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Slack,
    Discord,
}

impl Kind {
    pub fn parse(s: &str) -> Result<Kind, String> {
        match s {
            "slack" => Ok(Kind::Slack),
            "discord" => Ok(Kind::Discord),
            _ => Err("Pick slack or discord.".into()),
        }
    }
}

fn path(dir: &Path) -> PathBuf {
    dir.join("webhooks.json")
}

fn file_lock() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(Default::default)
}

pub fn load(dir: &Path) -> Config {
    std::fs::read_to_string(path(dir)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// `https://hooks.slack.com/…` → `hooks.slack.com/…a1b2`. Empty stays empty.
pub fn redact(url: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    let host = url.trim_start_matches("https://").split('/').next().unwrap_or("");
    let tail: String = url.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{host}/…{tail}")
}

/// Only the real webhook endpoints, over HTTPS, with no credentials or odd characters.
pub fn valid(kind: Kind, url: &str) -> bool {
    let prefixes: &[&str] = match kind {
        Kind::Slack => &["https://hooks.slack.com/services/", "https://hooks.slack.com/workflows/"],
        Kind::Discord => &["https://discord.com/api/webhooks/", "https://discordapp.com/api/webhooks/", "https://ptb.discord.com/api/webhooks/", "https://canary.discord.com/api/webhooks/"],
    };
    let Some(rest) = prefixes.iter().find_map(|p| url.strip_prefix(p)) else { return false };
    !rest.is_empty() && url.len() < 512 && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_'))
}

fn body(kind: Kind, msg: &str) -> serde_json::Value {
    let text: String = format!("Corral · {msg}").chars().take(1900).collect();
    match kind {
        // Discord: no @everyone/@here pings from chat titles.
        Kind::Discord => serde_json::json!({ "content": text, "username": "Corral", "allowed_mentions": { "parse": [] } }),
        Kind::Slack => serde_json::json!({ "text": text }),
    }
}

fn post(kind: Kind, url: &str, msg: &str) -> Result<(), String> {
    match ureq::post(url).timeout(std::time::Duration::from_secs(10)).send_json(body(kind, msg)) {
        Ok(_) => Ok(()),
        // Status only: the error's Display can contain the URL.
        Err(ureq::Error::Status(code, _)) => Err(format!("{kind:?} answered {code}.")),
        Err(_) => Err(format!("Couldn't reach {kind:?}.")),
    }
}

/// Sends `msg` to every configured webhook, off the calling thread.
pub fn notify(dir: &Path, msg: &str) {
    let c = load(dir);
    for (kind, url) in [(Kind::Slack, c.slack), (Kind::Discord, c.discord)] {
        if valid(kind, &url) {
            let msg = msg.to_string();
            std::thread::spawn(move || {
                let _ = post(kind, &url, &msg);
            });
        }
    }
}

impl Core {
    pub fn webhooks_status(&self) -> Status {
        let c = load(&self.data_dir);
        let hint = |u: &str| (!u.is_empty()).then(|| redact(u));
        Status { slack: hint(&c.slack), discord: hint(&c.discord) }
    }

    /// Sets (or with an empty URL, clears) one webhook.
    pub fn webhooks_set(&self, kind: &str, url: &str) -> Result<Status, String> {
        let kind = Kind::parse(kind)?;
        let url = url.trim();
        if !url.is_empty() && !valid(kind, url) {
            return Err(match kind {
                Kind::Slack => "Paste a Slack incoming-webhook URL (https://hooks.slack.com/services/…).",
                Kind::Discord => "Paste a Discord webhook URL (https://discord.com/api/webhooks/…).",
            }
            .into());
        }
        {
            let _g = file_lock().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut c = load(&self.data_dir);
            match kind {
                Kind::Slack => c.slack = url.to_string(),
                Kind::Discord => c.discord = url.to_string(),
            }
            store::write_private(&path(&self.data_dir), &serde_json::to_string_pretty(&c).map_err(|e| e.to_string())?)?;
        }
        Ok(self.webhooks_status())
    }

    /// Sends a test message now and reports how it went. Blocks.
    pub fn webhooks_test(&self, kind: &str) -> Result<(), String> {
        let kind = Kind::parse(kind)?;
        let c = load(&self.data_dir);
        let url = if kind == Kind::Slack { c.slack } else { c.discord };
        if !valid(kind, &url) {
            return Err("Add a webhook URL first.".into());
        }
        post(kind, &url, "Test alert. Webhooks are working.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_hosts() {
        assert!(valid(Kind::Slack, "https://hooks.slack.com/services/T000/B000/XXXX"));
        assert!(valid(Kind::Discord, "https://discord.com/api/webhooks/123/abc-_D"));
        assert!(!valid(Kind::Slack, "http://hooks.slack.com/services/T/B/X"), "https only");
        assert!(!valid(Kind::Slack, "https://hooks.slack.com.evil.io/services/T/B/X"));
        assert!(!valid(Kind::Discord, "https://discord.com/api/webhooks/1@evil.io/x"));
        assert!(!valid(Kind::Discord, "https://hooks.slack.com/services/T/B/X"), "kinds don't mix");
        assert!(!valid(Kind::Slack, "https://hooks.slack.com/services/"));
        assert!(!valid(Kind::Slack, "https://hooks.slack.com/services/a?x=1"));
    }

    #[test]
    fn redacted_everywhere() {
        let url = "https://hooks.slack.com/services/T000/B000/SECRETxyz9";
        assert_eq!(redact(url), "hooks.slack.com/…xyz9");
        let c = Config { slack: url.into(), discord: String::new() };
        assert!(!format!("{c:?}").contains("SECRET"));
    }

    #[test]
    fn stored_privately_and_not_exported() {
        let dir = std::env::temp_dir().join(format!("corral-hooks-{}", std::process::id()));
        let core = Core::open(dir.clone()).unwrap();
        let url = "https://discord.com/api/webhooks/1/SECRETtoken";
        assert!(core.webhooks_set("discord", "https://example.com/x").is_err());
        let st = core.webhooks_set("discord", url).unwrap();
        assert!(!serde_json::to_string(&st).unwrap().contains("SECRET"));
        assert_eq!(load(&dir).discord, url);
        assert!(!core.export_settings().unwrap().contains("SECRET"), "never in settings export");
        core.webhooks_set("discord", "").unwrap();
        assert!(core.webhooks_status().discord.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
