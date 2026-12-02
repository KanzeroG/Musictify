//! Connection setup and versioned migrations (tracked with `PRAGMA user_version`).

use rusqlite::Connection;

use crate::Result;

/// Ordered migrations. Never edit a released migration; append a new one instead.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_initial.sql"),
    include_str!("../migrations/0002_cloud.sql"),
    include_str!("../migrations/0003_track_credits.sql"),
];

/// Version whose SQL is followed by [`crate::artists::split_existing`].
const TRACK_CREDITS_VERSION: usize = 3;

pub fn configure(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

pub fn migrate(conn: &mut Connection) -> Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        if i + 1 == TRACK_CREDITS_VERSION {
            crate::artists::split_existing(&tx)?;
        }
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
        log::info!("applied database migration {}", i + 1);
    }
    Ok(())
}

pub fn schema_version(conn: &Connection) -> Result<usize> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_migration_splits_combined_artists() {
        let mut conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        for sql in &MIGRATIONS[..2] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 2).unwrap();
        conn.execute_batch(
            "INSERT INTO artists (id, name, created_at) VALUES ('ab', 'Alpha/Bravo', 1), ('a', 'Alpha', 1), ('x', 'AC/DC', 1), ('e', 'Echo/Delta', 1);
             INSERT INTO albums (id, title, artist_id, created_at) VALUES ('al1', 'One', 'a', 1), ('al2', 'One', 'ab', 1), ('al3', 'Two', 'ab', 1);
             INSERT INTO tracks (id, path, file_size, file_mtime, fingerprint, title, artist_id, album_id, user_edited, added_at, updated_at) VALUES
               ('t1', 'p1', 1, 1, 'f1', 'S1', 'a', 'al1', 0, 1, 1), ('t2', 'p2', 1, 1, 'f2', 'S2', 'ab', 'al2', 0, 1, 1),
               ('t3', 'p3', 1, 1, 'f3', 'S3', 'ab', 'al3', 0, 1, 1), ('t4', 'p4', 1, 1, 'f4', 'S4', 'x', NULL, 0, 1, 1),
               ('t5', 'p5', 1, 1, 'f5', 'S5', 'e', NULL, 1, 1, 1);
             INSERT INTO favorites VALUES ('artist', 'ab', 5), ('album', 'al2', 6), ('track', 't2', 7);",
        )
        .unwrap();
        migrate(&mut conn).unwrap();

        let list = |sql: &str| -> Vec<String> {
            let mut s = conn.prepare(sql).unwrap();
            let r = s.query_map([], |r| r.get(0)).unwrap();
            r.collect::<rusqlite::Result<_>>().unwrap()
        };
        assert_eq!(list("SELECT name FROM artists ORDER BY name"), ["AC/DC", "Alpha", "Bravo", "Echo/Delta"]);
        assert_eq!(
            list("SELECT a.name FROM track_credits c JOIN artists a ON a.id = c.artist_id WHERE track_id = 't3' ORDER BY position"),
            ["Alpha", "Bravo"]
        );
        assert_eq!(list("SELECT id FROM albums ORDER BY id"), ["al1", "al3"], "same-title album merged");
        assert_eq!(list("SELECT album_id FROM tracks WHERE id = 't2'"), ["al1"]);
        assert_eq!(
            list("SELECT entity_type || ':' || entity_id FROM favorites ORDER BY 1"),
            ["album:al1", "artist:a", "track:t2"]
        );
        assert_eq!(list("SELECT track_id FROM tracks_fts WHERE tracks_fts MATCH 'bravo' ORDER BY 1"), ["t2", "t3"]);
        assert!(list("SELECT id FROM tracks WHERE id NOT IN (SELECT track_id FROM track_credits)").is_empty());
    }

    #[test]
    fn migrations_apply_once_and_are_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), MIGRATIONS.len());
        migrate(&mut conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), MIGRATIONS.len());
        let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
        assert_eq!(fk, 1);
    }
}
