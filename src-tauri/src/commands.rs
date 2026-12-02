//! IPC commands exposed to the webview.
//!
//! Security notes:
//! * the player only accepts track ids; file paths come from the library database;
//! * paths the UI does pass (folder/file import, M3U, artwork, lyrics) come from native file
//!   dialogs or drag & drop and are validated (existence, type, size) before use;
//! * artwork is served by content hash through the `artwork://` protocol, never by path.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use musictify_audio::{list_output_devices, Command, OutputDevice, QueueItem, RepeatMode, SleepTimer};
use musictify_library::{
    lyrics, m3u, AlbumSummary, ArtistSummary, Library, LibraryCounts, ListeningStats, Mix, MusicFolder, Playlist,
    PlaylistFolder, ScanReport, SearchResults, Track, TrackEdit, TrackQuery,
};
use serde::Deserialize;
use tauri::http::{header, Response, StatusCode};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;

use crate::error::{CmdError, CmdResult};
use crate::state::{AppPaths, AppState};

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    use crate::cloud_commands::*;
    tauri::generate_handler![
        // cloud
        cloud_status,
        cloud_test_url,
        cloud_connect,
        cloud_disconnect,
        cloud_info,
        cloud_devices,
        cloud_revoke_device,
        cloud_update_settings,
        cloud_upload,
        cloud_upload_missing,
        cloud_download,
        cloud_remove_download,
        cloud_delete,
        cloud_jobs,
        cloud_cancel_job,
        cloud_cancel_all_jobs,
        cloud_resync,
        cloud_retry_job,
        cloud_clear_jobs,
        cloud_sync_now,
        // library browsing
        library_counts,
        list_tracks,
        get_track,
        tracks_by_ids,
        list_albums,
        recently_added_albums,
        liked_albums,
        get_album,
        list_artists,
        liked_artists,
        get_artist,
        artist_albums,
        search,
        set_favorite,
        related_tracks,
        daily_mixes,
        listening_stats,
        clear_history,
        // editing
        update_track,
        remove_tracks,
        reveal_track,
        // lyrics
        get_lyrics,
        import_lyrics,
        // folders & import
        list_folders,
        add_folder,
        remove_folder,
        rescan_folder,
        rescan_all,
        import_paths,
        cancel_scan,
        // playlists
        list_playlists,
        get_playlist,
        create_playlist,
        update_playlist,
        delete_playlist,
        set_playlist_artwork,
        add_to_playlist,
        remove_from_playlist,
        move_in_playlist,
        list_playlist_folders,
        create_playlist_folder,
        rename_playlist_folder,
        delete_playlist_folder,
        export_playlist_m3u,
        import_m3u,
        // player
        player_load,
        player_command,
        player_enqueue,
        list_audio_devices,
        set_audio_device,
        // settings
        get_settings,
        set_setting,
        app_paths,
    ]
}

// ---- artwork protocol ------------------------------------------------------------------

pub fn artwork_response(library: &Library, uri_path: &str) -> Response<Vec<u8>> {
    let id = uri_path.trim_start_matches('/');
    let not_found = || Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()).expect("static response");
    // Ids are 32-char hex content hashes; reject anything else (no path traversal possible).
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return not_found();
    }
    match library.artwork_path(id) {
        Ok(Some((path, mime))) => match std::fs::read(&path) {
            Ok(bytes) => Response::builder()
                .header(header::CONTENT_TYPE, mime)
                // Content-addressed, so it can be cached forever.
                .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
                // Lets the UI sample cover colours on a canvas (the webview origin differs).
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(bytes)
                .unwrap_or_else(|_| not_found()),
            Err(_) => not_found(),
        },
        _ => not_found(),
    }
}

// ---- helpers ---------------------------------------------------------------------------

fn lib(state: &State<'_, AppState>) -> Arc<Library> {
    state.library.clone()
}

/// Run a blocking library call off the async runtime's worker threads.
async fn blocking<T, F>(f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> CmdResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| CmdError(e.to_string()))?
}

fn to_items(library: &Library, ids: &[String]) -> CmdResult<Vec<QueueItem>> {
    Ok(library
        .tracks_by_ids(ids)?
        .into_iter()
        .filter(|t| t.playable)
        .map(|t| QueueItem { track_id: t.id, path: PathBuf::from(t.path), duration_ms: Some(t.duration_ms) })
        .collect())
}

