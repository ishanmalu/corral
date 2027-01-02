//! Thin Tauri shell over corral-core: commands in, events out, plus the menu bar item.
use base64::{engine::general_purpose::STANDARD, Engine};
use corral_core::{models, Chat, Core, CoreEvent, NewProfile, Profile, Sink, Snapshot};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{NewWindowResponse, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, RunEvent, State, WebviewUrl, WindowEvent};

type C<'a> = State<'a, Arc<Core>>;

mod canvas;
mod input;
mod pages;
mod speak;
mod unattended;

#[tauri::command]
fn speak_text(app: AppHandle, c: C<'_>, text: String, engine: String, voice: Option<String>, rate: Option<f32>) -> Result<(), String> {
    speak::speak(&app, &c.data_dir_path(), text, engine, voice, rate.unwrap_or(1.0))
}
#[tauri::command]
fn speak_stop(app: AppHandle) {
    speak::stop(&app)
}
#[tauri::command(async)]
fn speak_status(c: C<'_>) -> speak::Status {
    speak::status(&c.data_dir_path())
}
#[tauri::command(async)]
fn speak_voices() -> Vec<String> {
    speak::voices()
}
#[tauri::command]
fn kokoro_setup(app: AppHandle, c: C<'_>) -> Result<(), String> {
    speak::setup(&app, &c.data_dir_path())
}
/// Opens an http(s) link in the default browser.
#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only web links can be opened".into());
    }
    std::process::Command::new("open").arg(&url).spawn().map(|_| ()).map_err(|e| e.to_string())
}
/// Browsers sign-in links can open in, when installed. "corral" is Corral's own private window.
const SIGNIN_BROWSERS: [&str; 7] = ["Brave Browser", "Google Chrome", "Arc", "Safari", "Firefox", "Microsoft Edge", "Zen"];

fn signin_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("signin-browser"))
}

fn signin_pick(app: &AppHandle) -> String {
    let v = signin_file(app).and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let v = v.trim();
    if v == "corral" || SIGNIN_BROWSERS.contains(&v) { v.to_string() } else { "default".into() }
}

#[derive(serde::Serialize)]
struct SigninBrowsers { pick: String, installed: Vec<String> }

#[tauri::command(async)]
fn signin_browser_get(app: AppHandle) -> SigninBrowsers {
    let installed = SIGNIN_BROWSERS.iter().filter(|b| std::path::Path::new(&format!("/Applications/{b}.app")).exists()
        || (**b == "Safari" && std::path::Path::new("/System/Applications/Safari.app").exists()))
        .map(|b| b.to_string()).collect();
    SigninBrowsers { pick: signin_pick(&app), installed }
}

#[tauri::command]
fn signin_browser_set(app: AppHandle, pick: String) -> Result<(), String> {
    if !(pick == "corral" || pick == "default" || SIGNIN_BROWSERS.contains(&pick.as_str())) {
        return Err("Unknown browser".into());
    }
    let f = signin_file(&app).ok_or("No data folder")?;
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(f, pick).map_err(|e| e.to_string())
}

/// The agent whose site this artifact link is on: Claude's artifacts (and gallery), or a canvas or
/// answer shared from ChatGPT, which Codex accounts are signed in to. Exact site and https only.
fn artifact_agent(u: &tauri::Url) -> Option<&'static str> {
    if is_artifact(u) {
        return Some("claude");
    }
    let plain = u.scheme() == "https" && u.port().is_none() && u.username().is_empty() && u.password().is_none();
    (plain && u.host_str() == Some("chatgpt.com") && ["/canvas/shared/", "/share/", "/s/", "/codex/"].iter().any(|p| u.path().starts_with(p))).then_some("codex")
}

fn is_artifact(u: &tauri::Url) -> bool {
    if u.scheme() != "https" || u.port().is_some() || !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    let path = u.path();
    match u.host_str() {
        Some("claude.ai" | "www.claude.ai") => path == "/artifacts" || ["/artifact/", "/artifacts/", "/code/artifact/", "/code/artifacts/", "/public/artifacts/"].iter().any(|p| path.starts_with(p)),
        Some("claude.site") => path.starts_with("/artifacts/") || path.starts_with("/public/artifacts/"),
        _ => false,
    }
}

/// Opens an artifact in its own window, signed in as the account whose chat made it:
/// it shares that account's sign-in store with Corral's sign-in window, so you sign in once.
/// The page gets no Corral permissions (it isn't in the capability list).
#[tauri::command]
async fn artifact_open(app: AppHandle, c: C<'_>, url: String, profile_id: String, chat_id: Option<String>) -> Result<(), String> {
    use std::hash::{Hash, Hasher};
    let u: tauri::Url = url.trim().parse().map_err(|_| "That isn't a web address".to_string())?;
    let agent = artifact_agent(&u).ok_or("That isn't an artifact link")?;
    let account = c.snapshot().profiles.iter().find(|p| p.id == profile_id && p.agent == agent).map(|p| p.name.clone()).ok_or(if agent == "claude" { "Pick a Claude account for this artifact" } else { "Pick a Codex account for this page" })?;
    // Who made it, and with which model.
    let core = c.inner().clone();
    let model = match chat_id {
        Some(id) => tauri::async_runtime::spawn_blocking(move || core.chat_model_name(&id)).await.ok().flatten(),
        None => None,
    };
    let name = match model { Some(m) => format!("{account} · {m}"), None => account };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (u.path(), &profile_id).hash(&mut h);
    let label = format!("artifact-{:x}", h.finish());
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.unminimize();
        let _ = w.show();
        return w.set_focus().map_err(|e| e.to_string());
    }
    let (popup_app, who) = (app.clone(), name.clone());
    tauri::WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(u))
        .title(format!("Artifact · {name}"))
        .inner_size(1180.0, 820.0)
        .min_inner_size(380.0, 420.0)
        .data_store_identifier(store_id(&format!("signin-{profile_id}")))
        .user_agent(SAFARI_UA)
        // There's no address bar, so the title says when the window has left Claude.
        .on_page_load(move |w, p| {
            let host = p.url().host_str().unwrap_or("").to_string();
            let ours = matches!(host.as_str(), "claude.site" | "claude.ai" | "chatgpt.com") || host.ends_with(".claude.ai");
            let _ = w.set_title(&if ours { format!("Artifact · {who}") } else { format!("{host} · {who}") });
        })
        // Sign-in popups stay here; links out of an artifact go to your browser.
        .on_new_window(move |url, features| {
            const SIGNIN: [&str; 5] = ["claude.ai", "auth.openai.com", "accounts.google.com", "appleid.apple.com", "login.microsoftonline.com"];
            if matches!(url.scheme(), "http" | "https") && !url.host_str().is_some_and(|h| SIGNIN.contains(&h)) {
                let _ = open_external(url.to_string());
                return NewWindowResponse::Deny;
            }
            if !matches!(url.scheme(), "https" | "about") {
                return NewWindowResponse::Deny;
            }
            static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            match tauri::WebviewWindowBuilder::new(&popup_app, format!("artifactpop-{n}"), WebviewUrl::External("about:blank".parse().unwrap()))
                .window_features(features)
                .title(url.host_str().unwrap_or("Sign in"))
                .build()
            {
                Ok(window) => NewWindowResponse::Create { window },
                Err(_) => NewWindowResponse::Deny,
            }
        })
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Artifacts and pages your open chats made.
#[tauri::command]
async fn artifacts_list(c: C<'_>) -> Result<Vec<corral_core::replay::Artifact>, String> {
    let core = c.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.pages()).await.map_err(|e| e.to_string())
}

/// One published artifact Corral has a copy of, up to date with its chat.
#[tauri::command]
async fn kept_get(c: C<'_>, key: String) -> Result<corral_core::published::Kept, String> {
    let core = c.inner().clone();
    blocking(move || core.kept_one(&key)).await
}
/// What to tell a chat about the screens you chose.
#[tauri::command]
async fn kept_message(c: C<'_>, key: String, files: Vec<String>, note: String) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.kept_message(&key, &files, &note)).await
}

