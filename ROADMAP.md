# Roadmap

Legend: ✅ implemented and tested · 🟡 implemented, partially tested (see note) · ⬜ not started.
A feature is only marked ✅ once it has been exercised by automated tests or in the running app.

## Phase 0 — Research and planning ✅
- ✅ Environment, toolchain and dependency versions verified (Rust 1.97, Tauri 2.13, rodio 0.23, rusqlite 0.43)
- ✅ Audio library evaluation (rodio / Symphonia / cpal / FFmpeg) — see ARCHITECTURE.md
- ✅ Provider research — see PROVIDERS.md
- ✅ Cloud architecture — see ARCHITECTURE.md, CLOUD_SETUP.md

## Phase 1 — Desktop foundation ✅
- ✅ Tauri 2 + React + TypeScript + Vite + Tailwind + Zustand
- ✅ Original branding (logo, icons)
- ✅ Custom title bar, three-panel layout, persistent player bar, back/forward navigation
- ✅ SQLite with versioned migrations

## Phase 2 — Functional music player
- ✅ Folder scanning (incremental), file import, drag-and-drop import, duplicate detection
- ✅ Metadata + embedded/folder artwork extraction; metadata editing (DB-only, survives rescans)
- ✅ Real playback: play/pause/seek/next/previous/volume/mute/speed (device test on a real-time audio sink)
- ✅ Gapless playback (device test verifies sample-continuous transition)
- ✅ Queue: up-next, play next, add to queue, reorder/remove, shuffle, repeat one/all (unit tests)
- ✅ Playlists, folders, drag reorder, liked songs, favourite albums/artists, M3U8 import/export
- ✅ Local search (FTS5, prefix matching)
- ✅ Playback session persistence (verified across app restart)
- ✅ Output device selection; device-loss recovery with backoff
- 🟡 Windows media session (SMTC) and media keys — implemented via `souvlaki`; to be verified on Windows
- 🟡 System tray, minimize to tray, single instance — implemented; to be verified on Windows
- ⬜ Opus playback (needs an Opus decoder; Symphonia 0.5 has none)
- ⬜ Folder watching (currently: manual / on-demand rescans)
- ⬜ Writing edited tags back into audio files (deliberately DB-only for now)

## Phase 3 — Music providers
- ✅ Provider research and policy (PROVIDERS.md)
- ⬜ Provider trait + capability model in Rust
- ⬜ MusicBrainz / Cover Art Archive metadata & artwork lookup
- ⬜ Openly licensed audio sources (Jamendo with user API key, Internet Archive)
- ⬜ Online lyrics provider (only one whose terms allow it)

## Phase 4 — Cloud integration
- ✅ Cloud API (Worker + D1 + R2): pairing, revocable devices, access tokens, quotas, deduplicated multipart
  uploads, Range streaming, signed URLs, LWW sync, orphan cleanup, remote-ingestion contract (8 workerd tests)
- ✅ CLOUD_SETUP.md deployment guide (nothing is deployed by the project)
- ✅ Desktop Cloud Mode: setup wizard (URL test → pairing), device list/revoke, disconnect — verified in the running app
- ✅ Device token in the OS credential store (`keyring`; Windows Credential Manager on Windows, Secret Service verified on Linux)
- ✅ Persistent background jobs: upload, offline download, cache prefetch; progress, cancel, retry with backoff (unit tests)
- ✅ Resumable multipart upload, Range-resumable download, content-hash dedupe, sync push/pull with LWW
  (two-device end-to-end test against `wrangler dev`; byte-identical streaming)
- ✅ Playing cloud-only songs: streamed into an LRU cache before decoding; upcoming songs prefetched (verified in app)
- ✅ Offline downloads (never auto-evicted) vs. cache with configurable limit; Downloads page; cloud/offline badges
- ✅ Optional FFmpeg conversion (WAV/AIFF → FLAC only, no lossy re-encoding; tags kept, cancellable — unit tests)
- ⬜ Progressive streaming (start playback before the whole file is cached)
- ⬜ "Downloaded only" offline mode toggle
- ⬜ Additional storage backends behind the API (B2, COS, AWS S3, MinIO)

## Phase 5 — Advanced features
- ✅ Synced lyrics (LRC sidecar, embedded, manual import), click-to-seek, fullscreen lyrics
- ✅ Listening statistics; history-based mixes; related tracks
- ✅ Fullscreen Now Playing
- ✅ Sleep timer (timed with 10 s fade-out, or end of current track; runs in the engine so it works minimized — device test)
- ⬜ Equalizer, crossfade, ReplayGain/normalization, visualizer
- ⬜ Smart playlists; mini player window; Discord Rich Presence (opt-in)

## Phase 6 — Optimization and release
- 🟡 CI: Rust fmt/clippy/tests, TypeScript lint/typecheck/tests, Worker tests, Windows build (workflows added)
- ⬜ Performance measurements on Windows release builds (startup, memory, CPU, installer size)
- ⬜ Signed installer and auto-updates (requires signing keys owned by the maintainer)
- ⬜ Accessibility audit

## Future — Android
Reuse: audio-engine queue logic, library models, sync protocol, Cloud API. Not started by design.