// ---- library browsing ------------------------------------------------------------------

#[tauri::command]
async fn library_counts(state: State<'_, AppState>) -> CmdResult<LibraryCounts> {
    let l = lib(&state);
    blocking(move || Ok(l.counts()?)).await
}

#[tauri::command]
async fn list_tracks(state: State<'_, AppState>, query: TrackQuery) -> CmdResult<Vec<Track>> {
    let l = lib(&state);
    blocking(move || Ok(l.tracks(&query)?)).await
}

#[tauri::command]
async fn get_track(state: State<'_, AppState>, id: String) -> CmdResult<Track> {
    let l = lib(&state);
    blocking(move || Ok(l.track(&id)?)).await
}

#[tauri::command]
async fn tracks_by_ids(state: State<'_, AppState>, ids: Vec<String>) -> CmdResult<Vec<Track>> {
    let l = lib(&state);
    blocking(move || Ok(l.tracks_by_ids(&ids)?)).await
}

#[tauri::command]
async fn list_albums(state: State<'_, AppState>) -> CmdResult<Vec<AlbumSummary>> {
    let l = lib(&state);
    blocking(move || Ok(l.albums()?)).await
}

#[tauri::command]
async fn recently_added_albums(state: State<'_, AppState>, limit: u32) -> CmdResult<Vec<AlbumSummary>> {
    let l = lib(&state);
    blocking(move || Ok(l.recently_added_albums(limit.min(200))?)).await
}

#[tauri::command]
async fn liked_albums(state: State<'_, AppState>) -> CmdResult<Vec<AlbumSummary>> {
    let l = lib(&state);
    blocking(move || Ok(l.liked_albums()?)).await
}

#[tauri::command]
async fn get_album(state: State<'_, AppState>, id: String) -> CmdResult<AlbumSummary> {
    let l = lib(&state);
    blocking(move || Ok(l.album(&id)?)).await
}

#[tauri::command]
async fn list_artists(state: State<'_, AppState>) -> CmdResult<Vec<ArtistSummary>> {
    let l = lib(&state);
    blocking(move || Ok(l.artists()?)).await
}

#[tauri::command]
async fn liked_artists(state: State<'_, AppState>) -> CmdResult<Vec<ArtistSummary>> {
    let l = lib(&state);
    blocking(move || Ok(l.liked_artists()?)).await
}

#[tauri::command]
async fn get_artist(state: State<'_, AppState>, id: String) -> CmdResult<ArtistSummary> {
    let l = lib(&state);
    blocking(move || Ok(l.artist(&id)?)).await
}

#[tauri::command]
async fn artist_albums(state: State<'_, AppState>, id: String) -> CmdResult<Vec<AlbumSummary>> {
    let l = lib(&state);
    blocking(move || Ok(l.artist_albums(&id)?)).await
}

#[tauri::command]
async fn search(state: State<'_, AppState>, query: String, limit: Option<u32>) -> CmdResult<SearchResults> {
    let l = lib(&state);
    blocking(move || Ok(l.search(&query, limit.unwrap_or(30).min(200))?)).await
}

#[tauri::command]
async fn set_favorite(
    app: AppHandle,
    state: State<'_, AppState>,
    entity: String,
    id: String,
    liked: bool,
) -> CmdResult<()> {
    let l = lib(&state);
    blocking(move || Ok(l.set_favorite(&entity, &id, liked)?)).await?;
    let _ = app.emit("library://favorites-changed", ());
    Ok(())
}

#[tauri::command]
async fn related_tracks(state: State<'_, AppState>, id: String, limit: Option<u32>) -> CmdResult<Vec<Track>> {
    let l = lib(&state);
    blocking(move || Ok(l.related_tracks(&id, limit.unwrap_or(20).min(100))?)).await
}

#[tauri::command]
async fn daily_mixes(state: State<'_, AppState>) -> CmdResult<Vec<Mix>> {
    let l = lib(&state);
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    blocking(move || Ok(l.daily_mixes(now, 6)?)).await
}