/// Opens a file a chat mentioned (`src/App.tsx:42`) in your code editor at that line.
/// Relative paths resolve against the chat's folder. Never runs the file: with no editor
/// found it's only revealed in Finder.
#[tauri::command]
fn open_file(cwd: String, path: String, line: Option<u32>, col: Option<u32>) -> Result<String, String> {
    let p = std::path::Path::new(&path);
    let full = if p.is_absolute() { p.to_path_buf() } else if let Some(rest) = path.strip_prefix("~/") {
        std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(rest)
    } else { std::path::Path::new(&cwd).join(p) };
    let full = full.canonicalize().map_err(|_| format!("{path} isn't there"))?;
    // Only files inside this chat's project open in an editor; anything else (a path an
    // agent was tricked into printing, like ~/.ssh) is just shown in Finder.
    let inside = std::path::Path::new(&cwd).canonicalize().map(|c| full.starts_with(&c)).unwrap_or(false);
    if !inside {
        std::process::Command::new("open").arg("-R").arg(&full).spawn().map_err(|e| e.to_string())?;
        return Ok("Outside this project · shown in Finder".into());
    }
    let target = match line { Some(l) => format!("{}:{}:{}", full.display(), l, col.unwrap_or(1)), None => full.display().to_string() };
    let home = std::env::var("HOME").unwrap_or_default();
    let editors: [(&str, &str, bool); 7] = [
        ("Cursor", "/Applications/Cursor.app/Contents/Resources/app/bin/cursor", true),
        ("VS Code", "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code", true),
        ("VS Code", "/opt/homebrew/bin/code", true),
        ("VS Code", "/usr/local/bin/code", true),
        ("Zed", "/Applications/Zed.app/Contents/MacOS/cli", false),
        ("Windsurf", "/Applications/Windsurf.app/Contents/Resources/app/bin/windsurf", true),
        ("Sublime Text", "/Applications/Sublime Text.app/Contents/SharedSupport/bin/subl", false),
    ];
    let pref = std::fs::read_to_string(format!("{home}/.corral-editor")).ok().map(|s| s.trim().to_lowercase());
    let mut list: Vec<_> = editors.iter().filter(|e| std::path::Path::new(e.1).exists()).collect();
    if let Some(p) = &pref { list.sort_by_key(|e| !e.0.to_lowercase().contains(p.as_str())); }
    if let Some((name, bin, goto)) = list.first() {
        let mut cmd = std::process::Command::new(bin);
        if *goto { cmd.arg("-g"); }
        cmd.arg(&target).spawn().map_err(|e| e.to_string())?;
        return Ok(format!("Opened in {name}"));
    }
    std::process::Command::new("open").arg("-R").arg(&full).spawn().map_err(|e| e.to_string())?;
    Ok("Shown in Finder (no code editor found)".into())
}
#[tauri::command]
async fn chat_todos(c: C<'_>, id: String) -> Result<Vec<corral_core::replay::Todo>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.chat_todos(&id))).await
}
#[tauri::command]
async fn last_reply(c: C<'_>, id: String) -> Result<Option<String>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.last_reply(&id))).await
}
/// Saves a report where you chose in the save dialog. Markdown only.
#[tauri::command]
async fn report_save(path: String, text: String) -> Result<(), String> {
    if !path.ends_with(".md") {
        return Err("Reports are saved as .md files.".into());
    }
    blocking(move || std::fs::write(&path, text).map_err(|e| e.to_string())).await
}
/// The licences of the open source packages inside Corral.
#[tauri::command]
fn open_notices(app: AppHandle) -> Result<(), String> {
    let f = app.path().resource_dir().map_err(|e| e.to_string())?.join("THIRD_PARTY_NOTICES.txt");
    if !f.is_file() {
        return Err("The licences file is in the installed app only. In the source it's THIRD_PARTY_NOTICES.txt.".into());
    }
    std::process::Command::new("/usr/bin/open").arg("-t").arg(f).spawn().map(|_| ()).map_err(|e| e.to_string())
}
#[tauri::command]
async fn news_get(c: C<'_>, force: Option<bool>) -> Result<corral_core::news::News, String> {
    let dir = c.data_dir_path();
    tauri::async_runtime::spawn_blocking(move || corral_core::news::get(&dir, force.unwrap_or(false))).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn voice_start(app: AppHandle, c: C<'_>, locale: Option<String>) -> Result<(), String> {
    input::start(&app, &c.data_dir_path(), locale)
}
#[tauri::command]
fn voice_stop(app: AppHandle) {
    input::stop(&app)
}
#[tauri::command(async)]
fn save_paste(c: C<'_>, id: String, data: String, ext: String) -> Result<String, String> {
    input::save_paste(&c.data_dir_path(), &id, &data, &ext)
}
mod phone;
mod reach;
mod together;
mod speed;
mod brain_cmds;
mod prflow_cmds;
const TRAY: &str = "corral";

#[derive(Serialize, Clone)]
struct OutputEvt {
    id: String,
    run: u64,
    offset: u64,
    data: String,
}

#[derive(Serialize, Clone)]
struct ExitEvt {
    id: String,
    code: Option<u32>,
}

#[derive(Serialize, Clone)]
struct AgentEvt {
    id: String,
    kind: String,
    message: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct UsageEvt {
    profile_id: String,
    json: String,
}

#[derive(Serialize, Clone)]
struct DeltaEvt {
    id: String,
    text: String,
}

#[derive(Serialize)]
struct BufferDto {
    data: String,
    end: u64,
    run: u64,
}

fn sink(app: AppHandle) -> Sink {
    Arc::new(move |e| {
    // Structured requests and exits come straight here (not through the hook
    // watcher): keep the pending-approvals list in step with them.
    // "idle" too: a chat view that was stopped, or a request you turned down.
    let idle = matches!(&e, CoreEvent::Agent { kind, .. } if kind == "idle");
    if idle || matches!(e, CoreEvent::Exit { .. } | CoreEvent::Stream { .. }) {
        if let Some(core) = app.try_state::<Arc<Core>>() {
            core.track_approval(&e);
        }
    }
    match e {
        CoreEvent::Output { id, run, offset, data } => {
            let _ = app.emit("chat-output", OutputEvt { id, run, offset, data: STANDARD.encode(data) });
        }
        CoreEvent::Exit { id, code } => {
            if let Some(core) = app.try_state::<Arc<Core>>() {
                core.note_exited(&id);
            }
            let _ = app.emit("chat-exit", ExitEvt { id, code });
        }
        CoreEvent::Agent { id, kind, message } => {
            if let Some(core) = app.try_state::<Arc<Core>>() {
                core.note_event(&id, &kind, &message);
                match kind.as_str() {
                    "working" => core.mark_conversation(&id),
                    "stop" => core.record_turn(&id),
                    // Autopilot did something on its own: say so, even with the window closed.
                    "auto" => {
                        if allowed(&app, Kind::Autopilot) {
                            send_native(&app, "Corral".into(), message.clone(), Some(id.clone()), None);
                        }
                    }
                    "notification" if is_approval(&message) => notify_approval(&app, &core, &id),
                    "open" => {
                        if let Some(p) = core.chat_profile(&id) {
                            open_signin(&app, &p.id, &p.name, &message);
                        }
                    }
                    _ => {}
                }
            }
            let _ = app.emit("chat-agent", AgentEvt { id, kind, message });
        }
        CoreEvent::Usage { profile_id, json } => {
            let _ = app.emit("usage", UsageEvt { profile_id, json });
        }
        CoreEvent::Delta { id, text } => {
            let _ = app.emit("chat-delta", DeltaEvt { id, text });
        }
        CoreEvent::Stream { id, line } => {
            if line.contains("\"can_use_tool\"") {
                if let Some(core) = app.try_state::<Arc<Core>>() {
                    notify_approval(&app, &core, &id);
                }
            }
            let _ = app.emit("chat-stream", DeltaEvt { id, text: line });
        }
    }
    })
}

fn show_main(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

// ---- accounts & terminal chats -------------------------------------------

#[tauri::command(async)]
fn get_state(c: C<'_>) -> Snapshot {
    c.snapshot()
}
#[tauri::command]
fn add_profile(c: C<'_>, input: NewProfile) -> Result<Profile, String> {
    c.add_profile(input)
}
#[tauri::command]
fn update_profile(c: C<'_>, profile: Profile) -> Result<(), String> {
    c.update_profile(profile)
}
#[tauri::command(async)]
fn delete_profile(c: C<'_>, id: String) -> Result<(), String> {
    c.delete_profile(&id)
}
#[tauri::command]
async fn create_chat(c: C<'_>, profile_id: String, cwd: String, worktree: bool, model: Option<String>, name: Option<String>) -> Result<Chat, String> {
    // Worktree setup runs git, so keep it off the main thread.
    let core = c.inner().clone();
    blocking(move || core.create_chat_named(&profile_id, &cwd, worktree, model.as_deref(), name.as_deref())).await
}
#[tauri::command(async)]
fn new_folder_place(c: C<'_>, profile_id: String) -> Result<String, String> {
    c.new_folder_place(&profile_id)
}
#[tauri::command(async)]
fn new_folder(c: C<'_>, profile_id: String, parent: String, name: String) -> Result<String, String> {
    c.new_folder(&profile_id, &parent, &name)
}
#[tauri::command]
fn start_chat(app: AppHandle, c: C<'_>, id: String, cols: u16, rows: u16, resume: bool) -> Result<(), String> {
    c.start_chat(&id, cols, rows, resume, sink(app))
}
#[tauri::command]
fn write_chat(c: C<'_>, id: String, data: String) -> Result<(), String> {
    c.write(&id, data.as_bytes())
}
#[tauri::command]
fn resize_chat(c: C<'_>, id: String, cols: u16, rows: u16) -> Result<(), String> {
    c.resize(&id, cols, rows)
}
#[tauri::command]
fn stop_chat(c: C<'_>, id: String) {
    c.stop(&id)
}
#[tauri::command]
async fn archive_chat(c: C<'_>, id: String) -> Result<Option<String>, String> {
    let core = c.inner().clone();
    blocking(move || core.archive_chat(&id)).await
}
#[tauri::command]
async fn delete_chat(c: C<'_>, id: String) -> Result<Option<String>, String> {
    let core = c.inner().clone();
    blocking(move || core.delete_chat(&id)).await
}
#[tauri::command]
fn rename_chat(c: C<'_>, id: String, title: String) -> Result<(), String> {
    c.rename_chat(&id, &title)
}
/// Where each chat stands: a page that has just loaded missed the events.
#[tauri::command(async)]
fn live_states(c: C<'_>) -> Vec<corral_core::approvals::LiveState> {
    c.live_states()
}
#[tauri::command(async)]
fn chat_buffer(c: C<'_>, id: String) -> BufferDto {
    let (data, end, run) = c.attach(&id);
    BufferDto { data: STANDARD.encode(data), end, run }
}

/// Which kind of notification this is, to match the user's settings.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Approval,
    Finished,
    Autopilot,
    Other,
}

use corral_core::approvals::is_approval;

fn minutes(hhmm: &str) -> Option<u32> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Inside [from, to) local time; wraps past midnight (22:00–07:00).
fn in_quiet(from: Option<&str>, to: Option<&str>, now: u32) -> bool {
    let (Some(f), Some(t)) = (from.and_then(minutes), to.and_then(minutes)) else { return false };
    if f == t {
        return false;
    }
    if f < t { now >= f && now < t } else { now >= f || now < t }
}

fn allowed(app: &AppHandle, kind: Kind) -> bool {
    let Some(core) = app.try_state::<Arc<Core>>() else { return true };
    let p = core.snapshot().claude;
    let on = match kind {
        Kind::Approval => p.notify_approvals,
        Kind::Finished => p.notify_finished,
        Kind::Autopilot => p.notify_autopilot,
        Kind::Other => true,
    };
    use chrono::Timelike;
    let now = chrono::Local::now();
    on && !in_quiet(p.quiet_from.as_deref(), p.quiet_to.as_deref(), now.hour() * 60 + now.minute())
}

/// Native notification (shows as Corral, not Script Editor). Clicking it opens
/// the chat; an approval (`since` = which request) gets Allow / Deny. Waiting for the click
/// blocks, so each one gets its own thread.
fn send_native(app: &AppHandle, title: String, body: String, chat: Option<String>, approval: Option<u64>) {
    #[cfg(target_os = "macos")]
    {
        use mac_notification_sys::{MainButton, Notification, NotificationResponse};
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            let _ = mac_notification_sys::set_application("dev.ishanmalu.corral");
        });
        let app = app.clone();
        std::thread::spawn(move || {
            let mut n = Notification::new();
            n.title(&title).message(&body).wait_for_click(chat.is_some());
            if approval.is_some() && chat.is_some() {
                n.main_button(MainButton::SingleAction("Allow")).close_button("Deny");
            }
            let Ok(r) = n.send() else { return };
            let Some(chat) = chat else { return };
            // Only the request this notification showed: an old one must not answer a newer one.
            if let (Some(since), NotificationResponse::ActionButton(_) | NotificationResponse::CloseButton(_)) = (approval, &r) {
                let allow = matches!(r, NotificationResponse::ActionButton(_));
                if let Some(core) = app.try_state::<Arc<Core>>() {
                    if let Err(e) = core.answer_shown(&chat, since, allow) {
                        if allow {
                            send_native(&app, "Corral".into(), e, Some(chat), None);
                        }
                    }
                }
                return;
            }
            match r {
                NotificationResponse::Click | NotificationResponse::ActionButton(_) => {
                    let a2 = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        show_main(&a2);
                        let _ = a2.emit_to("main", "open-chat", chat);
                    });
                }
                _ => {}
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, title, body, chat, approval);
}

/// From the UI. Approvals are sent from the core side (with Allow / Deny), so
/// they're skipped here to avoid a second notification.
#[tauri::command]
fn notify(app: AppHandle, title: String, body: String, chat: Option<String>) {
    let kind = if body.starts_with("Finished") {
        Kind::Finished
    } else if is_approval(&body) || body.starts_with("Wants to use") {
        return;
    } else {
        Kind::Other
    };
    if allowed(&app, kind) {
        send_native(&app, title, body, chat, None);
    }
}

/// A chat started waiting for permission: one actionable notification per request.
fn notify_approval(app: &AppHandle, core: &Core, chat: &str) {
    static SEEN: std::sync::Mutex<Option<HashMap<String, u64>>> = std::sync::Mutex::new(None);
    let Some(a) = core.approvals().into_iter().find(|a| a.chat_id == chat) else { return };
    {
        let mut seen = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let m = seen.get_or_insert_with(HashMap::new);
        if m.get(chat) == Some(&a.since) {
            return;
        }
        m.insert(chat.to_string(), a.since);
    }
    if !allowed(app, Kind::Approval) {
        return;
    }
    // Nothing to show means nothing to allow from here: the notification opens the chat instead.
    let (body, since) = if a.detail.is_empty() { ("Open the chat to see what it's asking.".into(), None) } else { (format!("{}: {}", a.tool, a.detail), Some(a.since)) };
    send_native(app, format!("{} · needs approval", a.title), body, Some(chat.to_string()), since);
}

// ---- model chat (network work runs off the main thread) -------------------

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_models(provider: String) -> Result<Vec<models::ModelInfo>, String> {
    blocking(move || models::list(&provider)).await
}
#[tauri::command]
async fn provider_status(c: C<'_>) -> Result<HashMap<String, bool>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.providers())).await
}
#[tauri::command]
async fn set_key(provider: String, key: String) -> Result<(), String> {
    blocking(move || models::set_user_key(&provider, &key)).await
}
/// Whether an X key is saved (never the key itself).
#[tauri::command]
async fn x_key_set() -> Result<bool, String> {
    blocking(|| Ok(models::key_exists("x"))).await
}
/// Design runs in flight, so Stop and closing the studio end them.
static DESIGN_STOP: std::sync::Mutex<Vec<(String, Arc<std::sync::atomic::AtomicBool>)>> = std::sync::Mutex::new(vec![]);

/// Runs one design job under `job`, at most eight at a time.
async fn design_job<T: Send + 'static>(job: String, f: impl FnOnce(&std::sync::atomic::AtomicBool) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let mut l = DESIGN_STOP.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if l.len() >= 8 {
            return Err("Eight designs are already being made.".into());
        }
        l.push((job, flag.clone()));
    }
    let f2 = flag.clone();
    let r = blocking(move || f(&f2)).await;
    DESIGN_STOP.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|(_, x)| !Arc::ptr_eq(x, &flag));
    r
}
#[tauri::command]
fn design_stop(c: C<'_>, job: String) {
    for (j, f) in DESIGN_STOP.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter() {
        if *j == job {
            f.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    c.design_cancel(&job);
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn design_svg(c: C<'_>, job: String, provider: String, model: String, brief: String, kind: String, n: usize, more_like: Option<String>, folder: Option<String>) -> Result<corral_core::design::Variant, String> {
    let core = c.inner().clone();
    design_job(job, move |stop| {
        let brand = folder.as_deref().and_then(|f| corral_core::design::brand_hint(&corral_core::design::brand_get(f)));
        Ok(corral_core::design::svg_variant(&core, &provider, &model, &brief, &kind, n, more_like.as_deref(), brand.as_deref(), stop))
    })
    .await
}
#[tauri::command]
async fn design_ui(c: C<'_>, job: String, ask: corral_core::design::UiAsk, meta: corral_core::designs::Meta) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.design_make(&job, &ask, meta)).await
}
/// Options on the shelf, so the ones asked for from the phone show up here too.
#[tauri::command(async)]
fn designs_list(c: C<'_>) -> Vec<serde_json::Value> {
    c.designs()
}
#[tauri::command(async)]
fn design_get(c: C<'_>, id: String) -> Option<corral_core::designs::Made> {
    c.design_get(&id)
}
#[tauri::command]
fn design_remove(c: C<'_>, id: String) {
    c.design_remove(&id);
}
#[tauri::command]
async fn design_skills(c: C<'_>, folder: Option<String>) -> Result<Vec<corral_core::design::Skill>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.design_skills(folder.as_deref()))).await
}
#[tauri::command]
async fn design_save_html(folder: String, name: String, html: String) -> Result<String, String> {
    blocking(move || corral_core::design::save_html(&folder, &name, &html)).await
}
#[tauri::command(async)]
fn brand_get(folder: String) -> corral_core::design::Brand {
    corral_core::design::brand_get(&folder)
}
#[tauri::command]
fn brand_set(folder: String, brand: corral_core::design::Brand) -> Result<corral_core::design::Brand, String> {
    corral_core::design::brand_set(&folder, brand)
}
#[tauri::command]
async fn design_export_icons(folder: String, svg: String) -> Result<Vec<String>, String> {
    blocking(move || corral_core::design::export_icons(&folder, &svg)).await
}
#[tauri::command]
async fn design_save(folder: String, name: String, svg: String) -> Result<String, String> {
    blocking(move || corral_core::design::save(&folder, &name, &svg)).await
}
#[tauri::command]
async fn agent_runs(c: C<'_>) -> Result<Vec<corral_core::templates::RunView>, String> {
    let c = c.inner().clone();
    blocking(move || Ok(c.agent_runs())).await
}
#[tauri::command]
async fn agent_run_keep(c: C<'_>, id: String) -> Result<String, String> {
    let c = c.inner().clone();
    blocking(move || c.agent_run_keep(&id)).await
}
#[tauri::command]
async fn agent_run_discard(c: C<'_>, id: String) -> Result<Option<String>, String> {
    let c = c.inner().clone();
    blocking(move || c.agent_run_discard(&id)).await
}
#[tauri::command(async)]
fn spend_get() -> models::Spend {
    models::spend()
}
#[tauri::command]
fn spend_set_cap(provider: String, cap: Option<u32>) -> Result<models::Spend, String> {
    models::set_cap(&provider, cap)
}
#[tauri::command(async)]
fn project_notes_get(c: C<'_>, folder: String) -> String {
    c.project_notes(&folder)
}
#[tauri::command]
fn project_notes_set(c: C<'_>, folder: String, text: String) -> Result<(), String> {
    c.set_project_notes(&folder, &text)
}
/// A LaunchAgent that opens Corral when you log in (so scheduled agents keep running).
fn login_plist() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/LaunchAgents/dev.ishanmalu.corral.login.plist")
}
#[tauri::command]
fn login_item_get() -> bool {
    login_plist().exists()
}
#[tauri::command]
fn login_item_set(on: bool) -> Result<(), String> {
    let p = login_plist();
    if !on {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    }
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>dev.ishanmalu.corral.login</string>
<key>ProgramArguments</key><array><string>/usr/bin/open</string><string>-g</string><string>-b</string><string>dev.ishanmalu.corral</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>
"#).map_err(|e| e.to_string())
}
#[tauri::command]
async fn set_custom_url(url: String) -> Result<(), String> {
    blocking(move || models::set_custom_url(&url)).await
}
#[tauri::command]
async fn delete_key(provider: String) -> Result<(), String> {
    blocking(move || models::delete_user_key(&provider)).await
}
// ---- review: changes, commit, merge, PR (git runs off the main thread) -----

#[tauri::command]
async fn chat_changes(c: C<'_>, id: String) -> Result<corral_core::worktree::Changes, String> {
    let core = c.inner().clone();
    blocking(move || core.chat_changes(&id)).await
}
#[tauri::command]
async fn chat_commit(c: C<'_>, id: String, message: String) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.chat_commit(&id, &message)).await
}
#[tauri::command]
async fn chat_merge(c: C<'_>, id: String) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.chat_merge(&id)).await
}
// ---- task board, templates, projects (corral_core::tasks / templates) ----
#[tauri::command(async)]
fn tasks_board(c: C<'_>) -> corral_core::tasks::Board {
    c.task_board()
}
#[tauri::command]
async fn task_save(c: C<'_>, input: corral_core::tasks::TaskInput) -> Result<corral_core::tasks::Task, String> {
    let core = c.inner().clone();
    blocking(move || core.task_save(input)).await
}
#[tauri::command]
fn task_delete(c: C<'_>, id: String) -> Result<(), String> {
    c.task_delete(&id)
}
#[tauri::command]
async fn task_pictures(c: C<'_>, id: String) -> Result<Vec<String>, String> {
    let core = c.inner().clone();
    blocking(move || core.task_pictures(&id)).await
}
#[tauri::command]
async fn task_start(c: C<'_>, id: String) -> Result<corral_core::tasks::Task, String> {
    let core = c.inner().clone();
    blocking(move || core.task_start(&id)).await
}
#[tauri::command]
async fn task_move(c: C<'_>, id: String, status: String, before: Option<String>) -> Result<corral_core::tasks::Task, String> {
    let core = c.inner().clone();
    blocking(move || core.task_move(&id, &status, before.as_deref())).await
}
#[tauri::command]
async fn task_done(c: C<'_>, id: String, merge: bool) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.task_done(&id, merge)).await
}
#[tauri::command]
async fn task_set_auto(c: C<'_>, enabled: bool, max: u32) -> Result<corral_core::tasks::Board, String> {
    let core = c.inner().clone();
    blocking(move || core.task_set_auto(enabled, max)).await
}
#[tauri::command]
async fn task_set_collect(c: C<'_>, on: bool) -> Result<corral_core::tasks::Board, String> {
    let core = c.inner().clone();
    blocking(move || core.task_set_collect(on)).await
}
#[tauri::command]
async fn left_continue(c: C<'_>, chat: String) -> Result<usize, String> {
    let core = c.inner().clone();
    blocking(move || core.left_continue(&chat)).await
}
// ---- lean mode + custom / commands ----
#[tauri::command(async)]
fn lean_get(c: C<'_>, profile: String) -> corral_core::lean::LeanSettings {
    c.lean_settings(&profile)
}
#[tauri::command]
fn lean_set(c: C<'_>, profile: String, settings: corral_core::lean::LeanSettings) -> Result<(), String> {
    c.set_lean_settings(&profile, settings)
}
#[tauri::command]
fn chat_lean_set(c: C<'_>, id: String, on: Option<bool>, mcp: Option<Vec<String>>) -> Result<corral_core::Auto, String> {
    c.set_chat_lean(&id, on, mcp)
}
#[tauri::command]
async fn lean_budget(c: C<'_>, id: String, budget: Option<corral_core::lean::Budget>) -> Result<corral_core::Auto, String> {
    let core = c.inner().clone();
    blocking(move || core.set_budget(&id, budget)).await
}
#[tauri::command]
async fn compact_chat(c: C<'_>, id: String) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.compact_now(&id)).await
}
#[tauri::command]
async fn claude_md_check(c: C<'_>, id: String) -> Result<corral_core::lean::MdCheck, String> {
    let core = c.inner().clone();
    blocking(move || core.claude_md_check(&id)).await
}
#[tauri::command(async)]
fn commands_list(c: C<'_>) -> corral_core::commands::Commands {
    c.commands()
}
#[tauri::command]
async fn command_save(c: C<'_>, command: corral_core::commands::UserCommand) -> Result<corral_core::commands::Commands, String> {
    let core = c.inner().clone();
    blocking(move || core.command_save(command)).await
}
#[tauri::command]
async fn command_delete(c: C<'_>, id: String) -> Result<corral_core::commands::Commands, String> {
    let core = c.inner().clone();
    blocking(move || core.command_delete(&id)).await
}
#[tauri::command]
async fn command_expand(c: C<'_>, id: String, name: String, args: String, selection: String) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.command_expand(&id, &name, &args, &selection)).await
}
#[tauri::command]
async fn command_sync(c: C<'_>, on: bool) -> Result<Vec<(String, corral_core::commands::SyncReport)>, String> {
    let core = c.inner().clone();
    blocking(move || core.set_command_sync(on)).await
}
#[tauri::command(async)]
fn templates_list(c: C<'_>) -> Vec<corral_core::templates::Template> {
    c.templates()
}
#[tauri::command]
fn template_save(c: C<'_>, template: corral_core::templates::Template) -> Result<corral_core::templates::Template, String> {
    c.template_save(template)
}
#[tauri::command]
fn template_delete(c: C<'_>, id: String) -> Result<(), String> {
    c.template_delete(&id)
}
#[tauri::command]
fn template_from_chat(c: C<'_>, id: String, name: String, prompt: String) -> Result<corral_core::templates::Template, String> {
    c.template_from_chat(&id, &name, &prompt)
}
#[tauri::command]
async fn template_use(c: C<'_>, id: String, folder: Option<String>) -> Result<corral_core::Chat, String> {
    let core = c.inner().clone();
    blocking(move || core.template_use(&id, folder.as_deref())).await
}
#[tauri::command]
async fn chat_projects(c: C<'_>) -> Result<std::collections::HashMap<String, String>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.chat_projects())).await
}

#[tauri::command]
async fn mcp_save(c: C<'_>, server: corral_core::McpServer, secrets: HashMap<String, String>) -> Result<corral_core::McpServer, String> {
    let core = c.inner().clone();
    blocking(move || core.mcp_save(server, secrets)).await
}
#[tauri::command]
async fn mcp_delete(c: C<'_>, id: String) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.mcp_delete(&id)).await
}
#[tauri::command(async)]
fn blood_browser_installed() -> bool {
    Core::blood_browser_installed()
}
#[tauri::command]
fn mcp_toggle(c: C<'_>, id: String, profile_id: String, on: bool) -> Result<(), String> {
    c.mcp_toggle(&id, &profile_id, on)
}

#[tauri::command(async)]
fn purge_archived(c: C<'_>) -> Result<usize, String> {
    c.purge_archived()
}
#[tauri::command]
fn clear_stats(c: C<'_>) -> Result<(), String> {
    c.clear_stats()
}
#[tauri::command(async)]
fn data_info(c: C<'_>) -> (String, usize) {
    (c.data_dir(), c.archived_count())
}

/// Links ~/.local/bin/corral to this app, so `corral` works in any terminal.
#[tauri::command]
fn install_cli() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if !exe.to_string_lossy().contains(".app/Contents/MacOS/") {
        return Err("Run the installed Corral.app to install the command.".into());
    }
    let home = std::env::var_os("HOME").ok_or("No home folder")?;
    let bin = std::path::Path::new(&home).join(".local/bin");
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let link = bin.join("corral");
    if link.exists() || link.symlink_metadata().is_ok() {
        let target = std::fs::read_link(&link).map_err(|_| format!("{} exists and isn't Corral's link — not touching it.", link.display()))?;
        if !target.to_string_lossy().contains("Corral.app") {
            return Err(format!("{} points somewhere else — not touching it.", link.display()));
        }
        std::fs::remove_file(&link).map_err(|e| e.to_string())?;
    }
    std::os::unix::fs::symlink(&exe, &link).map_err(|e| e.to_string())?;
    Ok(link.to_string_lossy().into_owned())
}

#[tauri::command(async)]
fn archived_chats(c: C<'_>) -> Vec<corral_core::Chat> {
    c.archived_chats()
}

#[tauri::command]
async fn restore_chat(c: C<'_>, id: String) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.restore_chat(&id)).await
}

/// Settings › Storage: build folders and worktrees of your projects, with their size.
#[tauri::command]
async fn storage_scan(c: C<'_>) -> Result<Vec<corral_core::StorageItem>, String> {
    let core = c.inner().clone();
    blocking(move || core.storage_scan()).await
}

#[tauri::command]
async fn storage_clear(c: C<'_>, paths: Vec<String>) -> Result<corral_core::Cleared, String> {
    let core = c.inner().clone();
    blocking(move || core.storage_clear(&paths)).await
}

#[tauri::command]
async fn storage_folders(c: C<'_>) -> Result<Vec<String>, String> {
    Ok(c.storage_folders())
}

#[tauri::command]
async fn storage_add_folder(c: C<'_>, path: String) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.storage_add_folder(&path)).await
}

#[tauri::command]
async fn storage_remove_folder(c: C<'_>, path: String) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.storage_remove_folder(&path)).await
}

/// Setup guide: look again for agents installed since launch.
#[tauri::command]
async fn rescan_agents(c: C<'_>) -> Result<bool, String> {
    let core = c.inner().clone();
    blocking(move || core.rescan_agents()).await
}

// ---- autopilot: queue, continue at reset, task runs, moving accounts ----------

#[tauri::command(async)]
fn usage_history(c: C<'_>) -> HashMap<String, Vec<corral_core::Sample>> {
    c.usage_history()
}

#[tauri::command]
fn queue_prompt(c: C<'_>, id: String, text: String) -> Result<corral_core::Auto, String> {
    c.queue_prompt(&id, &text)
}

#[tauri::command]
fn set_queue(c: C<'_>, id: String, queue: Vec<String>) -> Result<corral_core::Auto, String> {
    c.set_queue(&id, queue)
}

/// at: null cancels; 0 = this account's next reset; else a time in ms.
#[tauri::command]
fn set_resume(c: C<'_>, id: String, at: Option<u64>) -> Result<corral_core::Auto, String> {
    c.set_resume(&id, at)
}

#[tauri::command]
async fn start_run(c: C<'_>, id: String, prompt: String, max: u32) -> Result<corral_core::Auto, String> {
    let core = c.inner().clone();
    blocking(move || core.start_run(&id, &prompt, max)).await
}

#[tauri::command]
fn stop_run(c: C<'_>, id: String) -> Result<corral_core::Auto, String> {
    c.stop_run(&id)
}

#[tauri::command]
async fn send_prompt(c: C<'_>, id: String, text: String) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.send_prompt(&id, &text)).await
}

#[tauri::command]
async fn move_chat(c: C<'_>, id: String, to: String) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.move_chat(&id, &to)).await
}

#[tauri::command]
async fn chat_tokens(c: C<'_>, ids: Vec<String>) -> Result<HashMap<String, Vec<(String, corral_core::Tokens)>>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.chat_tokens(&ids))).await
}

// ---- insights: PR comments, weekly report, session replay ------------------

#[tauri::command]
async fn pr_status(c: C<'_>, id: String) -> Result<Option<corral_core::github::PrStatus>, String> {
    let core = c.inner().clone();
    blocking(move || core.chat_pr_status(&id)).await
}
#[tauri::command]
async fn pr_send(c: C<'_>, id: String, number: u64, comments: Vec<corral_core::github::PrComment>, queue: bool) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.chat_pr_send(&id, number, comments, queue)).await
}
#[tauri::command]
async fn weekly_report(c: C<'_>) -> Result<corral_core::WeeklyReport, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.weekly_report())).await
}
#[tauri::command]
async fn chat_replay(c: C<'_>, id: String) -> Result<corral_core::replay::Replay, String> {
    let core = c.inner().clone();
    blocking(move || core.chat_replay(&id)).await
}

/// Permission requests waiting on you, across every chat.
#[tauri::command(async)]
fn approvals(c: C<'_>) -> Vec<corral_core::Approval> {
    c.approvals()
}

#[tauri::command]
fn answer_approval(c: C<'_>, id: String, allow: bool, since: Option<u64>) -> Result<(), String> {
    // `since`: the request you were shown. A newer one isn't answered by an old click.
    match since {
        Some(s) => c.answer_shown(&id, s, allow),
        None => c.answer_approval(&id, allow),
    }
}

#[tauri::command]
async fn chat_review(c: C<'_>, id: String) -> Result<corral_core::review::Review, String> {
    let core = c.inner().clone();
    blocking(move || core.chat_review(&id)).await
}

#[tauri::command]
async fn chat_apply_review(c: C<'_>, id: String, fingerprint: String, decisions: Vec<corral_core::review::Decision>) -> Result<corral_core::review::ApplyResult, String> {
    let core = c.inner().clone();
    blocking(move || core.chat_apply_review(&id, &fingerprint, &decisions)).await
}

#[tauri::command]
async fn chat_review_count(c: C<'_>, id: String) -> Result<usize, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.chat_review_count(&id))).await
}

/// How full each Claude chat's context window is.
#[tauri::command]
async fn chat_context(c: C<'_>, ids: Vec<String>) -> Result<HashMap<String, corral_core::ContextUse>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.chat_context(&ids))).await
}

#[tauri::command]
fn set_daily(c: C<'_>, id: String, at: Option<String>, prompt: String) -> Result<corral_core::Auto, String> {
    c.set_daily(&id, at, &prompt)
}

// ---- usage smarts (corral-core/src/routing.rs) ----

#[tauri::command]
async fn route_accounts(c: C<'_>, agent: String, folder: Option<String>, model: Option<String>) -> Result<Vec<corral_core::routing::Headroom>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.route(&agent, folder.as_deref(), model.as_deref()))).await
}

#[tauri::command]
async fn routed_profile(c: C<'_>, profile: String, folder: String, model: Option<String>) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.routed_profile(&profile, &folder, model.as_deref()))).await
}

#[tauri::command]
async fn limit_forecasts(c: C<'_>) -> Result<HashMap<String, corral_core::routing::Forecast>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.forecasts())).await
}

#[tauri::command(async)]
fn smart_routing(c: C<'_>) -> bool {
    c.smart_routing()
}

#[tauri::command]
fn set_smart_routing(c: C<'_>, on: bool) -> Result<(), String> {
    c.set_smart_routing(on)
}

#[tauri::command]
async fn handoff_chat(c: C<'_>, id: String, to: Option<String>) -> Result<corral_core::Chat, String> {
    let core = c.inner().clone();
    blocking(move || core.handoff_chat(&id, to.as_deref())).await
}

// ---- automation (corral-core/src/automation.rs) ----

#[tauri::command]
async fn start_run_until(c: C<'_>, id: String, prompt: String, max: u32, check: String) -> Result<corral_core::Auto, String> {
    let core = c.inner().clone();
    blocking(move || core.start_run_until(&id, &prompt, max, &check)).await
}

#[tauri::command]
async fn add_schedule(c: C<'_>, id: String, text: String) -> Result<corral_core::Auto, String> {
    let core = c.inner().clone();
    blocking(move || core.add_schedule(&id, &text)).await
}

#[tauri::command]
fn set_schedules(c: C<'_>, id: String, schedules: Vec<corral_core::automation::Schedule>) -> Result<corral_core::Auto, String> {
    c.set_schedules(&id, schedules)
}

#[tauri::command]
async fn set_review_gate(c: C<'_>, id: String, on: bool) -> Result<corral_core::Auto, String> {
    let core = c.inner().clone();
    blocking(move || core.set_review_gate(&id, on)).await
}

#[tauri::command(async)]
fn review_notes(c: C<'_>, id: String) -> Option<corral_core::automation::Notes> {
    c.review_notes(&id)
}

#[tauri::command(async)]
fn plan_status(c: C<'_>) -> HashMap<String, corral_core::automation::PlanStatus> {
    c.plan_status()
}

/// Every chat paused for a limit continues now (own account, or the one with most room).
#[tauri::command]
async fn continue_all(c: C<'_>) -> Result<usize, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.continue_all())).await
}

/// Fresh usage now (the panel calls this when it opens). Free: no model call.
#[tauri::command]
async fn refresh_usage(c: C<'_>) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || {
        core.refresh_claude_usage();
        Ok(())
    })
    .await
}

