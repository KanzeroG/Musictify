//! Musictify local library.
//!
//! Audio files stay on the filesystem; SQLite stores metadata, playlists, favourites and
//! listening history. All public types serialise as camelCase JSON for the UI.

mod artists;
pub mod cloud;
mod db;
pub mod lyrics;
pub mod m3u;
mod models;
mod playlists;
mod queries;
pub mod scan;
mod stats;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};

pub use models::*;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or_default()
}

pub(crate) fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub struct Library {
    conn: Mutex<Connection>,
    artwork_dir: PathBuf,
}

impl Library {
    /// Open (or create) the library database at `db_path`, storing extracted artwork in
    /// `artwork_dir`. Runs pending migrations.
    pub fn open(db_path: &Path, artwork_dir: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::create_dir_all(artwork_dir)?;
        let conn = Connection::open(db_path)?;
        Self::with_connection(conn, artwork_dir)
    }

    /// In-memory library, for tests.
    pub fn open_in_memory(artwork_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(artwork_dir)?;
        Self::with_connection(Connection::open_in_memory()?, artwork_dir)
    }

    fn with_connection(mut conn: Connection, artwork_dir: &Path) -> Result<Self> {
        db::configure(&conn)?;
        db::migrate(&mut conn)?;
        Ok(Self { conn: Mutex::new(conn), artwork_dir: artwork_dir.to_path_buf() })
    }

    pub(crate) fn conn(&self) -> MutexGuard<'_, Connection> {
        // A poisoned lock means a panic mid-query; SQLite itself is still consistent
        // (transactions roll back), so continuing is safe.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn schema_version(&self) -> Result<usize> {
        db::schema_version(&self.conn())
    }

    pub fn artwork_dir(&self) -> &Path {
        &self.artwork_dir
    }

    /// Resolve an artwork id to its file on disk, if it exists.
    pub fn artwork_path(&self, id: &str) -> Result<Option<(PathBuf, String)>> {
        let row: Option<(String, String)> = self
            .conn()
            .query_row("SELECT file_name, mime FROM artwork WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        Ok(row.map(|(f, m)| (self.artwork_dir.join(f), m)))
    }

    // ---- settings ----------------------------------------------------------------------

    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<String> =
            self.conn().query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        Ok(match raw {
            Some(s) => Some(serde_json::from_str(&s)?),
            None => None,
        })
    }

    pub fn set_setting<T: Serialize + ?Sized>(&self, key: &str, value: &T) -> Result<()> {
        let json = serde_json::to_string(value)?;
        self.conn().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, json],
        )?;
        Ok(())
    }

    /// All settings as a JSON object (for backups and the settings page).
    pub fn all_settings(&self) -> Result<serde_json::Map<String, serde_json::Value>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = serde_json::Map::new();
        for row in rows {
            let (k, v) = row?;
            map.insert(k, serde_json::from_str(&v).unwrap_or(serde_json::Value::Null));
        }
        Ok(map)
    }
}
