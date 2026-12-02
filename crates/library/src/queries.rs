//! Read/write queries over tracks, albums, artists, favourites and search.

use rusqlite::{params, params_from_iter, OptionalExtension, Row};

use crate::artists::{set_credits, upsert_artists};
use crate::scan::{prune_orphans, refresh_fts, upsert_album, upsert_artist};
use crate::{
    now_ms, AlbumSummary, ArtistRef, ArtistSummary, Error, Library, LibraryCounts, Result, SearchResults, SortField,
    Track, TrackEdit, TrackQuery, TrackSource,
};

pub(crate) const TRACK_SELECT: &str = "
SELECT t.id, t.path, t.title, t.artist_id, ar.name, t.album_id, al.title, t.track_no, t.disc_no, t.year, t.genre,
       t.duration_ms, t.bitrate_kbps, t.sample_rate, t.codec, COALESCE(t.artwork_id, al.artwork_id),
       (fav.entity_id IS NOT NULL), t.play_count, t.last_played_at, t.added_at, t.playable,
       (t.cloud_audio_key IS NOT NULL), (t.path NOT LIKE 'cloud://%' OR dl.track_id IS NOT NULL), dl.kind,
       (SELECT json_group_array(json_object('id', ca.id, 'name', ca.name) ORDER BY c.position)
          FROM track_credits c JOIN artists ca ON ca.id = c.artist_id WHERE c.track_id = t.id)
FROM tracks t
JOIN artists ar ON ar.id = t.artist_id
LEFT JOIN albums al ON al.id = t.album_id
LEFT JOIN favorites fav ON fav.entity_type = 'track' AND fav.entity_id = t.id
LEFT JOIN downloads dl ON dl.track_id = t.id";

pub(crate) fn track_from_row(r: &Row) -> rusqlite::Result<Track> {
    let artist_id: String = r.get(3)?;
    let mut artists: Vec<ArtistRef> = serde_json::from_str(&r.get::<_, String>(24)?).unwrap_or_default();
    if artists.is_empty() {
        artists.push(ArtistRef { id: artist_id.clone(), name: r.get(4)? });
    }
    Ok(Track {
        id: r.get(0)?,
        path: r.get(1)?,
        title: r.get(2)?,
        artist_id,
        artist_name: artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
        artists,
        album_id: r.get(5)?,
        album_title: r.get(6)?,
        track_no: r.get(7)?,
        disc_no: r.get(8)?,
        year: r.get(9)?,
        genre: r.get(10)?,
        duration_ms: r.get::<_, i64>(11)? as u64,
        bitrate_kbps: r.get(12)?,
        sample_rate: r.get(13)?,
        codec: r.get(14)?,
        artwork_id: r.get(15)?,
        liked: r.get(16)?,
        play_count: r.get(17)?,
        last_played_at: r.get(18)?,
        added_at: r.get(19)?,
        playable: r.get(20)?,
        in_cloud: r.get(21)?,
        local_file: r.get(22)?,
        download: r.get(23)?,
    })
}

const ALBUM_SELECT: &str = "
SELECT al.id, al.title, al.artist_id, ar.name, al.year, al.artwork_id,
       COUNT(t.id), COALESCE(SUM(t.duration_ms), 0), (fav.entity_id IS NOT NULL), COALESCE(MIN(t.added_at), al.created_at)
FROM albums al
JOIN artists ar ON ar.id = al.artist_id
LEFT JOIN tracks t ON t.album_id = al.id
LEFT JOIN favorites fav ON fav.entity_type = 'album' AND fav.entity_id = al.id";

fn album_from_row(r: &Row) -> rusqlite::Result<AlbumSummary> {
    Ok(AlbumSummary {
        id: r.get(0)?,
        title: r.get(1)?,
        artist_id: r.get(2)?,
        artist_name: r.get(3)?,
        year: r.get(4)?,
        artwork_id: r.get(5)?,
        track_count: r.get(6)?,
        duration_ms: r.get::<_, i64>(7)? as u64,
        liked: r.get(8)?,
        added_at: r.get(9)?,
    })
}