// ---- structured chats -----------------------------------------------------

#[tauri::command]
fn set_claude_prefs(c: C<'_>, prefs: corral_core::ClaudePrefs) -> Result<(), String> {
    c.set_claude_prefs(prefs)
}
#[tauri::command(async)]
fn folder_info(c: C<'_>, profile_id: String) -> Vec<corral_core::FolderInfo> {
    c.folder_info(&profile_id)
}
#[tauri::command]
async fn token_stats(c: C<'_>) -> Result<corral_core::TokenStats, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.token_stats())).await
}
#[tauri::command]
fn reorder(c: C<'_>, ids: Vec<String>) -> Result<(), String> {
    c.reorder(&ids)
}
#[tauri::command]
fn clear_restorable(c: C<'_>) {
    c.clear_restorable()
}
#[tauri::command]
fn set_view(c: C<'_>, id: String, structured: bool) -> Result<(), String> {
    c.set_view(&id, structured)
}
#[tauri::command]
fn make_structured(c: C<'_>, id: String) -> Result<(), String> {
    c.make_structured(&id)
}
#[tauri::command(async)]
fn structured_history(c: C<'_>, id: String) -> Vec<String> {
    c.structured_history(&id)
}
#[tauri::command]
async fn structured_send(app: AppHandle, c: C<'_>, id: String, text: String) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.structured_send(&id, &text, sink(app))).await
}
#[tauri::command]
fn structured_answer(app: AppHandle, c: C<'_>, id: String, request_id: String, allow: bool, input: serde_json::Value, always: Option<serde_json::Value>) -> Result<(), String> {
    c.structured_answer(&id, &request_id, allow, input, always, sink(app))
}
#[tauri::command]
fn structured_stop(c: C<'_>, id: String) {
    c.structured_stop(&id)
}
#[tauri::command(async)]
fn extensions_list(c: C<'_>) -> Vec<corral_core::extensions::Extension> {
    c.extensions()
}
#[tauri::command]
fn extension_set(c: C<'_>, kind: String, name: String, on: bool) -> Result<(), String> {
    c.set_extension(&kind, &name, on)
}
#[tauri::command]
fn chat_options(c: C<'_>, id: String, model: Option<String>, mode: Option<String>) -> Result<(), String> {
    c.set_chat_options(&id, model, mode)
}
#[tauri::command]
fn structured_mode(c: C<'_>, id: String, mode: String) -> Result<(), String> {
    c.structured_set_mode(&id, &mode)
}

