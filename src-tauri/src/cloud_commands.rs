//! IPC commands for Cloud Mode. Network calls run on blocking worker threads.

use musictify_cloud::{CloudService, CloudSettings, CloudStatus};
use musictify_library::cloud::Job;
use serde::Deserialize;
use serde_json::Value;
use tauri::State;

use crate::error::{CmdError, CmdResult};
use crate::state::AppState;

async fn run<T: Send + 'static>(
    cloud: &CloudService,
    f: impl FnOnce(CloudService) -> Result<T, musictify_cloud::CloudError> + Send + 'static,
) -> CmdResult<T> {
    let c = cloud.clone();
    tauri::async_runtime::spawn_blocking(move || f(c))
        .await
        .map_err(|e| CmdError(e.to_string()))?
        .map_err(|e| CmdError(e.to_string()))
}

#[tauri::command]
pub fn cloud_status(state: State<'_, AppState>) -> CloudStatus {
    state.cloud.status()
}

#[tauri::command]
pub async fn cloud_test_url(url: String) -> CmdResult<Value> {
    tauri::async_runtime::spawn_blocking(move || CloudService::test_url(&url))
        .await
        .map_err(|e| CmdError(e.to_string()))?
        .map_err(|e| CmdError(e.to_string()))
}

#[tauri::command]
pub async fn cloud_connect(
    state: State<'_, AppState>,
    url: String,
    passphrase: String,
    device_name: String,
) -> CmdResult<CloudStatus> {
    if passphrase.is_empty() || device_name.trim().is_empty() {
        return Err("Passphrase and device name are required".into());
    }
    run(&state.cloud, move |c| c.connect(&url, &passphrase, device_name.trim())).await
}

#[tauri::command]
pub async fn cloud_disconnect(state: State<'_, AppState>) -> CmdResult<()> {
    run(&state.cloud, |c| c.disconnect()).await
}

#[tauri::command]
pub async fn cloud_info(state: State<'_, AppState>) -> CmdResult<Value> {
    run(&state.cloud, |c| c.info()).await
}

#[tauri::command]
pub async fn cloud_devices(state: State<'_, AppState>) -> CmdResult<Value> {
    run(&state.cloud, |c| c.devices()).await
}

#[tauri::command]
pub async fn cloud_revoke_device(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    run(&state.cloud, move |c| c.revoke_device(&id)).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    cache_limit_bytes: Option<u64>,
    auto_upload: Option<bool>,
    convert_lossless: Option<bool>,
    #[serde(default)]
    ffmpeg_path: Option<Option<String>>,
}

#[tauri::command]
pub async fn cloud_update_settings(state: State<'_, AppState>, patch: SettingsPatch) -> CmdResult<CloudSettings> {
    run(&state.cloud, move |c| {
        c.update_settings(patch.cache_limit_bytes, patch.auto_upload, patch.convert_lossless, patch.ffmpeg_path)
    })
    .await
}

#[tauri::command]
pub fn cloud_upload(state: State<'_, AppState>, track_ids: Vec<String>) -> usize {
    state.cloud.upload_tracks(&track_ids)
}

#[tauri::command]
pub async fn cloud_upload_missing(state: State<'_, AppState>) -> CmdResult<usize> {
    run(&state.cloud, |c| c.upload_missing()).await
}

#[tauri::command]
pub fn cloud_download(state: State<'_, AppState>, track_ids: Vec<String>) -> usize {
    state.cloud.download_tracks(&track_ids)
}

#[tauri::command]
pub async fn cloud_remove_download(state: State<'_, AppState>, track_id: String) -> CmdResult<()> {
    run(&state.cloud, move |c| c.remove_download(&track_id)).await
}

/// Deletes a song from the user's cloud for all devices (explicit, confirmed in the UI).
#[tauri::command]
pub async fn cloud_delete(state: State<'_, AppState>, track_id: String) -> CmdResult<()> {
    run(&state.cloud, move |c| c.delete_from_cloud(&track_id)).await
}

#[tauri::command]
pub fn cloud_jobs(state: State<'_, AppState>) -> Vec<Job> {
    state.cloud.jobs()
}

#[tauri::command]
pub fn cloud_cancel_job(state: State<'_, AppState>, id: i64) {
    state.cloud.cancel_job(id);
}

#[tauri::command]
pub fn cloud_cancel_all_jobs(state: State<'_, AppState>) {
    state.cloud.cancel_all_jobs();
}

#[tauri::command]
pub fn cloud_retry_job(state: State<'_, AppState>, id: i64) {
    state.cloud.retry_job(id);
}

#[tauri::command]
pub fn cloud_clear_jobs(state: State<'_, AppState>) {
    state.cloud.clear_finished_jobs();
}

#[tauri::command]
pub async fn cloud_sync_now(state: State<'_, AppState>) -> CmdResult<(usize, usize)> {
    run(&state.cloud, |c| c.sync_now()).await
}

#[tauri::command]
pub async fn cloud_resync(state: State<'_, AppState>) -> CmdResult<(usize, usize)> {
    run(&state.cloud, |c| c.resync_from_cloud()).await
}
