//! Lyrics: sidecar `.lrc` files, embedded tags, and manual imports.
//!
//! Lookup order: user-imported file in the lyrics directory → `.lrc` next to the audio file →
//! embedded lyrics tag. Nothing is fabricated: if none exist, `None` is returned.

use std::path::{Path, PathBuf};

use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Lyrics {
    /// Time-synchronised lines, sorted by time. Empty if only plain lyrics are available.
    pub synced: Vec<LyricLine>,
    pub plain: String,
    /// "imported", "sidecar" or "embedded".
    pub source: String,
}

/// Parse LRC text. Supports multiple timestamps per line (`[00:12.00][01:30.50]text`),
/// `[mm:ss]`, `[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss:xx]` and the `[offset:+/-ms]` tag.
/// Returns plain text when the input contains no timestamps.
pub fn parse_lrc(input: &str) -> (Vec<LyricLine>, String) {
    let mut lines = Vec::new();
    let mut plain = Vec::new();
    let mut offset: i64 = 0;
    for raw in input.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            if let Some(ms) = parse_timestamp(tag) {
                stamps.push(ms);
            } else if let Some(v) = tag.strip_prefix("offset:") {
                offset = v.trim().parse().unwrap_or(0);
            } else if stamps.is_empty() {
                // Metadata tag like [ar:Artist]; ignore the whole line.
                rest = "";
                break;
            }
            rest = stripped[end + 1..].trim_start();
        }
        let text = rest.trim().to_string();
        if stamps.is_empty() {
            if !text.is_empty() {
                plain.push(text);
            }
            continue;
        }
        plain.push(text.clone());
        for s in stamps {
            // A positive LRC offset means lyrics should appear earlier.
            let t = (s as i64 - offset).max(0) as u64;
            lines.push(LyricLine { time_ms: t, text: text.clone() });
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    // Drop trailing empty spacer lines but keep interior ones (they mark instrumental gaps).
    while lines.last().is_some_and(|l| l.text.is_empty()) {
        lines.pop();
    }
    (lines, plain.join("\n").trim().to_string())
}

fn parse_timestamp(tag: &str) -> Option<u64> {
    let (min, rest) = tag.split_once(':')?;
    let min: u64 = min.trim().parse().ok()?;
    let (sec, frac) = match rest.split_once(['.', ':']) {
        Some((s, f)) => (s, Some(f)),
        None => (rest, None),
    };
    let sec: u64 = sec.trim().parse().ok()?;
    if sec >= 60 {
        return None;
    }
    let frac_ms = match frac {
        Some(f) if !f.is_empty() && f.chars().all(|c| c.is_ascii_digit()) => {
            let digits = &f[..f.len().min(3)];
            let v: u64 = digits.parse().ok()?;
            match digits.len() {
                1 => v * 100,
                2 => v * 10,
                _ => v,
            }
        }
        Some(_) => return None,
        None => 0,
    };
    Some(min * 60_000 + sec * 1000 + frac_ms)
}

fn from_text(text: &str, source: &str) -> Option<Lyrics> {
    let (synced, plain) = parse_lrc(text);
    if synced.is_empty() && plain.is_empty() {
        return None;
    }
    Some(Lyrics { synced, plain, source: source.to_string() })
}

pub fn sidecar_path(audio: &Path) -> PathBuf {
    audio.with_extension("lrc")
}

/// Load lyrics for an audio file. `imported` is the user-imported lyrics file, if any.
pub fn load(audio: &Path, imported: Option<&Path>) -> Option<Lyrics> {
    if let Some(text) = imported.and_then(|p| std::fs::read_to_string(p).ok()) {
        if let Some(l) = from_text(&text, "imported") {
            return Some(l);
        }
    }
    if let Ok(text) = std::fs::read_to_string(sidecar_path(audio)) {
        if let Some(l) = from_text(&text, "sidecar") {
            return Some(l);
        }
    }
    let tagged = lofty::read_from_path(audio).ok()?;
    for tag in tagged.tags() {
        for key in [ItemKey::Lyrics, ItemKey::UnsyncLyrics] {
            if let Some(text) = tag.get_string(key) {
                if let Some(l) = from_text(text, "embedded") {
                    return Some(l);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synced_lyrics_with_metadata_and_offsets() {
        let lrc = "[ar:Someone]\n[ti:Song]\n[offset:500]\n[00:12.00]First line\n[00:15.5]Second\n[01:02.345][00:20.10]Chorus\n[00:30.00]\n";
        let (lines, plain) = parse_lrc(lrc);
        let times: Vec<u64> = lines.iter().map(|l| l.time_ms).collect();
        // The empty 00:30 line is an interior instrumental-gap marker and is kept.
        assert_eq!(times, vec![11_500, 15_000, 19_600, 29_500, 61_845]);
        assert_eq!(lines[2].text, "Chorus");
        assert!(plain.starts_with("First line\nSecond\nChorus"));
    }

    #[test]
    fn plain_text_is_not_synced() {
        let (lines, plain) = parse_lrc("Just words\nMore words\n");
        assert!(lines.is_empty());
        assert_eq!(plain, "Just words\nMore words");
    }

    #[test]
    fn rejects_bad_timestamps() {
        assert_eq!(parse_timestamp("00:75.00"), None);
        assert_eq!(parse_timestamp("ab:10"), None);
        assert_eq!(parse_timestamp("02:03"), Some(123_000));
        assert_eq!(parse_timestamp("02:03:5"), Some(123_500));
    }
}
