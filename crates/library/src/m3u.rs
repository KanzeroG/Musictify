//! M3U / M3U8 playlist import and export.

use std::path::{Path, PathBuf};

use crate::Track;

/// Render an extended M3U8 playlist (UTF-8) with absolute paths.
pub fn export(name: &str, tracks: &[Track]) -> String {
    let mut out = String::from("#EXTM3U\n");
    out.push_str(&format!("#PLAYLIST:{}\n", name.replace('\n', " ")));
    for t in tracks {
        let secs = t.duration_ms / 1000;
        out.push_str(&format!(
            "#EXTINF:{secs},{} - {}\n",
            t.artist_name.replace('\n', " "),
            t.title.replace('\n', " ")
        ));
        // Other players do not understand the Windows extended-length prefix.
        out.push_str(t.path.strip_prefix(r"\\?\").filter(|p| !p.starts_with("UNC")).unwrap_or(&t.path));
        out.push('\n');
    }
    out
}

/// Parse an M3U/M3U8 file into absolute local paths. Relative entries are resolved against
/// the playlist's directory; URLs and comment lines are skipped. Returns (name, paths).
pub fn parse(content: &str, playlist_path: &Path) -> (Option<String>, Vec<PathBuf>) {
    let base = playlist_path.parent().unwrap_or(Path::new(""));
    let mut name = None;
    let mut paths = Vec::new();
    for line in content.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        if let Some(n) = line.strip_prefix("#PLAYLIST:") {
            name = Some(n.trim().to_string());
            continue;
        }
        if line.starts_with('#') || line.contains("://") {
            continue;
        }
        let p = PathBuf::from(line.replace('\\', std::path::MAIN_SEPARATOR_STR));
        paths.push(if p.is_absolute() { p } else { base.join(p) });
    }
    (name, paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_resolves_relative_and_skips_urls() {
        let content = "#EXTM3U\n#PLAYLIST:Road\n#EXTINF:10,A - B\nsongs/a.mp3\nhttp://example.com/x.mp3\n/abs/b.flac\n";
        let (name, paths) = parse(content, Path::new("/music/list.m3u8"));
        assert_eq!(name.as_deref(), Some("Road"));
        assert_eq!(paths, vec![PathBuf::from("/music/songs/a.mp3"), PathBuf::from("/abs/b.flac")]);
    }
}
