-- Cloud Mode support (all optional; unused in Local Mode).

-- Cloud object keys for tracks uploaded to (or synced from) the user's Cloud API.
-- Cloud-only tracks (synced from another device) use the pseudo-path `cloud://<audio key>`.
ALTER TABLE tracks ADD COLUMN content_sha256 TEXT;
ALTER TABLE tracks ADD COLUMN cloud_audio_key TEXT;
ALTER TABLE tracks ADD COLUMN cloud_artwork_key TEXT;
CREATE INDEX tracks_cloud ON tracks(cloud_audio_key);

-- Local copies of cloud audio. 'offline' = explicit download, never evicted automatically;
-- 'cache' = temporary, evicted least-recently-used first when over the cache limit.
CREATE TABLE downloads (
    track_id        TEXT PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    kind            TEXT NOT NULL CHECK (kind IN ('offline', 'cache')),
    file_name       TEXT NOT NULL,
    size            INTEGER NOT NULL,
    created_at      INTEGER NOT NULL,
    last_access_at  INTEGER NOT NULL
);
CREATE INDEX downloads_lru ON downloads(kind, last_access_at);

-- Persistent background jobs (upload, download, sync), with retry bookkeeping.
CREATE TABLE jobs (
    id               INTEGER PRIMARY KEY,
    kind             TEXT NOT NULL,
    track_id         TEXT,
    status           TEXT NOT NULL CHECK (status IN ('queued', 'running', 'done', 'failed', 'cancelled')),
    progress         REAL NOT NULL DEFAULT 0,
    attempts         INTEGER NOT NULL DEFAULT 0,
    error            TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL,
    next_attempt_at  INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX jobs_status ON jobs(status, next_attempt_at);
CREATE UNIQUE INDEX jobs_active ON jobs(kind, track_id) WHERE status IN ('queued', 'running');

-- Deletions to propagate to the cloud.
CREATE TABLE sync_tombstones (
    kind        TEXT NOT NULL,
    id          TEXT NOT NULL,
    deleted_at  INTEGER NOT NULL,
    PRIMARY KEY (kind, id)
);

-- Plays received from other devices are not pushed back.
ALTER TABLE play_history ADD COLUMN remote INTEGER NOT NULL DEFAULT 0;
