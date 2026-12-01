//! Playlists and playlist folders.

use rusqlite::{params, OptionalExtension, Transaction};

use crate::{new_id, now_ms, Error, Library, Playlist, PlaylistFolder, Result};

const PLAYLIST_SELECT: &str = "
SELECT p.id, p.name, p.description, p.folder_id, p.artwork_id, p.created_at, p.updated_at,
       COUNT(t.id), COALESCE(SUM(t.duration_ms), 0)
FROM playlists p
LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
LEFT JOIN tracks t ON t.id = pt.track_id";

fn renumber(tx: &Transaction, playlist_id: &str, track_ids: &[String]) -> rusqlite::Result<()> {
    let added: Vec<(String, i64)> = {
        let mut stmt =
            tx.prepare("SELECT track_id, added_at FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position")?;
        let rows = stmt.query_map([playlist_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    tx.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?1", [playlist_id])?;
    let now = now_ms();
    let mut stmt =
        tx.prepare("INSERT INTO playlist_tracks (playlist_id, position, track_id, added_at) VALUES (?1, ?2, ?3, ?4)")?;
    // Preserve each entry's original added_at (matching duplicates in order).
    let mut pool = added;
    for (pos, id) in track_ids.iter().enumerate() {
        let added_at = match pool.iter().position(|(t, _)| t == id) {
            Some(i) => pool.remove(i).1,
            None => now,
        };
        stmt.execute(params![playlist_id, pos as i64, id, added_at])?;
    }
    tx.execute("UPDATE playlists SET updated_at = ?2 WHERE id = ?1", params![playlist_id, now])?;
    Ok(())
}

impl Library {
    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!("{PLAYLIST_SELECT} GROUP BY p.id ORDER BY p.updated_at DESC"))?;
        let rows = stmt.query_map([], |r| {
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                folder_id: r.get(3)?,
                artwork_id: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
                track_count: r.get(7)?,
                duration_ms: r.get::<_, i64>(8)? as u64,
                mosaic: Vec::new(),
            })
        })?;
        let mut list: Vec<Playlist> = rows.collect::<rusqlite::Result<_>>()?;
        let mut mosaic = conn.prepare_cached(
            "SELECT DISTINCT COALESCE(t.artwork_id, al.artwork_id) AS art FROM playlist_tracks pt
             JOIN tracks t ON t.id = pt.track_id LEFT JOIN albums al ON al.id = t.album_id
             WHERE pt.playlist_id = ?1 AND art IS NOT NULL ORDER BY pt.position LIMIT 4",
        )?;
        for p in &mut list {
            p.mosaic = mosaic.query_map([&p.id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        }
        Ok(list)
    }

    pub fn playlist(&self, id: &str) -> Result<Playlist> {
        self.playlists()?.into_iter().find(|p| p.id == id).ok_or_else(|| Error::NotFound(format!("playlist {id}")))
    }

    pub fn create_playlist(&self, name: &str, description: &str, folder_id: Option<&str>) -> Result<Playlist> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("playlist name cannot be empty".into()));
        }
        let id = new_id();
        let now = now_ms();
        self.conn().execute(
            "INSERT INTO playlists (id, name, description, folder_id, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, name, description.trim(), folder_id, now],
        )?;
        self.playlist(&id)
    }

    pub fn update_playlist(
        &self,
        id: &str,
        name: Option<&str>,
        description: Option<&str>,
        folder_id: Option<Option<&str>>,
    ) -> Result<Playlist> {
        {
            let conn = self.conn();
            if let Some(n) = name.map(str::trim) {
                if n.is_empty() {
                    return Err(Error::Invalid("playlist name cannot be empty".into()));
                }
                conn.execute(
                    "UPDATE playlists SET name = ?2, updated_at = ?3 WHERE id = ?1",
                    params![id, n, now_ms()],
                )?;
            }
            if let Some(d) = description {
                conn.execute(
                    "UPDATE playlists SET description = ?2, updated_at = ?3 WHERE id = ?1",
                    params![id, d.trim(), now_ms()],
                )?;
            }
            if let Some(f) = folder_id {
                conn.execute("UPDATE playlists SET folder_id = ?2 WHERE id = ?1", params![id, f])?;
            }
        }
        self.playlist(id)
    }

    /// Set custom artwork from image bytes (or clear it with `None`).
    pub fn set_playlist_artwork(&self, id: &str, image: Option<(&[u8], &str)>) -> Result<Playlist> {
        let art_id = match image {
            Some((bytes, mime)) => {
                if !mime.starts_with("image/") || bytes.len() > 20 * 1024 * 1024 {
                    return Err(Error::Invalid("artwork must be an image under 20 MB".into()));
                }
                let (art, mime, file) = self.store_artwork_file(bytes, mime)?;
                self.conn().execute(
                    "INSERT OR IGNORE INTO artwork (id, mime, file_name, created_at) VALUES (?1, ?2, ?3, ?4)",
                    params![art, mime, file, now_ms()],
                )?;
                Some(art)
            }
            None => None,
        };
        self.conn().execute(
            "UPDATE playlists SET artwork_id = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, art_id, now_ms()],
        )?;
        self.playlist(id)
    }

    pub fn delete_playlist(&self, id: &str) -> Result<()> {
        self.conn().execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        self.tombstone("playlist", id)?;
        Ok(())
    }

    pub fn playlist_track_ids(&self, id: &str) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare_cached("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position")?;
        let rows = stmt.query_map([id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Append tracks. Returns how many were added (tracks already present are skipped when
    /// `skip_duplicates` is set).
    pub fn add_to_playlist(&self, id: &str, track_ids: &[String], skip_duplicates: bool) -> Result<u32> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let exists: Option<String> =
            tx.query_row("SELECT id FROM playlists WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        if exists.is_none() {
            return Err(Error::NotFound(format!("playlist {id}")));
        }
        let mut next: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM playlist_tracks WHERE playlist_id = ?1",
            [id],
            |r| r.get(0),
        )?;
        let now = now_ms();
        let mut added = 0;
        for t in track_ids {
            if skip_duplicates {
                let present: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2)",
                    params![id, t],
                    |r| r.get(0),
                )?;
                if present {
                    continue;
                }
            }
            tx.execute(
                "INSERT INTO playlist_tracks (playlist_id, position, track_id, added_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, next, t, now],
            )?;
            next += 1;
            added += 1;
        }
        tx.execute("UPDATE playlists SET updated_at = ?2 WHERE id = ?1", params![id, now])?;
        tx.commit()?;
        Ok(added)
    }

    /// Remove entries by position (positions refer to the current order).
    pub fn remove_from_playlist(&self, id: &str, positions: &[usize]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut ids = {
            let mut stmt =
                tx.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position")?;
            let rows = stmt.query_map([id], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut sorted = positions.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        for p in sorted.into_iter().rev() {
            if p < ids.len() {
                ids.remove(p);
            }
        }
        renumber(&tx, id, &ids)?;
        tx.commit()?;
        Ok(())
    }

    /// Move the entries at `positions` so they start at `to` (index in the resulting list).
    pub fn move_in_playlist(&self, id: &str, positions: &[usize], to: usize) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let ids = {
            let mut stmt =
                tx.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position")?;
            let rows = stmt.query_map([id], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut sel: Vec<usize> = positions.iter().copied().filter(|&p| p < ids.len()).collect();
        sel.sort_unstable();
        sel.dedup();
        let moving: Vec<String> = sel.iter().map(|&p| ids[p].clone()).collect();
        let mut rest: Vec<String> =
            ids.iter().enumerate().filter(|(i, _)| !sel.contains(i)).map(|(_, t)| t.clone()).collect();
        let at = to.min(rest.len());
        rest.splice(at..at, moving);
        renumber(&tx, id, &rest)?;
        tx.commit()?;
        Ok(())
    }

    // ---- folders -----------------------------------------------------------------------

    pub fn playlist_folders(&self) -> Result<Vec<PlaylistFolder>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, name, parent_id FROM playlist_folders ORDER BY name COLLATE NOCASE")?;
        let rows =
            stmt.query_map([], |r| Ok(PlaylistFolder { id: r.get(0)?, name: r.get(1)?, parent_id: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_playlist_folder(&self, name: &str, parent_id: Option<&str>) -> Result<PlaylistFolder> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("folder name cannot be empty".into()));
        }
        let id = new_id();
        self.conn().execute(
            "INSERT INTO playlist_folders (id, name, parent_id, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, name, parent_id, now_ms()],
        )?;
        Ok(PlaylistFolder { id, name: name.to_string(), parent_id: parent_id.map(str::to_owned) })
    }

    pub fn rename_playlist_folder(&self, id: &str, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Err(Error::Invalid("folder name cannot be empty".into()));
        }
        self.conn().execute("UPDATE playlist_folders SET name = ?2 WHERE id = ?1", params![id, name.trim()])?;
        Ok(())
    }

    /// Delete a folder. Playlists inside are kept and moved to the top level.
    pub fn delete_playlist_folder(&self, id: &str) -> Result<()> {
        self.conn().execute("DELETE FROM playlist_folders WHERE id = ?1", [id])?;
        Ok(())
    }
}
