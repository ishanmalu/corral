//! Voice prompts and pasted images: the input helpers for chats.
//!
//! Voice runs the bundled Swift helper (`voice/main.swift`, compiled by build.rs),
//! which uses Apple's on-device speech recognition. Its JSON lines become `voice`
//! events: `{kind: "ready"|"partial"|"final"|"error", text}`.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

const HELPER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/corral-voice"));

/// The running dictation, if any. Dropping its stdin tells the helper to stop.
#[derive(Default)]
pub struct Voice(Mutex<Option<(Child, Option<ChildStdin>)>>);

#[derive(Serialize, Clone)]
struct VoiceEvent {
    kind: String,
    text: String,
}

fn emit(app: &AppHandle, kind: &str, text: &str) {
    let _ = app.emit("voice", VoiceEvent { kind: kind.into(), text: text.into() });
}

/// Writes the helper next to Corral's data (owner-only) when it changed.
fn helper_path(data: &Path) -> Result<PathBuf, String> {
    if HELPER.is_empty() {
        return Err("Voice isn't in this build (it needs the Xcode command line tools to compile).".into());
    }
    let dir = data.join("bin");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("corral-voice");
    if std::fs::read(&path).ok().as_deref() != Some(HELPER) {
        let tmp = dir.join("corral-voice.tmp");
        std::fs::write(&tmp, HELPER).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    }
    Ok(path)
}

pub fn start(app: &AppHandle, data: &Path, locale: Option<String>) -> Result<(), String> {
    let state = app.state::<Voice>();
    let mut cur = state.0.lock().map_err(|e| e.to_string())?;
    if let Some((mut old, _)) = cur.take() {
        let _ = old.kill();
        let _ = old.wait();
    }
    let mut cmd = Command::new(helper_path(data)?);
    if let Some(l) = locale.filter(|l| l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
        cmd.arg(l);
    }
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().ok_or("no output")?;
    let handle = app.clone();
    std::thread::spawn(move || {
        let mut ended = false;
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&line) else { continue };
            if let Some((k, t)) = v.iter().next() {
                ended |= k == "final" || k == "error";
                emit(&handle, k, t.as_str().unwrap_or(""));
            }
        }
        if !ended {
            emit(&handle, "error", "Dictation stopped unexpectedly.");
        }
    });
    *cur = Some((child, stdin));
    Ok(())
}

/// Let go of the key: close the helper's stdin; it sends its final text and exits.
pub fn stop(app: &AppHandle) {
    let state = app.state::<Voice>();
    let Ok(mut cur) = state.0.lock() else { return };
    if let Some((mut child, stdin)) = cur.take() {
        drop(stdin);
        // Reap it in the background once it has sent its final text.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// Saves a pasted image (base64) as an owner-only file in Corral's data folder
/// and returns its path, so it can be typed into a terminal chat.
/// Kept in the chat's own folder, so deleting the chat deletes them.
pub fn save_paste(data: &Path, chat: &str, b64: &str, ext: &str) -> Result<String, String> {
    let ext = match ext {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "tiff" => ext,
        _ => "png",
    };
    let bytes = STANDARD.decode(b64).map_err(|e| e.to_string())?;
    if bytes.len() > 50 * 1024 * 1024 {
        return Err("That image is too big to paste (over 50 MB).".into());
    }
    if chat.is_empty() || !chat.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("Unknown chat".into());
    }
    let dir = data.join("pastes").join(chat);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let name = format!("paste-{}.{ext}", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f"));
    let path = dir.join(name);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(&path).and_then(|mut f| f.write_all(&bytes)).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_is_owner_only_and_typed() {
        let dir = std::env::temp_dir().join(format!("corral-paste-{}", std::process::id()));
        let p = save_paste(&dir, "c1", &STANDARD.encode([1u8, 2, 3]), "exe").unwrap();
        assert!(p.ends_with(".png"));
        assert_eq!(std::fs::read(&p).unwrap(), vec![1, 2, 3]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(save_paste(&dir, "c1", "not base64!!", "png").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