const ARTIST_SELECT: &str = "
SELECT ar.id, ar.name,
       (SELECT COUNT(*) FROM track_credits c WHERE c.artist_id = ar.id),
       (SELECT COUNT(*) FROM albums a WHERE a.artist_id = ar.id),
       (SELECT COALESCE(t.artwork_id, a.artwork_id) FROM track_credits c JOIN tracks t ON t.id = c.track_id LEFT JOIN albums a ON a.id = t.album_id
         WHERE c.artist_id = ar.id AND COALESCE(t.artwork_id, a.artwork_id) IS NOT NULL LIMIT 1),
       (fav.entity_id IS NOT NULL)
FROM artists ar
LEFT JOIN favorites fav ON fav.entity_type = 'artist' AND fav.entity_id = ar.id";

fn artist_from_row(r: &Row) -> rusqlite::Result<ArtistSummary> {
    Ok(ArtistSummary {
        id: r.get(0)?,
        name: r.get(1)?,
        track_count: r.get(2)?,
        album_count: r.get(3)?,
        artwork_id: r.get(4)?,
        liked: r.get(5)?,
    })
}

/// Escape user input into an FTS5 prefix query: every token must match (AND).
pub(crate) fn fts_query(input: &str) -> Option<String> {
    let tokens: Vec<String> = input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"*", t.replace('"', "")))
        .collect();
    (!tokens.is_empty()).then(|| tokens.join(" "))
}

fn like_pattern(input: &str) -> String {
    let escaped = input.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    format!("%{escaped}%")
}

