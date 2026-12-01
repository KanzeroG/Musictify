//! Playback session persistence: the queue, current track and position survive restarts.

use std::time::Duration;

use musictify_audio::{Command, PlayerState, QueueItem, RepeatMode};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

const KEY: &str = "player.session";
/// Hard cap so a huge "play all" context doesn't bloat the settings table.
const MAX_CONTEXT: usize = 10_000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub context_ids: Vec<String>,
    pub current_track_id: Option<String>,
    pub position_ms: u64,
    pub up_next_ids: Vec<String>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    #[serde(skip)]
    pub dirty: bool,
}

impl Session {
    pub fn update_from(&mut self, s: &PlayerState) {
        self.current_track_id = s.current.as_ref().map(|c| c.track_id.clone());
        self.position_ms = s.position_ms;
        self.up_next_ids = s.up_next.iter().map(|i| i.track_id.clone()).collect();
        self.shuffle = s.shuffle;
        self.repeat = s.repeat;
        self.dirty = true;
    }

    pub fn set_context(&mut self, ids: &[String]) {
        self.context_ids = ids.iter().take(MAX_CONTEXT).cloned().collect();
        self.dirty = true;
    }
}

pub fn save(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let snapshot = {
        let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
        s.dirty = false;
        s.clone()
    };
    if let Err(e) = state.library.set_setting(KEY, &snapshot) {
        log::warn!("could not save playback session: {e}");
    }
}

/// Persist every 10 s while something changed (cheap: one small row update).
pub fn start_autosave(app: AppHandle) {
    std::thread::Builder::new()
        .name("musictify-session".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(10));
            let dirty = app
                .try_state::<AppState>()
                .map(|s| s.session.lock().unwrap_or_else(|e| e.into_inner()).dirty)
                .unwrap_or(false);
            if dirty {
                save(&app);
            }
        })
        .ok();
}

/// Restore the last session paused at its saved position.
pub fn restore(app: &AppHandle) {
    let state = app.state::<AppState>();
    let saved: Session = match state.library.setting(KEY) {
        Ok(Some(s)) => s,
        _ => return,
    };
    let to_items = |ids: &[String]| -> Vec<QueueItem> {
        state
            .library
            .tracks_by_ids(ids)
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.playable)
            .map(|t| QueueItem { track_id: t.id, path: t.path.into(), duration_ms: Some(t.duration_ms) })
            .collect()
    };
    let items = to_items(&saved.context_ids);
    let Some(current) = saved.current_track_id.as_deref() else { return };
    let Some(start) = items.iter().position(|i| i.track_id == current) else { return };

    state.session.lock().unwrap_or_else(|e| e.into_inner()).set_context(&saved.context_ids);
    state.engine.send(Command::SetRepeat(saved.repeat));
    state.engine.send(Command::Load { items, start, position_ms: saved.position_ms, autoplay: false });
    if saved.shuffle {
        state.engine.send(Command::SetShuffle(true));
    }
    let up_next = to_items(&saved.up_next_ids);
    if !up_next.is_empty() {
        state.engine.send(Command::AddToQueue(up_next));
    }
}
