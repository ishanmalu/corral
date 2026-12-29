//! Tauri commands for the PR flow, review line comments and opt-in error reports.
use corral_core::crashreport::ErrorEvent;
use corral_core::prflow::{Check, LineComment, PrDraft};
use corral_core::Core;
use std::sync::Arc;
use tauri::State;

type C<'a> = State<'a, Arc<Core>>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn pr_draft(c: C<'_>, id: String) -> Result<PrDraft, String> {
    let core = c.inner().clone();
    blocking(move || core.pr_draft(&id)).await
}

#[tauri::command]
pub async fn pr_commit(c: C<'_>, id: String, message: String) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.pr_commit(&id, &message)).await
}

#[tauri::command]
pub async fn pr_push(c: C<'_>, id: String) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.pr_push(&id)).await
}

#[tauri::command]
pub async fn pr_create(c: C<'_>, id: String, title: String, body: String, base: String, draft: bool) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.pr_create(&id, &title, &body, &base, draft)).await
}

#[tauri::command]
pub async fn pr_checks(c: C<'_>, id: String) -> Result<Vec<Check>, String> {
    let core = c.inner().clone();
    blocking(move || core.pr_checks(&id)).await
}

#[tauri::command]
pub async fn pr_send_checks(c: C<'_>, id: String, number: u64, checks: Vec<Check>, queue: bool) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.pr_send_checks(&id, number, checks, queue)).await
}

#[tauri::command]
pub async fn review_send_comments(c: C<'_>, id: String, comments: Vec<LineComment>, queue: bool) -> Result<(), String> {
    let core = c.inner().clone();
    blocking(move || core.review_send_comments(&id, comments, queue)).await
}

#[tauri::command(async)]
pub fn error_report(c: C<'_>, app: tauri::AppHandle, events: Vec<ErrorEvent>) -> String {
    c.error_report(&app.package_info().version.to_string(), &events)
}

#[tauri::command(async)]
pub fn error_report_save(c: C<'_>, app: tauri::AppHandle, events: Vec<ErrorEvent>) -> Result<String, String> {
    c.save_error_report(&app.package_info().version.to_string(), &events).map(|p| p.to_string_lossy().into_owned())
}
