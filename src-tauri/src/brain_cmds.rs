//! Commands for the Brain view (graph of accounts, projects, chats and agent files).
use corral_core::Core;
use std::sync::Arc;
use tauri::State;

type C<'a> = State<'a, Arc<Core>>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn brain_graph(c: C<'_>) -> Result<corral_core::brain::BrainGraph, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.brain_graph())).await
}

#[tauri::command]
pub async fn brain_activity(c: C<'_>) -> Result<Vec<corral_core::brain::Activity>, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.brain_activity())).await
}

#[tauri::command]
pub async fn brain_file(c: C<'_>, path: String) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.brain_file(&path)).await
}

/// Show a Brain file in Finder. Same check as `brain_file`: only Markdown the Brain scans.
#[tauri::command]
pub async fn brain_reveal(c: C<'_>, path: String) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || {
        core.brain_file(&path)?;
        std::process::Command::new("open").arg("-R").arg(&path).status().map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}
