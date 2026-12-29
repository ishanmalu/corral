//! Tauri commands for Slack / Discord webhook alerts.
use corral_core::{webhooks, Core};
use std::sync::Arc;
use tauri::State;

type C<'a> = State<'a, Arc<Core>>;

#[tauri::command(async)]
pub fn webhooks_status(c: C<'_>) -> webhooks::Status {
    c.webhooks_status()
}

#[tauri::command]
pub fn webhooks_set(c: C<'_>, kind: String, url: String) -> Result<webhooks::Status, String> {
    c.webhooks_set(&kind, &url)
}

#[tauri::command]
pub async fn webhooks_test(c: C<'_>, kind: String) -> Result<(), String> {
    let core = c.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.webhooks_test(&kind)).await.map_err(|e| e.to_string())?
}
