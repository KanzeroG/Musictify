//! Operating-system media controls: Windows System Media Transport Controls (media keys,
//! the volume flyout, lock screen), MPRIS on Linux and Now Playing on macOS, via `souvlaki`.
//!
//! The platform objects are not guaranteed to be `Send`, so they live in a main-thread
//! `thread_local` and are only touched through `run_on_main_thread`.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use musictify_audio::{Command, PlaybackStatus, PlayerState};
use musictify_library::Library;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection,
};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

thread_local! {
    static CONTROLS: RefCell<Option<Controls>> = const { RefCell::new(None) };
}

struct Controls {
    inner: MediaControls,
    playing: bool,
    position_ms: u64,
}

const SEEK_STEP: Duration = Duration::from_secs(10);

pub fn init(app: &AppHandle) {
    // souvlaki's MPRIS backend panics in its own thread without a D-Bus session bus
    // (e.g. headless Linux), so only enable it when one exists.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        log::info!("no D-Bus session bus; OS media controls disabled");
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        #[cfg(windows)]
        let hwnd = handle.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as *mut std::ffi::c_void);
        #[cfg(not(windows))]
        let hwnd = None;

        let config = PlatformConfig { display_name: "Musictify", dbus_name: "musictify", hwnd };
        let mut controls = match MediaControls::new(config) {
            Ok(c) => c,
            Err(e) => {
                log::warn!("OS media controls unavailable: {e:?}");
                return;
            }
        };
        let engine = handle.state::<AppState>().engine.clone();
        let position = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let pos = position.clone();
        let attached = controls.attach(move |event| {
            let cmd = match event {
                MediaControlEvent::Play => Command::Play,
                MediaControlEvent::Pause => Command::Pause,
                MediaControlEvent::Toggle => Command::TogglePlay,
                MediaControlEvent::Next => Command::Next,
                MediaControlEvent::Previous => Command::Previous,
                MediaControlEvent::Stop => Command::Stop,
                MediaControlEvent::SetPosition(MediaPosition(p)) => Command::Seek(p.as_millis() as u64),
                MediaControlEvent::Seek(dir) | MediaControlEvent::SeekBy(dir, _) => {
                    let cur = pos.load(std::sync::atomic::Ordering::Relaxed);
                    let step = SEEK_STEP.as_millis() as u64;
                    Command::Seek(match dir {
                        SeekDirection::Forward => cur + step,
                        SeekDirection::Backward => cur.saturating_sub(step),
                    })
                }
                MediaControlEvent::SetVolume(v) => Command::SetVolume(v.clamp(0.0, 1.0) as f32),
                _ => return,
            };
            engine.send(cmd);
        });
        if let Err(e) = attached {
            log::warn!("could not attach OS media controls: {e:?}");
            return;
        }
        POSITION.with(|p| *p.borrow_mut() = Some(position));
        CONTROLS.with(|c| *c.borrow_mut() = Some(Controls { inner: controls, playing: false, position_ms: 0 }));
        log::info!("OS media controls attached");
    });
}

thread_local! {
    static POSITION: RefCell<Option<Arc<std::sync::atomic::AtomicU64>>> = const { RefCell::new(None) };
}

fn with_controls(app: &AppHandle, f: impl FnOnce(&mut Controls) + Send + 'static) {
    let _ = app.run_on_main_thread(move || {
        CONTROLS.with(|c| {
            if let Some(controls) = c.borrow_mut().as_mut() {
                f(controls);
            }
        })
    });
}

fn playback(playing: bool, stopped: bool, position_ms: u64) -> MediaPlayback {
    let progress = Some(MediaPosition(Duration::from_millis(position_ms)));
    match (stopped, playing) {
        (true, _) => MediaPlayback::Stopped,
        (false, true) => MediaPlayback::Playing { progress },
        (false, false) => MediaPlayback::Paused { progress },
    }
}

pub fn update_state(app: &AppHandle, s: &PlayerState) {
    let playing = s.status == PlaybackStatus::Playing;
    let stopped = s.status == PlaybackStatus::Stopped || s.current.is_none();
    let position_ms = s.position_ms;
    with_controls(app, move |c| {
        c.playing = playing;
        c.position_ms = position_ms;
        POSITION.with(|p| {
            if let Some(p) = p.borrow().as_ref() {
                p.store(position_ms, std::sync::atomic::Ordering::Relaxed);
            }
        });
        let _ = c.inner.set_playback(playback(playing, stopped, position_ms));
    });
}

pub fn update_position(app: &AppHandle, position_ms: u64) {
    with_controls(app, move |c| {
        c.position_ms = position_ms;
        POSITION.with(|p| {
            if let Some(p) = p.borrow().as_ref() {
                p.store(position_ms, std::sync::atomic::Ordering::Relaxed);
            }
        });
        // Only MPRIS needs periodic progress; SMTC extrapolates from the last update.
        #[cfg(target_os = "linux")]
        {
            let _ = c.inner.set_playback(playback(c.playing, false, position_ms));
        }
    });
}

pub fn update_track(app: &AppHandle, library: &Arc<Library>, track_id: &str) {
    let Ok(track) = library.track(track_id) else { return };
    let cover = track
        .artwork_id
        .as_deref()
        .and_then(|id| library.artwork_path(id).ok().flatten())
        .map(|(p, _)| format!("file://{}", p.to_string_lossy().replace('\\', "/")));
    with_controls(app, move |c| {
        let _ = c.inner.set_metadata(MediaMetadata {
            title: Some(&track.title),
            artist: Some(&track.artist_name),
            album: track.album_title.as_deref(),
            cover_url: cover.as_deref(),
            duration: Some(Duration::from_millis(track.duration_ms)),
        });
    });
}