impl Library {
    pub fn tracks(&self, q: &TrackQuery) -> Result<Vec<Track>> {
        let mut sql = String::from(TRACK_SELECT);
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        let mut wheres: Vec<String> = Vec::new();
        let source = q.source.clone().unwrap_or(TrackSource::All);
        let default_order = match &source {
            TrackSource::All => "t.title COLLATE NOCASE",
            TrackSource::Liked => {
                wheres.push("fav.entity_id IS NOT NULL".into());
                "fav.created_at DESC"
            }
            TrackSource::RecentlyAdded => "t.added_at DESC",
            TrackSource::Downloaded => {
                wheres.push("dl.kind = 'offline'".into());
                "dl.created_at DESC"
            }
            TrackSource::RecentlyPlayed => {
                wheres.push("t.last_played_at IS NOT NULL".into());
                "t.last_played_at DESC"
            }
            TrackSource::MostPlayed => {
                wheres.push("t.play_count > 0".into());
                "t.play_count DESC, t.last_played_at DESC"
            }
            TrackSource::Album(id) => {
                args.push(id.clone().into());
                wheres.push(format!("t.album_id = ?{}", args.len()));
                "COALESCE(t.disc_no, 1), COALESCE(t.track_no, 9999), t.title COLLATE NOCASE"
            }
            TrackSource::Artist(id) => {
                args.push(id.clone().into());
                let n = args.len();
                wheres.push(format!(
                    "(al.artist_id = ?{n} OR t.id IN (SELECT track_id FROM track_credits WHERE artist_id = ?{n}))"
                ));
                "t.play_count DESC, al.year DESC, al.title COLLATE NOCASE, t.track_no"
            }
            TrackSource::Playlist(id) => {
                sql.push_str(" JOIN playlist_tracks pt ON pt.track_id = t.id");
                args.push(id.clone().into());
                wheres.push(format!("pt.playlist_id = ?{}", args.len()));
                "pt.position"
            }
        };
        if let Some(f) = q.filter.as_deref().and_then(fts_query) {
            args.push(f.into());
            wheres.push(format!("t.id IN (SELECT track_id FROM tracks_fts WHERE tracks_fts MATCH ?{})", args.len()));
        }
        if !wheres.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&wheres.join(" AND "));
        }
        let dir = if q.descending { "DESC" } else { "ASC" };
        let order = match q.sort {
            SortField::Default => default_order.to_string(),
            SortField::Title => format!("t.title COLLATE NOCASE {dir}"),
            SortField::Artist => {
                format!("ar.name COLLATE NOCASE {dir}, al.title COLLATE NOCASE, t.disc_no, t.track_no")
            }
            SortField::Album => format!("al.title COLLATE NOCASE {dir}, t.disc_no, t.track_no"),
            SortField::Duration => format!("t.duration_ms {dir}"),
            SortField::DateAdded => format!("t.added_at {dir}"),
            SortField::PlayCount => format!("t.play_count {dir}"),
        };
        sql.push_str(" ORDER BY ");
        sql.push_str(&order);
        if let Some(limit) = q.limit {
            sql.push_str(&format!(" LIMIT {limit}"));
        }
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), track_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn track(&self, id: &str) -> Result<Track> {
        let conn = self.conn();
        conn.query_row(&format!("{TRACK_SELECT} WHERE t.id = ?1"), [id], track_from_row)
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("track {id}")))
    }

    /// Tracks by id, preserving the requested order and skipping unknown ids.
    pub fn tracks_by_ids(&self, ids: &[String]) -> Result<Vec<Track>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn();
        let placeholders = vec!["?"; ids.len()].join(",");
        let mut stmt = conn.prepare(&format!("{TRACK_SELECT} WHERE t.id IN ({placeholders})"))?;
        let found: Vec<Track> =
            stmt.query_map(params_from_iter(ids), track_from_row)?.collect::<rusqlite::Result<_>>()?;
        // Not removed on use: a playlist may contain the same track more than once.
        let by_id: std::collections::HashMap<String, Track> = found.into_iter().map(|t| (t.id.clone(), t)).collect();
        Ok(ids.iter().filter_map(|id| by_id.get(id).cloned()).collect())
    }

    pub fn albums(&self) -> Result<Vec<AlbumSummary>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare_cached(&format!("{ALBUM_SELECT} GROUP BY al.id ORDER BY al.title COLLATE NOCASE"))?;
        let rows = stmt.query_map([], album_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn recently_added_albums(&self, limit: u32) -> Result<Vec<AlbumSummary>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare_cached(&format!("{ALBUM_SELECT} GROUP BY al.id ORDER BY MAX(t.added_at) DESC LIMIT ?1"))?;
        let rows = stmt.query_map([limit], album_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn liked_albums(&self) -> Result<Vec<AlbumSummary>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "{ALBUM_SELECT} WHERE fav.entity_id IS NOT NULL GROUP BY al.id ORDER BY fav.created_at DESC"
        ))?;
        let rows = stmt.query_map([], album_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn album(&self, id: &str) -> Result<AlbumSummary> {
        let conn = self.conn();
        conn.query_row(&format!("{ALBUM_SELECT} WHERE al.id = ?1 GROUP BY al.id"), [id], album_from_row)
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("album {id}")))
    }

    pub fn artist_albums(&self, artist_id: &str) -> Result<Vec<AlbumSummary>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "{ALBUM_SELECT} WHERE al.artist_id = ?1 GROUP BY al.id ORDER BY al.year DESC, al.title"
        ))?;
        let rows = stmt.query_map([artist_id], album_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn artists(&self) -> Result<Vec<ArtistSummary>> {
        let conn = self.conn();
        // Skip artists that no track or album refers to.
        let mut stmt = conn.prepare_cached(&format!(
            "{ARTIST_SELECT} WHERE EXISTS (SELECT 1 FROM track_credits c WHERE c.artist_id = ar.id)
                OR EXISTS (SELECT 1 FROM albums a WHERE a.artist_id = ar.id)
             ORDER BY ar.name COLLATE NOCASE"
        ))?;
        let rows = stmt.query_map([], artist_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn artist(&self, id: &str) -> Result<ArtistSummary> {
        let conn = self.conn();
        conn.query_row(&format!("{ARTIST_SELECT} WHERE ar.id = ?1"), [id], artist_from_row)
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("artist {id}")))
    }

    pub fn search(&self, query: &str, limit: u32) -> Result<SearchResults> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(SearchResults::default());
        }
        let tracks = match fts_query(query) {
            Some(f) => {
                let conn = self.conn();
                let mut stmt = conn.prepare_cached(&format!(
                    "{TRACK_SELECT} JOIN (SELECT track_id, bm25(tracks_fts, 0, 10.0, 5.0, 3.0, 1.0) AS rank
                                        FROM tracks_fts WHERE tracks_fts MATCH ?1) m ON m.track_id = t.id
                     ORDER BY m.rank, t.play_count DESC LIMIT ?2"
                ))?;
                let rows = stmt.query_map(params![f, limit], track_from_row)?;
                rows.collect::<rusqlite::Result<_>>()?
            }
            None => Vec::new(),
        };
        let like = like_pattern(query);
        let conn = self.conn();
        let albums = {
            let mut stmt = conn.prepare_cached(&format!(
                "{ALBUM_SELECT} WHERE al.title LIKE ?1 ESCAPE '\\' OR ar.name LIKE ?1 ESCAPE '\\'
                 GROUP BY al.id ORDER BY (al.title LIKE ?2 ESCAPE '\\') DESC, al.title LIMIT ?3"
            ))?;
            let starts = format!("{}%", &like[1..]);
            let rows = stmt.query_map(params![like, starts, limit], album_from_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let artists = {
            let mut stmt = conn.prepare_cached(&format!(
                "{ARTIST_SELECT} WHERE ar.name LIKE ?1 ESCAPE '\\' ORDER BY ar.name LIMIT ?2"
            ))?;
            let rows = stmt.query_map(params![like, limit], artist_from_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        drop(conn);
        let playlists =
            self.playlists()?.into_iter().filter(|p| p.name.to_lowercase().contains(&query.to_lowercase())).collect();
        Ok(SearchResults { tracks, albums, artists, playlists })
    }

    // ---- favourites --------------------------------------------------------------------

    /// Like or unlike a track, album or artist.
    pub fn set_favorite(&self, entity_type: &str, id: &str, liked: bool) -> Result<()> {
        if !matches!(entity_type, "track" | "album" | "artist") {
            return Err(Error::Invalid(format!("unknown entity type {entity_type}")));
        }
        let conn = self.conn();
        if liked {
            conn.execute(
                "INSERT OR IGNORE INTO favorites (entity_type, entity_id, created_at) VALUES (?1, ?2, ?3)",
                params![entity_type, id, now_ms()],
            )?;
        } else {
            conn.execute("DELETE FROM favorites WHERE entity_type = ?1 AND entity_id = ?2", params![entity_type, id])?;
            drop(conn);
            if entity_type == "track" {
                self.tombstone("favorite", &format!("track:{id}"))?;
            }
        }
        Ok(())
    }

    pub fn liked_artists(&self) -> Result<Vec<ArtistSummary>> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare_cached(&format!("{ARTIST_SELECT} WHERE fav.entity_id IS NOT NULL ORDER BY fav.created_at DESC"))?;
        let rows = stmt.query_map([], artist_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---- history -----------------------------------------------------------------------

    /// Record a listen. Only listens of at least 30 s (or half a short track) count as plays,
    /// mirroring common scrobbling rules, so skipping through tracks doesn't inflate stats.
    pub fn record_play(&self, track_id: &str, listened_ms: u64, completed: bool) -> Result<bool> {
        let mut conn = self.conn();
        let duration: Option<i64> =
            conn.query_row("SELECT duration_ms FROM tracks WHERE id = ?1", [track_id], |r| r.get(0)).optional()?;
        let Some(duration) = duration else { return Ok(false) };
        let threshold = 30_000.min((duration as u64) / 2).max(1);
        if listened_ms < threshold && !completed {
            return Ok(false);
        }
        let now = now_ms();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO play_history (track_id, played_at, listened_ms, completed) VALUES (?1, ?2, ?3, ?4)",
            params![track_id, now, listened_ms as i64, completed],
        )?;
        tx.execute(
            "UPDATE tracks SET play_count = play_count + 1, last_played_at = ?2 WHERE id = ?1",
            params![track_id, now],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn clear_history(&self) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM play_history", [])?;
        tx.execute("UPDATE tracks SET play_count = 0, last_played_at = NULL", [])?;
        tx.commit()?;
        Ok(())
    }

    // ---- editing -----------------------------------------------------------------------

    /// Edit metadata in the library database. Audio files are not modified; the edit is kept
    /// across rescans.
    pub fn update_track(&self, id: &str, edit: &TrackEdit) -> Result<Track> {
        {
            let mut conn = self.conn();
            let tx = conn.transaction()?;
            let current = {
                let mut stmt = tx.prepare(&format!("{TRACK_SELECT} WHERE t.id = ?1"))?;
                stmt.query_row([id], track_from_row)
                    .optional()?
                    .ok_or_else(|| Error::NotFound(format!("track {id}")))?
            };
            // An unchanged artist field keeps the existing credits; otherwise ";" separates artists.
            let artist_ids: Vec<String> = match edit.artist.as_deref().map(str::trim) {
                Some(a) if !a.is_empty() && a != current.artist_name => {
                    let names: Vec<String> =
                        a.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
                    upsert_artists(&tx, &names)?
                }
                _ => current.artists.iter().map(|a| a.id.clone()).collect(),
            };
            let artist_id = artist_ids[0].clone();
            let album_title = match &edit.album {
                Some(a) if a.trim().is_empty() => None,
                Some(a) => Some(a.trim().to_string()),
                None => current.album_title.clone(),
            };
            let album_id = match album_title {
                Some(title) => {
                    let album_artist = match edit.album_artist.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                        Some(a) => upsert_artist(&tx, a)?,
                        None => match &current.album_id {
                            Some(aid) => {
                                tx.query_row("SELECT artist_id FROM albums WHERE id = ?1", [aid], |r| r.get(0))?
                            }
                            None => artist_id.clone(),
                        },
                    };
                    Some(upsert_album(
                        &tx,
                        &title,
                        &album_artist,
                        edit.year.or(current.year),
                        current.artwork_id.as_deref(),
                    )?)
                }
                None => None,
            };
            let title =
                edit.title.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&current.title).to_string();
            tx.execute(
                "UPDATE tracks SET title = ?2, artist_id = ?3, album_id = ?4, track_no = ?5, disc_no = ?6, year = ?7, genre = ?8,
                 user_edited = 1, updated_at = ?9 WHERE id = ?1",
                params![
                    id,
                    title,
                    artist_id,
                    album_id,
                    edit.track_no.or(current.track_no),
                    edit.disc_no.or(current.disc_no),
                    edit.year.or(current.year),
                    edit.genre.clone().filter(|g| !g.trim().is_empty()).or(current.genre),
                    now_ms()
                ],
            )?;
            set_credits(&tx, id, &artist_ids)?;
            refresh_fts(&tx, id)?;
            prune_orphans(&tx)?;
            tx.commit()?;
        }
        self.track(id)
    }

    /// Remove tracks from the library without touching the audio files. The paths are
    /// remembered so folder rescans don't re-add them.
    pub fn remove_tracks(&self, ids: &[String]) -> Result<u32> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut n = 0;
        for id in ids {
            let path: Option<String> =
                tx.query_row("SELECT path FROM tracks WHERE id = ?1", [id], |r| r.get(0)).optional()?;
            if let Some(path) = path {
                tx.execute(
                    "INSERT OR REPLACE INTO excluded_paths (path, excluded_at) VALUES (?1, ?2)",
                    params![path, now_ms()],
                )?;
                tx.execute("DELETE FROM tracks_fts WHERE track_id = ?1", [id])?;
                tx.execute("DELETE FROM tracks WHERE id = ?1", [id])?;
                n += 1;
            }
        }
        prune_orphans(&tx)?;
        tx.commit()?;
        Ok(n)
    }

    pub fn counts(&self) -> Result<LibraryCounts> {
        let conn = self.conn();
        Ok(conn.query_row(
            "SELECT (SELECT COUNT(*) FROM tracks), (SELECT COUNT(*) FROM albums),
                    (SELECT COUNT(*) FROM artists WHERE id IN (SELECT artist_id FROM track_credits UNION SELECT artist_id FROM albums)),
                    (SELECT COUNT(*) FROM playlists), (SELECT COUNT(*) FROM favorites WHERE entity_type = 'track'),
                    (SELECT COALESCE(SUM(file_size), 0) FROM tracks), (SELECT COALESCE(SUM(duration_ms), 0) FROM tracks)",
            [],
            |r| {
                Ok(LibraryCounts {
                    tracks: r.get(0)?,
                    albums: r.get(1)?,
                    artists: r.get(2)?,
                    playlists: r.get(3)?,
                    liked: r.get(4)?,
                    total_bytes: r.get::<_, i64>(5)? as u64,
                    total_duration_ms: r.get::<_, i64>(6)? as u64,
                })
            },
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::fts_query;

    #[test]
    fn fts_query_escapes_and_prefixes() {
        assert_eq!(fts_query("hello wor").as_deref(), Some("\"hello\"* \"wor\"*"));
        assert_eq!(fts_query("AC/DC \"x").as_deref(), Some("\"AC\"* \"DC\"* \"x\"*"));
        assert_eq!(fts_query("  -- "), None);
    }
}
