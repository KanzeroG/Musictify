//! Folder scanning, file import and metadata extraction.
//!
//! Scans are incremental: a file is only re-read when its size or modification time changed.
//! Metadata is read without holding the database lock, and rows are written in batched
//! transactions so a scan of tens of thousands of files stays fast and the UI stays responsive.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, PictureType};
use lofty::tag::{Accessor, ItemKey};
use rusqlite::{params, OptionalExtension, Transaction};

use crate::artists::{set_credits, split_artists, upsert_artists};
use crate::{new_id, now_ms, Error, Library, MusicFolder, Result, ScanFailure, ScanProgress, ScanReport};

/// Extensions the scanner indexes. Opus is indexed but marked unplayable until a decoder exists.
pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "ogg", "oga", "opus", "m4a", "mp4", "aac", "wav", "aif", "aiff"];
const UNPLAYABLE_EXTENSIONS: &[&str] = &["opus"];
const COVER_FILE_NAMES: &[&str] = &["cover", "folder", "front", "album", "albumart"];
const BATCH: usize = 200;
const FINGERPRINT_CHUNK: u64 = 64 * 1024;

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Metadata read from a file, before it is normalised into library rows.
#[derive(Debug, Clone, Default)]
pub struct FileMetadata {
    pub title: String,
    /// Credited artists in order; never empty.
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub duration_ms: u64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    pub codec: String,
    pub has_lyrics: bool,
    pub picture: Option<(Vec<u8>, String)>,
}

fn clean(s: Option<&str>) -> Option<String> {
    s.map(|v| v.trim().trim_matches('\0').trim().to_string()).filter(|v| !v.is_empty())
}

pub fn read_metadata(path: &Path) -> std::result::Result<FileMetadata, String> {
    let tagged = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let props = tagged.properties();
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let file_stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Unknown").to_string();

    let mut meta = FileMetadata {
        title: file_stem,
        artists: vec!["Unknown Artist".into()],
        duration_ms: props.duration().as_millis() as u64,
        bitrate_kbps: props.audio_bitrate(),
        sample_rate: props.sample_rate(),
        channels: props.channels(),
        codec: format!("{:?}", tagged.file_type()).to_ascii_uppercase(),
        ..Default::default()
    };
    if ext == "opus" {
        meta.codec = "OPUS".into();
    }

    // Prefer the primary tag, fall back to any tag present.
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    if let Some(tag) = tag {
        if let Some(t) = clean(tag.title().as_deref()) {
            meta.title = t;
        }
        // Formats with real multi-value tags yield one value per artist; others use separators.
        let mut artists: Vec<String> = Vec::new();
        for value in tag.get_strings(ItemKey::TrackArtist).filter_map(|v| clean(Some(v))) {
            for name in split_artists(&value) {
                if !artists.contains(&name) {
                    artists.push(name);
                }
            }
        }
        if !artists.is_empty() {
            meta.artists = artists;
        }
        meta.album = clean(tag.album().as_deref());
        meta.album_artist = clean(tag.get_string(ItemKey::AlbumArtist));
        meta.track_no = tag.track();
        meta.disc_no = tag.disk();
        meta.year = tag.date().map(|d| i32::from(d.year)).filter(|y| *y > 0);
        meta.genre = clean(tag.genre().as_deref());
        meta.has_lyrics = tag.get_string(ItemKey::UnsyncLyrics).is_some_and(|l| !l.trim().is_empty())
            || tag.get_string(ItemKey::Lyrics).is_some_and(|l| !l.trim().is_empty());

        let pictures = tag.pictures();
        let pic = pictures.iter().find(|p| p.pic_type() == PictureType::CoverFront).or_else(|| pictures.first());
        if let Some(p) = pic {
            let mime = match p.mime_type() {
                Some(MimeType::Png) => "image/png",
                Some(MimeType::Jpeg) => "image/jpeg",
                Some(MimeType::Gif) => "image/gif",
                Some(MimeType::Bmp) => "image/bmp",
                _ => sniff_image(p.data()).unwrap_or("application/octet-stream"),
            };
            if mime.starts_with("image/") && !p.data().is_empty() {
                meta.picture = Some((p.data().to_vec(), mime.to_string()));
            }
        }
    }
    if meta.picture.is_none() {
        meta.picture = folder_cover(path);
    }
    Ok(meta)
}

