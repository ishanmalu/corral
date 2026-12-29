//! "Feels faster": a system-wide hotkey and a menu bar item that open a small
//! floating prompt box (the `quick` window), session search across every
//! account, and project dashboards.
use corral_core::Core;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub const QUICK: &str = "quick";

type C<'a> = State<'a, Arc<Core>>;

fn hotkey_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("hotkey.txt"))
}

/// The saved shortcut ("" = off). Off until you choose one: macOS lets two apps answer the
/// same keys, so taking ⌥Space unasked opened Corral together with Raycast.
fn saved_hotkey(app: &AppHandle) -> String {
    hotkey_file(app).and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.trim().to_string()).unwrap_or_default()
}

pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _, e| {
            if e.state() == ShortcutState::Pressed {
                toggle_quick(app, None);
            }
        })
        .build()
}

/// Builds the hidden prompt window and registers the saved hotkey.
pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let w = tauri::WebviewWindowBuilder::new(app, QUICK, WebviewUrl::App("index.html".into()))
        .title("Quick prompt")
        .inner_size(560.0, 232.0)
        .decorations(false)
        .transparent(true)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .shadow(true)
        .center()
        .build()?;
    let w2 = w.clone();
    w.on_window_event(move |e| {
        if let WindowEvent::Focused(false) = e {
            let _ = w2.hide();
        }
    });
    let key = saved_hotkey(app);
    if !key.is_empty() {
        if let Err(e) = register(app, &key) {
            eprintln!("hotkey {key}: {e}");
        }
    }
    Ok(())
}

fn register(app: &AppHandle, key: &str) -> Result<(), String> {
    let sc: Shortcut = key.parse().map_err(|e| format!("“{key}” isn't a shortcut Corral understands ({e})."))?;
    app.global_shortcut().register(sc).map_err(|e| format!("Couldn't use {key}: {e}. Another app may own it."))
}

/// Shows the prompt box in the middle of the screen (or hides it). `target`
/// "tray" opens it with the recent-chats picker focused.
pub fn toggle_quick(app: &AppHandle, target: Option<String>) {
    let Some(w) = app.get_webview_window(QUICK) else { return };
    if w.is_visible().unwrap_or(false) && target.is_none() {
        let _ = w.hide();
        return;
    }
    let _ = w.center();
    let _ = w.show();
    let _ = w.set_focus();
    let _ = app.emit_to(QUICK, "quick-open", target);
}

#[tauri::command]
pub fn quick_hide(app: AppHandle) {
    if let Some(w) = app.get_webview_window(QUICK) {
        let _ = w.hide();
    }
}

/// From the prompt box: bring the main window up at a chat.
#[tauri::command]
pub fn quick_open_main(app: AppHandle, chat: Option<String>) {
    quick_hide(app.clone());
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    if let Some(c) = chat {
        let _ = app.emit_to("main", "open-chat", c);
    }
}

#[tauri::command]
pub fn hotkey_get(app: AppHandle) -> String {
    saved_hotkey(&app)
}

/// Replaces the hotkey ("" turns it off). The old one stays if the new one fails.
#[tauri::command]
pub fn hotkey_set(app: AppHandle, key: String) -> Result<(), String> {
    let key = key.trim().to_string();
    let old = saved_hotkey(&app);
    if !old.is_empty() {
        if let Ok(sc) = old.parse::<Shortcut>() {
            let _ = app.global_shortcut().unregister(sc);
        }
    }
    if !key.is_empty() {
        if let Err(e) = register(&app, &key) {
            if !old.is_empty() {
                let _ = register(&app, &old);
            }
            return Err(e);
        }
    }
    let path = hotkey_file(&app).ok_or("No data folder")?;
    std::fs::write(path, &key).map_err(|e| e.to_string())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn session_search(c: C<'_>, query: String) -> Result<Vec<corral_core::search::SessionHit>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.session_search(&query, 40))).await
}

#[tauri::command]
pub async fn session_open(c: C<'_>, profile_id: String, session: String, cwd: String, title: String) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.open_session(&profile_id, &session, &cwd, &title)).await
}

#[tauri::command]
pub async fn project_dash(c: C<'_>, repo: String) -> Result<corral_core::dash::Dash, String> {
    let core = c.inner().clone();
    blocking(move || core.project_dash(&repo)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every form the prompt box's recorder can produce must parse.
    #[test]
    fn recorded_shortcuts_parse() {
        for s in ["Alt+Space", "Cmd+Shift+K", "Ctrl+Alt+1", "Alt+Shift+Space", "Cmd+Comma", "Cmd+Ctrl+F5"] {
            assert!(s.parse::<Shortcut>().is_ok(), "{s}");
        }
        assert!("Cmd+Nope".parse::<Shortcut>().is_err());
    }
}
