<p align="center">
  <img src="assets/branding/musictify-mark.svg" width="96" height="96" alt="Musictify logo">
</p>

<h1 align="center">Musictify</h1>
<p align="center"><b>Your Music. Your Cloud. Your Rules.</b></p>
<p align="center">A free, open-source, privacy-first desktop music player built with Rust and Tauri.<br>
No ads. No account. No telemetry. Your library stays on your device, or in a cloud <i>you</i> own.</p>

---

> **Status: early development (v0.1.0, unreleased).** The local player and optional Cloud Mode work end to
> end. Windows-specific integrations are implemented but still need verification on Windows hardware.
> See [ROADMAP.md](ROADMAP.md) for an exact, honest feature checklist.

## What works today

- **Real audio engine in Rust** (rodio + Symphonia): play/pause/seek, gapless playback, queue with
  "play next"/"add to queue", shuffle, repeat one/all, volume curve, mute, playback speed, output-device
  selection, safe recovery when a device is unplugged, and session restore after restart.
- **Formats (tested):** MP3, FLAC, OGG Vorbis, M4A/AAC, WAV. Opus files are indexed but marked
  *unsupported* (Symphonia 0.5 has no Opus decoder yet).
- **Local library** in SQLite: incremental folder scanning, drag-and-drop import, embedded/folder artwork,
  duplicate detection, metadata editing (kept across rescans), "remove from library" without deleting files.
- **Spotify-inspired desktop UI:** three-panel layout, resizable/collapsible library sidebar with playlist
  folders, virtualized track lists, multi-select, drag-and-drop reordering, context menus, Now Playing panel,
  queue, synced lyrics (LRC or embedded) with click-to-seek, fullscreen player, search, listening stats,
  history-based mixes, light/dark themes and custom accent colors.
- **Windows integration:** custom title bar, system tray, minimize-to-tray, single instance,
  OS media controls / media keys (SMTC), NSIS/MSI bundling.
- **Optional Cloud Mode (Bring Your Own Storage):** a self-hosted Cloud API ([`cloud/worker`](cloud/worker))
  for Cloudflare Workers + D1 + R2 that each user deploys to **their own** account. The desktop app pairs
  with it through a setup wizard, uploads your library in the background (resumable, deduplicated, quota-aware),
  syncs playlists/likes/history across devices, streams cloud-only songs through a local cache, and keeps
  explicit offline downloads. Device tokens live in Windows Credential Manager.

## Principles

- **Local-first:** works fully offline with no cloud configuration.
- **Bring Your Own Storage:** no central server, no shared catalog, no developer-owned infrastructure.
- **Honest software:** no fake buttons, fake recommendations or fake stats. Recommendations come only
  from your own library and listening history.
- **Respect for creators:** Musictify plays music you own or are licensed to use. It does not bypass DRM
  and does not download from services whose terms forbid it. See [PROVIDERS.md](PROVIDERS.md).

## Getting started (development)

Prerequisites: Rust (stable), Node.js 22+, pnpm 10, and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/)
for your OS (WebView2 is preinstalled on Windows 10/11).

```bash
pnpm install
```

```bash
pnpm tauri dev
```

Then open **Settings → Library → Add folder** and pick a folder with music.
More detail, tests and tooling: [DEVELOPMENT.md](DEVELOPMENT.md).

## Documentation

| Document | Contents |
| --- | --- |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Components, data flow, Local vs Cloud Mode, security model |
| [ROADMAP.md](ROADMAP.md) | Phased plan with an implemented/tested checklist |
| [CLOUD_SETUP.md](CLOUD_SETUP.md) | Deploying your own Cloud API on Cloudflare (optional) |
| [PROVIDERS.md](PROVIDERS.md) | Music source research: capabilities, licensing, restrictions |
| [DEVELOPMENT.md](DEVELOPMENT.md) | Building, testing, project layout |
| [SECURITY.md](SECURITY.md) | Reporting vulnerabilities, security design |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How to contribute |

## License

[MIT](LICENSE). Third-party licenses: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
Musictify is not affiliated with Spotify; Spotify's desktop app was used only as a UI/UX reference.