#[tauri::command]
async fn listening_stats(state: State<'_, AppState>, from: i64, to: i64) -> CmdResult<ListeningStats> {
    let l = lib(&state);
    blocking(move || Ok(l.listening_stats(from, to)?)).await
}

#[tauri::command]
async fn clear_history(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let l = lib(&state);
    blocking(move || Ok(l.clear_history()?)).await?;
    let _ = app.emit("library://history-changed", ());
    Ok(())
}

// ---- editing ---------------------------------------------------------------------------

#[tauri::command]
async fn update_track(app: AppHandle, state: State<'_, AppState>, id: String, edit: TrackEdit) -> CmdResult<Track> {
    let l = lib(&state);
    let t = blocking(move || Ok(l.update_track(&id, &edit)?)).await?;
    let _ = app.emit("library://changed", ());
    Ok(t)
}

/// Remove tracks from the library. Audio files are never deleted by this command.
#[tauri::command]
async fn remove_tracks(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>) -> CmdResult<u32> {
    let l = lib(&state);
    let engine = state.engine.clone();
    let ids2 = ids.clone();
    let n = blocking(move || Ok(l.remove_tracks(&ids2)?)).await?;
    for id in ids {
        engine.send(Command::RemoveTrack(id));
    }
    let _ = app.emit("library://changed", ());
    Ok(n)
}

#[tauri::command]
async fn reveal_track(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let l = lib(&state);
    let path = blocking(move || Ok(l.track(&id)?.path)).await?;
    app.opener().reveal_item_in_dir(&path).map_err(|e| CmdError(e.to_string()))
}

// ---- lyrics ----------------------------------------------------------------------------

fn imported_lyrics_path(paths: &AppPaths, track_id: &str) -> PathBuf {
    // Track ids are UUIDs; sanitise anyway so the id can never escape the lyrics directory.
    let safe: String = track_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    paths.lyrics.join(format!("{safe}.lrc"))
}

#[tauri::command]
async fn get_lyrics(state: State<'_, AppState>, id: String) -> CmdResult<Option<lyrics::Lyrics>> {
    let l = lib(&state);
    let imported = imported_lyrics_path(&state.paths, &id);
    blocking(move || {
        let track = l.track(&id)?;
        Ok(lyrics::load(Path::new(&track.path), Some(&imported)))
    })
    .await
}

/// Import an `.lrc` or `.txt` lyrics file for a track (copied into the app's lyrics folder).
#[tauri::command]
async fn import_lyrics(state: State<'_, AppState>, id: String, path: String) -> CmdResult<Option<lyrics::Lyrics>> {
    let src = PathBuf::from(&path);
    let meta = std::fs::metadata(&src)?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return Err("lyrics must be a text file under 1 MB".into());
    }
    let text = std::fs::read_to_string(&src).map_err(|_| CmdError("lyrics file must be UTF-8 text".into()))?;
    let dest = imported_lyrics_path(&state.paths, &id);
    std::fs::write(&dest, text)?;
    let l = lib(&state);
    blocking(move || {
        let track = l.track(&id)?;
        Ok(lyrics::load(Path::new(&track.path), Some(&dest)))
    })
    .await
}

// ---- folders & import ------------------------------------------------------------------

#[tauri::command]
async fn list_folders(state: State<'_, AppState>) -> CmdResult<Vec<MusicFolder>> {
    let l = lib(&state);
    blocking(move || Ok(l.folders()?)).await
}

/// Run a scan job in the background, emitting `library://scan-progress` and
/// `library://scan-finished`. Only one scan runs at a time.
fn spawn_scan<F>(app: AppHandle, state: &AppState, job: F) -> CmdResult<()>
where
    F: FnOnce(
            &Library,
            &dyn Fn(musictify_library::ScanProgress),
            &std::sync::atomic::AtomicBool,
        ) -> musictify_library::Result<ScanReport>
        + Send
        + 'static,
{
    if state.scan_running.swap(true, Ordering::SeqCst) {
        return Err("a library scan is already running".into());
    }
    state.scan_cancel.store(false, Ordering::SeqCst);
    let (l, cancel, running) = (state.library.clone(), state.scan_cancel.clone(), state.scan_running.clone());
    let cloud = state.cloud.clone();
    std::thread::Builder::new()
        .name("musictify-scan".into())
        .spawn(move || {
            let progress = |p: musictify_library::ScanProgress| {
                let _ = app.emit("library://scan-progress", p);
            };
            let result = job(&l, &progress, &cancel);
            running.store(false, Ordering::SeqCst);
            match result {
                Ok(report) => {
                    if report.added > 0 {
                        cloud.on_tracks_imported();
                    }
                    let _ = app.emit("library://scan-finished", report);
                }
                Err(e) => {
                    log::error!("scan failed: {e}");
                    let _ = app.emit("library://scan-error", e.to_string());
                }
            }
            let _ = app.emit("library://changed", ());
        })
        .map_err(|e| CmdError(e.to_string()))?;
    Ok(())
}

