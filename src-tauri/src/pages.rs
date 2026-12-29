//! A page file an agent made (Claude, Codex, any of them), in a window of its own. It's served the
//! way Design studio's canvas is: only web files beside it, no Corral commands, no way out.
use crate::canvas::{self, SCHEME};
use corral_core::Core;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, State, WebviewUrl};

/// Window label → the folder its page is in.
static ROOTS: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

fn roots<T>(f: impl FnOnce(&mut HashMap<String, PathBuf>) -> T) -> T {
    f(ROOTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(Default::default))
}

pub fn root_of(label: &str) -> Option<PathBuf> {
    roots(|r| r.get(label).cloned())
}

/// When the page, or a web file beside it, last changed.
fn changed(file: &Path) -> Option<SystemTime> {
    let beside = file.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().take(300).map(|e| e.path()).filter(|p| canvas::mime(p).is_some());
    beside.chain([file.to_path_buf()]).filter_map(|p| std::fs::metadata(p).ok()?.modified().ok()).max()
}

#[derive(serde::Serialize)]
pub struct Where {
    path: String,
    title: String,
}

/// The full path and title of a page a chat named.
#[tauri::command]
pub async fn page_where(c: State<'_, Arc<Core>>, chat_id: String, path: String) -> Result<Where, String> {
    let core = c.inner().clone();
    let (file, title, _) = tauri::async_runtime::spawn_blocking(move || core.page_file(&chat_id, &path)).await.map_err(|e| e.to_string())??;
    Ok(Where { path: file.to_string_lossy().into_owned(), title })
}

#[tauri::command]
pub async fn page_open(app: AppHandle, c: State<'_, Arc<Core>>, chat_id: String, path: String) -> Result<(), String> {
    use std::hash::{Hash, Hasher};
    let core = c.inner().clone();
    let (file, title, by) = tauri::async_runtime::spawn_blocking(move || core.page_file(&chat_id, &path)).await.map_err(|e| e.to_string())??;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    file.hash(&mut h);
    let label = format!("page-{:x}", h.finish());
    let title = format!("{title} · {}", by.join(" · "));
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.set_title(&title);
        let _ = w.unminimize();
        let _ = w.show();
        return w.set_focus().map_err(|e| e.to_string());
    }
    // An address of its own, so what one page stores another can't read.
    let mut url: tauri::Url = format!("{SCHEME}://{label}/").parse().map_err(|_| "Bad address".to_string())?;
    url.set_path(&file.file_name().unwrap_or_default().to_string_lossy());
    if canvas::mime(&file) == Some("image/svg+xml") {
        url.set_query(Some(canvas::ALONE));
    }
    roots(|r| r.insert(label.clone(), file.parent().unwrap_or(Path::new("/")).to_path_buf()));
    let own = label.clone();
    let made = tauri::WebviewWindowBuilder::new(&app, &label, WebviewUrl::CustomProtocol(url))
        .title(title)
        .inner_size(1180.0, 820.0)
        .min_inner_size(380.0, 420.0)
        .data_store_identifier(crate::store_id("pages"))
        .initialization_script_for_all_frames(corral_core::published::SEAL)
        // It can read the web files beside it, and an address can carry what it read.
        .on_navigation(move |u| match u.scheme() {
            SCHEME => u.host_str() == Some(own.as_str()),
            s => matches!(s, "about" | "blob" | "data"),
        })
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build();
    if let Err(e) = made {
        roots(|r| r.remove(&label));
        return Err(e.to_string());
    }
    // Follows the agent: a change shows by itself.
    std::thread::spawn(move || {
        let mut seen = changed(&file);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let Some(w) = app.get_webview_window(&label) else { break };
            let at = changed(&file);
            // Gone for a moment while it's being written: wait for it.
            if at != seen && file.is_file() {
                seen = at;
                let _ = w.reload();
            }
        }
        roots(|r| r.remove(&label));
    });
    Ok(())
}
