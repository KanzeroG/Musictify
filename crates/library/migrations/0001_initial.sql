-- Musictify local library schema, version 1.
-- Identifiers are random UUIDv4 strings so rows can later be synchronised between devices
-- without collisions. Timestamps are Unix epoch milliseconds (UTC).

CREATE TABLE artists (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL COLLATE NOCASE UNIQUE,
    created_at  INTEGER NOT NULL
);

CREATE TABLE artwork (
    id          TEXT PRIMARY KEY,           -- blake3 hash of the image bytes
    mime        TEXT NOT NULL,
    file_name   TEXT NOT NULL,              -- relative to the artwork cache directory
    created_at  INTEGER NOT NULL
);

CREATE TABLE albums (
    id          TEXT PRIMARY KEY,
    title       TEXT NOT NULL COLLATE NOCASE,
    artist_id   TEXT NOT NULL REFERENCES artists(id),
    year        INTEGER,
    artwork_id  TEXT REFERENCES artwork(id) ON DELETE SET NULL,
    created_at  INTEGER NOT NULL,
    UNIQUE (title, artist_id)
);
CREATE INDEX albums_artist ON albums(artist_id);

CREATE TABLE music_folders (
    id            TEXT PRIMARY KEY,
    path          TEXT NOT NULL UNIQUE,
    added_at      INTEGER NOT NULL,
    last_scan_at  INTEGER
);

CREATE TABLE tracks (
    id              TEXT PRIMARY KEY,
    path            TEXT NOT NULL UNIQUE,
    folder_id       TEXT REFERENCES music_folders(id) ON DELETE SET NULL,
    file_size       INTEGER NOT NULL,
    file_mtime      INTEGER NOT NULL,
    fingerprint     TEXT NOT NULL,          -- fast content fingerprint for duplicate detection
    title           TEXT NOT NULL,
    artist_id       TEXT NOT NULL REFERENCES artists(id),
    album_id        TEXT REFERENCES albums(id),
    track_no        INTEGER,
    disc_no         INTEGER,
    year            INTEGER,
    genre           TEXT,
    duration_ms     INTEGER NOT NULL DEFAULT 0,
    bitrate_kbps    INTEGER,
    sample_rate     INTEGER,
    channels        INTEGER,
    codec           TEXT,
    artwork_id      TEXT REFERENCES artwork(id) ON DELETE SET NULL,
    has_embedded_lyrics INTEGER NOT NULL DEFAULT 0,
    playable        INTEGER NOT NULL DEFAULT 1, -- 0 when the format is known to be unsupported
    user_edited     INTEGER NOT NULL DEFAULT 0, -- 1 = keep DB metadata on rescan
    added_at        INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    play_count      INTEGER NOT NULL DEFAULT 0,
    last_played_at  INTEGER
);
CREATE INDEX tracks_album ON tracks(album_id, disc_no, track_no);
CREATE INDEX tracks_artist ON tracks(artist_id);
CREATE INDEX tracks_added ON tracks(added_at DESC);
CREATE INDEX tracks_fingerprint ON tracks(fingerprint);
CREATE INDEX tracks_last_played ON tracks(last_played_at DESC);

-- Liked songs, favourite albums and artists share one table.
CREATE TABLE favorites (
    entity_type TEXT NOT NULL CHECK (entity_type IN ('track', 'album', 'artist')),
    entity_id   TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    PRIMARY KEY (entity_type, entity_id)
);
CREATE INDEX favorites_recent ON favorites(entity_type, created_at DESC);

CREATE TABLE playlist_folders (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    parent_id   TEXT REFERENCES playlist_folders(id) ON DELETE CASCADE,
    created_at  INTEGER NOT NULL
);

CREATE TABLE playlists (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    folder_id   TEXT REFERENCES playlist_folders(id) ON DELETE SET NULL,
    artwork_id  TEXT REFERENCES artwork(id) ON DELETE SET NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE playlist_tracks (
    playlist_id TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    track_id    TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    added_at    INTEGER NOT NULL,
    PRIMARY KEY (playlist_id, position)
);
CREATE INDEX playlist_tracks_track ON playlist_tracks(track_id);

CREATE TABLE play_history (
    id          INTEGER PRIMARY KEY,
    track_id    TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    played_at   INTEGER NOT NULL,
    listened_ms INTEGER NOT NULL,
    completed   INTEGER NOT NULL
);
CREATE INDEX play_history_time ON play_history(played_at DESC);
CREATE INDEX play_history_track ON play_history(track_id);

-- Paths the user removed from the library; folder scans must not re-add them.
CREATE TABLE excluded_paths (
    path        TEXT PRIMARY KEY,
    excluded_at INTEGER NOT NULL
);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL                     -- JSON
);

-- Full-text index over the searchable fields; maintained by application code.
CREATE VIRTUAL TABLE tracks_fts USING fts5(
    track_id UNINDEXED, title, artist, album, genre,
    tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3'
);
