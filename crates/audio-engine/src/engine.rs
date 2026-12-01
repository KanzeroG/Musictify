//! The playback engine thread.
//!
//! The audio output stream (`cpal::Stream`) is not `Send` on every platform, so a single
//! dedicated thread owns the output device and the rodio [`Player`]. Everything else talks to
//! it through [`Command`]s and receives [`EngineEvent`]s through a callback.
//!
//! Gapless playback: when the current track has less than [`PRELOAD_WINDOW`] remaining, the
//! next track is decoded and appended to the same rodio player, so the transition is
//! sample-continuous. The engine detects the transition when the player's source count drops.

use std::fs::File;
use std::io::BufReader;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rodio::cpal::traits::HostTrait;
use rodio::decoder::DecoderBuilder;
use rodio::{DeviceSinkBuilder, DeviceTrait, MixerDeviceSink, Player, Source};
use serde::{Deserialize, Serialize};

use crate::queue::{PlayQueue, QueueItem, RepeatMode};

const PRELOAD_WINDOW: Duration = Duration::from_secs(8);
const POSITION_INTERVAL: Duration = Duration::from_millis(500);
const UPCOMING_LIMIT: usize = 100;
const SLEEP_FADE: Duration = Duration::from_secs(10);
const TRANSIENT_WINDOW: Duration = Duration::from_secs(5);
const TRANSIENT_LIMIT: usize = 20;
const RECOVERY_COOLDOWN: Duration = Duration::from_secs(3);

/// Errors after which the output stream no longer works and must be rebuilt.
fn is_fatal(e: &rodio::cpal::Error) -> bool {
    use rodio::CpalErrorKind as K;
    matches!(e.kind(), K::DeviceNotAvailable | K::StreamInvalidated | K::HostUnavailable)
}

