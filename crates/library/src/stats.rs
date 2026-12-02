//! Listening statistics and history-based mixes. Everything here is derived from the user's
//! own play history; with no history the results are empty (never invented).

use rusqlite::params;

use crate::queries::{track_from_row, TRACK_SELECT};
use crate::{ArtistSummary, Library, ListeningStats, Mix, Result, Track};

const DAY_MS: i64 = 86_400_000;
const MIX_SIZE: usize = 50;

impl Library {
    pub fn listening_stats(&self, from: i64, to: i64) -> Result<ListeningStats> {
        let conn = self.conn();
        let (total, plays, distinct): (i64, u32, u32) = conn.query_row(
            "SELECT COALESCE(SUM(listened_ms), 0), COUNT(*), COUNT(DISTINCT track_id) FROM play_history
             WHERE played_at >= ?1 AND played_at < ?2",
            params![from, to],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

        let top_tracks: Vec<(Track, u32)> = {
            let mut stmt = conn.prepare(&format!(
                "{TRACK_SELECT} JOIN (SELECT track_id, COUNT(*) AS n FROM play_history WHERE played_at >= ?1 AND played_at < ?2
                                     GROUP BY track_id) h ON h.track_id = t.id
                 ORDER BY h.n DESC, t.title LIMIT 10"
            ))?;
            let rows = stmt.query_map(params![from, to], |r| {
                let track = track_from_row(r)?;
                Ok(track)
            })?;
            let tracks: Vec<Track> = rows.collect::<rusqlite::Result<_>>()?;
            let mut count = conn.prepare(
                "SELECT COUNT(*) FROM play_history WHERE track_id = ?1 AND played_at >= ?2 AND played_at < ?3",
            )?;
            tracks
                .into_iter()
                .map(|t| {
                    let n: u32 = count.query_row(params![t.id, from, to], |r| r.get(0))?;
                    Ok((t, n))
                })
                .collect::<rusqlite::Result<_>>()?
        };

        let top_artist_ids: Vec<(String, u32)> = {
            let mut stmt = conn.prepare(
                "SELECT c.artist_id, COUNT(*) AS n FROM play_history h JOIN track_credits c ON c.track_id = h.track_id
                 WHERE h.played_at >= ?1 AND h.played_at < ?2 GROUP BY c.artist_id ORDER BY n DESC LIMIT 10",
            )?;
            let rows = stmt.query_map(params![from, to], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };

        let top_genres: Vec<(String, u32)> = {
            let mut stmt = conn.prepare(
                "SELECT t.genre, COUNT(*) AS n FROM play_history h JOIN tracks t ON t.id = h.track_id
                 WHERE h.played_at >= ?1 AND h.played_at < ?2 AND t.genre IS NOT NULL AND t.genre != ''
                 GROUP BY t.genre COLLATE NOCASE ORDER BY n DESC LIMIT 8",
            )?;
            let rows = stmt.query_map(params![from, to], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };

        let per_day: Vec<(i64, u64)> = {
            let mut stmt = conn.prepare(
                "SELECT (played_at / ?3) * ?3 AS day, SUM(listened_ms) FROM play_history
                 WHERE played_at >= ?1 AND played_at < ?2 GROUP BY day ORDER BY day",
            )?;
            let rows = stmt.query_map(params![from, to, DAY_MS], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        drop(conn);

        let mut top_artists: Vec<(ArtistSummary, u32)> = Vec::new();
        for (id, n) in top_artist_ids {
            if let Ok(a) = self.artist(&id) {
                top_artists.push((a, n));
            }
        }

        Ok(ListeningStats {
            from,
            to,
            total_listened_ms: total as u64,
            plays,
            distinct_tracks: distinct,
            top_tracks,
            top_artists,
            top_genres,
            per_day,
        })
    }

    /// Up to `count` mixes seeded by the most-listened artists of the last 90 days. Each mix
    /// contains the seed artist's tracks plus tracks sharing their genres, shuffled with a
    /// per-day seed so mixes are stable within a day and refresh daily.
    pub fn daily_mixes(&self, now: i64, count: usize) -> Result<Vec<Mix>> {
        let since = now - 90 * DAY_MS;
        let seeds: Vec<(String, String)> = {
            let conn = self.conn();
            let mut stmt = conn.prepare(
                "SELECT ar.id, ar.name FROM play_history h JOIN tracks t ON t.id = h.track_id JOIN artists ar ON ar.id = t.artist_id
                 WHERE h.played_at >= ?1 GROUP BY ar.id ORDER BY COUNT(*) DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![since, count as i64], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let day = (now / DAY_MS) as u64;
        let mut mixes = Vec::new();
        for (i, (artist_id, name)) in seeds.into_iter().enumerate() {
            let tracks: Vec<(String, Option<String>)> = {
                let conn = self.conn();
                let mut stmt = conn.prepare(
                    "SELECT t.id, COALESCE(t.artwork_id, al.artwork_id) FROM tracks t LEFT JOIN albums al ON al.id = t.album_id
                     WHERE t.playable = 1 AND (t.id IN (SELECT track_id FROM track_credits WHERE artist_id = ?1) OR (t.genre IS NOT NULL AND t.genre COLLATE NOCASE IN
                        (SELECT DISTINCT genre FROM tracks WHERE artist_id = ?1 AND genre IS NOT NULL)))",
                )?;
                let rows = stmt.query_map([&artist_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            if tracks.len() < 3 {
                continue;
            }
            let mut rng = fastrand_lite(day ^ (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut tracks = tracks;
            for k in (1..tracks.len()).rev() {
                let j = (rng() % (k as u64 + 1)) as usize;
                tracks.swap(k, j);
            }
            tracks.truncate(MIX_SIZE);
            let mut artwork_ids: Vec<String> = Vec::new();
            for (_, a) in &tracks {
                if let Some(a) = a {
                    if !artwork_ids.contains(a) {
                        artwork_ids.push(a.clone());
                    }
                }
                if artwork_ids.len() == 4 {
                    break;
                }
            }
            mixes.push(Mix {
                id: format!("mix-{artist_id}"),
                title: format!("Mix {}", mixes.len() + 1),
                description: format!("{name} and similar tracks from your library"),
                seed_artist_id: artist_id,
                artwork_ids,
                track_ids: tracks.into_iter().map(|(id, _)| id).collect(),
            });
        }
        Ok(mixes)
    }

    /// Library tracks related to `track_id` (same artist, album artist or genre), ordered by
    /// how often they were played. Used for "related tracks" and queue continuation.
    pub fn related_tracks(&self, track_id: &str, limit: u32) -> Result<Vec<Track>> {
        const SHARES_ARTIST: &str = "t.id IN (SELECT track_id FROM track_credits WHERE artist_id IN
                   (SELECT artist_id FROM track_credits WHERE track_id = ?1))";
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "{TRACK_SELECT}, (SELECT genre, album_id FROM tracks WHERE id = ?1) seed
             WHERE t.id != ?1 AND t.playable = 1 AND ({SHARES_ARTIST} OR
                   (seed.genre IS NOT NULL AND t.genre = seed.genre COLLATE NOCASE))
             ORDER BY ({SHARES_ARTIST}) DESC, (t.album_id IS seed.album_id) ASC, t.play_count DESC, random()
             LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![track_id, limit], track_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// Tiny deterministic PRNG (SplitMix64); avoids an extra dependency for mix shuffling.
fn fastrand_lite(seed: u64) -> impl FnMut() -> u64 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}