#[tauri::command(async)]
fn chat_history(c: C<'_>, id: String) -> Vec<models::Msg> {
    c.chat_history(&id)
}
#[tauri::command]
fn chat_send(app: AppHandle, c: C<'_>, id: String, text: String, images: Option<Vec<String>>) -> Result<(), String> {
    c.chat_send(&id, &text, images.unwrap_or_default(), sink(app))
}
#[tauri::command]
fn chat_cancel(c: C<'_>, id: String) {
    c.chat_cancel(&id)
}

// ---- web chats: the provider's own site, embedded, one sign-in store each ---

const SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Safari/605.1.15";

fn web_label(profile_id: &str) -> String {
    format!("web-{profile_id}")
}

/// Stable per-account WebKit data store, so each web chat keeps its own sign-in.
fn store_id(profile_id: &str) -> [u8; 16] {
    use std::hash::{Hash, Hasher};
    let mut out = [0u8; 16];
    for (i, salt) in ["corral-web-a", "corral-web-b"].iter().enumerate() {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (salt, profile_id).hash(&mut h);
        out[i * 8..i * 8 + 8].copy_from_slice(&h.finish().to_le_bytes());
    }
    out
}

fn hide_web_except(app: &AppHandle, keep: Option<&str>) {
    for (label, wv) in app.webviews() {
        if label.starts_with("web-") && Some(label.as_str()) != keep {
            let _ = wv.hide();
        }
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn web_show(app: AppHandle, c: C<'_>, profile_id: String, x: f64, y: f64, w: f64, h: f64) -> Result<(), String> {
    let label = web_label(&profile_id);
    hide_web_except(&app, Some(&label));
    let (pos, size) = (LogicalPosition::new(x, y), LogicalSize::new(w.max(1.0), h.max(1.0)));
    if let Some(wv) = app.get_webview(&label) {
        wv.set_position(pos).map_err(|e| e.to_string())?;
        wv.set_size(size).map_err(|e| e.to_string())?;
        return wv.show().map_err(|e| e.to_string());
    }
    let url: tauri::Url = c.web_url(&profile_id)?.parse().map_err(|_| "Bad address".to_string())?;
    let window = app.get_window("main").ok_or("Main window missing")?;
    let popup_app = app.clone();
    let builder = WebviewBuilder::new(&label, WebviewUrl::External(url))
        .data_store_identifier(store_id(&profile_id))
        .user_agent(SAFARI_UA)
        // Sign-in popups ("Continue with Google") open as a small window sharing this tab's store.
        .on_new_window(move |url, features| {
            static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            match tauri::WebviewWindowBuilder::new(&popup_app, format!("webpop-{n}"), WebviewUrl::External("about:blank".parse().unwrap()))
                .window_features(features)
                .title(url.host_str().unwrap_or("Sign in"))
                .inner_size(520.0, 700.0)
                .build()
            {
                Ok(window) => NewWindowResponse::Create { window },
                Err(_) => NewWindowResponse::Deny,
            }
        });
    window.add_child(builder, pos, size).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn web_hide(app: AppHandle) {
    hide_web_except(&app, None);
}

#[tauri::command]
fn web_nav(app: AppHandle, c: C<'_>, profile_id: String, action: String) -> Result<(), String> {
    let wv = app.get_webview(&web_label(&profile_id)).ok_or("Not open")?;
    match action.as_str() {
        "back" => wv.eval("history.back()"),
        "forward" => wv.eval("history.forward()"),
        "reload" => wv.reload(),
        "home" => wv.navigate(c.web_url(&profile_id)?.parse().map_err(|_| "Bad address".to_string())?),
        _ => return Err("Unknown action".into()),
    }
    .map_err(|e| e.to_string())
}

/// Closes the tab and deletes that account's cookies and site data (signs it out).
#[tauri::command]
async fn web_close(app: AppHandle, profile_id: String) -> Result<(), String> {
    if let Some(wv) = app.get_webview(&web_label(&profile_id)) {
        let _ = wv.close();
    }
    app.remove_data_store(store_id(&profile_id)).await.map_err(|e| e.to_string())
}

/// Sign-in links from an agent open here: a small window with its own private
/// cookie store per account, so each account signs in with its own Google login.
fn open_signin(app: &AppHandle, profile_id: &str, name: &str, url: &str) {
    let Ok(parsed) = url.parse::<tauri::Url>() else { return };
    let ok = parsed.scheme() == "https"
        || (parsed.scheme() == "http" && matches!(parsed.host_str(), Some("localhost") | Some("127.0.0.1")));
    if !ok {
        return;
    }
    // Agents open sign-in pages by themselves only on known sign-in hosts; anything else
    // could be a page a prompt-injected agent wants you to type a password into.
    const SIGNIN_HOSTS: [&str; 12] = ["claude.ai", "console.anthropic.com", "auth.openai.com", "chatgpt.com", "platform.openai.com", "accounts.google.com", "github.com", "login.microsoftonline.com", "auth.cursor.com", "x.ai", "accounts.x.ai", "localhost"];
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    let known = host == "127.0.0.1" || SIGNIN_HOSTS.iter().any(|h| host == *h || host.ends_with(&format!(".{h}")));
    if !known {
        send_native(app, format!("{name} wants to open a page"), format!("{host} isn't a known sign-in site, so Corral didn't open it. The link is in the chat."), None, None);
        return;
    }
    // Your choice in Settings › Accounts: a real browser instead of Corral's window.
    let pick = signin_pick(app);
    if pick != "corral" {
        let mut c = std::process::Command::new("open");
        if pick != "default" {
            c.args(["-a", &pick]);
        }
        // Wait for `open`: if that browser is gone, fall back to Corral's window instead of losing the link.
        if c.arg(url).status().map(|s| s.success()).unwrap_or(false) {
            return;
        }
    }
    let label = format!("signin-{profile_id}");
    let title = format!("Sign in · {name}");
    let store = store_id(&format!("signin-{profile_id}"));
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = app2.get_webview_window(&label) {
            let _ = w.navigate(parsed);
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let popup_app = app2.clone();
        let _ = tauri::WebviewWindowBuilder::new(&app2, &label, WebviewUrl::External(parsed))
            .title(&title)
            .inner_size(560.0, 760.0)
            .data_store_identifier(store)
            .user_agent(SAFARI_UA)
            .on_new_window(move |url, features| {
                static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                match tauri::WebviewWindowBuilder::new(&popup_app, format!("signinpop-{n}"), WebviewUrl::External("about:blank".parse().unwrap()))
                    .window_features(features)
                    .title(url.host_str().unwrap_or("Sign in"))
                    .build()
                {
                    Ok(window) => NewWindowResponse::Create { window },
                    Err(_) => NewWindowResponse::Deny,
                }
            })
            .build();
    });
}

// ---- menu bar -------------------------------------------------------------

fn tray_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("menubar-off"))
}

