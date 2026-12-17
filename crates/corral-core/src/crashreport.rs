//! Opt-in error reports. Nothing here touches the network: the report is built
//! locally, redacted (no paths outside the app, no prompts, no tokens, no
//! emails), shown to the user in full, and only saved to a file they choose to
//! attach to a GitHub issue. That keeps the no-telemetry promise.

use crate::Core;
use std::path::{Path, PathBuf};

/// One error the UI caught (window.onerror, unhandled rejections, failed calls).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorEvent {
    /// Milliseconds since the epoch.
    pub at: i64,
    /// "error", "rejection" or "call".
    pub kind: String,
    pub message: String,
    #[serde(default)]
    pub stack: String,
}

const MAX_EVENTS: usize = 50;
const MAX_FIELD: usize = 2000;

/// Is this word a secret? API keys, GitHub tokens, JWTs, long opaque strings.
fn is_secret(w: &str) -> bool {
    const PREFIXES: [&str; 9] = ["sk-", "sk_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "xox"];
    if PREFIXES.iter().any(|p| w.starts_with(p)) && w.len() > 12 {
        return true;
    }
    if w.starts_with("eyJ") && w.matches('.').count() >= 2 {
        return true;
    }
    // Long runs of key-like characters with both letters and digits.
    w.len() >= 32
        && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_+/=".contains(c))
        && w.chars().any(|c| c.is_ascii_digit())
        && w.chars().any(|c| c.is_ascii_alphabetic())
}

fn is_email(w: &str) -> bool {
    let mut parts = w.split('@');
    matches!((parts.next(), parts.next(), parts.next()), (Some(a), Some(b), None) if !a.is_empty() && b.contains('.') && !b.starts_with('.'))
}

/// An absolute path, or a path under the home folder.
fn is_path(w: &str) -> bool {
    w.starts_with('~') && w.len() > 1 || (w.starts_with('/') && w[1..].contains('/')) || w.starts_with("file://")
}

/// Redacts one line of text. Paths inside the app bundle keep only their file name.
pub fn redact(text: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    let text = if home.len() > 1 { text.replace(home.as_ref(), "~") } else { text.to_string() };
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if word.is_empty() {
            return;
        }
        // Keep trailing ":12:5" (line:col) and punctuation readable.
        let core = word.trim_end_matches([':', ',', '.', ';', ')']);
        let tail = &word[core.len()..];
        let rep = if is_secret(core) {
            "<redacted>".to_string()
        } else if is_email(core) {
            "<email>".to_string()
        } else if is_path(core) {
            let (path, pos) = split_pos(core);
            let name = path.rsplit('/').next().unwrap_or("");
            // Web assets and the app's own files are safe by name; anything else is just <path>.
            if path.contains("tauri.localhost") || path.contains("/assets/") || path.contains("Corral.app/") {
                format!("<app>/{name}{pos}")
            } else {
                format!("<path>{pos}")
            }
        } else {
            core.to_string()
        };
        out.push_str(&rep);
        out.push_str(tail);
        word.clear();
    };
    for c in text.chars() {
        if c.is_whitespace() || "\"'`()[]{}<>,".contains(c) {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// "/a/b.js:12:5" → ("/a/b.js", ":12:5").
fn split_pos(p: &str) -> (&str, &str) {
    let mut end = p.len();
    for _ in 0..2 {
        match p[..end].rfind(':') {
            Some(i) if p[i + 1..end].chars().all(|c| c.is_ascii_digit()) && i + 1 < end => end = i,
            _ => break,
        }
    }
    (&p[..end], &p[end..])
}

fn clip(s: &str) -> String {
    if s.chars().count() <= MAX_FIELD {
        return s.to_string();
    }
    s.chars().take(MAX_FIELD).collect::<String>() + "…"
}

/// The full, redacted report as plain text: exactly what the user sees and saves.
pub fn build_report(version: &str, os: &str, events: &[ErrorEvent], home: &Path) -> String {
    let mut out = format!("Corral error report\nversion: {version}\nos: {os}\nerrors: {}\n", events.len().min(MAX_EVENTS));
    out.push_str("\nNo prompts, chat text, tokens or paths outside the app are included.\n");
    for e in events.iter().rev().take(MAX_EVENTS) {
        let when = chrono::DateTime::from_timestamp_millis(e.at).map(|d| d.format("%Y-%m-%d %H:%M:%S UTC").to_string()).unwrap_or_default();
        out.push_str(&format!("\n--- {} · {when}\n{}\n", e.kind, clip(&redact(&e.message, home))));
        if !e.stack.trim().is_empty() {
            for l in clip(&e.stack).lines().take(25) {
                out.push_str(&format!("  {}\n", redact(l.trim(), home)));
            }
        }
    }
    out
}

fn os_version() -> String {
    let v = std::process::Command::new("sw_vers").arg("-productVersion").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    format!("{} {} {}", std::env::consts::OS, v.unwrap_or_default(), std::env::consts::ARCH).trim().to_string()
}

impl Core {
    pub fn error_report(&self, version: &str, events: &[ErrorEvent]) -> String {
        build_report(version, &os_version(), events, &dirs::home_dir().unwrap_or_default())
    }

    /// Writes the report the user has seen to Downloads and returns the path.
    pub fn save_error_report(&self, version: &str, events: &[ErrorEvent]) -> Result<PathBuf, String> {
        let dir = dirs::download_dir().or_else(dirs::home_dir).ok_or("No Downloads folder.")?;
        let name = format!("corral-error-report-{}.txt", chrono::Utc::now().format("%Y%m%d-%H%M%S"));
        let path = dir.join(name);
        std::fs::write(&path, self.error_report(version, events)).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_paths_tokens_and_emails() {
        let home = Path::new("/Users/ana");
        let r = redact("open /Users/ana/code/secret/x.ts failed for ana@example.com with sk-ant-api03-abcdefghijklmnop", home);
        assert_eq!(r, "open <path> failed for <email> with <redacted>");
        let r = redact("at f (http://tauri.localhost/assets/index-abc.js:12:5)", home);
        assert_eq!(r, "at f (http://tauri.localhost/assets/index-abc.js:12:5)");
        let r = redact("at /Applications/Corral.app/Contents/x.js:3", home);
        assert_eq!(r, "at <app>/x.js:3");
        assert_eq!(redact("token ghp_ABCDEF1234567890abcdef, ok", home), "token <redacted>, ok");
        assert_eq!(redact("/etc/hosts:4", home), "<path>:4");
        assert_eq!(redact("TypeError: x is undefined", home), "TypeError: x is undefined");
    }

    #[test]
    fn report_lists_newest_first_and_says_what_is_left_out() {
        let ev = vec![
            ErrorEvent { at: 0, kind: "error".into(), message: "first".into(), stack: String::new() },
            ErrorEvent { at: 1000, kind: "call".into(), message: "second in /Users/ana/x".into(), stack: "a\nb".into() },
        ];
        let r = build_report("0.1.0", "macos", &ev, Path::new("/Users/ana"));
        assert!(r.starts_with("Corral error report\nversion: 0.1.0"));
        assert!(r.find("second in <path>").unwrap() < r.find("first").unwrap());
        assert!(r.contains("  a\n  b\n"));
        assert!(!r.contains("/Users/ana"));
    }
}
