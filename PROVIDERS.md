# Music providers

Musictify plays music the user owns or is licensed to use. This document records what each potential
source **actually** offers, so features are never built on assumptions. Verify each provider's current
terms before enabling an integration — terms change.

**Status today:** only **local files** are implemented. Everything else below is research for Phase 3.

| Source | Metadata | Artwork | Playable audio | Auth | Licensing / restrictions | Status |
| --- | --- | --- | --- | --- | --- | --- |
| Local files & folders | ✅ tags via lofty | ✅ embedded / `cover.jpg` | ✅ | none | User's own files | **Implemented** |
| Direct URLs (user-supplied) | from file tags | from file | ✅ when the user has rights | none | User asserts rights to the file | Planned |
| MusicBrainz | ✅ | — | ❌ metadata only | none (meaningful User-Agent required) | Core data CC0; ~1 request/second rate limit | Planned |
| Cover Art Archive | — | ✅ | ❌ | none | Images remain © their rights holders; fine for personal display | Planned |
| Jamendo API | ✅ | ✅ | ✅ for tracks marked downloadable | user's own `client_id` | Creative Commons tracks; check each track's licence; API terms restrict commercial use | Planned |
| Internet Archive | ✅ | sometimes | ✅ for items whose licence permits | none | Licence varies **per item** (PD, CC, or none); must be checked per item | Planned |
| Audius API | ✅ | ✅ | streaming via API; downloads only if the artist enables them | app name | Audius API terms | Under evaluation |
| Spotify Web API | ✅ playlist metadata (OAuth) | ✅ | ❌ no full audio | user OAuth + developer app | Developer Terms restrict storing/combining content; verify current policy before use | Under evaluation (metadata import only) |

## Tools evaluated and not integrated

| Project | Licence | What it does | Decision |
| --- | --- | --- | --- |
| **yt-dlp** | Unlicense | Downloads media from YouTube and many sites | **Not integrated.** YouTube's Terms of Service prohibit downloading content except where YouTube provides a download feature; most music there is copyrighted. Conflicts with the "authorized sources only" principle. |
| **spotDL** | MIT | Matches Spotify metadata to YouTube audio and downloads it | **Not integrated** for the same reason: the audio comes from YouTube, not from a licensed source. |
| **FFmpeg** | LGPL 2.1+ (GPL if built with GPL components) | Transcoding | **Used as an external tool** for optional, lossless-target conversion at import. Invoked as a separate process, not linked. Users install it or point Musictify to it. |
| **rclone** | MIT | Sync to 70+ storage backends | Reference design for S3-compatible backends; not bundled. |
| **Lofty** | MIT / Apache-2.0 | Tag reading/writing | **Used** for metadata extraction. |
| **Symphonia** | MPL-2.0 | Pure-Rust decoding | **Used** (via rodio). File-level copyleft; unmodified. |

## Rules for any new provider

1. Declare capabilities explicitly (search, metadata, artwork, stream, download, lyrics, playlists).
2. Never present metadata-only results as playable.
3. Respect rate limits and identify the client honestly; never send the user's personal data.
4. No DRM circumvention, no scraping of services whose terms forbid it.
5. Credentials belong to the user and are stored in the OS credential store.