#[tauri::command]
async fn add_folder(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<MusicFolder> {
    let l = lib(&state);
    let folder = blocking(move || Ok(l.add_folder(Path::new(&path))?)).await?;
    let id = folder.id.clone();
    spawn_scan(app, &state, move |l, p, c| l.scan_folder(&id, p, c))?;
    Ok(folder)
}

#[tauri::command]
async fn remove_folder(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let l = lib(&state);
    blocking(move || Ok(l.remove_folder(&id)?)).await?;
    let _ = app.emit("library://changed", ());
    Ok(())
}

#[tauri::command]
async fn rescan_folder(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    spawn_scan(app, &state, move |l, p, c| l.scan_folder(&id, p, c))
}

#[tauri::command]
async fn rescan_all(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    spawn_scan(app, &state, move |l, p, c| {
        let mut total = ScanReport::default();
        for f in l.folders()? {
            let r = l.scan_folder(&f.id, p, c)?;
            total.scanned += r.scanned;
            total.added += r.added;
            total.updated += r.updated;
            total.unchanged += r.unchanged;
            total.removed += r.removed;
            total.duplicates += r.duplicates;
            total.failed.extend(r.failed);
            if r.cancelled {
                total.cancelled = true;
                break;
            }
        }
        Ok(total)
    })
}

/// Import dropped or picked files/folders (referenced in place, not copied).
#[tauri::command]
async fn import_paths(app: AppHandle, state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<()> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).filter(|p| p.exists()).collect();
    if paths.is_empty() {
        return Err("none of the dropped items exist".into());
    }
    spawn_scan(app, &state, move |l, p, c| l.import_files(&paths, p, c))
}

#[tauri::command]
fn cancel_scan(state: State<'_, AppState>) {
    state.scan_cancel.store(true, Ordering::SeqCst);
}

// ---- playlists -------------------------------------------------------------------------

#[tauri::command]
async fn list_playlists(state: State<'_, AppState>) -> CmdResult<Vec<Playlist>> {
    let l = lib(&state);
    blocking(move || Ok(l.playlists()?)).await
}

#[tauri::command]
async fn get_playlist(state: State<'_, AppState>, id: String) -> CmdResult<Playlist> {
    let l = lib(&state);
    blocking(move || Ok(l.playlist(&id)?)).await
}

#[tauri::command]
async fn create_playlist(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    description: Option<String>,
    folder_id: Option<String>,
    track_ids: Option<Vec<String>>,
) -> CmdResult<Playlist> {
    let l = lib(&state);
    let p = blocking(move || {
        let p = l.create_playlist(&name, description.as_deref().unwrap_or(""), folder_id.as_deref())?;
        if let Some(ids) = track_ids {
            l.add_to_playlist(&p.id, &ids, false)?;
        }
        Ok(l.playlist(&p.id)?)
    })
    .await?;
    let _ = app.emit("library://playlists-changed", ());
    Ok(p)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistPatch {
    name: Option<String>,
    description: Option<String>,
    /// `Some(None)` moves the playlist to the top level.
    #[serde(default, with = "double_option")]
    folder_id: Option<Option<String>>,
}

mod double_option {
    use serde::{Deserialize, Deserializer};
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
        Ok(Some(Option::deserialize(d)?))
    }
}

#[tauri::command]
async fn update_playlist(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    patch: PlaylistPatch,
) -> CmdResult<Playlist> {
    let l = lib(&state);
    let p = blocking(move || {
        Ok(l.update_playlist(
            &id,
            patch.name.as_deref(),
            patch.description.as_deref(),
            patch.folder_id.as_ref().map(|f| f.as_deref()),
        )?)
    })
    .await?;
    let _ = app.emit("library://playlists-changed", ());
    Ok(p)
}