/// The icon shows unless it was turned off in Settings.
fn tray_on(app: &AppHandle) -> bool {
    !tray_file(app).is_some_and(|f| f.exists())
}

#[tauri::command]
fn tray_get(app: AppHandle) -> bool {
    tray_on(&app)
}

#[tauri::command]
fn tray_show(app: AppHandle, on: bool) -> Result<(), String> {
    let file = tray_file(&app).ok_or("No data folder")?;
    if on {
        if let Err(e) = std::fs::remove_file(&file) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e.to_string());
            }
        }
    } else {
        std::fs::write(&file, "").map_err(|e| e.to_string())?;
        if let Some(w) = app.get_webview_window(PANEL) {
            let _ = w.hide();
        }
    }
    app.tray_by_id(TRAY).ok_or("Menu bar item missing")?.set_visible(on).map_err(|e| e.to_string())
}

/// The icon's title: only shows a count when something waits for you.
#[tauri::command]
fn update_tray(app: AppHandle, title: String) -> Result<(), String> {
    let tray = app.tray_by_id(TRAY).ok_or("Menu bar item missing")?;
    tray.set_title(if title.is_empty() { None } else { Some(title) }).map_err(|e| e.to_string())
}

/// The app menu. Shortcuts live here so they work wherever focus is — inside a
/// terminal, a model chat, or a web tab like Kimi.
/// `keys` holds what Settings → Shortcuts says ("" = none); the rest keep the standard ones.
fn app_menu(app: &AppHandle, keys: &std::collections::HashMap<String, String>) -> tauri::Result<Menu<tauri::Wry>> {
    type P = PredefinedMenuItem<tauri::Wry>;
    let item = |id: &str, text: &str, acc: &str| {
        let acc = keys.get(id).map_or(acc, String::as_str);
        MenuItem::with_id(app, id, text, true, (!acc.is_empty()).then_some(acc))
    };
    let corral = Submenu::with_items(
        app,
        "Corral",
        true,
        &[
            &P::about(app, Some("About Corral"), None)?,
            &P::separator(app)?,
            &item("settings", "Settings…", "CmdOrCtrl+,")?,
            &P::separator(app)?,
            &P::hide(app, None)?,
            &P::hide_others(app, None)?,
            &P::separator(app)?,
            &item("quit", "Quit Corral", "CmdOrCtrl+Q")?,
            &item("quit-all", "Quit and Stop Agents", "")?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[&P::undo(app, None)?, &P::redo(app, None)?, &P::separator(app)?, &P::cut(app, None)?, &P::copy(app, None)?, &P::paste(app, None)?, &P::select_all(app, None)?],
    )?;
    let chat = Submenu::with_items(
        app,
        "Chat",
        true,
        &[
            &item("new", "New Chat…", "CmdOrCtrl+N")?,
            &item("jump", "Jump To…", "CmdOrCtrl+K")?,
            &item("next", "Next That Needs You", "CmdOrCtrl+J")?,
            &P::separator(app)?,
            &item("review", "Show Changes", "CmdOrCtrl+D")?,
            &item("split", "Split View", "CmdOrCtrl+Shift+S")?,
            &P::separator(app)?,
            &item("terminal", "New Terminal", "CmdOrCtrl+T")?,
            &item("brain", "Brain", "CmdOrCtrl+B")?,
            &item("board", "Task Board", "CmdOrCtrl+Shift+T")?,
            &item("agents", "Agents", "CmdOrCtrl+Shift+A")?,
            &item("design", "Design Studio", "CmdOrCtrl+Shift+D")?,
            &item("inbox", "Inbox", "CmdOrCtrl+Shift+J")?,
            &P::separator(app)?,
            &item("archive", "Archive Chat", "CmdOrCtrl+W")?,
        ],
    )?;
    let go = Submenu::new(app, "Go", true)?;
    go.append(&item("home", "Home", "CmdOrCtrl+0")?)?;
    go.append(&P::separator(app)?)?;
    // One setting for all nine, saved as the first: "Cmd+1".
    let first = keys.get("go").map_or("CmdOrCtrl+1", String::as_str);
    for n in 1..=9 {
        let acc = first.strip_suffix('1').map(|m| format!("{m}{n}")).unwrap_or_default();
        go.append(&item(&format!("go:{n}"), &format!("Chat {n}"), &acc)?)?;
    }
    let window = Submenu::with_items(
        app,
        "Window",
        true,
        &[&P::minimize(app, None)?, &P::fullscreen(app, None)?, &item("close", "Close Window", "CmdOrCtrl+Shift+W")?],
    )?;
    let help = Submenu::with_items(app, "Help", true, &[&MenuItem::with_id(app, "help:tour", "Corral Tour", true, None::<&str>)?, &MenuItem::with_id(app, "help:report", "Error Report…", true, None::<&str>)?])?;
    Menu::with_items(app, &[&corral, &edit, &chat, &go, &window, &help])
}

/// Puts the shortcuts from Settings in the app menu.
#[tauri::command]
fn menu_keys(app: AppHandle, keys: std::collections::HashMap<String, String>) -> Result<(), String> {
    let menu = app_menu(&app, &keys).map_err(|e| e.to_string())?;
    app.set_menu(menu).map(|_| ()).map_err(|e| e.to_string())
}

/// Any chat has a live agent: a terminal, a chat view or a model answering.
fn agents_running(app: &AppHandle) -> bool {
    app.try_state::<Arc<Core>>().is_some_and(|c| {
        let s = c.snapshot();
        !s.running.is_empty() || !s.streaming.is_empty() || !c.structured_running().is_empty()
    })
}

/// ⌘Q with agents running keeps them alive: Corral steps back to the menu bar.
/// The menu bar's "Quit Corral" really quits (and stops them).
fn soft_quit(app: &AppHandle) {
    if !agents_running(app) {
        app.exit(0);
        return;
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    // Without the menu bar icon the Dock is the only way back in, so stay there.
    let how = if tray_on(app) {
        #[cfg(target_os = "macos")]
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
        "Open it from the menu bar; quit there to stop them."
    } else {
        "Open it from the Dock. Corral menu › Quit and Stop Agents ends them."
    };
    send_native(app, "Corral is still running".into(), format!("Your agents keep working. {how}"), None, None);
}

fn on_app_menu(app: &AppHandle, id: &str) {
    match id {
        "quit" => soft_quit(app),
        "quit-all" => app.exit(0),
        "close" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.hide();
            }
        }
        "settings" | "new" | "jump" | "next" | "archive" | "home" | "review" | "split" | "terminal" | "brain" | "board" | "inbox" | "agents" | "design" => send_command(app, id),
        x if x.starts_with("go:") || x.starts_with("help:") => send_command(app, x),
        _ => {}
    }
}

