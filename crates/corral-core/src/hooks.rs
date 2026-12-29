//! Exact agent status without touching the user's own agent config: Corral passes
//! its hooks per launch (`claude --settings`, `codex -c notify=…`). The scripts append
//! one line per event to a per-chat log; a watcher thread tails those logs.
//! Prompts are never written to disk — only event names and notification text.
use crate::{CoreEvent, Sink};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub struct Paths {
    pub hook: PathBuf,
    /// Set as $BROWSER for agents: sign-in links come back to Corral.
    pub open: PathBuf,
    pub claude_settings: PathBuf,
    pub events: PathBuf,
    pub usage: PathBuf,
}

const HOOK: &str = r#"#!/bin/sh
# Corral hook: <event>. Appends "event<TAB>message" to $CORRAL_EVENTS.
[ -n "$CORRAL_EVENTS" ] || exit 0
msg=""
# Before a tool runs: keep what it is (tool + input, latest only). Each call has its
# own file until it's checked, so two at once can't be judged on each other's input.
# The event itself is "working".
if [ "$1" = "pretool" ]; then
  umask 077
  t="$CORRAL_EVENTS.tool.$$"
  head -c 8388608 > "$t"
  printf 'working\t\n' >> "$CORRAL_EVENTS"
  # Safe-command lists (safety.rs): may print allow / ask.
  s="$(dirname "$0")/corral-safety.sh"
  [ -x "$s" ] && CORRAL_TOOL="$t" "$s"
  mv "$t" "$CORRAL_EVENTS.tool"
  exit 0
fi
# A new prompt starts a turn, even when Esc cut the last one short (that says nothing).
if [ "$1" = "prompt" ]; then
  printf 'working\tprompt\n' >> "$CORRAL_EVENTS"
  exit 0
fi
# Claude is about to ask you: keep exactly what it asks about.
if [ "$1" = "permission" ]; then
  umask 077
  head -c 8388608 > "$CORRAL_EVENTS.ask.$$"
  exit 0
fi
# When a turn ends: keep the hook input (64 KB) so the last reply can be read aloud.
if [ "$1" = "stop" ]; then
  umask 077
  head -c 65536 > "$CORRAL_EVENTS.stop.tmp" && mv "$CORRAL_EVENTS.stop.tmp" "$CORRAL_EVENTS.stop"
fi
if [ "$1" = "notification" ]; then
  msg=$(cat | tr '\n\t' '  ' | sed -n 's/.*"message"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')
fi
printf '%s\t%s\n' "$1" "$msg" >> "$CORRAL_EVENTS"
exit 0
"#;

const OPEN: &str = r#"#!/bin/sh
# Corral: agents call this as $BROWSER. The link opens in a private sign-in
# window for this account instead of your default browser.
[ -n "$CORRAL_EVENTS" ] || exit 1
for u in "$@"; do printf 'open\t%s\n' "$u" >> "$CORRAL_EVENTS"; done
exit 0
"#;

const STATUS: &str = r#"#!/bin/sh
# Corral status line: keeps the account's latest limits, then shows your own
# status line (from this account's settings.json), if you have one.
in=$(cat)
if [ -n "$CORRAL_USAGE" ]; then
  case "$in" in
    *'"rate_limits":{'*|*'"rate_limits": {'*)
      printf '%s' "$in" > "$CORRAL_USAGE.tmp" && mv "$CORRAL_USAGE.tmp" "$CORRAL_USAGE" ;;
  esac
fi
own=$(/usr/bin/plutil -extract statusLine.command raw -o - "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/settings.json" 2>/dev/null)
[ -n "$own" ] && printf '%s' "$in" | /bin/sh -c "$own"
exit 0
"#;