#[tauri::command]
async fn delete_playlist(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let l = lib(&state);
    blocking(move || Ok(l.delete_playlist(&id)?)).await?;
    let _ = app.emit("library://playlists-changed", ());
    Ok(())
}

#[tauri::command]
async fn set_playlist_artwork(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    path: Option<String>,
) -> CmdResult<Playlist> {
    let l = lib(&state);
    let p = blocking(move || {
        Ok(match path {
            Some(path) => {
                let meta = std::fs::metadata(&path)?;
                if meta.len() > 20 * 1024 * 1024 {
                    return Err("image must be under 20 MB".into());
                }
                let bytes = std::fs::read(&path)?;
                let mime =
                    match Path::new(&path).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref()
                    {
                        Some("png") => "image/png",
                        Some("jpg" | "jpeg") => "image/jpeg",
                        Some("webp") => "image/webp",
                        _ => return Err("unsupported image type (use PNG, JPEG or WebP)".into()),
                    };
                l.set_playlist_artwork(&id, Some((&bytes, mime)))?
            }
            None => l.set_playlist_artwork(&id, None)?,
        })
    })
    .await?;
    let _ = app.emit("library://playlists-changed", ());
    Ok(p)
}

#[tauri::command]
async fn add_to_playlist(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    track_ids: Vec<String>,
    skip_duplicates: bool,
) -> CmdResult<u32> {
    let l = lib(&state);
    let n = blocking(move || Ok(l.add_to_playlist(&id, &track_ids, skip_duplicates)?)).await?;
    let _ = app.emit("library://playlists-changed", ());
    Ok(n)
}

#[tauri::command]
async fn remove_from_playlist(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    positions: Vec<usize>,
) -> CmdResult<()> {
    let l = lib(&state);
    blocking(move || Ok(l.remove_from_playlist(&id, &positions)?)).await?;
    let _ = app.emit("library://playlists-changed", ());
    Ok(())
}

#[tauri::command]
async fn move_in_playlist(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    positions: Vec<usize>,
    to: usize,
) -> CmdResult<()> {
    let l = lib(&state);
    blocking(move || Ok(l.move_in_playlist(&id, &positions, to)?)).await?;
    let _ = app.emit("library://playlists-changed", ());
    Ok(())
}

#[tauri::command]
async fn list_playlist_folders(state: State<'_, AppState>) -> CmdResult<Vec<PlaylistFolder>> {
    let l = lib(&state);
    blocking(move || Ok(l.playlist_folders()?)).await
}

#[tauri::command]
async fn create_playlist_folder(app: AppHandle, state: State<'_, AppState>, name: String) -> CmdResult<PlaylistFolder> {
    let l = lib(&state);
    let f = blocking(move || Ok(l.create_playlist_folder(&name, None)?)).await?;
    let _ = app.emit("library://playlists-changed", ());
    Ok(f)
}

#[tauri::command]
async fn rename_playlist_folder(app: AppHandle, state: State<'_, AppState>, id: String, name: String) -> CmdResult<()> {
    let l = lib(&state);
    blocking(move || Ok(l.rename_playlist_folder(&id, &name)?)).await?;
    let _ = app.emit("library://playlists-changed", ());
    Ok(())
}

#[tauri::command]
async fn delete_playlist_folder(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let l = lib(&state);
    blocking(move || Ok(l.delete_playlist_folder(&id)?)).await?;
    let _ = app.emit("library://playlists-changed", ());
    Ok(())
}

#[tauri::command]
async fn export_playlist_m3u(state: State<'_, AppState>, id: String, path: String) -> CmdResult<()> {
    let l = lib(&state);
    blocking(move || {
        let p = l.playlist(&id)?;
        let tracks = l.tracks_by_ids(&l.playlist_track_ids(&id)?)?;
        std::fs::write(&path, m3u::export(&p.name, &tracks))?;
        Ok(())
    })
    .await
}