/// Hand a command to the UI and give it keyboard focus (a web tab may have it).
fn send_command(app: &AppHandle, id: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_focus();
    }
    let _ = app.emit("menu", id.to_string());
}

const PANEL: &str = "panel";
const PANEL_W: f64 = 320.0;

/// The menu bar panel: a small translucent popover rendered by the same UI.
fn setup_panel(app: &AppHandle) -> tauri::Result<()> {
    tauri::WebviewWindowBuilder::new(app, PANEL, WebviewUrl::App("index.html".into()))
        .title("Corral")
        .inner_size(PANEL_W, 196.0)
        .decorations(false)
        .transparent(true)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .shadow(true)
        .build()?;
    Ok(())
}

fn toggle_panel(app: &AppHandle, rect: tauri::Rect) {
    let Some(w) = app.get_webview_window(PANEL) else { return };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    let scale = w.scale_factor().unwrap_or(2.0);
    let pos = rect.position.to_physical::<f64>(scale);
    let size = rect.size.to_physical::<f64>(scale);
    let width = PANEL_W * scale;
    let mut x = pos.x + size.width / 2.0 - width / 2.0;
    let y = pos.y + size.height + 6.0 * scale;
    // Keep the whole panel on the screen the icon is on, with a small margin.
    let margin = 8.0 * scale;
    if let Ok(Some(m)) = w.monitor_from_point(pos.x, pos.y) {
        let (left, right) = (m.position().x as f64, m.position().x as f64 + m.size().width as f64);
        x = x.min(right - width - margin).max(left + margin);
    } else {
        x = x.max(margin);
    }
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    let _ = w.show();
    let _ = w.set_focus();
    let _ = app.emit_to(PANEL, "panel-open", ());
}