fn sniff_image(data: &[u8]) -> Option<&'static str> {
    match data {
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [b'G', b'I', b'F', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// Look for `cover.jpg`, `folder.png`, ... next to the audio file.
fn folder_cover(audio: &Path) -> Option<(Vec<u8>, String)> {
    let dir = audio.parent()?;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let p = entry.path();
        let stem = p.file_stem().and_then(|s| s.to_str()).map(str::to_ascii_lowercase);
        let ext = p.extension().and_then(|s| s.to_str()).map(str::to_ascii_lowercase);
        if let (Some(stem), Some(ext)) = (stem, ext) {
            if COVER_FILE_NAMES.contains(&stem.as_str()) && matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
                // Guard against absurdly large "cover" files.
                if entry.metadata().ok()?.len() > 20 * 1024 * 1024 {
                    continue;
                }
                let data = std::fs::read(&p).ok()?;
                let mime = sniff_image(&data)?;
                return Some((data, mime.to_string()));
            }
        }
    }
    None
}

/// Fast content fingerprint: file size + first and last 64 KiB. Cheap enough for large
/// libraries while still identifying byte-identical copies of the same file.
pub fn fingerprint(path: &Path) -> std::io::Result<String> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    let mut hasher = blake3::Hasher::new();
    hasher.update(&len.to_le_bytes());
    let mut buf = vec![0u8; FINGERPRINT_CHUNK as usize];
    let n = f.read(&mut buf)?;
    hasher.update(&buf[..n]);
    if len > FINGERPRINT_CHUNK * 2 {
        f.seek(SeekFrom::End(-(FINGERPRINT_CHUNK as i64)))?;
        f.read_exact(&mut buf)?;
        hasher.update(&buf);
    }
    Ok(hasher.finalize().to_hex()[..32].to_string())
}

fn file_stat(path: &Path) -> std::io::Result<(i64, i64)> {
    let m = std::fs::metadata(path)?;
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default();
    Ok((m.len() as i64, mtime))
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub(crate) fn upsert_artist(tx: &Transaction, name: &str) -> rusqlite::Result<String> {
    if let Some(id) = tx.query_row("SELECT id FROM artists WHERE name = ?1", [name], |r| r.get(0)).optional()? {
        return Ok(id);
    }
    let id = new_id();
    tx.execute("INSERT INTO artists (id, name, created_at) VALUES (?1, ?2, ?3)", params![id, name, now_ms()])?;
    Ok(id)
}

pub(crate) fn upsert_album(
    tx: &Transaction,
    title: &str,
    artist_id: &str,
    year: Option<i32>,
    artwork: Option<&str>,
) -> rusqlite::Result<String> {
    let existing: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT id, artwork_id FROM albums WHERE title = ?1 AND artist_id = ?2",
            params![title, artist_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((id, art)) = existing {
        if art.is_none() && artwork.is_some() {
            tx.execute("UPDATE albums SET artwork_id = ?1 WHERE id = ?2", params![artwork, id])?;
        }
        if year.is_some() {
            tx.execute("UPDATE albums SET year = COALESCE(year, ?1) WHERE id = ?2", params![year, id])?;
        }
        return Ok(id);
    }
    let id = new_id();
    tx.execute(
        "INSERT INTO albums (id, title, artist_id, year, artwork_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, title, artist_id, year, artwork, now_ms()],
    )?;
    Ok(id)
}

pub(crate) fn refresh_fts(tx: &Transaction, track_id: &str) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM tracks_fts WHERE track_id = ?1", [track_id])?;
    tx.execute(
        "INSERT INTO tracks_fts (track_id, title, artist, album, genre)
         SELECT t.id, t.title,
                COALESCE((SELECT group_concat(ca.name, ', ') FROM track_credits c JOIN artists ca ON ca.id = c.artist_id
                           WHERE c.track_id = t.id), ar.name),
                COALESCE(al.title, ''), COALESCE(t.genre, '')
         FROM tracks t JOIN artists ar ON ar.id = t.artist_id LEFT JOIN albums al ON al.id = t.album_id
         WHERE t.id = ?1",
        [track_id],
    )?;
    Ok(())
}

/// Delete artists and albums no longer referenced by any track.
pub(crate) fn prune_orphans(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM albums WHERE id NOT IN (SELECT DISTINCT album_id FROM tracks WHERE album_id IS NOT NULL)",
        [],
    )?;
    tx.execute(
        "DELETE FROM artists WHERE id NOT IN (SELECT artist_id FROM tracks) AND id NOT IN (SELECT artist_id FROM albums)
         AND id NOT IN (SELECT artist_id FROM track_credits)",
        [],
    )?;
    tx.execute("DELETE FROM favorites WHERE entity_type = 'album' AND entity_id NOT IN (SELECT id FROM albums)", [])?;
    tx.execute("DELETE FROM favorites WHERE entity_type = 'artist' AND entity_id NOT IN (SELECT id FROM artists)", [])?;
    tx.execute("DELETE FROM favorites WHERE entity_type = 'track' AND entity_id NOT IN (SELECT id FROM tracks)", [])?;
    Ok(())
}

