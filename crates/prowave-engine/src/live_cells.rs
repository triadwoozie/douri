//! Live cell playback, adapted from bramble-apps/echoes-pro-studio (GPL-3.0-only).

use crate::{ControlEvent, NoteEvent};
use std::sync::Arc;

/// Prepared on a project or worker thread. Beats in the events are relative to the cell.
#[derive(Clone)]
pub struct LiveCell {
    pub(crate) scene: u8,
    pub(crate) beats: f64,
    pub(crate) notes: Arc<[NoteEvent]>,
    pub(crate) controls: Arc<[ControlEvent]>,
    audio: Arc<[[f32; 2]]>,
}

impl LiveCell {
    pub fn new(
        scene: u8,
        beats: f64,
        mut notes: Vec<NoteEvent>,
        mut controls: Vec<ControlEvent>,
        audio: Vec<[f32; 2]>,
    ) -> Option<Self> {
        if !beats.is_finite() || beats < 1.0 / 64.0 {
            return None;
        }
        notes.retain_mut(|n| {
            n.end_beat = n.end_beat.min(beats);
            n.start_beat >= 0.0 && n.start_beat < n.end_beat
        });
        controls.retain(|c| c.beat >= 0.0 && c.beat < beats);
        notes.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
        controls.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        Some(Self {
            scene,
            beats,
            notes: notes.into(),
            controls: controls.into(),
            audio: audio.into(),
        })
    }

    pub(crate) fn frame(&self, offset: f64) -> Option<(f32, f32)> {
        let at = offset * self.audio.len() as f64 / self.beats;
        let i = at as usize;
        let [l, r] = *self.audio.get(i)?;
        let [nl, nr] = self.audio.get(i + 1).copied().unwrap_or([l, r]);
        let blend = (at - i as f64) as f32;
        Some((l + (nl - l) * blend, r + (nr - r) * blend))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveCellStatus {
    pub active: Option<u8>,
    pub queued: Option<u8>,
    pub stopping: bool,
    /// Elapsed percentage of the active cell's current iteration.
    pub progress_percent: u8,
}

#[derive(Default)]
pub(crate) struct LiveRow {
    pub active: Option<Box<LiveCell>>,
    pub queued: Option<Box<LiveCell>>,
    pub since: Option<f64>,
    pub at: Option<f64>,
    pub iteration: u64,
    pub note: usize,
    pub control: usize,
}

impl LiveRow {
    pub fn status(&self, clock: f64) -> LiveCellStatus {
        let active = self.since.zip(self.active.as_deref());
        LiveCellStatus {
            active: active.map(|(_, c)| c.scene),
            queued: self.at.and(self.queued.as_ref()).map(|c| c.scene),
            stopping: self.at.is_some() && self.queued.is_none(),
            progress_percent: active.map_or(0, |(since, cell)| {
                let offset = (clock - since).max(0.0).rem_euclid(cell.beats);
                (100.0 * offset / cell.beats) as u8
            }),
        }
    }
}
