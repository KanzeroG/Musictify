# Third-party notices

Musictify is MIT-licensed and builds on open-source software. Licence inventory of the Rust dependency
tree for the Windows target (generated from `cargo metadata`, excluding dev-dependencies):

| Licence | Crates |
| --- | --- |
| MIT and/or Apache-2.0 (incl. dual/tri-licensed with Zlib, BSD, 0BSD, CC0, Unlicense) | ~260 |
| Unicode-3.0 | 18 (ICU data, via `url`/`idna`) |
| BSD-3-Clause | 3 |
| **MPL-2.0** | 21 — Symphonia (audio decoding) and `cssparser`/`selectors`/`dtoa-short`/`option-ext` (via Tauri) |

**MPL-2.0 note:** MPL-2.0 is a file-level copyleft licence compatible with distributing Musictify under
MIT. Musictify uses these crates unmodified; their source code is available from crates.io and their
upstream repositories (e.g. <https://github.com/pdeljanov/Symphonia>). Any modification to MPL-licensed
files must be published under MPL-2.0.

No GPL-licensed code is linked into Musictify. FFmpeg, when used for optional conversion, runs as a
separate external program supplied by the user.

## Key components

| Component | Licence | Use |
| --- | --- | --- |
| Tauri | MIT / Apache-2.0 | Desktop shell |
| rodio, cpal | MIT / Apache-2.0 | Audio output |
| Symphonia | MPL-2.0 | Audio decoding |
| Lofty | MIT / Apache-2.0 | Tag reading |
| rusqlite / SQLite | MIT / Public domain | Database |
| souvlaki | MIT | OS media controls |
| React, React DOM | MIT | UI |
| Zustand | MIT | UI state |
| TanStack Virtual | MIT | List virtualization |
| Lucide | ISC | Icons |
| Tailwind CSS | MIT | Styling (build time) |

The Musictify logo and icons are original works, released under the project's MIT licence.
To regenerate the inventory: `cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc`.
