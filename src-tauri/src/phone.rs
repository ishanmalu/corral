//! Tauri commands for the phone companion and shared settings export/import.
use corral_core::{remote, Core, ImportPreview};
use std::sync::Arc;
use tauri::State;

type C<'a> = State<'a, Arc<Core>>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn remote_status(c: C<'_>) -> Result<remote::Status, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.remote_status())).await
}

#[tauri::command]
pub async fn remote_configure(c: C<'_>, enabled: bool, bind: String, port: u16) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || remote::configure(&core, enabled, &bind, port)).await
}

#[tauri::command]
pub fn remote_regenerate(c: C<'_>) -> Result<(), String> {
    c.remote_regenerate()
}

#[tauri::command]
pub fn remote_revoke(c: C<'_>, id: String) -> Result<(), String> {
    c.remote_revoke(&id)
}

#[tauri::command(async)]
pub fn export_settings(c: C<'_>, path: String) -> Result<(), String> {
    std::fs::write(&path, c.export_settings()?).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn import_settings(c: C<'_>, path: String, preview: bool) -> Result<ImportPreview, String> {
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.len() > 2_000_000 {
        return Err("That file is too big to be Corral settings.".into());
    }
    c.import_settings(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?, preview)
}