/// From the panel: open the main window, optionally at a chat.
#[tauri::command]
fn panel_open(app: AppHandle, chat: Option<String>) {
    if let Some(w) = app.get_webview_window(PANEL) {
        let _ = w.hide();
    }
    show_main(&app);
    if let Some(c) = chat {
        let _ = app.emit_to("main", "open-chat", c);
    }
}

#[tauri::command]
fn quit_all(app: AppHandle) {
    app.exit(0);
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(app, "open", "Open Corral", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "quick", "Quick chat…", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "quit-all", "Quit Corral (stops agents)", true, None::<&str>)?)?;
    TrayIconBuilder::with_id(TRAY)
        .icon(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .icon_as_template(true)
        .tooltip("Corral")
        .menu(&menu)
        // Left click: the panel. Right click: the small menu.
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = e {
                toggle_panel(tray.app_handle(), rect);
            }
        })
        .on_menu_event(|app, e| {
            let id = e.id().as_ref();
            if id == "open" {
                show_main(app);
            } else if id == "quick" {
                speed::toggle_quick(app, Some("tray".into()));
            } else if let Some(chat) = id.strip_prefix("chat:") {
                show_main(app);
                let _ = app.emit("open-chat", chat.to_string());
            }
        })
        .build(app)?
        .set_visible(tray_on(app))
}

/// Corral's own pages. Everything else (web tabs, sign-in and artifact windows, the page open in
/// Design studio) may run no command at all, whatever Tauri makes of its address.
fn ours(label: &str) -> bool {
    matches!(label, "main" | "panel" | "quick")
}

fn only_ours(handler: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if !ours(invoke.message.webview_ref().label()) {
            invoke.resolver.reject("Not allowed");
            return true;
        }
        handler(invoke)
    }
}

