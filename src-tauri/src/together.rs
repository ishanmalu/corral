//! "Agents together": cross-agent second opinion, race mode, team file.
use corral_core::race::RaceView;
use corral_core::team::TeamPreview;
use corral_core::Core;
use std::sync::Arc;
use tauri::State;

type C<'a> = State<'a, Arc<Core>>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command(async)]
pub fn cross_review_get(c: C<'_>, id: String) -> String {
    c.cross_review(&id)
}

#[tauri::command]
pub fn cross_review_set(c: C<'_>, id: String, who: String) -> Result<String, String> {
    c.set_cross_review(&id, &who)
}

#[tauri::command(async)]
pub fn races_list(c: C<'_>) -> Vec<RaceView> {
    c.races()
}

#[tauri::command]
pub async fn race_start(c: C<'_>, profiles: Vec<String>, cwd: String, task: String, check: String) -> Result<RaceView, String> {
    let core = c.inner().clone();
    blocking(move || core.start_race(&profiles, &cwd, &task, &check)).await
}

#[tauri::command]
pub async fn race_check(c: C<'_>, id: String) -> Result<RaceView, String> {
    let core = c.inner().clone();
    blocking(move || core.race_check(&id)).await
}

#[tauri::command]
pub async fn race_keep(c: C<'_>, id: String, lane: usize) -> Result<String, String> {
    let core = c.inner().clone();
    blocking(move || core.race_keep(&id, lane)).await
}

#[tauri::command]
pub fn race_forget(c: C<'_>, id: String) -> Result<(), String> {
    c.race_forget(&id)
}

#[tauri::command(async)]
pub fn team_export(c: C<'_>, path: String, lean_from: Option<String>) -> Result<(), String> {
    std::fs::write(&path, c.export_team(lean_from.as_deref())?).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn team_import(c: C<'_>, path: String, preview: bool) -> Result<TeamPreview, String> {
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.len() > 2_000_000 {
        return Err("That file is too big to be a Corral team file.".into());
    }
    c.import_team(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?, preview)
}

#[tauri::command(async)]
pub fn team_conventions(c: C<'_>) -> String {
    c.team_conventions()
}

#[tauri::command]
pub fn team_conventions_set(c: C<'_>, text: String) -> Result<(), String> {
    c.set_team_conventions(&text)
}