pub fn install(data_dir: &Path) -> Result<Paths, String> {
    let dir = data_dir.join("hooks");
    let events = data_dir.join("events");
    let usage = data_dir.join("usage");
    for d in [&dir, &events, &usage] {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
        crate::store::private(d);
    }
    let hook = dir.join("corral-hook.sh");
    let status = dir.join("corral-status.sh");
    let open = dir.join("corral-open.sh");
    crate::store::install_file(&open, OPEN, 0o700)?;
    crate::store::install_file(&hook, HOOK, 0o700)?;
    crate::store::install_file(&status, STATUS, 0o700)?;
    let h = |ev: &str| {
        serde_json::json!([{ "hooks": [{ "type": "command", "command": format!("'{}' {}", hook.display(), ev) }] }])
    };
    // The status line carries each account's 5h / weekly limits in live chats;
    // corral-status.sh saves them and still shows the account's own status line.
    let mut settings = serde_json::json!({
        "statusLine": { "type": "command", "command": format!("'{}'", status.display()) },
        "hooks": {
            "UserPromptSubmit": h("prompt"),
            "PreToolUse": h("pretool"),
            "PermissionRequest": h("permission"),
            "Stop": h("stop"),
            "Notification": h("notification"),
        },
    });
    crate::extensions::apply(&mut settings, &crate::extensions::load_off(data_dir));
    let claude_settings = dir.join("claude-settings.json");
    crate::store::install_file(&claude_settings, &serde_json::to_string_pretty(&settings).unwrap_or_default(), 0o600)?;
    Ok(Paths { hook, open, claude_settings, events, usage })
}

impl Paths {
    pub fn events_for(&self, chat: &str) -> PathBuf {
        self.events.join(format!("{}.log", clean(chat)))
    }
    /// The chat's latest tool call (from PreToolUse), for approvals.
    pub fn tool_for(&self, chat: &str) -> PathBuf {
        self.events.join(format!("{}.log.tool", clean(chat)))
    }
    /// What Claude is asking about now: the newest request, plus any made in the same moment
    /// (tools run side by side). Which of those is on screen isn't known, so you see them all.
    pub fn asks_for(&self, chat: &str) -> Vec<PathBuf> {
        let start = format!("{}.log.ask.", clean(chat));
        let mut v: Vec<(SystemTime, PathBuf)> = fs::read_dir(&self.events).into_iter().flatten().flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(&start))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        v.sort();
        let Some((last, _)) = v.last().cloned() else { return vec![] };
        v.into_iter().filter(|(t, _)| last.duration_since(*t).is_ok_and(|d| d < Duration::from_secs(10))).map(|(_, p)| p).collect()
    }
    /// Drops a chat's saved requests (its turn is over).
    pub fn clear_asks(&self, chat: &str) {
        let start = format!("{}.log.", clean(chat));
        for e in fs::read_dir(&self.events).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.strip_prefix(&start).is_some_and(|r| r.starts_with("ask.") || r.starts_with("tool.")) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    /// The chat's latest Stop hook input (last reply, transcript path).
    pub fn stop_for(&self, chat: &str) -> PathBuf {
        self.events.join(format!("{}.log.stop", clean(chat)))
    }
    pub fn usage_for(&self, profile: &str) -> PathBuf {
        self.usage.join(format!("{}.json", clean(profile)))
    }
}

/// File-name-safe id (ids are generated hex; this is a backstop).
fn clean(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(64).collect()
}