/// Import an M3U/M3U8 file as a new playlist. Entries are imported into the library first;
/// entries that cannot be found are reported back as a count.
#[tauri::command]
async fn import_m3u(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<serde_json::Value> {
    let l = lib(&state);
    let result = blocking(move || {
        let meta = std::fs::metadata(&path)?;
        if meta.len() > 10 * 1024 * 1024 {
            return Err("playlist file is too large".into());
        }
        let content = String::from_utf8_lossy(&std::fs::read(&path)?).into_owned();
        let (name, entries) = m3u::parse(&content, Path::new(&path));
        let existing: Vec<PathBuf> = entries.iter().filter(|p| p.is_file()).cloned().collect();
        let missing = entries.len() - existing.len();
        l.import_files(&existing, &|_| {}, &std::sync::atomic::AtomicBool::new(false))?;
        // Map imported paths back to track ids (canonicalised like the importer does).
        let all = l.tracks(&TrackQuery::default())?;
        let ids: Vec<String> = existing
            .iter()
            .filter_map(|p| std::fs::canonicalize(p).ok())
            .filter_map(|p| all.iter().find(|t| Path::new(&t.path) == p).map(|t| t.id.clone()))
            .collect();
        let fallback = Path::new(&path).file_stem().and_then(|s| s.to_str()).unwrap_or("Imported playlist").to_string();
        let playlist = l.create_playlist(name.as_deref().unwrap_or(&fallback), "Imported from M3U", None)?;
        l.add_to_playlist(&playlist.id, &ids, false)?;
        Ok(serde_json::json!({ "playlist": l.playlist(&playlist.id)?, "added": ids.len(), "missing": missing }))
    })
    .await?;
    let _ = app.emit("library://changed", ());
    let _ = app.emit("library://playlists-changed", ());
    Ok(result)
}

// ---- player ----------------------------------------------------------------------------

/// Start playing `track_ids` (the context) from `start`.
#[tauri::command]
async fn player_load(
    state: State<'_, AppState>,
    track_ids: Vec<String>,
    start: usize,
    shuffle: Option<bool>,
) -> CmdResult<()> {
    let l = lib(&state);
    let ids = track_ids.clone();
    let items = blocking(move || to_items(&l, &ids)).await?;
    // Unplayable tracks were filtered out: count the playable ones before the requested start
    // (by position, because a playlist may contain the same track twice).
    let playable: std::collections::HashSet<&str> = items.iter().map(|i| i.track_id.as_str()).collect();
    let start = track_ids.iter().take(start).filter(|id| playable.contains(id.as_str())).count();
    let start = start.min(items.len().saturating_sub(1));
    if items.is_empty() {
        return Err("none of these tracks can be played".into());
    }
    state.session.lock().unwrap_or_else(|e| e.into_inner()).set_context(&track_ids);
    if let Some(s) = shuffle {
        state.engine.send(Command::SetShuffle(s));
    }
    state.engine.send(Command::Load { items, start, position_ms: 0, autoplay: true });
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum PlayerCommand {
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Previous,
    Seek { position_ms: u64 },
    Volume { value: f32 },
    Mute { muted: bool },
    Shuffle { enabled: bool },
    Repeat { mode: RepeatMode },
    Speed { value: f32 },
    RemoveUpNext { index: usize },
    MoveUpNext { from: usize, to: usize },
    ClearUpNext,
    JumpUpNext { index: usize },
    JumpContext { index: usize },
    SleepTimer { timer: Option<SleepTimer> },
    Refresh,
}

#[tauri::command]
fn player_command(state: State<'_, AppState>, command: PlayerCommand) -> CmdResult<()> {
    let cmd = match command {
        PlayerCommand::Play => Command::Play,
        PlayerCommand::Pause => Command::Pause,
        PlayerCommand::Toggle => Command::TogglePlay,
        PlayerCommand::Stop => Command::Stop,
        PlayerCommand::Next => Command::Next,
        PlayerCommand::Previous => Command::Previous,
        PlayerCommand::Seek { position_ms } => Command::Seek(position_ms),
        PlayerCommand::Volume { value } => {
            let v = value.clamp(0.0, 1.0);
            let _ = state.library.set_setting("player.volume", &v);
            Command::SetVolume(v)
        }
        PlayerCommand::Mute { muted } => Command::SetMuted(muted),
        PlayerCommand::Shuffle { enabled } => Command::SetShuffle(enabled),
        PlayerCommand::Repeat { mode } => Command::SetRepeat(mode),
        PlayerCommand::Speed { value } => Command::SetSpeed(value),
        PlayerCommand::RemoveUpNext { index } => Command::RemoveUpNext(index),
        PlayerCommand::MoveUpNext { from, to } => Command::MoveUpNext { from, to },
        PlayerCommand::ClearUpNext => Command::ClearUpNext,
        PlayerCommand::JumpUpNext { index } => Command::JumpUpNext(index),
        PlayerCommand::JumpContext { index } => Command::JumpContext(index),
        PlayerCommand::SleepTimer { timer } => Command::SetSleepTimer(timer),
        PlayerCommand::Refresh => Command::Refresh,
    };
    state.engine.send(cmd);
    Ok(())
}

/// "Play next" (`next = true`) or "Add to queue".
#[tauri::command]
async fn player_enqueue(state: State<'_, AppState>, track_ids: Vec<String>, next: bool) -> CmdResult<usize> {
    let l = lib(&state);
    let items = blocking(move || to_items(&l, &track_ids)).await?;
    let n = items.len();
    state.engine.send(if next { Command::PlayNext(items) } else { Command::AddToQueue(items) });
    Ok(n)
}

#[tauri::command]
async fn list_audio_devices() -> CmdResult<Vec<OutputDevice>> {
    blocking(|| Ok(list_output_devices())).await
}

#[tauri::command]
fn set_audio_device(state: State<'_, AppState>, id: Option<String>) -> CmdResult<()> {
    state.library.set_setting("player.outputDevice", &id)?;
    state.engine.send(Command::SetOutputDevice(id));
    Ok(())
}

// ---- settings --------------------------------------------------------------------------

/// Keys the UI may write. Anything else is rejected so the webview can't tamper with
/// internal state such as the saved session.
const UI_SETTINGS: &[&str] = &[
    "app.closeToTray",
    "app.theme",
    "app.accentColor",
    "app.dynamicColors",
    "app.reduceMotion",
    "ui.sidebarWidth",
    "ui.sidebarCollapsed",
    "ui.nowPlayingVisible",
    "ui.nowPlayingWidth",
    "ui.librarySort",
    "ui.libraryFilter",
    "ui.libraryView",
    "playback.speed",
];

#[tauri::command]
async fn get_settings(state: State<'_, AppState>) -> CmdResult<serde_json::Map<String, serde_json::Value>> {
    let l = lib(&state);
    blocking(move || {
        let mut all = l.all_settings()?;
        all.retain(|k, _| UI_SETTINGS.contains(&k.as_str()) || k == "player.volume" || k == "player.outputDevice");
        Ok(all)
    })
    .await
}

#[tauri::command]
async fn set_setting(state: State<'_, AppState>, key: String, value: serde_json::Value) -> CmdResult<()> {
    if !UI_SETTINGS.contains(&key.as_str()) {
        return Err(format!("unknown setting {key}").into());
    }
    let l = lib(&state);
    blocking(move || Ok(l.set_setting(&key, &value)?)).await
}

#[tauri::command]
fn app_paths(state: State<'_, AppState>) -> AppPaths {
    state.paths.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The UI sends camelCase fields (see PlayerCommand in src/lib/types.ts).
    #[test]
    fn player_commands_accept_the_ui_payloads() {
        for json in [
            r#"{"type":"seek","positionMs":60000}"#,
            r#"{"type":"removeUpNext","index":1}"#,
            r#"{"type":"moveUpNext","from":0,"to":2}"#,
            r#"{"type":"repeat","mode":"one"}"#,
            r#"{"type":"sleepTimer","timer":{"kind":"after","ms":1000}}"#,
            r#"{"type":"sleepTimer","timer":{"kind":"endOfTrack"}}"#,
            r#"{"type":"sleepTimer","timer":null}"#,
        ] {
            assert!(serde_json::from_str::<PlayerCommand>(json).is_ok(), "{json}");
        }
        assert!(matches!(
            serde_json::from_str(r#"{"type":"seek","positionMs":60000}"#),
            Ok(PlayerCommand::Seek { position_ms: 60000 })
        ));
    }
}
