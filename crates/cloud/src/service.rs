//! Cloud Mode service: connection, background job workers, sync and local copies.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use musictify_library::cloud::{DownloadKind, Job, JobKind, CLOUD_PATH_PREFIX};
use musictify_library::Library;
use serde::Serialize;
use serde_json::Value;

use crate::client::{content_type_for, health, normalize_url, pair, sha256_file, ApiClient, CloudError, CloudResult};
use crate::secrets::SecretStore;

const KEY_URL: &str = "cloud.url";
const KEY_DEVICE: &str = "cloud.deviceId";
const KEY_CACHE_LIMIT: &str = "cloud.cacheLimitBytes";
const KEY_AUTO_UPLOAD: &str = "cloud.autoUpload";
const KEY_CONVERT: &str = "cloud.convertLossless";
const KEY_FFMPEG: &str = "cloud.ffmpegPath";
const KEY_LAST_PUSH: &str = "sync.lastPushAt";
const KEY_CURSOR: &str = "sync.pullCursor";
const DEFAULT_CACHE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
const SYNC_INTERVAL: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CloudEvent {
    JobsChanged,
    #[serde(rename_all = "camelCase")]
    JobProgress {
        id: i64,
        progress: f64,
    },
    #[serde(rename_all = "camelCase")]
    SyncFinished {
        pushed: usize,
        pulled: usize,
        error: Option<String>,
    },
    StatusChanged,
    LibraryChanged,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSettings {
    pub cache_limit_bytes: u64,
    pub auto_upload: bool,
    pub convert_lossless: bool,
    pub ffmpeg_path: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudStatus {
    pub connected: bool,
    pub url: Option<String>,
    pub device_id: Option<String>,
    pub secure_storage_error: Option<String>,
    pub last_sync_at: Option<i64>,
    pub offline_bytes: u64,
    pub cache_bytes: u64,
    pub settings: CloudSettings,
}

pub struct CloudPaths {
    pub downloads: PathBuf,
    pub cache: PathBuf,
    pub temp: PathBuf,
}

struct Inner {
    lib: Arc<Library>,
    secrets: Arc<dyn SecretStore>,
    paths: CloudPaths,
    client: Mutex<Option<Arc<ApiClient>>>,
    emit: Box<dyn Fn(CloudEvent) + Send + Sync>,
    wake: (Mutex<bool>, Condvar),
    sync_wake: (Mutex<bool>, Condvar),
    cancels: Mutex<HashMap<i64, Arc<AtomicBool>>>,
    sync_lock: Mutex<()>,
    last_sync_at: Mutex<Option<i64>>,
    secure_storage_error: Mutex<Option<String>>,
}

#[derive(Clone)]
pub struct CloudService(Arc<Inner>);

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl CloudService {
    pub fn new(
        lib: Arc<Library>,
        secrets: Arc<dyn SecretStore>,
        paths: CloudPaths,
        emit: impl Fn(CloudEvent) + Send + Sync + 'static,
    ) -> Self {
        for d in [&paths.downloads, &paths.cache, &paths.temp] {
            let _ = std::fs::create_dir_all(d);
        }
        let svc = Self(Arc::new(Inner {
            lib,
            secrets,
            paths,
            client: Mutex::new(None),
            emit: Box::new(emit),
            wake: (Mutex::new(false), Condvar::new()),
            sync_wake: (Mutex::new(false), Condvar::new()),
            cancels: Mutex::new(HashMap::new()),
            sync_lock: Mutex::new(()),
            last_sync_at: Mutex::new(None),
            secure_storage_error: Mutex::new(None),
        }));
        svc.restore_connection();
        svc
    }

    fn lib(&self) -> &Library {
        &self.0.lib
    }

    fn emit(&self, e: CloudEvent) {
        (self.0.emit)(e);
    }

    fn client(&self) -> Option<Arc<ApiClient>> {
        self.0.client.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn restore_connection(&self) {
        let Ok(Some(url)) = self.lib().setting::<String>(KEY_URL) else { return };
        match self.0.secrets.get(&url) {
            Ok(Some(token)) => *self.0.client.lock().unwrap() = Some(Arc::new(ApiClient::new(url, token))),
            Ok(None) => log::warn!("cloud URL configured but no device token in secure storage"),
            Err(e) => *self.0.secure_storage_error.lock().unwrap() = Some(e),
        }
    }

    // ---- connection --------------------------------------------------------------------

    /// Check a URL before asking for the passphrase (wizard step).
    pub fn test_url(url: &str) -> CloudResult<Value> {
        health(&normalize_url(url)?)
    }

    pub fn connect(&self, url: &str, passphrase: &str, device_name: &str) -> CloudResult<CloudStatus> {
        let url = normalize_url(url)?;
        health(&url)?;
        let paired = pair(&url, passphrase, device_name)?;
        self.0
            .secrets
            .set(&url, &paired.refresh_token)
            .map_err(|e| CloudError::Other(format!("Could not save the device token in secure storage: {e}")))?;
        let lib = self.lib();
        lib.set_setting(KEY_URL, &url).map_err(err_other)?;
        lib.set_setting(KEY_DEVICE, &paired.device_id).map_err(err_other)?;
        // A new server starts a fresh sync history.
        lib.set_setting(KEY_LAST_PUSH, &0i64).map_err(err_other)?;
        lib.set_setting(KEY_CURSOR, &0i64).map_err(err_other)?;
        *self.0.client.lock().unwrap() = Some(Arc::new(ApiClient::new(url, paired.refresh_token)));
        *self.0.secure_storage_error.lock().unwrap() = None;
        self.emit(CloudEvent::StatusChanged);
        self.request_sync();
        self.wake_workers();
        Ok(self.status())
    }

    /// Forget this server on this device (the device token is deleted locally). Cloud data and
    /// downloaded files are kept; revoke the device from another device to invalidate it remotely.
    pub fn disconnect(&self) -> CloudResult<()> {
        if let Ok(Some(url)) = self.lib().setting::<String>(KEY_URL) {
            let _ = self.0.secrets.delete(&url);
        }
        let _ = self.lib().set_setting(KEY_URL, &Value::Null);
        let _ = self.lib().set_setting(KEY_DEVICE, &Value::Null);
        *self.0.client.lock().unwrap() = None;
        self.emit(CloudEvent::StatusChanged);
        Ok(())
    }

    pub fn status(&self) -> CloudStatus {
        let lib = self.lib();
        let (offline, cache) = lib.download_usage().unwrap_or((0, 0));
        CloudStatus {
            connected: self.client().is_some(),
            url: lib.setting(KEY_URL).ok().flatten(),
            device_id: lib.setting(KEY_DEVICE).ok().flatten(),
            secure_storage_error: self.0.secure_storage_error.lock().unwrap().clone(),
            last_sync_at: *self.0.last_sync_at.lock().unwrap(),
            offline_bytes: offline,
            cache_bytes: cache,
            settings: self.settings(),
        }
    }

    pub fn settings(&self) -> CloudSettings {
        let lib = self.lib();
        CloudSettings {
            cache_limit_bytes: lib.setting(KEY_CACHE_LIMIT).ok().flatten().unwrap_or(DEFAULT_CACHE_LIMIT),
            auto_upload: lib.setting(KEY_AUTO_UPLOAD).ok().flatten().unwrap_or(false),
            convert_lossless: lib.setting(KEY_CONVERT).ok().flatten().unwrap_or(false),
            ffmpeg_path: lib.setting::<Option<String>>(KEY_FFMPEG).ok().flatten().flatten(),
        }
    }

    pub fn update_settings(
        &self,
        cache_limit: Option<u64>,
        auto_upload: Option<bool>,
        convert: Option<bool>,
        ffmpeg: Option<Option<String>>,
    ) -> CloudResult<CloudSettings> {
        let lib = self.lib();
        if let Some(v) = cache_limit {
            lib.set_setting(KEY_CACHE_LIMIT, &v.max(100 * 1024 * 1024)).map_err(err_other)?;
            self.evict_cache(None);
        }
        if let Some(v) = auto_upload {
            lib.set_setting(KEY_AUTO_UPLOAD, &v).map_err(err_other)?;
        }
        if let Some(v) = convert {
            lib.set_setting(KEY_CONVERT, &v).map_err(err_other)?;
        }
        if let Some(v) = ffmpeg {
            lib.set_setting(KEY_FFMPEG, &v).map_err(err_other)?;
        }
        Ok(self.settings())
    }

    pub fn info(&self) -> CloudResult<Value> {
        self.client().ok_or_else(not_connected)?.info()
    }

    pub fn devices(&self) -> CloudResult<Value> {
        self.client().ok_or_else(not_connected)?.devices()
    }

    pub fn revoke_device(&self, id: &str) -> CloudResult<()> {
        self.client().ok_or_else(not_connected)?.revoke_device(id)
    }

    // ---- jobs --------------------------------------------------------------------------

    pub fn start_workers(&self, count: usize) {
        let _ = self.lib().requeue_interrupted_jobs();
        for i in 0..count {
            let svc = self.clone();
            std::thread::Builder::new().name(format!("musictify-jobs-{i}")).spawn(move || svc.worker_loop()).ok();
        }
        let svc = self.clone();
        std::thread::Builder::new().name("musictify-sync".into()).spawn(move || svc.sync_loop()).ok();
    }

    fn wake_workers(&self) {
        let (m, c) = &self.0.wake;
        *m.lock().unwrap() = true;
        c.notify_all();
    }

    fn worker_loop(&self) {
        loop {
            let job = if self.client().is_some() { self.lib().claim_job().ok().flatten() } else { None };
            match job {
                Some(job) => self.run_job(job),
                None => {
                    // Sleep until woken (new job / connection) or the next retry may be due.
                    let (m, c) = &self.0.wake;
                    let mut woken = m.lock().unwrap();
                    if !*woken {
                        woken = c.wait_timeout(woken, Duration::from_secs(15)).unwrap().0;
                    }
                    *woken = false;
                }
            }
        }
    }

    fn enqueue(&self, kind: JobKind, ids: &[String]) -> usize {
        let n = ids.iter().filter(|id| matches!(self.lib().enqueue_job(kind, Some(id)), Ok(Some(_)))).count();
        if n > 0 {
            self.emit(CloudEvent::JobsChanged);
            self.wake_workers();
        }
        n
    }

    pub fn upload_tracks(&self, ids: &[String]) -> usize {
        self.enqueue(JobKind::Upload, ids)
    }

    pub fn upload_missing(&self) -> CloudResult<usize> {
        let ids = self.lib().tracks_missing_from_cloud().map_err(err_other)?;
        Ok(self.upload_tracks(&ids))
    }

    /// Called after imports: queue uploads when auto-upload is on and connected.
    pub fn on_tracks_imported(&self) {
        if self.client().is_some() && self.settings().auto_upload {
            let _ = self.upload_missing();
        }
    }

    pub fn download_tracks(&self, ids: &[String]) -> usize {
        self.enqueue(JobKind::Download, ids)
    }

    /// Prefetch upcoming cloud-only tracks into the cache so playback starts instantly.
    pub fn prefetch(&self, ids: &[String]) {
        let needed: Vec<String> = ids
            .iter()
            .filter(|id| {
                matches!(self.lib().cloud_track_info(id), Ok(i) if i.path.starts_with(CLOUD_PATH_PREFIX))
                    && !matches!(self.lib().download(id), Ok(Some(_)))
            })
            .cloned()
            .collect();
        self.enqueue(JobKind::CacheDownload, &needed);
    }

    pub fn remove_download(&self, id: &str) -> CloudResult<()> {
        if let Some(file) = self.lib().remove_download(id).map_err(err_other)? {
            let _ = std::fs::remove_file(self.0.paths.downloads.join(&file));
            let _ = std::fs::remove_file(self.0.paths.cache.join(&file));
        }
        self.emit(CloudEvent::LibraryChanged);
        Ok(())
    }

    pub fn delete_from_cloud(&self, id: &str) -> CloudResult<()> {
        if let Some(file) = self.lib().delete_from_cloud(id).map_err(err_other)? {
            let _ = std::fs::remove_file(self.0.paths.downloads.join(&file));
            let _ = std::fs::remove_file(self.0.paths.cache.join(&file));
        }
        self.request_sync();
        self.emit(CloudEvent::LibraryChanged);
        Ok(())
    }

    pub fn jobs(&self) -> Vec<Job> {
        self.lib().jobs(200).unwrap_or_default()
    }

    pub fn cancel_job(&self, id: i64) {
        if let Some(c) = self.0.cancels.lock().unwrap().get(&id) {
            c.store(true, Ordering::SeqCst);
        }
        let _ = self.lib().cancel_job(id);
        self.emit(CloudEvent::JobsChanged);
    }

    pub fn cancel_all_jobs(&self) {
        // Queued jobs first, so a worker that stops its current job does not claim another one.
        let _ = self.lib().cancel_all_jobs();
        for c in self.0.cancels.lock().unwrap().values() {
            c.store(true, Ordering::SeqCst);
        }
        self.emit(CloudEvent::JobsChanged);
    }

    pub fn retry_job(&self, id: i64) {
        let _ = self.lib().retry_job(id);
        self.emit(CloudEvent::JobsChanged);
        self.wake_workers();
    }

    pub fn clear_finished_jobs(&self) {
        let _ = self.lib().clear_finished_jobs();
        self.emit(CloudEvent::JobsChanged);
    }

    fn run_job(&self, job: Job) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.0.cancels.lock().unwrap().insert(job.id, cancel.clone());
        self.emit(CloudEvent::JobsChanged);
        let last = Mutex::new(Instant::now() - Duration::from_secs(1));
        let progress = |p: f64| {
            let mut l = last.lock().unwrap();
            if l.elapsed() >= Duration::from_millis(250) {
                *l = Instant::now();
                let _ = self.lib().set_job_progress(job.id, p);
                self.emit(CloudEvent::JobProgress { id: job.id, progress: p });
            }
        };
        let track = job.track_id.clone().unwrap_or_default();
        let result = match job.kind {
            JobKind::Upload => self.do_upload(&track, &progress, &cancel),
            JobKind::Download => self.do_download(&track, DownloadKind::Offline, &progress, &cancel).map(|_| ()),
            JobKind::CacheDownload => self.do_download(&track, DownloadKind::Cache, &progress, &cancel).map(|_| ()),
        };
        self.0.cancels.lock().unwrap().remove(&job.id);
        let outcome = match result {
            Ok(()) => Ok(()),
            Err(CloudError::Cancelled) => {
                let _ = self.lib().cancel_job(job.id);
                Ok(())
            }
            Err(e) => {
                log::warn!("job {} ({:?}) failed: {e}", job.id, job.kind);
                Err((e.to_string(), !e.is_retryable()))
            }
        };
        if self.lib().job_status(job.id).ok().as_deref() == Some("running") {
            let _ = self.lib().finish_job(job.id, outcome);
        }
        if job.kind == JobKind::Upload {
            self.request_sync();
        }
        self.emit(CloudEvent::JobsChanged);
        self.emit(CloudEvent::LibraryChanged);
    }

    fn do_upload(&self, track_id: &str, progress: &dyn Fn(f64), cancel: &AtomicBool) -> CloudResult<()> {
        let client = self.client().ok_or_else(not_connected)?;
        let info = self.lib().cloud_track_info(track_id).map_err(err_other)?;
        if info.cloud_audio_key.is_some() {
            return Ok(());
        }
        if info.path.starts_with(CLOUD_PATH_PREFIX) {
            return Err(CloudError::Other("This track has no local file to upload".into()));
        }
        let source = PathBuf::from(&info.path);
        if !source.is_file() {
            return Err(CloudError::Other(format!("File not found: {}", source.display())));
        }
        // Optional lossless conversion (WAV/AIFF → FLAC). Lossy formats are never re-encoded.
        let converted = self.maybe_convert(&source, cancel)?;
        let upload_path = converted.as_deref().unwrap_or(&source);
        let ext = upload_path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let ctype = content_type_for(&ext).ok_or_else(|| CloudError::Other(format!("Unsupported file type .{ext}")))?;
        let sha = sha256_file(upload_path, cancel)?;
        let result = client.upload(
            upload_path,
            "audio",
            ctype,
            &sha,
            &|done, total| progress(0.95 * done as f64 / total.max(1) as f64),
            cancel,
        );
        if let Some(tmp) = &converted {
            let _ = std::fs::remove_file(tmp);
        }
        let audio_key = result?;

        let mut artwork_key = None;
        if let Some(art) = info.artwork_id.as_deref() {
            if let Ok(Some((path, mime))) = self.lib().artwork_path(art) {
                if let Ok(art_sha) = sha256_file(&path, cancel) {
                    match client.upload(&path, "artwork", &mime, &art_sha, &|_, _| {}, cancel) {
                        Ok(k) => artwork_key = Some(k),
                        Err(e) => log::warn!("artwork upload failed (audio uploaded): {e}"),
                    }
                }
            }
        }
        self.lib().set_track_cloud(track_id, &sha, &audio_key, artwork_key.as_deref()).map_err(err_other)?;
        progress(1.0);
        Ok(())
    }

    fn maybe_convert(&self, source: &Path, cancel: &AtomicBool) -> CloudResult<Option<PathBuf>> {
        let s = self.settings();
        let ext = source.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !s.convert_lossless || !is_lossless_convertible(&ext) {
            return Ok(None);
        }
        let ffmpeg = s.ffmpeg_path.unwrap_or_else(|| "ffmpeg".into());
        let out = self.0.paths.temp.join(format!("convert-{}.flac", std::process::id() as u64 ^ now_ms() as u64));
        convert_to_flac(&ffmpeg, source, &out, cancel)?;
        Ok(Some(out))
    }

    fn do_download(
        &self,
        track_id: &str,
        kind: DownloadKind,
        progress: &dyn Fn(f64),
        cancel: &AtomicBool,
    ) -> CloudResult<PathBuf> {
        let client = self.client().ok_or_else(not_connected)?;
        let info = self.lib().cloud_track_info(track_id).map_err(err_other)?;
        let key = info.cloud_audio_key.ok_or_else(|| CloudError::Other("Track is not in the cloud".into()))?;
        let file_name = key.rsplit('/').next().unwrap_or(&key).to_string();
        // An existing copy can simply be promoted (cache -> offline) without re-downloading.
        if let Ok(Some(existing)) = self.lib().download(track_id) {
            let (from, to) =
                (self.dir_for(existing.kind).join(&existing.file_name), self.dir_for(kind).join(&existing.file_name));
            if from.is_file() {
                if existing.kind == DownloadKind::Cache && kind == DownloadKind::Offline {
                    std::fs::rename(&from, &to)?;
                    self.lib()
                        .record_download(track_id, kind, &existing.file_name, existing.size)
                        .map_err(err_other)?;
                    return Ok(to);
                }
                return Ok(from);
            }
        }
        let dest = self.dir_for(kind).join(&file_name);
        let size = client.download(&key, &dest, &|d, t| progress(d as f64 / t.max(1) as f64), cancel)?;
        self.lib().record_download(track_id, kind, &file_name, size).map_err(err_other)?;
        if kind == DownloadKind::Cache {
            self.evict_cache(Some(track_id));
        }
        Ok(dest)
    }

    fn dir_for(&self, kind: DownloadKind) -> &Path {
        match kind {
            DownloadKind::Offline => &self.0.paths.downloads,
            DownloadKind::Cache => &self.0.paths.cache,
        }
    }

    fn evict_cache(&self, keep: Option<&str>) {
        let limit = self.settings().cache_limit_bytes;
        for e in self.lib().cache_evictions(limit, keep).unwrap_or_default() {
            let _ = std::fs::remove_file(self.0.paths.cache.join(&e.file_name));
            let _ = self.lib().remove_download(&e.track_id);
        }
    }

    /// Local file to play for a track, downloading cloud-only audio into the cache if needed.
    /// Blocks while downloading; prefetching makes this instant for upcoming tracks.
    pub fn ensure_local(&self, track_id: &str, path: &str) -> Result<PathBuf, String> {
        if !path.starts_with(CLOUD_PATH_PREFIX) {
            return Ok(PathBuf::from(path));
        }
        if let Ok(Some(d)) = self.lib().download(track_id) {
            let p = self.dir_for(d.kind).join(&d.file_name);
            if p.is_file() {
                let _ = self.lib().touch_download(track_id);
                return Ok(p);
            }
            let _ = self.lib().remove_download(track_id);
        }
        if self.client().is_none() {
            return Err(
                "This song is stored in your cloud. Connect to your Cloud API or download it for offline use.".into()
            );
        }
        self.do_download(track_id, DownloadKind::Cache, &|_| {}, &AtomicBool::new(false))
            .map_err(|e| format!("Could not stream from your cloud: {e}"))
    }

    // ---- sync --------------------------------------------------------------------------

    /// Pull the whole library from the cloud again, e.g. after local songs were removed.
    /// Last-writer-wins still applies, so newer local edits are kept.
    pub fn resync_from_cloud(&self) -> CloudResult<(usize, usize)> {
        self.lib().set_setting(KEY_CURSOR, &0i64).map_err(err_other)?;
        self.sync_now()
    }

    pub fn request_sync(&self) {
        let (m, c) = &self.0.sync_wake;
        *m.lock().unwrap() = true;
        c.notify_all();
    }

    fn sync_loop(&self) {
        loop {
            {
                let (m, c) = &self.0.sync_wake;
                let mut flag = m.lock().unwrap();
                if !*flag {
                    flag = c.wait_timeout(flag, SYNC_INTERVAL).unwrap().0;
                }
                *flag = false;
            }
            // Debounce bursts (e.g. many uploads finishing).
            std::thread::sleep(Duration::from_secs(2));
            if self.client().is_some() {
                let _ = self.sync_now();
            }
        }
    }

    /// Push local changes, then pull remote ones. Returns (pushed, pulled).
    pub fn sync_now(&self) -> CloudResult<(usize, usize)> {
        let _guard = self.0.sync_lock.lock().unwrap_or_else(|e| e.into_inner());
        let client = self.client().ok_or_else(not_connected)?;
        let result = self.sync_inner(&client);
        match &result {
            Ok((pushed, pulled)) => {
                *self.0.last_sync_at.lock().unwrap() = Some(now_ms());
                self.emit(CloudEvent::SyncFinished { pushed: *pushed, pulled: *pulled, error: None });
                if *pulled > 0 {
                    self.emit(CloudEvent::LibraryChanged);
                }
            }
            Err(e) => self.emit(CloudEvent::SyncFinished { pushed: 0, pulled: 0, error: Some(e.to_string()) }),
        }
        result
    }

    fn sync_inner(&self, client: &ApiClient) -> CloudResult<(usize, usize)> {
        let lib = self.lib();
        let since: i64 = lib.setting(KEY_LAST_PUSH).ok().flatten().unwrap_or(0);
        let started = now_ms();
        let changes = lib.collect_changes(since).map_err(err_other)?;
        for chunk in changes.chunks(500) {
            client.push(chunk)?;
        }
        // Only advance after every chunk succeeded, so failures are retried next time.
        lib.set_setting(KEY_LAST_PUSH, &started).map_err(err_other)?;

        let mut cursor: i64 = lib.setting(KEY_CURSOR).ok().flatten().unwrap_or(0);
        let mut pulled = 0;
        loop {
            let page = client.pull(cursor)?;
            pulled += page.changes.len();
            let art = lib.apply_remote_changes(&page.changes).map_err(err_other)?;
            for (track_id, key) in art {
                match client.fetch_bytes(&key) {
                    Ok((bytes, mime)) => {
                        let _ = lib.set_track_artwork(&track_id, &bytes, &mime);
                    }
                    Err(e) => log::warn!("could not fetch artwork {key}: {e}"),
                }
            }
            cursor = page.cursor;
            lib.set_setting(KEY_CURSOR, &cursor).map_err(err_other)?;
            if !page.more {
                break;
            }
        }
        Ok((changes.len(), pulled))
    }
}

/// Only uncompressed PCM containers are converted (to lossless FLAC). Lossy formats are never
/// re-encoded, because lossy-to-lossy conversion always loses quality.
pub fn is_lossless_convertible(ext: &str) -> bool {
    matches!(ext, "wav" | "aif" | "aiff")
}

/// Convert `source` to FLAC at `out` with FFmpeg, keeping tags and cover art. Cancellable; a
/// partial output file is removed on failure or cancellation.
pub fn convert_to_flac(ffmpeg: &str, source: &Path, out: &Path, cancel: &AtomicBool) -> CloudResult<()> {
    let mut child = Command::new(ffmpeg)
        .args(["-nostdin", "-loglevel", "error", "-y", "-i"])
        .arg(source)
        .args(["-map", "0:a", "-map", "0:v?", "-c:a", "flac", "-c:v", "copy", "-map_metadata", "0"])
        .arg(out)
        .spawn()
        .map_err(|e| {
            CloudError::Other(format!(
                "FFmpeg not available ({ffmpeg}): {e}. Disable conversion or set the FFmpeg path in Settings."
            ))
        })?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(out);
            return Err(CloudError::Cancelled);
        }
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                let _ = std::fs::remove_file(out);
                return Err(CloudError::Other(format!("FFmpeg conversion failed ({status})")));
            }
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn not_connected() -> CloudError {
    CloudError::Other("Not connected to a Cloud API".into())
}

fn err_other(e: impl std::fmt::Display) -> CloudError {
    CloudError::Other(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn have_ffmpeg() -> bool {
        Command::new("ffmpeg").arg("-version").output().is_ok()
    }

    #[test]
    fn only_uncompressed_formats_are_converted() {
        for ext in ["wav", "aif", "aiff"] {
            assert!(is_lossless_convertible(ext));
        }
        for ext in ["mp3", "m4a", "ogg", "opus", "flac", "aac"] {
            assert!(!is_lossless_convertible(ext), "{ext} must never be re-encoded");
        }
    }

    #[test]
    fn converts_wav_to_flac_and_handles_failures() {
        if !have_ffmpeg() {
            eprintln!("ffmpeg missing; skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("in.wav");
        let ok = Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=330:duration=3",
                "-ac",
                "2",
                "-metadata",
                "title=Converted",
            ])
            .arg(&wav)
            .status()
            .unwrap()
            .success();
        assert!(ok);

        let out = dir.path().join("out.flac");
        convert_to_flac("ffmpeg", &wav, &out, &AtomicBool::new(false)).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[..4], b"fLaC");
        assert!(bytes.len() < std::fs::metadata(&wav).unwrap().len() as usize, "FLAC is smaller than WAV");
        let meta = musictify_library::scan::read_metadata(&out).unwrap();
        assert!(meta.duration_ms.abs_diff(3000) < 50, "duration preserved: {}", meta.duration_ms);
        assert_eq!(meta.title, "Converted", "tags preserved");

        // Cancellation leaves no partial file.
        let cancelled = dir.path().join("cancelled.flac");
        let r = convert_to_flac("ffmpeg", &wav, &cancelled, &AtomicBool::new(true));
        assert!(matches!(r, Err(CloudError::Cancelled)));
        assert!(!cancelled.exists());

        // A missing FFmpeg gives an actionable message.
        let r = convert_to_flac("/nonexistent/ffmpeg", &wav, &dir.path().join("x.flac"), &AtomicBool::new(false));
        assert!(matches!(r, Err(CloudError::Other(m)) if m.contains("FFmpeg not available")));
    }
}
