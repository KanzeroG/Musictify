//! Pure playback-queue logic.
//!
//! The queue follows the model used by mainstream desktop players:
//!
//! * a **context** (the album, playlist or track list playback was started from),
//!   traversed through an `order` permutation so shuffle never mutates the context;
//! * an **up next** list of tracks the user explicitly queued ("Play next" /
//!   "Add to queue"), which always takes priority over the context.
//!
//! This module performs no I/O, which keeps it deterministic and unit-testable.

use std::collections::VecDeque;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A playable entry. The engine only needs the file path; the id links back to the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub track_id: String,
    pub path: PathBuf,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

/// Where the current item came from. Needed so "previous" and "next" resume the context
/// correctly after an up-next item has been played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Context,
    UpNext,
}

#[derive(Debug, Default)]
pub struct PlayQueue {
    context: Vec<QueueItem>,
    /// Permutation of context indices: identity when shuffle is off.
    order: Vec<usize>,
    /// Position in `order` of the most recent context item played.
    cursor: Option<usize>,
    up_next: VecDeque<QueueItem>,
    current: Option<(QueueItem, Origin)>,
    shuffle: bool,
    repeat: RepeatMode,
    rng: Option<fastrand::Rng>,
}

impl PlayQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Seeded constructor, used by tests for deterministic shuffling.
    pub fn with_seed(seed: u64) -> Self {
        Self { rng: Some(fastrand::Rng::with_seed(seed)), ..Self::default() }
    }

    fn rng(&mut self) -> &mut fastrand::Rng {
        self.rng.get_or_insert_with(fastrand::Rng::new)
    }

    pub fn current(&self) -> Option<&QueueItem> {
        self.current.as_ref().map(|(item, _)| item)
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    pub fn set_repeat(&mut self, repeat: RepeatMode) {
        self.repeat = repeat;
    }

    pub fn up_next(&self) -> impl Iterator<Item = &QueueItem> {
        self.up_next.iter()
    }

    /// Context items that will play after the current one (not counting up-next).
    pub fn context_upcoming(&self, limit: usize) -> Vec<QueueItem> {
        let start = self.cursor.map_or(0, |c| c + 1);
        self.order.iter().skip(start).take(limit).map(|&i| self.context[i].clone()).collect()
    }

    pub fn context_len(&self) -> usize {
        self.context.len()
    }

    /// Replace the context and start at `start` (a context index). Returns the new current item.
    pub fn set_context(&mut self, items: Vec<QueueItem>, start: usize) -> Option<&QueueItem> {
        self.context = items;
        self.current = None;
        self.cursor = None;
        if self.context.is_empty() {
            self.order.clear();
            return None;
        }
        let start = start.min(self.context.len() - 1);
        self.rebuild_order(Some(start));
        self.cursor = self.order.iter().position(|&i| i == start);
        self.current = Some((self.context[start].clone(), Origin::Context));
        self.current()
    }

    /// Rebuild the traversal order. When shuffling, `pinned` is placed first so that the
    /// currently playing track stays current and everything else is shuffled after it.
    fn rebuild_order(&mut self, pinned: Option<usize>) {
        let len = self.context.len();
        self.order = (0..len).collect();
        if self.shuffle {
            let mut rest: Vec<usize> = (0..len).filter(|&i| Some(i) != pinned).collect();
            self.rng().shuffle(&mut rest);
            self.order = pinned.into_iter().chain(rest).collect();
        }
    }

    pub fn set_shuffle(&mut self, shuffle: bool) {
        if self.shuffle == shuffle {
            return;
        }
        self.shuffle = shuffle;
        let pinned = self.cursor.map(|c| self.order[c]);
        self.rebuild_order(pinned);
        self.cursor = pinned.and_then(|p| self.order.iter().position(|&i| i == p));
    }

    /// What `advance(true)` would return, without mutating. Used for gapless pre-buffering.
    pub fn peek_next(&self) -> Option<&QueueItem> {
        if self.repeat == RepeatMode::One {
            if let Some((item, _)) = &self.current {
                return Some(item);
            }
        }
        if let Some(item) = self.up_next.front() {
            return Some(item);
        }
        self.next_context_pos().map(|pos| &self.context[self.order[pos]])
    }

    fn next_context_pos(&self) -> Option<usize> {
        if self.order.is_empty() {
            return None;
        }
        let next = self.cursor.map_or(0, |c| c + 1);
        if next < self.order.len() {
            Some(next)
        } else if self.repeat == RepeatMode::All {
            Some(0)
        } else {
            None
        }
    }

    /// Move to the next item. `natural` is true when the previous track finished on its own,
    /// which is the only case where repeat-one replays the same track.
    pub fn advance(&mut self, natural: bool) -> Option<&QueueItem> {
        if natural && self.repeat == RepeatMode::One && self.current.is_some() {
            return self.current();
        }
        if let Some(item) = self.up_next.pop_front() {
            self.current = Some((item, Origin::UpNext));
            return self.current();
        }
        match self.next_context_pos() {
            Some(pos) => {
                self.cursor = Some(pos);
                self.current = Some((self.context[self.order[pos]].clone(), Origin::Context));
                self.current()
            }
            None => {
                self.current = None;
                // Leave the cursor at the end so "previous" still works after the queue ends.
                None
            }
        }
    }

    /// Move to the previous context item. Up-next items that already played are not revisited.
    pub fn previous(&mut self) -> Option<&QueueItem> {
        let target = match (self.current.as_ref().map(|(_, o)| *o), self.cursor) {
            // After an up-next item, "previous" returns to the context item before it.
            (Some(Origin::UpNext), Some(c)) => Some(c),
            (_, Some(0)) if self.repeat == RepeatMode::All => Some(self.order.len() - 1),
            (_, Some(0)) => Some(0),
            (_, Some(c)) => Some(c - 1),
            (_, None) => None,
        };
        let pos = target?;
        self.cursor = Some(pos);
        self.current = Some((self.context[self.order[pos]].clone(), Origin::Context));
        self.current()
    }

    pub fn add_to_queue(&mut self, items: impl IntoIterator<Item = QueueItem>) {
        self.up_next.extend(items);
    }

    pub fn play_next(&mut self, items: Vec<QueueItem>) {
        for item in items.into_iter().rev() {
            self.up_next.push_front(item);
        }
    }

    pub fn remove_up_next(&mut self, index: usize) -> Option<QueueItem> {
        self.up_next.remove(index)
    }

    pub fn move_up_next(&mut self, from: usize, to: usize) -> bool {
        if from >= self.up_next.len() || to >= self.up_next.len() {
            return false;
        }
        if let Some(item) = self.up_next.remove(from) {
            self.up_next.insert(to, item);
        }
        true
    }

    pub fn clear_up_next(&mut self) {
        self.up_next.clear();
    }

    /// Jump to the `n`-th item of the up-next list, discarding the items before it.
    pub fn jump_up_next(&mut self, n: usize) -> Option<&QueueItem> {
        if n >= self.up_next.len() {
            return None;
        }
        self.up_next.drain(..n);
        let item = self.up_next.pop_front()?;
        self.current = Some((item, Origin::UpNext));
        self.current()
    }

    /// Jump to the `n`-th upcoming context item (as returned by [`Self::context_upcoming`]).
    pub fn jump_context(&mut self, n: usize) -> Option<&QueueItem> {
        let pos = self.cursor.map_or(0, |c| c + 1) + n;
        if pos >= self.order.len() {
            return None;
        }
        self.cursor = Some(pos);
        self.current = Some((self.context[self.order[pos]].clone(), Origin::Context));
        self.current()
    }

    /// Drop every entry that refers to `track_id` (e.g. the track was removed from the library).
    pub fn remove_track(&mut self, track_id: &str) {
        self.up_next.retain(|i| i.track_id != track_id);
        let cur_ctx = self.cursor.map(|c| self.order[c]);
        let kept: Vec<usize> =
            (0..self.context.len()).filter(|&i| self.context[i].track_id != track_id).collect();
        if kept.len() == self.context.len() {
            return;
        }
        let remap = |old: usize| kept.iter().position(|&k| k == old);
        let new_order: Vec<usize> = self.order.iter().filter_map(|&o| remap(o)).collect();
        self.cursor = cur_ctx.and_then(|c| {
            // If the cursor item was removed, fall back to the item before it in play order.
            let before: Vec<usize> =
                self.order.iter().take_while(|&&o| o != c).filter_map(|&o| remap(o)).collect();
            remap(c).and_then(|n| new_order.iter().position(|&x| x == n)).or_else(|| {
                before.last().and_then(|b| new_order.iter().position(|x| x == b))
            })
        });
        self.context = kept.iter().map(|&k| self.context[k].clone()).collect();
        self.order = new_order;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(n: usize) -> Vec<QueueItem> {
        (0..n)
            .map(|i| QueueItem {
                track_id: format!("t{i}"),
                path: PathBuf::from(format!("/m/{i}.flac")),
                duration_ms: Some(1000),
            })
            .collect()
    }

    fn id(item: Option<&QueueItem>) -> Option<&str> {
        item.map(|i| i.track_id.as_str())
    }

    #[test]
    fn linear_playback_stops_at_end() {
        let mut q = PlayQueue::new();
        assert_eq!(id(q.set_context(items(3), 1)), Some("t1"));
        assert_eq!(id(q.advance(true)), Some("t2"));
        assert_eq!(id(q.peek_next()), None);
        assert_eq!(id(q.advance(true)), None);
        assert_eq!(q.current(), None);
    }

    #[test]
    fn repeat_all_wraps_and_repeat_one_only_on_natural_end() {
        let mut q = PlayQueue::new();
        q.set_context(items(2), 1);
        q.set_repeat(RepeatMode::All);
        assert_eq!(id(q.peek_next()), Some("t0"));
        assert_eq!(id(q.advance(true)), Some("t0"));

        q.set_repeat(RepeatMode::One);
        assert_eq!(id(q.peek_next()), Some("t0"));
        assert_eq!(id(q.advance(true)), Some("t0"));
        assert_eq!(id(q.advance(false)), Some("t1"), "manual next skips repeat-one");
    }

    #[test]
    fn up_next_has_priority_and_previous_returns_to_context() {
        let mut q = PlayQueue::new();
        q.set_context(items(4), 0);
        q.add_to_queue(vec![items(9).remove(8)]);
        q.play_next(vec![items(8).remove(7)]);
        let up: Vec<_> = q.up_next().map(|i| i.track_id.clone()).collect();
        assert_eq!(up, ["t7", "t8"]);
        assert_eq!(id(q.advance(false)), Some("t7"));
        assert_eq!(id(q.advance(false)), Some("t8"));
        assert_eq!(id(q.advance(false)), Some("t1"));
        assert_eq!(id(q.previous()), Some("t0"));
        q.add_to_queue(items(6).into_iter().skip(5));
        assert_eq!(id(q.advance(false)), Some("t5"));
        assert_eq!(id(q.previous()), Some("t0"), "previous after up-next returns to context");
    }

    #[test]
    fn shuffle_keeps_current_and_visits_every_item_once() {
        let mut q = PlayQueue::with_seed(7);
        q.set_context(items(20), 5);
        q.set_shuffle(true);
        assert_eq!(id(q.current()), Some("t5"));
        let mut seen = vec!["t5".to_string()];
        while let Some(i) = q.advance(true) {
            seen.push(i.track_id.clone());
        }
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(seen.len(), 20);
        assert_eq!(sorted.len(), 20);
        assert_ne!(seen, (0..20).map(|i| format!("t{i}")).collect::<Vec<_>>());
    }

    #[test]
    fn unshuffle_resumes_in_original_order_from_current() {
        let mut q = PlayQueue::with_seed(1);
        q.set_context(items(10), 0);
        q.set_shuffle(true);
        let cur = q.advance(false).unwrap().track_id.clone();
        q.set_shuffle(false);
        let n: usize = cur[1..].parse().unwrap();
        assert_eq!(id(q.current()), Some(cur.as_str()));
        let expected = format!("t{}", n + 1);
        if n < 9 {
            assert_eq!(id(q.peek_next()), Some(expected.as_str()));
        }
    }

    #[test]
    fn up_next_editing() {
        let mut q = PlayQueue::new();
        q.set_context(items(1), 0);
        q.add_to_queue(items(4));
        assert!(q.move_up_next(3, 0));
        assert!(!q.move_up_next(9, 0));
        assert_eq!(q.remove_up_next(1).unwrap().track_id, "t0");
        assert_eq!(id(q.jump_up_next(1)), Some("t1"));
        let rest: Vec<_> = q.up_next().map(|i| i.track_id.clone()).collect();
        assert_eq!(rest, ["t2"]);
    }

    #[test]
    fn jump_context_and_upcoming() {
        let mut q = PlayQueue::new();
        q.set_context(items(5), 0);
        let up: Vec<_> = q.context_upcoming(2).into_iter().map(|i| i.track_id).collect();
        assert_eq!(up, ["t1", "t2"]);
        assert_eq!(id(q.jump_context(2)), Some("t3"));
        assert_eq!(id(q.peek_next()), Some("t4"));
    }

    #[test]
    fn remove_track_keeps_cursor_consistent() {
        let mut q = PlayQueue::new();
        q.set_context(items(5), 2);
        q.remove_track("t1");
        assert_eq!(q.context_len(), 4);
        assert_eq!(id(q.peek_next()), Some("t3"));
        q.remove_track("t2"); // the current track's context entry
        assert_eq!(id(q.peek_next()), Some("t3"));
    }

    #[test]
    fn empty_context() {
        let mut q = PlayQueue::new();
        assert!(q.set_context(vec![], 0).is_none());
        assert!(q.advance(true).is_none());
        assert!(q.previous().is_none());
    }
}