struct Prepared {
    path: PathBuf,
    size: i64,
    mtime: i64,
    fingerprint: String,
    meta: FileMetadata,
    existing_id: Option<String>,
}

enum Outcome {
    Added,
    Updated,
    Duplicate,
}

impl Library {
    // ---- folders -----------------------------------------------------------------------

    pub fn add_folder(&self, path: &Path) -> Result<MusicFolder> {
        let canonical = std::fs::canonicalize(path)?;
        if !canonical.is_dir() {
            return Err(Error::Invalid(format!("{} is not a directory", path.display())));
        }
        let key = path_key(&canonical);
        let conn = self.conn();
        let existing: Option<String> =
            conn.query_row("SELECT id FROM music_folders WHERE path = ?1", [&key], |r| r.get(0)).optional()?;
        if existing.is_none() {
            conn.execute(
                "INSERT INTO music_folders (id, path, added_at) VALUES (?1, ?2, ?3)",
                params![new_id(), key, now_ms()],
            )?;
        }
        drop(conn);
        self.folders()?.into_iter().find(|f| f.path == key).ok_or_else(|| Error::NotFound(key))
    }

    /// Stop watching a folder and remove its tracks from the library (files are untouched).
    pub fn remove_folder(&self, id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM tracks_fts WHERE track_id IN (SELECT id FROM tracks WHERE folder_id = ?1)", [id])?;
        tx.execute("DELETE FROM tracks WHERE folder_id = ?1", [id])?;
        tx.execute("DELETE FROM music_folders WHERE id = ?1", [id])?;
        prune_orphans(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub fn folders(&self) -> Result<Vec<MusicFolder>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT f.id, f.path, f.added_at, f.last_scan_at, (SELECT COUNT(*) FROM tracks t WHERE t.folder_id = f.id)
             FROM music_folders f ORDER BY f.path",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(MusicFolder {
                id: r.get(0)?,
                path: r.get(1)?,
                added_at: r.get(2)?,
                last_scan_at: r.get(3)?,
                track_count: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---- scanning ----------------------------------------------------------------------

    /// Incrementally scan a registered folder.
    pub fn scan_folder(
        &self,
        folder_id: &str,
        progress: &dyn Fn(ScanProgress),
        cancel: &AtomicBool,
    ) -> Result<ScanReport> {
        let root: String = self
            .conn()
            .query_row("SELECT path FROM music_folders WHERE id = ?1", [folder_id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("folder {folder_id}")))?;

        let files: Vec<PathBuf> = walkdir::WalkDir::new(&root)
            .follow_links(true)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file() && is_audio_file(e.path()))
            .map(|e| e.into_path())
            .collect();

        let mut report = self.import_paths(&files, Some(folder_id), &root, true, progress, cancel)?;

        if !report.cancelled {
            // Remove tracks whose files disappeared from this folder. Tracks also stored in the cloud
            // stay in the library as cloud-only tracks and stream from there.
            let on_disk: std::collections::HashSet<String> = files.iter().map(|p| path_key(p)).collect();
            let mut conn = self.conn();
            let tx = conn.transaction()?;
            let known: Vec<(String, String, Option<String>)> = {
                let mut stmt = tx.prepare("SELECT id, path, cloud_audio_key FROM tracks WHERE folder_id = ?1")?;
                let rows = stmt.query_map([folder_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for (id, path, cloud_key) in known {
                if !on_disk.contains(&path) {
                    if let Some(key) = cloud_key {
                        tx.execute(
                            "UPDATE tracks SET path = ?2, folder_id = NULL, updated_at = ?3 WHERE id = ?1",
                            params![id, format!("{}{key}", crate::cloud::CLOUD_PATH_PREFIX), now_ms()],
                        )?;
                        continue;
                    }
                    tx.execute("DELETE FROM tracks_fts WHERE track_id = ?1", [&id])?;
                    tx.execute("DELETE FROM tracks WHERE id = ?1", [&id])?;
                    report.removed += 1;
                }
            }
            prune_orphans(&tx)?;
            tx.execute("UPDATE music_folders SET last_scan_at = ?1 WHERE id = ?2", params![now_ms(), folder_id])?;
            tx.commit()?;
        }
        Ok(report)
    }

    /// Import individual files (drag & drop, file picker). Files are referenced in place.
    pub fn import_files(
        &self,
        paths: &[PathBuf],
        progress: &dyn Fn(ScanProgress),
        cancel: &AtomicBool,
    ) -> Result<ScanReport> {
        let mut files = Vec::new();
        for p in paths {
            if p.is_dir() {
                files.extend(
                    walkdir::WalkDir::new(p)
                        .into_iter()
                        .filter_map(|e| e.ok())
                        .filter(|e| e.file_type().is_file() && is_audio_file(e.path()))
                        .map(|e| e.into_path()),
                );
            } else if is_audio_file(p) {
                files.push(p.clone());
            }
        }
        let files: Vec<PathBuf> = files.into_iter().filter_map(|p| std::fs::canonicalize(p).ok()).collect();
        // Attribute files inside a registered folder to that folder so rescans manage them.
        let folders = self.folders()?;
        let mut report = ScanReport::default();
        for folder in &folders {
            let inside: Vec<PathBuf> = files.iter().filter(|p| p.starts_with(&folder.path)).cloned().collect();
            if !inside.is_empty() {
                merge(
                    &mut report,
                    self.import_paths(&inside, Some(&folder.id), &folder.path, false, progress, cancel)?,
                );
            }
        }
        let loose: Vec<PathBuf> =
            files.into_iter().filter(|p| !folders.iter().any(|f| p.starts_with(&f.path))).collect();
        if !loose.is_empty() {
            merge(&mut report, self.import_paths(&loose, None, "", false, progress, cancel)?);
        }
        Ok(report)
    }

    /// `respect_exclusions`: automatic folder scans skip paths the user removed from the
    /// library; an explicit import (drag & drop, file picker) overrides that.
    fn import_paths(
        &self,
        files: &[PathBuf],
        folder_id: Option<&str>,
        label: &str,
        respect_exclusions: bool,
        progress: &dyn Fn(ScanProgress),
        cancel: &AtomicBool,
    ) -> Result<ScanReport> {
        let mut report = ScanReport::default();
        let total = files.len() as u32;

        // Snapshot of what we already know, to skip unchanged files without touching them.
        let known: HashMap<String, (String, i64, i64)> = {
            let conn = self.conn();
            let mut stmt = conn.prepare("SELECT path, id, file_size, file_mtime FROM tracks")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let excluded: std::collections::HashSet<String> = if respect_exclusions {
            let conn = self.conn();
            let mut stmt = conn.prepare("SELECT path FROM excluded_paths")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        } else {
            Default::default()
        };

        let mut batch: Vec<Prepared> = Vec::with_capacity(BATCH);
        for (i, path) in files.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                break;
            }
            report.scanned += 1;
            if i % 25 == 0 || i + 1 == files.len() {
                progress(ScanProgress {
                    folder: label.to_string(),
                    processed: i as u32,
                    total,
                    current: Some(path_key(path)),
                });
            }
            let key = path_key(path);
            if excluded.contains(&key) {
                continue;
            }
            let (size, mtime) = match file_stat(path) {
                Ok(s) => s,
                Err(e) => {
                    report.failed.push(ScanFailure { path: key, reason: e.to_string() });
                    continue;
                }
            };
            let existing = known.get(&key);
            if let Some((_, s, m)) = existing {
                if *s == size && *m == mtime {
                    report.unchanged += 1;
                    continue;
                }
            }
            match (read_metadata(path), fingerprint(path)) {
                (Ok(meta), Ok(fp)) => batch.push(Prepared {
                    path: path.clone(),
                    size,
                    mtime,
                    fingerprint: fp,
                    meta,
                    existing_id: existing.map(|(id, _, _)| id.clone()),
                }),
                (Err(e), _) => report.failed.push(ScanFailure { path: key, reason: e }),
                (_, Err(e)) => report.failed.push(ScanFailure { path: key, reason: e.to_string() }),
            }
            if batch.len() >= BATCH {
                self.write_batch(std::mem::take(&mut batch), folder_id, &mut report)?;
            }
        }
        self.write_batch(batch, folder_id, &mut report)?;
        progress(ScanProgress { folder: label.to_string(), processed: report.scanned, total, current: None });
        Ok(report)
    }

    fn write_batch(&self, batch: Vec<Prepared>, folder_id: Option<&str>, report: &mut ScanReport) -> Result<()> {
        if batch.is_empty() {
            return Ok(());
        }
        // Save artwork files before taking the DB lock.
        let mut artwork: Vec<Option<(String, String, String)>> = Vec::with_capacity(batch.len());
        for p in &batch {
            artwork.push(match &p.meta.picture {
                Some((bytes, mime)) => self.store_artwork_file(bytes, mime).ok(),
                None => None,
            });
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for (p, art) in batch.into_iter().zip(artwork) {
            let art_id = match art {
                Some((id, mime, file)) => {
                    tx.execute(
                        "INSERT OR IGNORE INTO artwork (id, mime, file_name, created_at) VALUES (?1, ?2, ?3, ?4)",
                        params![id, mime, file, now_ms()],
                    )?;
                    Some(id)
                }
                None => None,
            };
            match write_track(&tx, p, folder_id, art_id.as_deref()) {
                Ok(Outcome::Added) => report.added += 1,
                Ok(Outcome::Updated) => report.updated += 1,
                Ok(Outcome::Duplicate) => report.duplicates += 1,
                Err(e) => return Err(e.into()),
            }
        }
        prune_orphans(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Write image bytes to the artwork cache (content-addressed). Returns (id, mime, file name).
    pub(crate) fn store_artwork_file(&self, bytes: &[u8], mime: &str) -> Result<(String, String, String)> {
        let id = blake3::hash(bytes).to_hex()[..32].to_string();
        let ext = match mime {
            "image/png" => "png",
            "image/gif" => "gif",
            "image/webp" => "webp",
            "image/bmp" => "bmp",
            _ => "jpg",
        };
        let file = format!("{id}.{ext}");
        let dest = self.artwork_dir.join(&file);
        if !dest.exists() {
            let tmp = self.artwork_dir.join(format!("{file}.tmp"));
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, &dest)?;
        }
        Ok((id, mime.to_string(), file))
    }
}

fn merge(into: &mut ScanReport, r: ScanReport) {
    into.scanned += r.scanned;
    into.added += r.added;
    into.updated += r.updated;
    into.unchanged += r.unchanged;
    into.removed += r.removed;
    into.duplicates += r.duplicates;
    into.failed.extend(r.failed);
    into.cancelled |= r.cancelled;
}

fn write_track(
    tx: &Transaction,
    p: Prepared,
    folder_id: Option<&str>,
    art_id: Option<&str>,
) -> rusqlite::Result<Outcome> {
    let key = path_key(&p.path);
    let now = now_ms();
    let ext = p.path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let playable = !UNPLAYABLE_EXTENSIONS.contains(&ext.as_str());

    if p.existing_id.is_none() {
        // Duplicate detection: identical content already in the library at a path that still exists.
        let dup: Option<String> = tx
            .query_row(
                "SELECT path FROM tracks WHERE fingerprint = ?1 AND path != ?2 LIMIT 1",
                params![p.fingerprint, key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(other) = dup {
            if Path::new(&other).exists() {
                return Ok(Outcome::Duplicate);
            }
            // The original moved: update its path instead of creating a second row.
            tx.execute(
                "UPDATE tracks SET path = ?1, folder_id = ?2, file_size = ?3, file_mtime = ?4, updated_at = ?5 WHERE path = ?6",
                params![key, folder_id, p.size, p.mtime, now, other],
            )?;
            return Ok(Outcome::Updated);
        }
    }

    if let Some(id) = &p.existing_id {
        let user_edited: bool = tx.query_row("SELECT user_edited FROM tracks WHERE id = ?1", [id], |r| r.get(0))?;
        if user_edited {
            tx.execute(
                "UPDATE tracks SET file_size = ?1, file_mtime = ?2, fingerprint = ?3, duration_ms = ?4, bitrate_kbps = ?5,
                 sample_rate = ?6, channels = ?7, codec = ?8, updated_at = ?9 WHERE id = ?10",
                params![p.size, p.mtime, p.fingerprint, p.meta.duration_ms as i64, p.meta.bitrate_kbps, p.meta.sample_rate, p.meta.channels, p.meta.codec, now, id],
            )?;
            return Ok(Outcome::Updated);
        }
    }

    let m = &p.meta;
    let artist_ids = upsert_artists(tx, &m.artists)?;
    let artist_id = artist_ids[0].clone();
    let album_artist_id = match m.album_artist.as_deref().map(split_artists).and_then(|names| names.into_iter().next())
    {
        Some(a) => upsert_artist(tx, &a)?,
        None => artist_id.clone(),
    };
    let album_id = match &m.album {
        Some(title) => Some(upsert_album(tx, title, &album_artist_id, m.year, art_id)?),
        None => None,
    };

    let id = match &p.existing_id {
        Some(id) => {
            tx.execute(
                "UPDATE tracks SET folder_id = ?2, file_size = ?3, file_mtime = ?4, fingerprint = ?5, title = ?6, artist_id = ?7,
                 album_id = ?8, track_no = ?9, disc_no = ?10, year = ?11, genre = ?12, duration_ms = ?13, bitrate_kbps = ?14,
                 sample_rate = ?15, channels = ?16, codec = ?17, artwork_id = ?18, has_embedded_lyrics = ?19, playable = ?20,
                 updated_at = ?21 WHERE id = ?1",
                params![id, folder_id, p.size, p.mtime, p.fingerprint, m.title, artist_id, album_id, m.track_no, m.disc_no, m.year,
                    m.genre, m.duration_ms as i64, m.bitrate_kbps, m.sample_rate, m.channels, m.codec, art_id, m.has_lyrics, playable, now],
            )?;
            id.clone()
        }
        None => {
            let id = new_id();
            tx.execute(
                "INSERT INTO tracks (id, path, folder_id, file_size, file_mtime, fingerprint, title, artist_id, album_id, track_no,
                 disc_no, year, genre, duration_ms, bitrate_kbps, sample_rate, channels, codec, artwork_id, has_embedded_lyrics,
                 playable, added_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?22)",
                params![id, key, folder_id, p.size, p.mtime, p.fingerprint, m.title, artist_id, album_id, m.track_no, m.disc_no,
                    m.year, m.genre, m.duration_ms as i64, m.bitrate_kbps, m.sample_rate, m.channels, m.codec, art_id, m.has_lyrics,
                    playable, now],
            )?;
            tx.execute("DELETE FROM excluded_paths WHERE path = ?1", [&key])?;
            id
        }
    };
    set_credits(tx, &id, &artist_ids)?;
    refresh_fts(tx, &id)?;
    Ok(if p.existing_id.is_some() { Outcome::Updated } else { Outcome::Added })
}
