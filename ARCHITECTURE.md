# Architecture

## Overview

```
┌──────────────────────────── Desktop app (Tauri 2) ────────────────────────────┐
│  React UI (src/)  ──IPC (typed commands, events)──►  Rust shell (src-tauri/)  │
│                                                        │         │            │
│                                   musictify-audio ◄────┘         └──► musictify-library
│                                   (crates/audio-engine)               (crates/library)
│                                   rodio · Symphonia · cpal            SQLite · lofty
└──────────────────────────────────────────────────────────────────────────────┘
                                            │ HTTPS (Cloud Mode only, optional)
                                            ▼
                 ┌──────── User's own Cloudflare account ────────┐
                 │  Musictify Cloud API (cloud/worker)           │
                 │  Worker ──► D1 (metadata, sync, devices)      │
                 │         └─► R2 (audio + artwork objects)      │
                 └───────────────────────────────────────────────┘
                                            ▲
                       Future Android app ──┘ (same API, no desktop needed)
```

## Components

| Component | Path | Responsibility |
| --- | --- | --- |
| Audio engine | `crates/audio-engine` | Dedicated audio thread owning the output device; queue (context + up-next), shuffle/repeat, gapless pre-buffering, device selection and recovery. Pure queue logic is unit-tested separately. |
| Library | `crates/library` | SQLite schema + versioned migrations, incremental scanner, metadata/artwork extraction, playlists, favourites, history, stats, mixes, lyrics, M3U. |
| Desktop shell | `src-tauri` | IPC commands, `artwork://` protocol, tray, OS media controls, session persistence, single instance. |
| UI | `src` | React + Zustand + Tailwind. Engine state arrives via events; position is extrapolated locally (no polling). |
| Cloud API | `cloud/worker` | Optional, self-hosted. Auth, uploads, Range streaming, sync, quotas, remote-ingestion job contract. |

These were split into crates for testability (engine and library tests run without a webview) and for
reuse by a future Android client (models, queue logic and sync protocol are platform-independent).

## Key design decisions

- **Audio library choice.** *rodio 0.23* (on *cpal 0.18* + *Symphonia 0.5*) was chosen after evaluating
  rodio, Symphonia, CPAL and FFmpeg. It provides sample-accurate seeking, gapless source chaining,
  resampling and device APIs while staying pure Rust (no bundled native codec binaries). Limitation:
  no Opus decoder. FFmpeg is reserved for optional *conversion* at import time, invoked as an external
  process, never linked.
- **Engine threading.** `cpal::Stream` is not `Send` on all platforms, so one thread owns it and receives
  `Command`s; it sleeps when idle (no busy polling) and ticks every 50 ms only while playing.
- **Gapless.** When < 8 s remain, the next track is decoded and appended to the same rodio player; the
  transition is detected via the source count. If the queue changes after pre-buffering, the current
  track is reloaded at its position rather than playing the wrong song.
- **Device errors.** cpal error kinds are classified: device loss / invalidated stream → pause and
  rebuild (rate-limited); xruns and backend hiccups are ignored unless they persist.
- **Files, not blobs.** Audio stays on the filesystem (or in object storage); SQLite stores metadata only.
  Artwork is cached content-addressed (`blake3`) and served by hash through a custom protocol.
- **Security of IPC.** The webview never passes file paths to the player — only track ids, resolved in
  Rust. Paths the UI does send come from native dialogs or drag & drop and are validated. Tauri
  capabilities grant only window controls and dialogs; the settings command accepts an allow-list of keys.
- **Stable ids.** UUIDv4 for all library rows so they can sync across devices without collisions.

## Operating modes

**Local Mode (default, implemented).** Everything runs on the device; no network requests are made.

**Cloud Mode (optional, implemented).**
- The desktop *ingestion engine* (Rust) imports, fingerprints and optionally converts audio (FFmpeg, lossless
  targets only — no lossy-to-lossy re-encoding), then uploads via resumable multipart to the user's Cloud API.
- Objects are content-addressed (`audio/<sha256>.<ext>`), so identical files upload once across devices.
- Library metadata, playlists, favourites, play history and settings sync as JSON entities with
  last-writer-wins conflict resolution (newer `updatedAt` wins; ties break on device id so all replicas
  converge). Deletions are tombstones.
- Devices stream with HTTP Range requests using a bearer token, or short-lived signed URLs for players
  that cannot set headers. Local copies are either **offline downloads** (never evicted automatically) or
  **cache** (LRU-evicted under a size limit).
- **Ingestion is separate from streaming.** Workers cannot run FFmpeg or long downloads, so the Worker only
  stores *ingestion jobs*; an optional separate compute service (container/VM run by the user) can claim
  jobs with its own token, process them and upload results through the same API.

## Cloud API security model

- One owner per deployment. Devices pair once with `OWNER_PASSPHRASE` (constant-time comparison,
  10 failures / 15 min per IP).
- Refresh tokens are random 256-bit values stored only as SHA-256 hashes; revoking a device takes effect
  on the next request (revocation is checked on every authenticated call).
- Access tokens are HMAC-SHA256 signed, 15-minute lifetime. Stream URLs are HMAC-signed and expire in 1 hour.
- R2 is reached only via the Worker binding: no storage credentials exist on any device.
- Uploads: content type allow-list, size limits, quota reservation for in-flight uploads, and verification
  that the completed object matches the declared size.

## Data model (local SQLite, migration 0001)

Migration 0001: `artists`, `albums`, `tracks`, `artwork`, `music_folders`, `favorites`
(tracks/albums/artists), `playlists`, `playlist_folders`, `playlist_tracks`, `play_history`, `excluded_paths`,
`settings`, and the `tracks_fts` FTS5 index.

Migration 0002 (Cloud Mode): cloud object keys and content hash on `tracks` (cloud-only tracks use the pseudo-path
`cloud://<key>`), `downloads` (offline vs. cache, LRU by last access), `jobs` (persistent queue with retry/backoff),
`sync_tombstones`, and a `remote` flag on `play_history` so synced plays are not echoed back.

The desktop side of Cloud Mode lives in `crates/cloud` (API client, keyring secrets, job workers, sync), and the
audio engine resolves cloud-only queue entries to a cached file through a resolver hook right before decoding.

## Performance notes

Measured on the development container (not a benchmark of a release build): the engine thread is idle
(blocking receive) when not playing; while playing it wakes every 50 ms. The UI re-renders the seek bar at
~4 fps only while playing and visible. Formal measurements (startup time, memory, installer size) are a
Phase 6 task; no performance claims are made until they are measured on Windows release builds.