/// macOS can end a page's process when memory runs low, which leaves its window blank for
/// good. The chats live in this process and keep running, so load the page again.
#[cfg(target_os = "macos")]
fn revive(w: &tauri::Webview) {
    static LAST: std::sync::Mutex<Vec<(String, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    last.retain(|(_, t)| t.elapsed().as_secs() < 60);
    // A page that ends every time it loads would go round forever.
    if last.iter().filter(|(l, _)| l == w.label()).count() >= 5 {
        eprintln!("{} keeps ending, leaving it", w.label());
        return;
    }
    last.push((w.label().to_string(), std::time::Instant::now()));
    drop(last);
    if let Err(e) = w.reload() {
        eprintln!("couldn't reload {}: {e}", w.label());
    }
}

pub fn run() {
    let app = tauri::Builder::default()
        .register_uri_scheme_protocol(canvas::SCHEME, canvas::serve)
        .plugin(tauri_plugin_dialog::init())
        .plugin(speed::plugin())
        .on_web_content_process_terminate(revive)
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let core = Arc::new(Core::open(dir)?);
            Core::watch(&core, sink(app.handle().clone()));
            core.start_keep_awake();
            if let Err(e) = corral_core::api::serve(core.clone(), sink(app.handle().clone())) {
                eprintln!("{e}");
            }
            if let Err(e) = corral_core::remote::apply(&core) {
                eprintln!("phone companion: {e}");
            }
            app.manage(core);
            setup_tray(app.handle())?;
            setup_panel(app.handle())?;
            speed::setup(app.handle())?;
            let menu = app_menu(app.handle(), &Default::default())?;
            app.set_menu(menu)?;
            app.on_menu_event(|app, e| on_app_menu(app, e.id().as_ref()));
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_focus();
            }
            Ok(())
        })
        // Closing the window keeps every agent running; ⌘Q or the menu bar quits.
        // The panel hides itself when you click elsewhere.
        .on_window_event(|w, e| match e {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = w.hide();
            }
            WindowEvent::Focused(false) if w.label() == PANEL => {
                let _ = w.hide();
            }
            _ => {}
        })
        .manage(input::Voice::default())
        .invoke_handler(only_ours(tauri::generate_handler![
            voice_start, voice_stop, save_paste, speak_text, speak_stop, speak_status, speak_voices, kokoro_setup, last_reply, chat_todos, chat_options, extensions_list, extension_set, news_get, open_external, open_file, artifact_open, artifacts_list, pages::page_open, pages::page_where, signin_browser_get, signin_browser_set, set_custom_url, login_item_get, login_item_set, x_key_set, design_svg, design_ui, designs_list, design_get, design_remove, design_stop, design_skills, design_save_html, design_save,
            kept_get, kept_message, canvas::canvas_open, canvas::canvas_place, canvas::canvas_hide, canvas::canvas_close, canvas::canvas_do, canvas::canvas_restore, canvas::canvas_servers, canvas::canvas_snapshot, canvas::canvas_picture, canvas::canvas_window, brand_get, brand_set, design_export_icons, agent_runs, agent_run_keep, agent_run_discard, spend_get, spend_set_cap, project_notes_get, project_notes_set,
            phone::remote_status, phone::remote_configure, phone::remote_regenerate, phone::remote_revoke,
            phone::export_settings, phone::import_settings,
            reach::webhooks_status, reach::webhooks_set, reach::webhooks_test,
            together::cross_review_get, together::cross_review_set, together::races_list, together::race_start, together::race_check, together::race_keep, together::race_forget, together::team_export, together::team_import, together::team_conventions, together::team_conventions_set,
            prflow_cmds::pr_draft, prflow_cmds::pr_commit, prflow_cmds::pr_push, prflow_cmds::pr_create, prflow_cmds::pr_checks, prflow_cmds::pr_send_checks,
            prflow_cmds::review_send_comments, prflow_cmds::error_report, prflow_cmds::error_report_save,
            get_state, add_profile, update_profile, delete_profile, create_chat, new_folder_place, new_folder, start_chat,
            write_chat, resize_chat, stop_chat, archive_chat, delete_chat, rename_chat, chat_buffer, live_states,
            tray_get, tray_show, menu_keys, notify, list_models, provider_status, set_key, delete_key,
            chat_history, chat_send, chat_cancel, refresh_usage, rescan_agents, archived_chats, restore_chat, storage_scan, storage_clear, storage_folders, storage_add_folder, storage_remove_folder, install_cli, token_stats, reorder, clear_restorable, set_claude_prefs, folder_info, set_view, make_structured, structured_history, structured_send, structured_answer, structured_stop, structured_mode, panel_open, quit_all, mcp_save, mcp_delete, blood_browser_installed, mcp_toggle, purge_archived, clear_stats, data_info, chat_changes, chat_commit, chat_merge, report_save, open_notices, update_tray, web_show, web_hide, web_nav, web_close,
            usage_history, queue_prompt, set_queue, set_resume, start_run, stop_run, send_prompt, move_chat, chat_tokens, set_daily, continue_all, approvals, answer_approval, chat_review, chat_apply_review, chat_review_count, chat_context,
            route_accounts, routed_profile, limit_forecasts, smart_routing, set_smart_routing, handoff_chat,
            tasks_board, task_save, task_delete, task_pictures, task_start, task_move, task_done, task_set_auto, task_set_collect, left_continue, templates_list, template_save, template_delete, template_from_chat, template_use, chat_projects,
            start_run_until, add_schedule, set_schedules, set_review_gate, review_notes, plan_status,
            pr_status, pr_send, weekly_report, chat_replay,
            lean_get, lean_set, chat_lean_set, lean_budget, compact_chat, claude_md_check, commands_list, command_save, command_delete, command_expand, command_sync,
            unattended::keep_awake_get, unattended::keep_awake_set, unattended::safety_get, unattended::safety_set, unattended::safety_defaults, unattended::chat_checkpoints, unattended::chat_undo, unattended::task_chains, unattended::task_chain_set, unattended::away_ping, unattended::away_summary,
            speed::quick_hide, speed::quick_open_main, speed::hotkey_get, speed::hotkey_set, speed::session_search, speed::session_open, speed::project_dash, brain_cmds::brain_graph, brain_cmds::brain_activity, brain_cmds::brain_file, brain_cmds::brain_reveal
        ]))
        .build(tauri::generate_context!())
        .expect("failed to build Corral");

    app.run(|app, e| match e {
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_main(app),
        // Dock "Quit" / system quit (code None) with agents running: keep them alive.
        // app.exit(0) from the menu bar carries a code and goes through.
        RunEvent::ExitRequested { code: None, api, .. } => {
            if agents_running(app) {
                api.prevent_exit();
                soft_quit(app);
            }
        }
        RunEvent::Exit => {
            // Designs being made run in process groups of their own: give them a moment to end.
            let making = DESIGN_STOP.lock().map(|l| l.iter().map(|(_, f)| f.store(true, std::sync::atomic::Ordering::Relaxed)).count()).unwrap_or(0);
            if let Some(core) = app.try_state::<Arc<Core>>() {
                let more = core.design_cancel_all();
                core.stop_all();
                if making + more > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_corrals_own_pages_run_commands() {
        assert!(["main", "panel", "quick"].iter().all(|l| ours(l)));
        assert!(["canvas", "web-1", "signin-x", "artifact", "", "Main"].iter().all(|l| !ours(l)));
        let caps: serde_json::Value = serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        assert!(caps["webviews"].as_array().unwrap().iter().all(|w| ours(w.as_str().unwrap())));
    }
    #[test]
    fn quiet_hours() {
        assert!(in_quiet(Some("22:00"), Some("07:00"), 23 * 60));
        assert!(in_quiet(Some("22:00"), Some("07:00"), 6 * 60));
        assert!(!in_quiet(Some("22:00"), Some("07:00"), 12 * 60));
        assert!(in_quiet(Some("12:00"), Some("13:00"), 12 * 60 + 30));
        assert!(!in_quiet(None, Some("13:00"), 0));
        assert!(!in_quiet(Some("bad"), Some("13:00"), 0));
    }
}

#[cfg(test)]
mod artifact_link_tests {
    #[test]
    fn only_claudes_own_artifact_pages() {
        let ok = |s: &str| super::is_artifact(&s.parse().unwrap());
        for u in ["https://claude.ai/artifact/12Tke", "https://claude.ai/code/artifact/1-2", "https://claude.ai/public/artifacts/x", "https://claude.ai/artifacts", "https://claude.site/artifacts/x"] {
            assert!(ok(u), "{u}");
        }
        for u in ["http://claude.ai/artifact/x", "https://claude.ai.evil.com/artifact/x", "https://claude.ai@evil.com/artifact/x", "https://claude.ai:8443/artifact/x", "https://claude.ai/chat/x", "https://claude.ai/artifact/../chat/x", "file:///artifact/x"] {
            assert!(!ok(u), "{u}");
        }
        let agent = |s: &str| super::artifact_agent(&s.parse().unwrap());
        assert_eq!(agent("https://claude.ai/artifact/12Tke"), Some("claude"));
        assert_eq!(agent("https://chatgpt.com/canvas/shared/abc"), Some("codex"));
        for u in ["https://chatgpt.com/", "https://chatgpt.com/c/1", "http://chatgpt.com/share/1", "https://chatgpt.com.evil.com/share/1", "https://x@chatgpt.com/share/1"] {
            assert_eq!(agent(u), None, "{u}");
        }
    }
}
