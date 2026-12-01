# Development

## Prerequisites

- Rust stable (see `rust-version` in `Cargo.toml`), Node.js 22+, pnpm 10
- Tauri 2 system prerequisites: <https://v2.tauri.app/start/prerequisites/>
  - Windows: Microsoft C++ Build Tools and WebView2 (preinstalled on Windows 10/11)
  - Linux (development only): `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libasound2-dev libxdo-dev libssl-dev`
- FFmpeg on `PATH` is needed only to run the audio-format tests (fixtures are generated, not committed).

## Run

```bash
pnpm install
```

```bash
pnpm tauri dev
```

Use a throwaway library while developing by pointing the app at another data folder:

```bash
MUSICTIFY_DATA_DIR=/tmp/musictify-dev pnpm tauri dev
```

Index a folder without starting the UI:

```bash
cargo run -p musictify-library --example seed -- /tmp/musictify-dev /path/to/music
```

## Test & lint

```bash
cargo test --workspace
```

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

```bash
cargo fmt --all -- --check
```

```bash
pnpm typecheck && pnpm lint && pnpm test
```

The end-to-end audio test needs a real-time output device and is opt-in:

```bash
MUSICTIFY_DEVICE_TESTS=1 cargo test -p musictify-audio --test engine
```

On a headless Linux machine, a PulseAudio null sink works:
`pulseaudio --start && pactl load-module module-null-sink` (ALSA's `null` PCM is not real-time paced).

Cloud API tests (`cloud/worker`) run in `workerd` with local D1/R2:

```bash
cd cloud/worker && pnpm install && pnpm test
```

## Build an installer (Windows)

```bash
pnpm tauri build
```

Outputs NSIS and MSI installers under `target/release/bundle/`.

## Layout

```
crates/audio-engine   playback engine (queue logic + audio thread)
crates/library        SQLite library, scanner, playlists, lyrics, stats
src-tauri             desktop shell: IPC commands, tray, media controls, session
src                   React UI (components, layouts, pages, stores)
cloud/worker          self-hosted Cloud API (Cloudflare Worker, D1, R2)
assets/branding       logo sources
```