/// Tails every chat's event log and watches usage files; emits CoreEvents.
pub fn watch(events: PathBuf, usage: PathBuf, sink: Sink) {
    std::thread::spawn(move || {
        let mut offsets: HashMap<PathBuf, u64> = HashMap::new();
        let mut seen: HashMap<PathBuf, SystemTime> = HashMap::new();
        // Start at the end of existing logs: old events are history, not news.
        if let Ok(rd) = fs::read_dir(&events) {
            for e in rd.flatten() {
                let len = e.metadata().map(|m| m.len()).unwrap_or(0);
                offsets.insert(e.path(), len);
            }
        }
        let mut idle_since = std::time::Instant::now();
        loop {
            let mut busy = false;
            if let Ok(rd) = fs::read_dir(&events) {
                for e in rd.flatten() {
                    let p = e.path();
                    // Only the event logs; tool snapshots sit beside them.
                    if p.extension().map(|x| x != "log").unwrap_or(true) {
                        continue;
                    }
                    let Some(id) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
                    let len = e.metadata().map(|m| m.len()).unwrap_or(0);
                    let off = offsets.entry(p.clone()).or_insert(0);
                    if len < *off {
                        *off = 0;
                    }
                    if len == *off {
                        continue;
                    }
                    let Ok(mut f) = fs::File::open(&p) else { continue };
                    let _ = f.seek(SeekFrom::Start(*off));
                    // Bytes, not text: one cut character must not stop this chat's events for good.
                    let mut raw = vec![];
                    let _ = f.read_to_end(&mut raw);
                    let complete = raw.iter().rposition(|b| *b == b'\n').map(|i| i + 1).unwrap_or(0);
                    *off += complete as u64;
                    let s = String::from_utf8_lossy(&raw[..complete]);
                    busy |= complete > 0;
                    for line in s.lines() {
                        let mut it = line.splitn(2, '\t');
                        let kind = it.next().unwrap_or("").to_string();
                        let message = it.next().unwrap_or("").to_string();
                        if !kind.is_empty() {
                            sink(CoreEvent::Agent { id: id.clone(), kind, message });
                        }
                    }
                }
            }
            if let Ok(rd) = fs::read_dir(&usage) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.extension().map(|x| x != "json").unwrap_or(true) {
                        continue;
                    }
                    let Ok(m) = e.metadata().and_then(|m| m.modified()) else { continue };
                    if seen.get(&p) == Some(&m) {
                        continue;
                    }
                    seen.insert(p.clone(), m);
                    busy = true;
                    if let (Some(id), Ok(json)) = (p.file_stem(), fs::read_to_string(&p)) {
                        sink(CoreEvent::Usage { profile_id: id.to_string_lossy().into_owned(), json });
                    }
                }
            }
            // Fast while things are happening, slower when everything's quiet.
            if busy {
                idle_since = std::time::Instant::now();
            }
            std::thread::sleep(Duration::from_millis(match idle_since.elapsed().as_secs() {
                0..=10 => 250,
                11..=300 => 1000,
                _ => 2500,
            }));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::sync::{mpsc, Arc, Mutex};

    #[test]
    fn hook_script_events_reach_the_sink() {
        let tmp = std::env::temp_dir().join(format!("corral-hooks-{}", crate::new_id()));
        let p = install(&tmp).unwrap();
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        watch(
            p.events.clone(),
            p.usage.clone(),
            Arc::new(move |e| {
                if let CoreEvent::Agent { id, kind, message } = e {
                    let _ = tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send((id, kind, message));
                }
            }),
        );
        let fire = |ev: &str, input: &str| {
            let mut c = Command::new(&p.hook)
                .arg(ev)
                .env("CORRAL_EVENTS", p.events_for("chat1"))
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            std::io::Write::write_all(c.stdin.as_mut().unwrap(), input.as_bytes()).unwrap();
            drop(c.stdin.take());
            c.wait().unwrap();
        };
        // $BROWSER script: links come back as "open" events.
        Command::new(&p.open)
            .arg("https://claude.ai/oauth/authorize?x=1")
            .env("CORRAL_EVENTS", p.events_for("chat1"))
            .status()
            .unwrap();
        fire("prompt", "{\"prompt\":\"secret text\"}");
        fire("notification", "{\"message\":\"Claude needs your permission to use Bash\"}");
        let t = Duration::from_secs(5);
        assert_eq!(rx.recv_timeout(t).unwrap(), ("chat1".into(), "open".into(), "https://claude.ai/oauth/authorize?x=1".into()));
        assert_eq!(rx.recv_timeout(t).unwrap(), ("chat1".into(), "working".into(), "prompt".into()));
        let n = rx.recv_timeout(t).unwrap();
        assert_eq!(n.1, "notification");
        assert_eq!(n.2, "Claude needs your permission to use Bash");
        // Prompts must never be written to disk.
        let log = fs::read_to_string(p.events_for("chat1")).unwrap();
        assert!(!log.contains("secret"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
