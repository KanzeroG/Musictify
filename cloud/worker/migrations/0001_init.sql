-- Musictify Cloud API schema (Cloudflare D1). Times are Unix epoch milliseconds.

-- Paired devices. Refresh tokens are stored only as SHA-256 hashes.
CREATE TABLE devices (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    platform      TEXT NOT NULL,
    token_hash    TEXT NOT NULL UNIQUE,
    created_at    INTEGER NOT NULL,
    last_seen_at  INTEGER NOT NULL,
    revoked_at    INTEGER
);

-- Failed pairing attempts per client IP, for brute-force protection.
CREATE TABLE auth_failures (
    ip          TEXT NOT NULL,
    at          INTEGER NOT NULL
);
CREATE INDEX auth_failures_ip ON auth_failures(ip, at);

-- Stored media objects (content-addressed keys: audio/<sha256>.<ext>, artwork/<sha256>.<ext>).
CREATE TABLE objects (
    key           TEXT PRIMARY KEY,
    kind          TEXT NOT NULL CHECK (kind IN ('audio', 'artwork')),
    size          INTEGER NOT NULL,
    sha256        TEXT NOT NULL,
    content_type  TEXT NOT NULL,
    created_at    INTEGER NOT NULL,
    created_by    TEXT
);

-- In-progress multipart uploads; their declared size is reserved against the quota.
CREATE TABLE uploads (
    upload_id     TEXT PRIMARY KEY,
    key           TEXT NOT NULL,
    kind          TEXT NOT NULL,
    size          INTEGER NOT NULL,
    sha256        TEXT NOT NULL,
    content_type  TEXT NOT NULL,
    device_id     TEXT NOT NULL,
    created_at    INTEGER NOT NULL
);

-- Synchronised library entities (tracks, playlists, favourites, plays, settings) as JSON
-- documents with last-writer-wins conflict resolution. `seq` orders changes for pulls.
CREATE TABLE entities (
    kind        TEXT NOT NULL,
    id          TEXT NOT NULL,
    data        TEXT,
    updated_at  INTEGER NOT NULL,
    deleted     INTEGER NOT NULL DEFAULT 0,
    device_id   TEXT NOT NULL,
    seq         INTEGER NOT NULL,
    PRIMARY KEY (kind, id)
);
CREATE INDEX entities_seq ON entities(seq);

CREATE TABLE counters (
    name   TEXT PRIMARY KEY,
    value  INTEGER NOT NULL
);
INSERT INTO counters (name, value) VALUES ('seq', 0);

-- Remote ingestion jobs. The Worker only stores and hands out jobs; a separate compute
-- service (authenticated with INGEST_WORKER_TOKEN) performs downloads/conversion.
CREATE TABLE ingest_jobs (
    id          TEXT PRIMARY KEY,
    source      TEXT NOT NULL,              -- JSON: { "type": "url", "url": "..." }
    options     TEXT NOT NULL DEFAULT '{}', -- JSON
    status      TEXT NOT NULL CHECK (status IN ('queued', 'claimed', 'running', 'done', 'failed', 'cancelled')),
    progress    REAL NOT NULL DEFAULT 0,
    result      TEXT,                       -- JSON: { "trackId": "...", "audioKey": "..." }
    error       TEXT,
    created_by  TEXT NOT NULL,
    claimed_by  TEXT,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX ingest_jobs_status ON ingest_jobs(status, created_at);
