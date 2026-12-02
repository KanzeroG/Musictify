//! Artist credits: a track can be credited to several artists, in order.
//!
//! `tracks.artist_id` is the primary (first) artist; `track_credits` holds every artist,
//! including the primary one.

use rusqlite::{params, OptionalExtension, Transaction};

use crate::scan::{prune_orphans, refresh_fts, upsert_artist};

/// Parts shorter than this keep a "/" name whole, so "AC/DC" or "M/A/R/R/S" stay one artist.
const MIN_SLASH_PART: usize = 3;

/// Split one artist tag value into names.
///
/// ";" always separates. "/" is the ID3v2.3 list separator but also appears in band names, so it
/// only separates when every part is at least [`MIN_SLASH_PART`] characters long, or when it is
/// surrounded by spaces. Commas and "&" are never split ("Earth, Wind & Fire").
pub fn split_artists(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for group in value.split(';') {
        for spaced in group.split(" / ") {
            let parts: Vec<&str> = spaced.split('/').map(str::trim).collect();
            let is_list = parts.len() > 1 && parts.iter().all(|p| p.chars().count() >= MIN_SLASH_PART);
            for name in if is_list { parts } else { vec![spaced.trim()] } {
                if !name.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(name)) {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

/// Find or create the artists, in order. Never empty.
pub(crate) fn upsert_artists(tx: &Transaction, names: &[String]) -> rusqlite::Result<Vec<String>> {
    if names.is_empty() {
        return Ok(vec![upsert_artist(tx, "Unknown Artist")?]);
    }
    names.iter().map(|n| upsert_artist(tx, n)).collect()
}

pub(crate) fn set_credits(tx: &Transaction, track_id: &str, artist_ids: &[String]) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM track_credits WHERE track_id = ?1", [track_id])?;
    for (pos, artist) in artist_ids.iter().enumerate() {
        tx.execute(
            "INSERT OR IGNORE INTO track_credits (track_id, artist_id, position) VALUES (?1, ?2, ?3)",
            params![track_id, artist, pos as i64],
        )?;
    }
    Ok(())
}

/// Migration step: split combined artists that earlier versions stored as a single name.
/// Tracks the user edited by hand keep the artist they chose.
pub(crate) fn split_existing(tx: &Transaction) -> rusqlite::Result<()> {
    let combined: Vec<(String, Vec<String>)> = {
        let mut stmt = tx.prepare("SELECT id, name FROM artists")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .map(|(id, name)| (id, split_artists(&name)))
            .filter(|(_, names)| names.len() > 1)
            .collect()
    };
    for (old, names) in combined {
        let ids = upsert_artists(tx, &names)?;
        let primary = &ids[0];

        let tracks: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM tracks WHERE artist_id = ?1 AND user_edited = 0")?;
            let rows = stmt.query_map([&old], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for id in &tracks {
            tx.execute("UPDATE tracks SET artist_id = ?1 WHERE id = ?2", params![primary, id])?;
            set_credits(tx, id, &ids)?;
        }

        let albums: Vec<(String, String)> = {
            let mut stmt = tx.prepare("SELECT id, title FROM albums WHERE artist_id = ?1")?;
            let rows = stmt.query_map([&old], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (album, title) in albums {
            let existing: Option<String> = tx
                .query_row("SELECT id FROM albums WHERE title = ?1 AND artist_id = ?2", params![title, primary], |r| {
                    r.get(0)
                })
                .optional()?;
            match existing {
                // The primary artist already has this album: merge into it.
                Some(target) => {
                    tx.execute("UPDATE tracks SET album_id = ?1 WHERE album_id = ?2", params![target, album])?;
                    move_favorite(tx, "album", &album, &target)?;
                    tx.execute("DELETE FROM albums WHERE id = ?1", [&album])?;
                }
                None => {
                    tx.execute("UPDATE albums SET artist_id = ?1 WHERE id = ?2", params![primary, album])?;
                }
            }
        }

        let still_used: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM tracks WHERE artist_id = ?1) OR EXISTS (SELECT 1 FROM albums WHERE artist_id = ?1)",
            [&old],
            |r| r.get(0),
        )?;
        if !still_used {
            move_favorite(tx, "artist", &old, primary)?;
        }
        for id in &tracks {
            refresh_fts(tx, id)?;
        }
    }
    prune_orphans(tx)
}

fn move_favorite(tx: &Transaction, kind: &str, from: &str, to: &str) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO favorites (entity_type, entity_id, created_at)
         SELECT entity_type, ?3, created_at FROM favorites WHERE entity_type = ?1 AND entity_id = ?2",
        params![kind, from, to],
    )?;
    tx.execute("DELETE FROM favorites WHERE entity_type = ?1 AND entity_id = ?2", params![kind, from])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::split_artists;

    #[test]
    fn splits_lists_but_keeps_band_names() {
        let s = |v: &str| split_artists(v);
        assert_eq!(s("Bondan Prakoso/Fade2Black"), ["Bondan Prakoso", "Fade2Black"]);
        assert_eq!(s("Kendis/adis"), ["Kendis", "adis"]);
        assert_eq!(s("A One; B Two;C Three"), ["A One", "B Two", "C Three"]);
        assert_eq!(s("U2 / Mary"), ["U2", "Mary"]);
        for whole in ["AC/DC", "M/A/R/R/S", "Au/Ra", "Earth, Wind & Fire", "Tyler, The Creator", ".Feast"] {
            assert_eq!(s(whole), [whole]);
        }
        assert_eq!(s("AC/DC; Someone"), ["AC/DC", "Someone"]);
        assert_eq!(s("Same/same"), ["Same"]);
        assert!(s(" ; / ").iter().all(|n| !n.trim().is_empty()));
    }
}
