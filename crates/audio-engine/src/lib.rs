//! Musictify audio engine.
//!
//! * [`queue`] — pure, unit-tested queue/shuffle/repeat logic.
//! * [`engine`] — the playback thread (rodio + symphonia decoding, cpal output).

pub mod engine;
pub mod queue;

pub use engine::{
    list_output_devices, open_source, AudioEngine, Command, EngineError, EngineEvent, OutputDevice, PlaybackStatus,
    PlayerState, Resolver, SleepTimer, SleepTimerState,
};
pub use queue::{PlayQueue, QueueItem, RepeatMode};