/// "Previous" restarts the current track instead when we are further in than this.
const RESTART_THRESHOLD: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackStatus {
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub status: PlaybackStatus,
    pub current: Option<QueueItem>,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub speed: f32,
    pub up_next: Vec<QueueItem>,
    pub context_upcoming: Vec<QueueItem>,
    /// Persisted device id, `None` = follow the system default.
    pub output_device: Option<String>,
    pub sleep_timer: Option<SleepTimerState>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SleepTimer {
    /// Pause after this many milliseconds of wall-clock time (with a short fade-out).
    #[serde(rename_all = "camelCase")]
    After { ms: u64 },
    /// Pause when the current track ends.
    EndOfTrack,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SleepTimerState {
    /// Remaining milliseconds for a timed sleep; `None` for end-of-track.
    pub remaining_ms: Option<u64>,
    pub end_of_track: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EngineEvent {
    /// Full state; emitted whenever anything other than the position changes.
    State(PlayerState),
    /// Lightweight position update while playing.
    #[serde(rename_all = "camelCase")]
    Position { position_ms: u64, duration_ms: Option<u64> },
    #[serde(rename_all = "camelCase")]
    TrackStarted { track_id: String },
    /// `listened_ms` is wall-clock listening time (excluding pauses), used for history/stats.
    #[serde(rename_all = "camelCase")]
    TrackEnded { track_id: String, listened_ms: u64, completed: bool },
    #[serde(rename_all = "camelCase")]
    Error { message: String, track_id: Option<String> },
}

#[derive(Debug)]
pub enum Command {
    /// Replace the context and start playing `start` at `position_ms`.
    Load {
        items: Vec<QueueItem>,
        start: usize,
        position_ms: u64,
        autoplay: bool,
    },
    Play,
    Pause,
    TogglePlay,
    Stop,
    Next,
    Previous,
    Seek(u64),
    SetVolume(f32),
    SetMuted(bool),
    SetShuffle(bool),
    SetRepeat(RepeatMode),
    SetSpeed(f32),
    AddToQueue(Vec<QueueItem>),
    PlayNext(Vec<QueueItem>),
    RemoveUpNext(usize),
    MoveUpNext {
        from: usize,
        to: usize,
    },
    ClearUpNext,
    JumpUpNext(usize),
    JumpContext(usize),
    RemoveTrack(String),
    SetOutputDevice(Option<String>),
    /// Start (`Some`) or cancel (`None`) the sleep timer.
    SetSleepTimer(Option<SleepTimer>),
    /// Request a fresh `State` event.
    Refresh,
    /// Internal: the output stream reported an error. `fatal` means the stream is gone
    /// (device unplugged, stream invalidated) and must be rebuilt.
    DeviceError {
        message: String,
        fatal: bool,
    },
    Shutdown,
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("could not open audio output: {0}")]
    Output(String),
    #[error("could not open file {path}: {source}")]
    Io { path: String, source: std::io::Error },
    #[error("{0}")]
    Unavailable(String),
    #[error("unsupported or corrupt audio file {path}: {reason}")]
    Decode { path: String, reason: String },
}

/// Handle to the engine thread. Dropping it shuts the engine down.
pub struct AudioEngine {
    tx: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

/// Maps a queue item to a local file right before it is decoded. Used for items that are not
/// plain local files (e.g. cloud audio fetched into a cache). May block while fetching.
pub type Resolver = std::sync::Arc<dyn Fn(&QueueItem) -> Result<std::path::PathBuf, String> + Send + Sync>;

impl AudioEngine {
    pub fn spawn<F>(initial_volume: f32, output_device: Option<String>, on_event: F) -> Self
    where
        F: Fn(EngineEvent) + Send + 'static,
    {
        Self::spawn_with_resolver(initial_volume, output_device, None, on_event)
    }

    pub fn spawn_with_resolver<F>(
        initial_volume: f32,
        output_device: Option<String>,
        resolver: Option<Resolver>,
        on_event: F,
    ) -> Self
    where
        F: Fn(EngineEvent) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let thread_tx = tx.clone();
        let thread = std::thread::Builder::new()
            .name("musictify-audio".into())
            .spawn(move || {
                let mut worker = Worker::new(thread_tx, Box::new(on_event), initial_volume, output_device);
                worker.resolver = resolver;
                worker.run(rx);
            })
            .expect("failed to spawn audio thread");
        Self { tx, thread: Some(thread) }
    }

    pub fn send(&self, cmd: Command) {
        // The only failure mode is a dead engine thread, which is logged where it died.
        let _ = self.tx.send(cmd);
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Enumerate output devices of the default host.
pub fn list_output_devices() -> Vec<OutputDevice> {
    let host = rodio::cpal::default_host();
    let default_id = host.default_output_device().and_then(|d| d.id().ok());
    let Ok(devices) = host.output_devices() else { return Vec::new() };
    devices
        .filter_map(|d| {
            let id = d.id().ok()?;
            let name = d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| id.to_string());
            Some(OutputDevice { is_default: Some(&id) == default_id.as_ref(), id: id.to_string(), name })
        })
        .collect()
}

/// Decode a file into a rodio source. Exposed for tests and tooling.
pub fn open_source(path: &std::path::Path) -> Result<rodio::Decoder<BufReader<File>>, EngineError> {
    let display = path.display().to_string();
    let file = File::open(path).map_err(|source| EngineError::Io { path: display.clone(), source })?;
    let len = file.metadata().map(|m| m.len()).ok();
    let mut builder = DecoderBuilder::new().with_data(BufReader::new(file)).with_seekable(true).with_gapless(true);
    if let Some(len) = len {
        builder = builder.with_byte_len(len);
    }
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        builder = builder.with_hint(&ext.to_ascii_lowercase());
    }
    builder.build().map_err(|e| EngineError::Decode { path: display, reason: e.to_string() })
}

struct Worker {
    self_tx: Sender<Command>,
    emit: Box<dyn Fn(EngineEvent) + Send>,
    resolver: Option<Resolver>,
    sink: Option<MixerDeviceSink>,
    player: Option<Player>,
    queue: PlayQueue,
    /// Duration of the current source as reported by the decoder (more reliable than tags).
    duration: Option<Duration>,
    /// Item appended for gapless playback and its decoded duration.
    preloaded: Option<(QueueItem, Option<Duration>)>,
    status: PlaybackStatus,
    volume: f32,
    muted: bool,
    speed: f32,
    output_device: Option<String>,
    listened: Duration,
    sleep_deadline: Option<Instant>,
    sleep_end_of_track: bool,
    /// Output-recovery bookkeeping, so a misbehaving device can't cause a rebuild loop.
    last_recovery: Option<Instant>,
    transient_errors: Vec<Instant>,
    last_tick: Instant,
    last_position_emit: Instant,
}

impl Worker {
    fn new(
        self_tx: Sender<Command>,
        emit: Box<dyn Fn(EngineEvent) + Send>,
        volume: f32,
        output_device: Option<String>,
    ) -> Self {
        Self {
            self_tx,
            emit,
            resolver: None,
            sink: None,
            player: None,
            queue: PlayQueue::new(),
            duration: None,
            preloaded: None,
            status: PlaybackStatus::Stopped,
            volume: volume.clamp(0.0, 1.0),
            muted: false,
            speed: 1.0,
            output_device,
            listened: Duration::ZERO,
            sleep_deadline: None,
            sleep_end_of_track: false,
            last_tick: Instant::now(),
            last_position_emit: Instant::now(),
            last_recovery: None,
            transient_errors: Vec::new(),
        }
    }

    fn run(&mut self, rx: Receiver<Command>) {
        loop {
            // Poll quickly only while audio is playing; idle otherwise to keep CPU near zero.
            let timeout = if self.status == PlaybackStatus::Playing {
                Duration::from_millis(50)
            } else {
                Duration::from_secs(3600)
            };
            match rx.recv_timeout(timeout) {
                Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.tick();
        }
        self.finish_current(false);
    }

    // ---- output management -------------------------------------------------------------

    fn ensure_output(&mut self) -> Result<(), EngineError> {
        if self.sink.is_some() {
            return Ok(());
        }
        let tx = self.self_tx.clone();
        let on_error = move |e: rodio::cpal::Error| {
            let _ = tx.send(Command::DeviceError { fatal: is_fatal(&e), message: e.to_string() });
        };
        let host = rodio::cpal::default_host();
        let preferred = self.output_device.as_ref().and_then(|id| {
            let wanted: rodio::cpal::DeviceId = id.parse().ok()?;
            host.output_devices().ok()?.find(|d| d.id().ok().as_ref() == Some(&wanted))
        });
        if self.output_device.is_some() && preferred.is_none() {
            log::warn!("preferred output device unavailable, using system default");
        }
        let device = match preferred.or_else(|| host.default_output_device()) {
            Some(d) => d,
            None => return Err(EngineError::Output("no output device available".into())),
        };
        let mut sink = DeviceSinkBuilder::from_device(device)
            .map_err(|e| EngineError::Output(e.to_string()))?
            .with_error_callback(on_error)
            .open_sink_or_fallback()
            .map_err(|e| EngineError::Output(e.to_string()))?;
        sink.log_on_drop(false);
        self.sink = Some(sink);
        Ok(())
    }

    fn drop_output(&mut self) {
        self.player = None;
        self.preloaded = None;
        self.sink = None;
    }

    // ---- loading -----------------------------------------------------------------------

    /// Start `item` from `position`. Replaces any existing player (and preloaded track).
    fn load(&mut self, item: QueueItem, position: Duration, play: bool) {
        self.player = None;
        self.preloaded = None;
        if let Err(e) = self.ensure_output() {
            self.fail(e, Some(&item.track_id));
            self.status = PlaybackStatus::Stopped;
            return;
        }
        let source = match self.resolve(&item).and_then(|p| open_source(&p)) {
            Ok(s) => s,
            Err(e) => {
                self.fail(e, Some(&item.track_id));
                // Skip unplayable files rather than stalling the queue, but avoid infinite loops
                // when every item fails: only continue if something else is queued.
                if play && self.queue.peek_next().is_some_and(|n| n.track_id != item.track_id) {
                    if let Some(next) = self.queue.advance(false).cloned() {
                        return self.load(next, Duration::ZERO, true);
                    }
                }
                self.status = PlaybackStatus::Stopped;
                return;
            }
        };
        self.duration = source.total_duration();
        let player = Player::connect_new(self.sink.as_ref().expect("output opened").mixer());
        player.set_volume(self.effective_volume());
        player.set_speed(self.speed);
        if play {
            player.play();
        } else {
            player.pause();
        }
        player.append(source);
        if position > Duration::ZERO {
            if let Err(e) = player.try_seek(position) {
                log::warn!("initial seek failed: {e}");
            }
        }
        self.player = Some(player);
        self.listened = Duration::ZERO;
        // Idle time (and time spent opening the file) before playback starts is not listening time.
        self.last_tick = Instant::now();
        self.status = if play { PlaybackStatus::Playing } else { PlaybackStatus::Paused };
        (self.emit)(EngineEvent::TrackStarted { track_id: item.track_id });
    }

    fn resolve(&self, item: &QueueItem) -> Result<std::path::PathBuf, EngineError> {
        match &self.resolver {
            Some(r) => r(item).map_err(EngineError::Unavailable),
            None => Ok(item.path.clone()),
        }
    }

    fn fail(&self, e: EngineError, track_id: Option<&str>) {
        log::error!("{e}");
        (self.emit)(EngineEvent::Error { message: e.to_string(), track_id: track_id.map(str::to_owned) });
    }

    fn effective_volume(&self) -> f32 {
        // Perceptual (roughly logarithmic) curve: linear sliders sound "all loud" otherwise.
        if self.muted {
            0.0
        } else {
            self.volume * self.volume
        }
    }

    fn position(&self) -> Duration {
        self.player.as_ref().map_or(Duration::ZERO, |p| p.get_pos())
    }

    /// Report the end of the current track (for history) before moving elsewhere.
    fn finish_current(&mut self, completed: bool) {
        if let Some(cur) = self.queue.current() {
            if self.player.is_some() {
                (self.emit)(EngineEvent::TrackEnded {
                    track_id: cur.track_id.clone(),
                    listened_ms: self.listened.as_millis() as u64,
                    completed,
                });
            }
        }
        self.listened = Duration::ZERO;
    }

    fn go_next(&mut self, natural: bool) {
        self.finish_current(natural);
        let play = natural || self.status != PlaybackStatus::Stopped;
        match self.queue.advance(natural).cloned() {
            Some(item) if natural && self.sleep_end_of_track => {
                // Sleep timer: stop before the next song, ready to resume from it.
                self.sleep_end_of_track = false;
                self.load(item, Duration::ZERO, false);
            }
            Some(item) => self.load(item, Duration::ZERO, play || natural),
            None => self.stop(),
        }
    }

    fn stop(&mut self) {
        self.player = None;
        self.preloaded = None;
        self.duration = None;
        self.status = PlaybackStatus::Stopped;
    }

    /// If the queue changed so that the preloaded track is no longer next, rebuild the player
    /// at the current position (a short re-buffer, which is rare and preferable to playing the
    /// wrong song).
    fn validate_preload(&mut self) {
        let stale = match (&self.preloaded, self.queue.peek_next()) {
            (Some((pre, _)), Some(next)) => pre != next,
            (Some(_), None) => true,
            _ => false,
        };
        if stale {
            if let Some(cur) = self.queue.current().cloned() {
                let pos = self.position();
                let play = self.status == PlaybackStatus::Playing;
                let listened = self.listened;
                self.load(cur, pos, play);
                self.listened = listened;
            }
        }
    }

    // ---- command handling --------------------------------------------------------------

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Load { items, start, position_ms, autoplay } => {
                self.finish_current(false);
                match self.queue.set_context(items, start).cloned() {
                    Some(item) => self.load(item, Duration::from_millis(position_ms), autoplay),
                    None => self.stop(),
                }
            }
            Command::Play => self.resume(),
            Command::Pause => self.pause(),
            Command::TogglePlay => match self.status {
                PlaybackStatus::Playing => self.pause(),
                _ => self.resume(),
            },
            Command::Stop => {
                self.finish_current(false);
                self.stop();
            }
            Command::Next => self.go_next(false),
            Command::Previous => {
                if self.position() > RESTART_THRESHOLD || self.queue.context_len() == 0 {
                    self.seek(Duration::ZERO);
                } else {
                    self.finish_current(false);
                    let play = self.status != PlaybackStatus::Paused;
                    if let Some(item) = self.queue.previous().cloned() {
                        self.load(item, Duration::ZERO, play);
                    }
                }
            }
            Command::Seek(ms) => {
                self.seek(Duration::from_millis(ms));
            }
            Command::SetVolume(v) => {
                self.volume = v.clamp(0.0, 1.0);
                if self.volume > 0.0 {
                    self.muted = false;
                }
                self.apply_volume();
            }
            Command::SetMuted(m) => {
                self.muted = m;
                self.apply_volume();
            }
            Command::SetShuffle(s) => {
                self.queue.set_shuffle(s);
                self.validate_preload();
            }
            Command::SetRepeat(r) => {
                self.queue.set_repeat(r);
                self.validate_preload();
            }
            Command::SetSpeed(s) => {
                self.speed = s.clamp(0.5, 2.0);
                if let Some(p) = &self.player {
                    p.set_speed(self.speed);
                }
            }
            Command::AddToQueue(items) => {
                let was_empty = self.queue.current().is_none();
                self.queue.add_to_queue(items);
                if was_empty {
                    // Nothing playing: start the queue right away, like other players do.
                    if let Some(item) = self.queue.advance(false).cloned() {
                        self.load(item, Duration::ZERO, true);
                    }
                } else {
                    self.validate_preload();
                }
            }
            Command::PlayNext(items) => {
                let was_empty = self.queue.current().is_none();
                self.queue.play_next(items);
                if was_empty {
                    if let Some(item) = self.queue.advance(false).cloned() {
                        self.load(item, Duration::ZERO, true);
                    }
                } else {
                    self.validate_preload();
                }
            }
            Command::RemoveUpNext(i) => {
                self.queue.remove_up_next(i);
                self.validate_preload();
            }
            Command::MoveUpNext { from, to } => {
                self.queue.move_up_next(from, to);
                self.validate_preload();
            }
            Command::ClearUpNext => {
                self.queue.clear_up_next();
                self.validate_preload();
            }
            Command::JumpUpNext(i) => {
                self.finish_current(false);
                if let Some(item) = self.queue.jump_up_next(i).cloned() {
                    self.load(item, Duration::ZERO, true);
                }
            }
            Command::JumpContext(i) => {
                self.finish_current(false);
                if let Some(item) = self.queue.jump_context(i).cloned() {
                    self.load(item, Duration::ZERO, true);
                }
            }
            Command::RemoveTrack(id) => {
                let is_current = self.queue.current().is_some_and(|c| c.track_id == id);
                self.queue.remove_track(&id);
                if is_current {
                    self.go_next(false);
                } else {
                    self.validate_preload();
                }
            }
            Command::SetSleepTimer(timer) => {
                self.sleep_deadline = None;
                self.sleep_end_of_track = false;
                match timer {
                    Some(SleepTimer::After { ms }) => {
                        self.sleep_deadline = Some(Instant::now() + Duration::from_millis(ms))
                    }
                    Some(SleepTimer::EndOfTrack) => {
                        self.sleep_end_of_track = true;
                        // A gapless successor may already be queued; drop it so we stop at the boundary.
                        if self.preloaded.is_some() {
                            if let Some(cur) = self.queue.current().cloned() {
                                let (pos, play, listened) =
                                    (self.position(), self.status == PlaybackStatus::Playing, self.listened);
                                self.load(cur, pos, play);
                                self.listened = listened;
                            }
                        }
                    }
                    None => {}
                }
                self.apply_volume();
            }
            Command::SetOutputDevice(id) => {
                self.output_device = id;
                self.reopen_output();
            }
            Command::DeviceError { message, fatal } => self.on_device_error(&message, fatal),
            Command::Refresh => {}
            Command::Shutdown => unreachable!("handled in run loop"),
        }
        self.emit_state();
    }

    fn on_device_error(&mut self, message: &str, fatal: bool) {
        let now = Instant::now();
        if !fatal {
            // Transient (xrun, backend hiccup): the stream keeps running. Only escalate when
            // errors persist, which indicates a broken stream that needs rebuilding.
            self.transient_errors.retain(|t| now - *t < TRANSIENT_WINDOW);
            self.transient_errors.push(now);
            log::debug!("transient audio output error: {message}");
            if self.transient_errors.len() < TRANSIENT_LIMIT {
                return;
            }
            log::warn!("persistent audio output errors ({message}); rebuilding output");
        } else {
            log::warn!("audio output lost: {message}");
        }
        self.transient_errors.clear();
        if self.last_recovery.is_some_and(|t| now - t < RECOVERY_COOLDOWN) {
            // We just rebuilt and it failed again: stop instead of looping, and tell the user once.
            self.drop_output();
            if self.status == PlaybackStatus::Playing {
                self.status = PlaybackStatus::Paused;
            }
            (self.emit)(EngineEvent::Error {
                message: format!(
                    "Audio output stopped working ({message}). Press play to retry or choose another output device."
                ),
                track_id: None,
            });
            self.last_recovery = None;
            return;
        }
        self.last_recovery = Some(now);
        // Pause on device loss (unplugged headphones must not fall through to the speakers);
        // the user resumes explicitly. For persistent transient errors keep playing.
        if fatal && self.status == PlaybackStatus::Playing {
            self.status = PlaybackStatus::Paused;
            (self.emit)(EngineEvent::Error {
                message: "Audio device disconnected — playback paused.".into(),
                track_id: None,
            });
        }
        self.reopen_output();
    }

    fn reopen_output(&mut self) {
        let pos = self.position();
        let play = self.status == PlaybackStatus::Playing;
        let listened = self.listened;
        self.drop_output();
        match self.queue.current().cloned() {
            Some(cur) if self.status != PlaybackStatus::Stopped => {
                self.load(cur, pos, play);
                self.listened = listened;
            }
            _ => {
                if let Err(e) = self.ensure_output() {
                    self.fail(e, None);
                }
            }
        }
    }

    fn resume(&mut self) {
        match (&self.player, self.queue.current().cloned()) {
            (Some(p), _) => {
                p.play();
                self.status = PlaybackStatus::Playing;
            }
            // Stopped (e.g. queue finished or restored session): restart the current item.
            (None, Some(item)) => self.load(item, Duration::ZERO, true),
            (None, None) => {}
        }
        self.last_tick = Instant::now();
    }

    fn pause(&mut self) {
        if let Some(p) = &self.player {
            p.pause();
            self.status = PlaybackStatus::Paused;
        }
    }

    fn seek(&mut self, pos: Duration) {
        // If a gapless successor is already queued in the player, seeking must only affect the
        // current source; rodio applies seeks to the current source so this is safe.
        let Some(p) = &self.player else { return };
        if let Err(e) = p.try_seek(pos) {
            log::warn!("seek failed: {e}; reloading at position");
            if let Some(cur) = self.queue.current().cloned() {
                let play = self.status == PlaybackStatus::Playing;
                self.load(cur, pos, play);
            }
        }
        self.last_position_emit = Instant::now() - POSITION_INTERVAL;
    }

    fn apply_volume(&self) {
        if let Some(p) = &self.player {
            p.set_volume(self.effective_volume());
        }
    }

    // ---- periodic work -----------------------------------------------------------------

    fn tick(&mut self) {
        let now = Instant::now();
        if self.status == PlaybackStatus::Playing {
            self.listened += now - self.last_tick;
        }
        self.last_tick = now;

        if let Some(deadline) = self.sleep_deadline {
            if self.status == PlaybackStatus::Playing {
                if now >= deadline {
                    self.sleep_deadline = None;
                    self.pause();
                    self.apply_volume(); // restore full volume for the next resume
                    self.emit_state();
                    return;
                }
                // Fade out over the last few seconds.
                if let Some(p) = &self.player {
                    let left = (deadline - now).as_secs_f32();
                    if left < SLEEP_FADE.as_secs_f32() {
                        p.set_volume(self.effective_volume() * (left / SLEEP_FADE.as_secs_f32()));
                    }
                }
            }
        }

        let Some(player) = &self.player else { return };
        let queued = player.len();

        if self.preloaded.is_some() && queued == 1 {
            // Gapless transition happened inside rodio.
            let (item, dur) = self.preloaded.take().expect("checked");
            self.finish_current(true);
            let next = self.queue.advance(true).cloned();
            debug_assert_eq!(next.as_ref(), Some(&item));
            self.duration = dur;
            (self.emit)(EngineEvent::TrackStarted { track_id: item.track_id });
            self.emit_state();
            return;
        }

        if queued == 0 && self.status == PlaybackStatus::Playing {
            self.go_next(true);
            self.emit_state();
            return;
        }

        if self.status == PlaybackStatus::Playing && self.preloaded.is_none() && queued == 1 && !self.sleep_end_of_track
        {
            if let (Some(total), Some(next)) = (self.duration, self.queue.peek_next().cloned()) {
                let remaining = total.saturating_sub(player.get_pos());
                if remaining <= PRELOAD_WINDOW {
                    match self.resolve(&next).and_then(|p| open_source(&p)) {
                        Ok(src) => {
                            let d = src.total_duration();
                            player.append(src);
                            self.preloaded = Some((next, d));
                        }
                        // Leave it: the natural end path will try (and report) it again.
                        Err(e) => log::warn!("gapless preload failed: {e}"),
                    }
                }
            }
        }

        if self.status == PlaybackStatus::Playing && now - self.last_position_emit >= POSITION_INTERVAL {
            self.last_position_emit = now;
            (self.emit)(EngineEvent::Position {
                position_ms: self.position().as_millis() as u64,
                duration_ms: self.duration_ms(),
            });
        }
    }

    fn duration_ms(&self) -> Option<u64> {
        self.duration.map(|d| d.as_millis() as u64).or_else(|| self.queue.current().and_then(|c| c.duration_ms))
    }

    fn emit_state(&mut self) {
        self.last_position_emit = Instant::now();
        (self.emit)(EngineEvent::State(PlayerState {
            status: self.status,
            current: self.queue.current().cloned(),
            position_ms: self.position().as_millis() as u64,
            duration_ms: self.duration_ms(),
            volume: self.volume,
            muted: self.muted,
            shuffle: self.queue.shuffle(),
            repeat: self.queue.repeat(),
            speed: self.speed,
            up_next: self.queue.up_next().cloned().collect(),
            context_upcoming: self.queue.context_upcoming(UPCOMING_LIMIT),
            output_device: self.output_device.clone(),
            sleep_timer: if self.sleep_end_of_track {
                Some(SleepTimerState { remaining_ms: None, end_of_track: true })
            } else {
                self.sleep_deadline.map(|d| SleepTimerState {
                    remaining_ms: Some(d.saturating_duration_since(Instant::now()).as_millis() as u64),
                    end_of_track: false,
                })
            },
        }));
    }
}
