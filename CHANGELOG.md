# Changelog

All notable changes are documented here. The project follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- Sleep timer (5–60 minutes with fade-out, or end of current track).
- Rust audio engine: gapless playback, queue, shuffle/repeat, device selection and recovery.
- SQLite library with incremental scanning, artwork, playlists, favourites, history, stats, lyrics, M3U.
- Tauri 2 desktop app with a Spotify-inspired UI, tray, OS media controls and session restore.
- Self-hosted Cloud API (Cloudflare Worker + D1 + R2) with auth, uploads, Range streaming and sync.
- Optional desktop Cloud Mode: setup wizard, background uploads/downloads, cross-device sync, cloud streaming cache and offline downloads.

### Fixed
- Global focus outline could not be overridden by components (double focus ring in the search box).
- Collection titles wrapped unnecessarily; they now scale to the header width.
- Quick-access tiles were invisible in the light theme.
- Volume slider was squeezed at common window widths; optional player buttons now hide below 1500 px.
- Now Playing panel no longer takes space when nothing is loaded.
