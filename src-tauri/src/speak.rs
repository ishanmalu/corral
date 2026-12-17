//! Spoken replies, all on this Mac and free.
//!
//! Two engines:
//! - `system`: macOS's own voices through `say` (works out of the box; Premium and
//!   Enhanced voices from System Settings › Accessibility › Spoken Content sound best).
//! - `kokoro`: Kokoro-82M (Apache-2.0) through kokoro-onnx, run with `uv`. The model
//!   files (~330 MB) are downloaded once into Corral's data folder by `setup`.
//!
//! Only one thing speaks at a time: a new reply (or `stop`) cuts off the last.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};

static CURRENT: Mutex<Option<Child>> = Mutex::new(None);

const MODEL_URL: &str = "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.onnx";
const VOICES_URL: &str = "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin";

const SCRIPT: &str = r#"
import sys, soundfile as sf
from kokoro_onnx import Kokoro
d, text_file, out, voice, speed = sys.argv[1:6]
text = open(text_file, encoding="utf-8").read()
k = Kokoro(d + "/kokoro-v1.0.onnx", d + "/voices-v1.0.bin")
samples, sr = k.create(text, voice=voice, speed=float(speed), lang="en-us")
sf.write(out, samples, sr)
"#;

fn kokoro_dir(data: &Path) -> PathBuf {
    data.join("kokoro")
}

/// Homebrew and ~/.local paths, since apps launched from Finder get a bare PATH.
fn find(bin: &str) -> Option<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    ["/opt/homebrew/bin".to_string(), "/usr/local/bin".into(), format!("{home}/.local/bin"), format!("{home}/.cargo/bin")]
        .iter()
        .map(|d| Path::new(d).join(bin))
        .find(|p| p.exists())
}

fn lock() -> std::sync::MutexGuard<'static, Option<Child>> {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner())
}

fn stop_current() {
    if let Some(mut c) = lock().take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    let _ = Command::new("pkill").args(["-f", "corral-speak.wav"]).status();
    let _ = Command::new("pkill").args(["-f", "corral-kokoro.py"]).status();
}

/// Waits for the current child without holding the lock, so `stop_current` can kill it.
fn wait_current() -> bool {
    loop {
        std::thread::sleep(std::time::Duration::from_millis(150));
        let mut g = lock();
        match g.as_mut().map(|c| c.try_wait()) {
            Some(Ok(None)) => continue,
            Some(Ok(Some(st))) => {
                g.take();
                return st.success();
            }
            _ => {
                g.take();
                return false;
            }
        }
    }
}

#[derive(serde::Serialize)]
pub struct Status {
    pub uv: bool,
    pub kokoro: bool,
}

pub fn status(data: &Path) -> Status {
    let d = kokoro_dir(data);
    Status { uv: find("uv").is_some(), kokoro: d.join("kokoro-v1.0.onnx").exists() && d.join("voices-v1.0.bin").exists() }
}

/// English system voices on this Mac, best first (Premium, then Enhanced).
pub fn voices() -> Vec<String> {
    let out = Command::new("say").args(["-v", "?"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let mut v: Vec<String> = out
        .lines()
        .filter(|l| l.contains("en_") || l.contains("en-"))
        .filter_map(|l| l.split("  ").next().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .collect();
    v.sort_by_key(|s| if s.contains("Premium") { 0 } else if s.contains("Enhanced") { 1 } else { 2 });
    v.dedup();
    v
}

pub fn speak(app: &AppHandle, data: &Path, text: String, engine: String, voice: Option<String>, rate: f32) -> Result<(), String> {
    stop_current();
    let text = text.trim().to_string();
    if text.is_empty() {
        return Ok(());
    }
    let tmp = std::env::temp_dir();
    let txt = tmp.join("corral-speak.txt");
    std::fs::write(&txt, &text).map_err(|e| e.to_string())?;
    let rate = rate.clamp(0.5, 2.0);
    let _ = app.emit("speak", "start");
    let app = app.clone();
    if engine == "kokoro" && status(data).kokoro {
        let uv = find("uv").ok_or("Kokoro needs uv: brew install uv")?;
        let script = tmp.join("corral-kokoro.py");
        std::fs::write(&script, SCRIPT).map_err(|e| e.to_string())?;
        let wav = tmp.join("corral-speak.wav");
        let voice = voice.filter(|v| v.starts_with(|c: char| c.is_ascii_lowercase()) && v.contains('_')).unwrap_or_else(|| "af_heart".into());
        let child = Command::new(uv)
            .args(["run", "--quiet", "--python", "3.12", "--with", "kokoro-onnx", "--with", "soundfile", "python"])
            .arg(&script)
            .arg(kokoro_dir(data))
            .arg(&txt)
            .arg(&wav)
            .arg(voice)
            .arg(format!("{rate:.2}"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        *lock() = Some(child);
        std::thread::spawn(move || {
            if wait_current() {
                if let Ok(c) = Command::new("afplay").arg(&wav).spawn() {
                    *lock() = Some(c);
                    wait_current();
                }
            }
            let _ = app.emit("speak", "end");
        });
        return Ok(());
    }
    let mut cmd = Command::new("say");
    if let Some(v) = voice.filter(|v| !v.is_empty() && !v.contains('_')) {
        cmd.args(["-v", &v]);
    }
    cmd.args(["-r", &format!("{}", (185.0 * rate) as i32), "-f"]).arg(&txt);
    *lock() = Some(cmd.spawn().map_err(|e| e.to_string())?);
    std::thread::spawn(move || {
        wait_current();
        let _ = app.emit("speak", "end");
    });
    Ok(())
}

pub fn stop(app: &AppHandle) {
    stop_current();
    let _ = app.emit("speak", "end");
}

/// Downloads the Kokoro model files once, with curl.
pub fn setup(app: &AppHandle, data: &Path) -> Result<(), String> {
    let d = kokoro_dir(data);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let app = app.clone();
    std::thread::spawn(move || {
        for (url, name) in [(MODEL_URL, "kokoro-v1.0.onnx"), (VOICES_URL, "voices-v1.0.bin")] {
            let dest = d.join(name);
            if dest.exists() {
                continue;
            }
            let part = d.join(format!("{name}.part"));
            let _ = app.emit("kokoro-setup", format!("Downloading {name}…"));
            let ok = Command::new("curl").args(["-fsSL", "--proto", "=https", "--tlsv1.2", "-o"]).arg(&part).arg(url).status().map(|s| s.success()).unwrap_or(false);
            if !ok || std::fs::rename(&part, &dest).is_err() {
                let _ = std::fs::remove_file(&part);
                let _ = app.emit("kokoro-setup", "error:Download failed. Check your connection and try again.");
                return;
            }
        }
        let _ = app.emit("kokoro-setup", "done");
    });
    Ok(())
}
