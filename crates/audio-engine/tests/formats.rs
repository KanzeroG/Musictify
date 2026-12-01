//! Decoding and seeking tests against real encoded files.
//!
//! Fixtures are generated with FFmpeg at test time so no audio is committed to the repository.
//! If `ffmpeg` is not on PATH the tests are skipped (with a message) rather than failing.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use musictify_audio::open_source;
use rodio::Source;

const SECONDS: u64 = 12;

fn fixture_dir() -> Option<PathBuf> {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        eprintln!("ffmpeg not found; skipping format tests");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("musictify-fixtures-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Some(dir)
}

fn encode(dir: &Path, ext: &str, codec_args: &[&str]) -> PathBuf {
    let out = dir.join(format!("tone.{ext}"));
    if !out.exists() {
        let status = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=440:duration={SECONDS}"))
            .args(["-ac", "2", "-ar", "44100"])
            .args(codec_args)
            .arg(&out)
            .status()
            .unwrap();
        assert!(status.success(), "ffmpeg failed for {ext}");
    }
    out
}

/// Decode, check duration, seek to the middle and verify the remaining sample count.
fn check_decode_and_seek(path: &Path) {
    let mut src = open_source(path).unwrap_or_else(|e| panic!("{e}"));
    let channels = u64::from(src.channels().get());
    let rate = u64::from(src.sample_rate().get());
    let total = src.total_duration().expect("duration should be known");
    let diff = total.as_millis().abs_diff(u128::from(SECONDS) * 1000);
    assert!(diff < 150, "{}: duration {total:?}", path.display());

    // Decode the first second to make sure samples are real (non-silent).
    let first: Vec<f32> = src.by_ref().take((rate * channels) as usize).collect();
    let peak = first.iter().fold(0f32, |m, s| m.max(s.abs()));
    assert!(peak > 0.05, "{}: decoded audio is silent", path.display());

    src.try_seek(Duration::from_secs(SECONDS / 2)).unwrap_or_else(|e| panic!("{}: seek: {e}", path.display()));
    let remaining = src.count() as u64;
    let expected = (SECONDS / 2) * rate * channels;
    // Allow 100 ms of slack for encoder padding.
    let slack = rate * channels / 10;
    assert!(
        remaining.abs_diff(expected) < slack,
        "{}: {remaining} samples after seek, expected ~{expected}",
        path.display()
    );
}

macro_rules! format_test {
    ($name:ident, $ext:literal, [$($arg:literal),*]) => {
        #[test]
        fn $name() {
            let Some(dir) = fixture_dir() else { return };
            check_decode_and_seek(&encode(&dir, $ext, &[$($arg),*]));
        }
    };
}

format_test!(wav, "wav", []);
format_test!(flac, "flac", ["-c:a", "flac"]);
format_test!(mp3, "mp3", ["-c:a", "libmp3lame", "-b:a", "192k"]);
format_test!(ogg_vorbis, "ogg", ["-c:a", "libvorbis"]);
format_test!(m4a_aac, "m4a", ["-c:a", "aac"]);

/// Symphonia 0.5 (used by rodio 0.23) has no Opus decoder. This test documents that the
/// engine reports a clean error instead of crashing, so the UI can mark the file unsupported.
#[test]
fn opus_is_reported_as_unsupported() {
    let Some(dir) = fixture_dir() else { return };
    let path = encode(&dir, "opus", &["-c:a", "libopus", "-ar", "48000"]);
    match open_source(&path) {
        Err(e) => eprintln!("opus correctly rejected: {e}"),
        Ok(mut src) => {
            // If a future dependency update adds Opus support, this flags it so docs get updated.
            let n = src.by_ref().take(48_000).count();
            panic!("Opus now decodes ({n} samples) — update the supported-format docs");
        }
    }
}
