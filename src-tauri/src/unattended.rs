//! Tauri commands for safe unattended work: keep awake, safe-command lists,
//! checkpoints and undo, task chains, the "While you were away" summary.
use corral_core::checkpoints::Checkpoint;
use corral_core::safety::SafetyPrefs;
use corral_core::unattended::{AwaySummary, Chain};
use corral_core::Core;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use tauri::State;

type C<'a> = State<'a, Arc<Core>>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AwakeStatus {
    on: bool,
    held: bool,
    reason: Option<String>,
}

fn awake(core: &Core) -> AwakeStatus {
    AwakeStatus { on: core.keep_awake(), held: core.awake_held(), reason: core.busy_reason() }
}

#[tauri::command]
pub async fn keep_awake_get(c: State<'_, Arc<Core>>) -> Result<AwakeStatus, String> {
    let core = c.inner().clone();
    blocking(move || Ok(awake(&core))).await
}

#[tauri::command]
pub async fn keep_awake_set(c: State<'_, Arc<Core>>, on: bool) -> Result<AwakeStatus, String> {
    let core = c.inner().clone();
    blocking(move || {
        core.set_keep_awake(on)?;
        Ok(awake(&core))
    })
    .await
}

#[tauri::command(async)]
pub fn safety_get(c: C<'_>) -> SafetyPrefs {
    c.safety_prefs()
}

#[tauri::command]
pub fn safety_set(c: C<'_>, prefs: SafetyPrefs) -> Result<SafetyPrefs, String> {
    c.set_safety_prefs(prefs)
}

#[tauri::command(async)]
pub fn safety_defaults() -> corral_core::safety::Rules {
    corral_core::safety::default_rules()
}

#[tauri::command]
pub async fn chat_checkpoints(c: State<'_, Arc<Core>>, id: String) -> Result<Vec<Checkpoint>, String> {
    let core = c.inner().clone();
    blocking(move || core.chat_checkpoints(&id)).await
}

#[tauri::command]
pub async fn chat_undo(c: State<'_, Arc<Core>>, id: String, checkpoint: String) -> Result<usize, String> {
    let core = c.inner().clone();
    blocking(move || core.chat_undo(&id, &checkpoint)).await
}

#[tauri::command(async)]
pub fn task_chains(c: C<'_>) -> BTreeMap<String, Chain> {
    c.task_chains()
}

#[tauri::command]
pub async fn task_chain_set(c: State<'_, Arc<Core>>, task: String, next: Option<String>, profile_id: Option<String>) -> Result<BTreeMap<String, Chain>, String> {
    let core = c.inner().clone();
    blocking(move || core.task_chain_set(&task, next, profile_id)).await
}

#[tauri::command]
pub async fn away_ping(c: State<'_, Arc<Core>>) -> Result<Option<AwaySummary>, String> {
    let core = c.inner().clone();
    blocking(move || core.away_ping()).await
}

#[tauri::command]
pub async fn away_summary(c: State<'_, Arc<Core>>) -> Result<AwaySummary, String> {
    let core = c.inner().clone();
    blocking(move || Ok(core.away_summary())).await
}
