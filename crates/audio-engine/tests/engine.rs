//! End-to-end engine test against a real output device.
//!
//! Requires an audio output, so it only runs when `MUSICTIFY_DEVICE_TESTS=1`. On a headless
//! Linux box, ALSA's built-in null device works: `printf 'pcm.!default { type null }\n' > ~/.asoundrc`.

use std::path::PathBuf;
use std::process::Command as Proc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use musictify_audio::{AudioEngine, Command, EngineEvent, PlaybackStatus, QueueItem};

/// Device tests share one audio output; run them one at a time.
static DEVICE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn tone(dir: &std::path::Path, name: &str, secs: u32) -> PathBuf {
    let out = dir.join(name);
    let ok = Proc::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("sine=frequency=440:duration={secs}"))
        .args(["-ac", "2", "-ar", "44100", "-c:a", "flac"])
        .arg(&out)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    out
}

fn wait_for(rx: &mpsc::Receiver<EngineEvent>, timeout: Duration, mut pred: impl FnMut(&EngineEvent) -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(ev) if pred(&ev) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

#[test]
fn plays_seeks_and_advances_gaplessly() {
    if std::env::var("MUSICTIFY_DEVICE_TESTS").as_deref() != Ok("1") {
        eprintln!("set MUSICTIFY_DEVICE_TESTS=1 to run device tests");
        return;
    }
    let _device = DEVICE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("musictify-engine-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let items: Vec<QueueItem> = [("a.flac", 3), ("b.flac", 2)]
        .iter()
        .map(|(n, s)| QueueItem { track_id: n.to_string(), path: tone(&dir, n, *s), duration_ms: None })
        .collect();

    let (tx, rx) = mpsc::channel();
    let engine = AudioEngine::spawn(0.5, None, move |ev| {
        let _ = tx.send(ev);
    });

    engine.send(Command::Load { items, start: 0, position_ms: 0, autoplay: true });
    assert!(wait_for(
        &rx,
        Duration::from_secs(5),
        |e| matches!(e, EngineEvent::State(s) if s.status == PlaybackStatus::Playing && s.duration_ms.is_some_and(|d| d.abs_diff(3000) < 100))
    ));

    // Position advances in real time.
    assert!(wait_for(
        &rx,
        Duration::from_secs(3),
        |e| matches!(e, EngineEvent::Position { position_ms, .. } if *position_ms >= 500)
    ));

    // Pause holds position.
    engine.send(Command::Pause);
    let mut paused_at = 0;
    assert!(wait_for(&rx, Duration::from_secs(2), |e| match e {
        EngineEvent::State(s) if s.status == PlaybackStatus::Paused => {
            paused_at = s.position_ms;
            true
        }
        _ => false,
    }));
    std::thread::sleep(Duration::from_millis(400));
    engine.send(Command::Refresh);
    assert!(wait_for(
        &rx,
        Duration::from_secs(2),
        |e| matches!(e, EngineEvent::State(s) if s.position_ms.abs_diff(paused_at) < 60)
    ));

    // Seek near the end, resume, and expect a gapless transition to track b.
    engine.send(Command::Seek(2_000));
    engine.send(Command::Play);
    assert!(wait_for(
        &rx,
        Duration::from_secs(5),
        |e| matches!(e, EngineEvent::TrackEnded { track_id, completed: true, .. } if track_id == "a.flac")
    ));
    assert!(wait_for(
        &rx,
        Duration::from_secs(2),
        |e| matches!(e, EngineEvent::State(s) if s.current.as_ref().is_some_and(|c| c.track_id == "b.flac"))
    ));

    // End of queue -> stopped.
    assert!(wait_for(
        &rx,
        Duration::from_secs(5),
        |e| matches!(e, EngineEvent::State(s) if s.status == PlaybackStatus::Stopped && s.current.is_none())
    ));
}

#[test]
fn sleep_timer_pauses_and_end_of_track_stops_before_next_song() {
    if std::env::var("MUSICTIFY_DEVICE_TESTS").as_deref() != Ok("1") {
        eprintln!("set MUSICTIFY_DEVICE_TESTS=1 to run device tests");
        return;
    }
    let _device = DEVICE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("musictify-sleep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let items: Vec<QueueItem> = [("s1.flac", 3), ("s2.flac", 3)]
        .iter()
        .map(|(n, s)| QueueItem { track_id: n.to_string(), path: tone(&dir, n, *s), duration_ms: None })
        .collect();
    let (tx, rx) = mpsc::channel();
    let engine = AudioEngine::spawn(0.5, None, move |ev| {
        let _ = tx.send(ev);
    });

    // Timed: pauses after ~1 s and reports the timer while running.
    engine.send(Command::Load { items: items.clone(), start: 0, position_ms: 0, autoplay: true });
    engine.send(Command::SetSleepTimer(Some(musictify_audio::SleepTimer::After { ms: 1000 })));
    assert!(wait_for(
        &rx,
        Duration::from_secs(2),
        |e| matches!(e, EngineEvent::State(s) if s.sleep_timer.is_some_and(|t| t.remaining_ms.is_some()))
    ));
    let started = Instant::now();
    assert!(wait_for(
        &rx,
        Duration::from_secs(3),
        |e| matches!(e, EngineEvent::State(s) if s.status == PlaybackStatus::Paused && s.sleep_timer.is_none())
    ));
    assert!(started.elapsed() < Duration::from_millis(1500));

    // End of track: the first song finishes, the second is loaded but not played.
    engine.send(Command::Load { items, start: 0, position_ms: 0, autoplay: true });
    engine.send(Command::SetSleepTimer(Some(musictify_audio::SleepTimer::EndOfTrack)));
    assert!(wait_for(&rx, Duration::from_secs(6), |e| matches!(e, EngineEvent::State(s)
        if s.status == PlaybackStatus::Paused && s.current.as_ref().is_some_and(|c| c.track_id == "s2.flac") && s.sleep_timer.is_none())));
}

#[test]
fn idle_time_before_load_is_not_listening_time() {
    if std::env::var("MUSICTIFY_DEVICE_TESTS").as_deref() != Ok("1") {
        eprintln!("set MUSICTIFY_DEVICE_TESTS=1 to run device tests");
        return;
    }
    let dir = std::env::temp_dir().join(format!("musictify-engine-idle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let items = vec![QueueItem { track_id: "a".into(), path: tone(&dir, "a.flac", 3), duration_ms: None }];

    let (tx, rx) = mpsc::channel();
    let engine = AudioEngine::spawn(0.0, None, move |ev| {
        let _ = tx.send(ev);
    });

    std::thread::sleep(Duration::from_secs(3));
    engine.send(Command::Load { items, start: 0, position_ms: 0, autoplay: true });
    assert!(wait_for(
        &rx,
        Duration::from_secs(5),
        |e| matches!(e, EngineEvent::State(s) if s.status == PlaybackStatus::Playing)
    ));
    std::thread::sleep(Duration::from_millis(300));
    engine.send(Command::Stop);

    let mut listened = None;
    assert!(wait_for(&rx, Duration::from_secs(2), |e| match e {
        EngineEvent::TrackEnded { listened_ms, .. } => {
            listened = Some(*listened_ms);
            true
        }
        _ => false,
    }));
    let listened = listened.unwrap();
    assert!((100..1_500).contains(&listened), "listened {listened} ms after ~300 ms of playback");
}
