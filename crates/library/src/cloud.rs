//! Cloud Mode bookkeeping in the local database: cloud keys on tracks, local copies of cloud
//! audio (offline downloads vs. LRU cache), the persistent job queue and sync change sets.
//! No network access happens here; see the `musictify-cloud` crate.

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::artists::{set_credits, upsert_artists};
use crate::scan::{prune_orphans, refresh_fts, upsert_album, upsert_artist};
use crate::{new_id, now_ms, Error, Library, Result};

pub const CLOUD_PATH_PREFIX: &str = "cloud://";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudTrackInfo {
    pub id: String,
    pub path: String,
    pub artwork_id: Option<String>,
    pub content_sha256: Option<String>,
    pub cloud_audio_key: Option<String>,
    pub cloud_artwork_key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DownloadKind {
    Offline,
    Cache,
}

impl DownloadKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Cache => "cache",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadEntry {
    pub track_id: String,
    pub kind: DownloadKind,
    pub file_name: String,
    pub size: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    Upload,
    Download,
    CacheDownload,
}

impl JobKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::Download => "download",
            Self::CacheDownload => "cacheDownload",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "upload" => Self::Upload,
            "download" => Self::Download,
            "cacheDownload" => Self::CacheDownload,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: i64,
    pub kind: JobKind,
    pub track_id: Option<String>,
    pub track_title: Option<String>,
    pub status: String,
    pub progress: f64,
    pub attempts: u32,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A change to send to / received from the Cloud API.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncChange {
    pub kind: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted: bool,
}

const MAX_ATTEMPTS: u32 = 5;

fn ext_of(path: &str) -> String {
    std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

impl Library {
    // ---- cloud keys --------------------------------------------------------------------

    pub fn cloud_track_info(&self, id: &str) -> Result<CloudTrackInfo> {
        self.conn()
            .query_row(
                "SELECT t.id, t.path, COALESCE(t.artwork_id, al.artwork_id), t.content_sha256, t.cloud_audio_key, t.cloud_artwork_key
                 FROM tracks t LEFT JOIN albums al ON al.id = t.album_id WHERE t.id = ?1",
                [id],
                |r| {
                    Ok(CloudTrackInfo {
                        id: r.get(0)?,
                        path: r.get(1)?,
                        artwork_id: r.get(2)?,
                        content_sha256: r.get(3)?,
                        cloud_audio_key: r.get(4)?,
                        cloud_artwork_key: r.get(5)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("track {id}")))
    }

    /// Record a completed upload. Bumps `updated_at` so the next sync pushes the track.
    pub fn set_track_cloud(&self, id: &str, sha256: &str, audio_key: &str, artwork_key: Option<&str>) -> Result<()> {
        self.conn().execute(
            "UPDATE tracks SET content_sha256 = ?2, cloud_audio_key = ?3, cloud_artwork_key = COALESCE(?4, cloud_artwork_key),
             updated_at = ?5 WHERE id = ?1",
            params![id, sha256, audio_key, artwork_key, now_ms()],
        )?;
        Ok(())
    }

    /// Delete a track from the cloud for every device: a tombstone is synced and the object
    /// becomes an orphan the API cleans up. A local file the user owns is kept; a cloud-only
    /// entry is removed. Returns the local cached file name to delete, if any.
    pub fn delete_from_cloud(&self, id: &str) -> Result<Option<String>> {
        let info = self.cloud_track_info(id)?;
        if info.cloud_audio_key.is_none() {
            return Ok(None);
        }
        self.tombstone("track", id)?;
        let file = self.remove_download(id)?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        if info.path.starts_with(CLOUD_PATH_PREFIX) {
            tx.execute("DELETE FROM tracks_fts WHERE track_id = ?1", [id])?;
            tx.execute("DELETE FROM tracks WHERE id = ?1", [id])?;
            prune_orphans(&tx)?;
        } else {
            tx.execute("UPDATE tracks SET cloud_audio_key = NULL, cloud_artwork_key = NULL WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(file)
    }

    /// Ids of local tracks not yet in the cloud (for "upload library").
    pub fn tracks_missing_from_cloud(&self) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id FROM tracks WHERE cloud_audio_key IS NULL AND path NOT LIKE 'cloud://%' ORDER BY added_at",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---- local copies ------------------------------------------------------------------

    pub fn download(&self, track_id: &str) -> Result<Option<DownloadEntry>> {
        Ok(self
            .conn()
            .query_row("SELECT track_id, kind, file_name, size FROM downloads WHERE track_id = ?1", [track_id], |r| {
                Ok(DownloadEntry {
                    track_id: r.get(0)?,
                    kind: if r.get::<_, String>(1)? == "offline" { DownloadKind::Offline } else { DownloadKind::Cache },
                    file_name: r.get(2)?,
                    size: r.get::<_, i64>(3)? as u64,
                })
            })
            .optional()?)
    }

    /// Record a local copy. An offline download is never downgraded to cache.
    pub fn record_download(&self, track_id: &str, kind: DownloadKind, file_name: &str, size: u64) -> Result<()> {
        let now = now_ms();
        self.conn().execute(
            "INSERT INTO downloads (track_id, kind, file_name, size, created_at, last_access_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(track_id) DO UPDATE SET
               kind = CASE WHEN downloads.kind = 'offline' THEN 'offline' ELSE excluded.kind END,
               file_name = excluded.file_name, size = excluded.size, last_access_at = excluded.last_access_at",
            params![track_id, kind.as_str(), file_name, size as i64, now],
        )?;
        Ok(())
    }

    pub fn touch_download(&self, track_id: &str) -> Result<()> {
        self.conn()
            .execute("UPDATE downloads SET last_access_at = ?2 WHERE track_id = ?1", params![track_id, now_ms()])?;
        Ok(())
    }

    /// Forget a local copy; returns its file name so the caller can delete the file.
    pub fn remove_download(&self, track_id: &str) -> Result<Option<String>> {
        let entry = self.download(track_id)?;
        self.conn().execute("DELETE FROM downloads WHERE track_id = ?1", [track_id])?;
        Ok(entry.map(|e| e.file_name))
    }

    /// (offline bytes, cache bytes)
    pub fn download_usage(&self) -> Result<(u64, u64)> {
        Ok(self.conn().query_row(
            "SELECT COALESCE(SUM(CASE WHEN kind = 'offline' THEN size END), 0), COALESCE(SUM(CASE WHEN kind = 'cache' THEN size END), 0) FROM downloads",
            [],
            |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
        )?)
    }

    /// Cache entries to evict (least recently used first) to get under `limit` bytes.
    /// Offline downloads are never returned.
    pub fn cache_evictions(&self, limit: u64, keep: Option<&str>) -> Result<Vec<DownloadEntry>> {
        let (_, mut used) = self.download_usage()?;
        let conn = self.conn();
        let mut stmt = conn
            .prepare("SELECT track_id, file_name, size FROM downloads WHERE kind = 'cache' ORDER BY last_access_at")?;
        let rows =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)? as u64)))?;
        let mut out = Vec::new();
        for row in rows {
            if used <= limit {
                break;
            }
            let (track_id, file_name, size) = row?;
            if Some(track_id.as_str()) == keep {
                continue;
            }
            used = used.saturating_sub(size);
            out.push(DownloadEntry { track_id, kind: DownloadKind::Cache, file_name, size });
        }
        Ok(out)
    }

    // ---- jobs --------------------------------------------------------------------------

    /// Queue a job. Returns `None` if an identical job is already queued or running.
    pub fn enqueue_job(&self, kind: JobKind, track_id: Option<&str>) -> Result<Option<i64>> {
        let now = now_ms();
        let n = self.conn().execute(
            "INSERT OR IGNORE INTO jobs (kind, track_id, status, created_at, updated_at) VALUES (?1, ?2, 'queued', ?3, ?3)",
            params![kind.as_str(), track_id, now],
        )?;
        Ok((n > 0).then(|| self.conn().last_insert_rowid()))
    }

    /// Atomically claim the next runnable job.
    pub fn claim_job(&self) -> Result<Option<Job>> {
        let now = now_ms();
        let id: Option<i64> = self
            .conn()
            .query_row(
                "UPDATE jobs SET status = 'running', attempts = attempts + 1, updated_at = ?1
                 WHERE id = (SELECT id FROM jobs WHERE status = 'queued' AND next_attempt_at <= ?1
                             ORDER BY CASE kind WHEN 'cacheDownload' THEN 0 ELSE 1 END, id LIMIT 1)
                 RETURNING id",
                [now],
                |r| r.get(0),
            )
            .optional()?;
        match id {
            Some(id) => self.job(id).map(Some),
            None => Ok(None),
        }
    }

    pub fn job(&self, id: i64) -> Result<Job> {
        let conn = self.conn();
        conn.query_row(
            "SELECT j.id, j.kind, j.track_id, t.title, j.status, j.progress, j.attempts, j.error, j.created_at, j.updated_at
             FROM jobs j LEFT JOIN tracks t ON t.id = j.track_id WHERE j.id = ?1",
            [id],
            job_from_row,
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("job {id}")))
    }

    pub fn jobs(&self, limit: u32) -> Result<Vec<Job>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT j.id, j.kind, j.track_id, t.title, j.status, j.progress, j.attempts, j.error, j.created_at, j.updated_at
             FROM jobs j LEFT JOIN tracks t ON t.id = j.track_id
             ORDER BY CASE j.status WHEN 'running' THEN 0 WHEN 'queued' THEN 1 WHEN 'failed' THEN 2 ELSE 3 END, j.updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], job_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_job_progress(&self, id: i64, progress: f64) -> Result<()> {
        self.conn().execute(
            "UPDATE jobs SET progress = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, progress.clamp(0.0, 1.0), now_ms()],
        )?;
        Ok(())
    }

    /// Finish a job. Failures are retried with exponential backoff up to MAX_ATTEMPTS
    /// unless `permanent` (e.g. the source file no longer exists).
    pub fn finish_job(&self, id: i64, result: std::result::Result<(), (String, bool)>) -> Result<()> {
        let conn = self.conn();
        let now = now_ms();
        match result {
            Ok(()) => {
                conn.execute("UPDATE jobs SET status = 'done', progress = 1, error = NULL, updated_at = ?2 WHERE id = ?1 AND status = 'running'", params![id, now])?;
            }
            Err((msg, permanent)) => {
                let attempts: u32 = conn.query_row("SELECT attempts FROM jobs WHERE id = ?1", [id], |r| r.get(0))?;
                if permanent || attempts >= MAX_ATTEMPTS {
                    conn.execute("UPDATE jobs SET status = 'failed', error = ?2, updated_at = ?3 WHERE id = ?1 AND status = 'running'", params![id, msg, now])?;
                } else {
                    let backoff = 5_000i64 * (1 << attempts.min(6));
                    conn.execute(
                        "UPDATE jobs SET status = 'queued', error = ?2, updated_at = ?3, next_attempt_at = ?4 WHERE id = ?1 AND status = 'running'",
                        params![id, msg, now, now + backoff],
                    )?;
                }
            }
        }
        Ok(())
    }

    pub fn cancel_job(&self, id: i64) -> Result<bool> {
        let n = self.conn().execute(
            "UPDATE jobs SET status = 'cancelled', updated_at = ?2 WHERE id = ?1 AND status IN ('queued', 'running')",
            params![id, now_ms()],
        )?;
        Ok(n > 0)
    }

    /// Cancel every queued and running job. Returns how many were cancelled.
    pub fn cancel_all_jobs(&self) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE jobs SET status = 'cancelled', updated_at = ?1 WHERE status IN ('queued', 'running')",
            [now_ms()],
        )?)
    }

    pub fn job_status(&self, id: i64) -> Result<String> {
        Ok(self.conn().query_row("SELECT status FROM jobs WHERE id = ?1", [id], |r| r.get(0))?)
    }

    /// Re-queue a failed or cancelled job immediately.
    pub fn retry_job(&self, id: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE jobs SET status = 'queued', attempts = 0, error = NULL, next_attempt_at = 0, updated_at = ?2
             WHERE id = ?1 AND status IN ('failed', 'cancelled')",
            params![id, now_ms()],
        )?;
        Ok(())
    }

    pub fn clear_finished_jobs(&self) -> Result<()> {
        self.conn().execute("DELETE FROM jobs WHERE status IN ('done', 'cancelled')", [])?;
        Ok(())
    }

    /// After a crash or restart, jobs left 'running' go back to the queue.
    pub fn requeue_interrupted_jobs(&self) -> Result<()> {
        self.conn().execute("UPDATE jobs SET status = 'queued', next_attempt_at = 0 WHERE status = 'running'", [])?;
        Ok(())
    }

    // ---- sync --------------------------------------------------------------------------

    pub(crate) fn tombstone(&self, kind: &str, id: &str) -> Result<()> {
        self.conn().execute(
            "INSERT INTO sync_tombstones (kind, id, deleted_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(kind, id) DO UPDATE SET deleted_at = excluded.deleted_at",
            params![kind, id, now_ms()],
        )?;
        Ok(())
    }

    /// Local changes since `since` (epoch ms) to push. Only tracks that exist in the cloud are
    /// shared; playlist entries are filtered to such tracks on the receiving side.
    pub fn collect_changes(&self, since: i64) -> Result<Vec<SyncChange>> {
        let conn = self.conn();
        let mut out = Vec::new();
        {
            let mut stmt = conn.prepare(
                "SELECT t.id, t.title, ar.name, al.title, aa.name, t.track_no, t.disc_no, t.year, t.genre, t.duration_ms, t.codec,
                        t.bitrate_kbps, t.sample_rate, t.cloud_audio_key, t.cloud_artwork_key, t.content_sha256, t.added_at, t.updated_at, t.path,
                        (SELECT json_group_array(ca.name ORDER BY c.position) FROM track_credits c JOIN artists ca ON ca.id = c.artist_id
                          WHERE c.track_id = t.id)
                 FROM tracks t JOIN artists ar ON ar.id = t.artist_id LEFT JOIN albums al ON al.id = t.album_id
                 LEFT JOIN artists aa ON aa.id = al.artist_id
                 WHERE t.cloud_audio_key IS NOT NULL AND t.updated_at > ?1",
            )?;
            let rows = stmt.query_map([since], |r| {
                let audio_key: String = r.get(13)?;
                Ok(SyncChange {
                    kind: "track".into(),
                    id: r.get(0)?,
                    data: Some(json!({
                        "title": r.get::<_, String>(1)?, "artist": r.get::<_, String>(2)?,
                        "artists": serde_json::from_str::<Value>(&r.get::<_, String>(19)?).unwrap_or_default(), "album": r.get::<_, Option<String>>(3)?,
                        "albumArtist": r.get::<_, Option<String>>(4)?, "trackNo": r.get::<_, Option<u32>>(5)?, "discNo": r.get::<_, Option<u32>>(6)?,
                        "year": r.get::<_, Option<i32>>(7)?, "genre": r.get::<_, Option<String>>(8)?, "durationMs": r.get::<_, i64>(9)?,
                        "codec": r.get::<_, Option<String>>(10)?, "bitrateKbps": r.get::<_, Option<u32>>(11)?, "sampleRate": r.get::<_, Option<u32>>(12)?,
                        "ext": ext_of(&audio_key), "audioKey": audio_key, "artworkKey": r.get::<_, Option<String>>(14)?,
                        "sha256": r.get::<_, Option<String>>(15)?, "addedAt": r.get::<_, i64>(16)?,
                    })),
                    updated_at: r.get(17)?,
                    deleted: false,
                })
            })?;
            out.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        {
            let mut stmt = conn.prepare(
                "SELECT entity_id, created_at FROM favorites WHERE entity_type = 'track' AND created_at > ?1",
            )?;
            let rows = stmt.query_map([since], |r| {
                Ok(SyncChange {
                    kind: "favorite".into(),
                    id: format!("track:{}", r.get::<_, String>(0)?),
                    data: Some(json!({})),
                    updated_at: r.get(1)?,
                    deleted: false,
                })
            })?;
            out.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        {
            let mut stmt = conn
                .prepare("SELECT id, name, description, created_at, updated_at FROM playlists WHERE updated_at > ?1")?;
            let lists: Vec<(String, String, String, i64, i64)> = stmt
                .query_map([since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                .collect::<rusqlite::Result<_>>()?;
            let mut items =
                conn.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position")?;
            for (id, name, description, created_at, updated_at) in lists {
                let track_ids: Vec<String> = items.query_map([&id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
                out.push(SyncChange {
                    kind: "playlist".into(),
                    id,
                    data: Some(json!({ "name": name, "description": description, "createdAt": created_at, "trackIds": track_ids })),
                    updated_at,
                    deleted: false,
                });
            }
        }
        {
            let mut stmt = conn.prepare(
                "SELECT h.track_id, h.played_at, h.listened_ms, h.completed FROM play_history h JOIN tracks t ON t.id = h.track_id
                 WHERE h.remote = 0 AND h.played_at > ?1 AND t.cloud_audio_key IS NOT NULL",
            )?;
            let rows = stmt.query_map([since], |r| {
                let track_id: String = r.get(0)?;
                let played_at: i64 = r.get(1)?;
                Ok(SyncChange {
                    kind: "play".into(),
                    id: format!("{track_id}@{played_at}"),
                    data: Some(json!({ "trackId": track_id, "playedAt": played_at, "listenedMs": r.get::<_, i64>(2)?, "completed": r.get::<_, bool>(3)? })),
                    updated_at: played_at,
                    deleted: false,
                })
            })?;
            out.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        {
            let mut stmt = conn.prepare("SELECT kind, id, deleted_at FROM sync_tombstones WHERE deleted_at > ?1")?;
            let rows = stmt.query_map([since], |r| {
                Ok(SyncChange { kind: r.get(0)?, id: r.get(1)?, data: None, updated_at: r.get(2)?, deleted: true })
            })?;
            out.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        Ok(out)
    }

    /// Apply changes pulled from the cloud. Local rows only change when the remote change is
    /// newer (last-writer-wins, same rule as the server). Returns the artwork keys of newly
    /// added tracks so the caller can fetch their covers.
    pub fn apply_remote_changes(&self, changes: &[SyncChange]) -> Result<Vec<(String, String)>> {
        let mut need_artwork = Vec::new();
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for c in changes {
            match (c.kind.as_str(), c.deleted) {
                ("track", false) => {
                    let Some(d) = &c.data else { continue };
                    let s = |k: &str| d.get(k).and_then(Value::as_str).map(str::to_owned);
                    let n = |k: &str| d.get(k).and_then(Value::as_i64);
                    let Some(audio_key) = s("audioKey") else { continue };
                    let local: Option<i64> = tx
                        .query_row("SELECT updated_at FROM tracks WHERE id = ?1", [&c.id], |r| r.get(0))
                        .optional()?;
                    if local.is_some_and(|u| u >= c.updated_at) {
                        continue;
                    }
                    // "artists" is absent in changes from versions without multi-artist credits.
                    let mut names: Vec<String> = match d.get("artists").and_then(Value::as_array) {
                        Some(a) => a.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
                        None => Vec::new(),
                    };
                    if names.is_empty() {
                        names.extend(s("artist"));
                    }
                    let artist_ids = upsert_artists(&tx, &names)?;
                    let artist_id = artist_ids[0].clone();
                    let album_id = match s("album") {
                        Some(a) => {
                            let aa = match s("albumArtist") {
                                Some(x) => upsert_artist(&tx, &x)?,
                                None => artist_id.clone(),
                            };
                            Some(upsert_album(&tx, &a, &aa, n("year").map(|y| y as i32), None)?)
                        }
                        None => None,
                    };
                    let ext = s("ext").unwrap_or_default();
                    let playable = ext != "opus";
                    if local.is_some() {
                        tx.execute(
                            "UPDATE tracks SET title = ?2, artist_id = ?3, album_id = ?4, track_no = ?5, disc_no = ?6, year = ?7, genre = ?8,
                             cloud_audio_key = ?9, cloud_artwork_key = ?10, content_sha256 = ?11, updated_at = ?12 WHERE id = ?1",
                            params![c.id, s("title"), artist_id, album_id, n("trackNo"), n("discNo"), n("year"), s("genre"), audio_key, s("artworkKey"), s("sha256"), c.updated_at],
                        )?;
                    } else {
                        tx.execute(
                            "INSERT INTO tracks (id, path, folder_id, file_size, file_mtime, fingerprint, title, artist_id, album_id, track_no, disc_no,
                             year, genre, duration_ms, bitrate_kbps, sample_rate, codec, playable, added_at, updated_at,
                             content_sha256, cloud_audio_key, cloud_artwork_key)
                             VALUES (?1, ?2, NULL, 0, 0, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?3, ?18, ?19)",
                            params![
                                c.id,
                                format!("{CLOUD_PATH_PREFIX}{audio_key}"),
                                s("sha256").unwrap_or_else(|| audio_key.clone()),
                                s("title").unwrap_or_else(|| "Unknown".into()),
                                artist_id,
                                album_id,
                                n("trackNo"),
                                n("discNo"),
                                n("year"),
                                s("genre"),
                                n("durationMs").unwrap_or(0),
                                n("bitrateKbps"),
                                n("sampleRate"),
                                s("codec"),
                                playable,
                                n("addedAt").unwrap_or(c.updated_at),
                                c.updated_at,
                                audio_key,
                                s("artworkKey"),
                            ],
                        )?;
                        if let Some(k) = s("artworkKey") {
                            need_artwork.push((c.id.clone(), k));
                        }
                    }
                    set_credits(&tx, &c.id, &artist_ids)?;
                    refresh_fts(&tx, &c.id)?;
                }
                ("track", true) => {
                    // Only cloud-only copies are removed; a local file the user owns stays.
                    tx.execute("DELETE FROM tracks_fts WHERE track_id = ?1 AND track_id IN (SELECT id FROM tracks WHERE path LIKE 'cloud://%')", [&c.id])?;
                    tx.execute("DELETE FROM tracks WHERE id = ?1 AND path LIKE 'cloud://%'", [&c.id])?;
                    tx.execute(
                        "UPDATE tracks SET cloud_audio_key = NULL, cloud_artwork_key = NULL WHERE id = ?1",
                        [&c.id],
                    )?;
                }
                ("favorite", deleted) => {
                    let Some(track_id) = c.id.strip_prefix("track:") else { continue };
                    if deleted {
                        tx.execute(
                            "DELETE FROM favorites WHERE entity_type = 'track' AND entity_id = ?1 AND created_at < ?2",
                            params![track_id, c.updated_at],
                        )?;
                    } else {
                        tx.execute(
                            "INSERT OR IGNORE INTO favorites (entity_type, entity_id, created_at) SELECT 'track', ?1, ?2 WHERE EXISTS (SELECT 1 FROM tracks WHERE id = ?1)",
                            params![track_id, c.updated_at],
                        )?;
                    }
                }
                ("playlist", false) => {
                    let Some(d) = &c.data else { continue };
                    let local: Option<i64> = tx
                        .query_row("SELECT updated_at FROM playlists WHERE id = ?1", [&c.id], |r| r.get(0))
                        .optional()?;
                    if local.is_some_and(|u| u >= c.updated_at) {
                        continue;
                    }
                    let name = d.get("name").and_then(Value::as_str).unwrap_or("Playlist");
                    let desc = d.get("description").and_then(Value::as_str).unwrap_or("");
                    let created = d.get("createdAt").and_then(Value::as_i64).unwrap_or(c.updated_at);
                    tx.execute(
                        "INSERT INTO playlists (id, name, description, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT(id) DO UPDATE SET name = excluded.name, description = excluded.description, updated_at = excluded.updated_at",
                        params![c.id, name, desc, created, c.updated_at],
                    )?;
                    tx.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?1", [&c.id])?;
                    let ids: Vec<&str> = d
                        .get("trackIds")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    let mut pos = 0i64;
                    for t in ids {
                        let n = tx.execute(
                            "INSERT INTO playlist_tracks (playlist_id, position, track_id, added_at) SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM tracks WHERE id = ?3)",
                            params![c.id, pos, t, c.updated_at],
                        )?;
                        pos += n as i64;
                    }
                }
                ("playlist", true) => {
                    tx.execute(
                        "DELETE FROM playlists WHERE id = ?1 AND updated_at <= ?2",
                        params![c.id, c.updated_at],
                    )?;
                }
                ("play", false) => {
                    let Some(d) = &c.data else { continue };
                    let (Some(track), Some(at)) =
                        (d.get("trackId").and_then(Value::as_str), d.get("playedAt").and_then(Value::as_i64))
                    else {
                        continue;
                    };
                    let exists: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM play_history WHERE track_id = ?1 AND played_at = ?2)",
                        params![track, at],
                        |r| r.get(0),
                    )?;
                    let has_track: bool =
                        tx.query_row("SELECT EXISTS(SELECT 1 FROM tracks WHERE id = ?1)", [track], |r| r.get(0))?;
                    if !exists && has_track {
                        tx.execute(
                            "INSERT INTO play_history (track_id, played_at, listened_ms, completed, remote) VALUES (?1, ?2, ?3, ?4, 1)",
                            params![track, at, d.get("listenedMs").and_then(Value::as_i64).unwrap_or(0), d.get("completed").and_then(Value::as_bool).unwrap_or(false)],
                        )?;
                        tx.execute(
                            "UPDATE tracks SET play_count = play_count + 1, last_played_at = MAX(COALESCE(last_played_at, 0), ?2) WHERE id = ?1",
                            params![track, at],
                        )?;
                    }
                }
                _ => {}
            }
        }
        prune_orphans(&tx)?;
        tx.commit()?;
        Ok(need_artwork)
    }

    /// Attach downloaded cover art to a cloud-only track.
    pub fn set_track_artwork(&self, track_id: &str, bytes: &[u8], mime: &str) -> Result<()> {
        let (id, mime, file) = self.store_artwork_file(bytes, mime)?;
        let conn = self.conn();
        conn.execute(
            "INSERT OR IGNORE INTO artwork (id, mime, file_name, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, mime, file, now_ms()],
        )?;
        conn.execute("UPDATE tracks SET artwork_id = ?2 WHERE id = ?1", params![track_id, id])?;
        conn.execute("UPDATE albums SET artwork_id = ?2 WHERE artwork_id IS NULL AND id = (SELECT album_id FROM tracks WHERE id = ?1)", params![track_id, id])?;
        Ok(())
    }

    /// Stable per-installation device label used in sync bookkeeping.
    pub fn installation_id(&self) -> Result<String> {
        if let Some(id) = self.setting::<String>("app.installationId")? {
            return Ok(id);
        }
        let id = new_id();
        self.set_setting("app.installationId", &id)?;
        Ok(id)
    }
}

fn job_from_row(r: &rusqlite::Row) -> rusqlite::Result<Job> {
    let kind: String = r.get(1)?;
    Ok(Job {
        id: r.get(0)?,
        kind: JobKind::parse(&kind).unwrap_or(JobKind::Upload),
        track_id: r.get(2)?,
        track_title: r.get(3)?,
        status: r.get(4)?,
        progress: r.get(5)?,
        attempts: r.get(6)?,
        error: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> (tempfile::TempDir, Library) {
        let d = tempfile::tempdir().unwrap();
        let l = Library::open_in_memory(&d.path().join("art")).unwrap();
        (d, l)
    }

    #[test]
    fn job_queue_dedupes_retries_and_cancels() {
        let (_d, l) = lib();
        let id = l.enqueue_job(JobKind::Upload, Some("t1")).unwrap().unwrap();
        assert!(l.enqueue_job(JobKind::Upload, Some("t1")).unwrap().is_none(), "duplicate active job ignored");
        let j = l.claim_job().unwrap().unwrap();
        assert_eq!((j.id, j.status.as_str(), j.attempts), (id, "running", 1));
        assert!(l.claim_job().unwrap().is_none());

        l.finish_job(id, Err(("network".into(), false))).unwrap();
        assert_eq!(l.job(id).unwrap().status, "queued");
        assert!(l.claim_job().unwrap().is_none(), "backoff delays the retry");

        l.finish_job(id, Err(("gone".into(), true))).unwrap(); // not running -> no-op
        l.conn().execute("UPDATE jobs SET next_attempt_at = 0", []).unwrap();
        l.claim_job().unwrap().unwrap();
        l.finish_job(id, Err(("file missing".into(), true))).unwrap();
        assert_eq!(l.job(id).unwrap().status, "failed");
        l.retry_job(id).unwrap();
        assert!(l.cancel_job(id).unwrap());
        assert_eq!(l.job(id).unwrap().status, "cancelled");

        l.enqueue_job(JobKind::Upload, Some("t2")).unwrap();
        l.enqueue_job(JobKind::Upload, Some("t3")).unwrap();
        l.claim_job().unwrap().unwrap();
        assert_eq!(l.cancel_all_jobs().unwrap(), 2, "queued and running");
        assert!(l.claim_job().unwrap().is_none());
    }

    #[test]
    fn cache_eviction_is_lru_and_never_touches_offline() {
        let (_d, l) = lib();
        // downloads.track_id references tracks; create minimal rows via remote apply.
        let mk = |id: &str| SyncChange {
            kind: "track".into(),
            id: id.into(),
            data: Some(
                json!({"title": id, "artist": "A", "audioKey": format!("audio/{id}.mp3"), "ext": "mp3", "durationMs": 1000}),
            ),
            updated_at: 10,
            deleted: false,
        };
        l.apply_remote_changes(&[mk("a"), mk("b"), mk("c")]).unwrap();
        l.record_download("a", DownloadKind::Cache, "a.mp3", 100).unwrap();
        l.record_download("b", DownloadKind::Offline, "b.mp3", 100).unwrap();
        l.record_download("c", DownloadKind::Cache, "c.mp3", 100).unwrap();
        l.conn().execute("UPDATE downloads SET last_access_at = 1 WHERE track_id = 'c'", []).unwrap();
        assert_eq!(l.download_usage().unwrap(), (100, 200));
        let ev: Vec<_> = l.cache_evictions(100, None).unwrap().into_iter().map(|e| e.track_id).collect();
        assert_eq!(ev, ["c"], "least recently used cache entry goes first");
        assert!(l.cache_evictions(0, Some("a")).unwrap().iter().all(|e| e.track_id == "c"));
        l.record_download("b", DownloadKind::Cache, "b.mp3", 100).unwrap();
        assert_eq!(l.download("b").unwrap().unwrap().kind, DownloadKind::Offline, "offline never downgraded");
    }

    #[test]
    fn remote_changes_round_trip_with_last_writer_wins() {
        let (_d, l) = lib();
        let track = |title: &str, at: i64| SyncChange {
            kind: "track".into(),
            id: "t1".into(),
            data: Some(
                json!({"title": title, "artist": "Kite", "artists": ["Kite", "Lantern"], "album": "Sky", "audioKey": "audio/x.flac", "artworkKey": "artwork/y.jpg", "ext": "flac", "durationMs": 5000}),
            ),
            updated_at: at,
            deleted: false,
        };
        let art = l.apply_remote_changes(&[track("First", 100)]).unwrap();
        assert_eq!(art, vec![("t1".to_string(), "artwork/y.jpg".to_string())]);
        let t = l.track("t1").unwrap();
        assert_eq!(
            (t.title.as_str(), t.path.as_str(), t.album_title.as_deref()),
            ("First", "cloud://audio/x.flac", Some("Sky"))
        );

        assert_eq!(t.artist_name, "Kite, Lantern");
        let pushed = l.collect_changes(0).unwrap();
        assert_eq!(pushed[0].data.as_ref().unwrap()["artists"], json!(["Kite", "Lantern"]));

        l.apply_remote_changes(&[track("Stale", 50)]).unwrap();
        assert_eq!(l.track("t1").unwrap().title, "First");
        l.apply_remote_changes(&[track("Newer", 200)]).unwrap();
        assert_eq!(l.track("t1").unwrap().title, "Newer");

        let pl = SyncChange {
            kind: "playlist".into(),
            id: "p1".into(),
            data: Some(json!({"name": "Mix", "trackIds": ["t1", "unknown"]})),
            updated_at: 300,
            deleted: false,
        };
        let fav = SyncChange {
            kind: "favorite".into(),
            id: "track:t1".into(),
            data: Some(json!({})),
            updated_at: 300,
            deleted: false,
        };
        let play = SyncChange {
            kind: "play".into(),
            id: "t1@400".into(),
            data: Some(json!({"trackId": "t1", "playedAt": 400, "listenedMs": 4000, "completed": true})),
            updated_at: 400,
            deleted: false,
        };
        l.apply_remote_changes(&[pl, fav, play.clone(), play]).unwrap();
        assert_eq!(l.playlist_track_ids("p1").unwrap(), vec!["t1".to_string()], "unknown tracks are skipped");
        let t = l.track("t1").unwrap();
        assert!(t.liked);
        assert_eq!(t.play_count, 1, "duplicate play ignored");

        // Remote plays are not echoed back; the track itself is (it has a cloud key).
        let changes = l.collect_changes(0).unwrap();
        assert!(changes.iter().all(|c| c.kind != "play"));
        assert!(changes.iter().any(|c| c.kind == "track" && c.id == "t1"));
        assert!(changes.iter().any(|c| c.kind == "playlist" && c.id == "p1"));

        l.apply_remote_changes(&[SyncChange {
            kind: "track".into(),
            id: "t1".into(),
            data: None,
            updated_at: 500,
            deleted: true,
        }])
        .unwrap();
        assert!(l.track("t1").is_err(), "cloud-only track removed by remote deletion");
    }
}
