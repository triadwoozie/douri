//! Live performance cell-launch capture and X/Y macro effect state.
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2024 the prowave authors

//! Live performance capture helpers for the prowave host.
//!
//! The capture layer records scene/clip launches and their matching stops so
//! that a live set can be analysed (or exported) as a list of played regions.
//! Regions that are still open when the performance ends are flushed by
//! [`PerfCapture::drain_regions`] so that no timing information is lost.

/// A single launch or stop notification coming from the transport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaunchEvent {
    pub beat: f64,
    pub track: usize,
    pub scene: usize,
    pub started: bool,
}

/// A completed region of a single track/scene pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CapturedRegion {
    pub track: usize,
    pub scene: usize,
    pub start_beat: f64,
    pub len_beats: f64,
}

/// Bookkeeping for open and closed performance regions.
#[derive(Default, Debug)]
pub struct PerfCapture {
    active: Vec<(usize, usize, f64)>,
    regions: Vec<CapturedRegion>,
}

impl PerfCapture {
    /// Number of launches that have not been stopped yet.
    pub fn open_count(&self) -> usize {
        self.active.len()
    }

    /// Number of regions collected so far.
    pub fn region_count(&self) -> usize {
        self.regions.len()
    }

    /// Mark a launch as open.
    pub fn record_launch(&mut self, track: usize, scene: usize, beat: f64) {
        self.active.push((track, scene, beat));
    }

    /// Close the most recent open launch on `track`.
    ///
    /// Stops without a matching open launch are ignored.
    pub fn record_stop(&mut self, track: usize, beat: f64) {
        let pos = match self.active.iter().rposition(|entry| entry.0 == track) {
            Some(pos) => pos,
            None => return,
        };
        let (open_track, open_scene, start_beat) = self.active[pos];
        self.active.remove(pos);
        self.regions.push(CapturedRegion {
            track: open_track,
            scene: open_scene,
            start_beat,
            len_beats: (beat - start_beat).max(0.0),
        });
    }

    /// Flush every still open cell against `end_beat` and hand over all
    /// collected regions.
    pub fn drain_regions(&mut self, end_beat: f64) -> Vec<CapturedRegion> {
        for &(track, scene, start_beat) in &self.active {
            self.regions.push(CapturedRegion {
                track,
                scene,
                start_beat,
                len_beats: (end_beat - start_beat).max(0.0),
            });
        }
        self.active.clear();
        let mut out = Vec::with_capacity(self.regions.len());
        out.extend(self.regions.drain(..));
        out
    }
}

/// Which parameter pair the X/Y pad currently drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum XyMode {
    #[default]
    Filter,
    Delay,
    Reverb,
    Stutter,
}

/// Current state of the X/Y performance pad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XyEffectState {
    pub x: f32,
    pub y: f32,
    pub active: bool,
    pub mode: XyMode,
}

impl Default for XyEffectState {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            active: false,
            mode: XyMode::default(),
        }
    }
}

impl XyEffectState {
    /// Store a new pad position, clamped to the unit square.
    pub fn set_xy(&mut self, x: f32, y: f32) {
        self.x = x.clamp(0.0, 1.0);
        self.y = y.clamp(0.0, 1.0);
        self.active = true;
    }

    /// Select the parameter mapping.
    pub fn set_mode(&mut self, mode: XyMode) {
        self.mode = mode;
    }

    /// Cutoff frequency in hertz, mapped logarithmically from 80 Hz to 18 kHz.
    pub fn cutoff_hz(&self) -> f32 {
        let x = self.x.clamp(0.0, 1.0);
        let lo = 80.0f32;
        let hi = 18_000.0f32;
        (lo * (hi / lo).powf(x)).clamp(lo, hi)
    }

    /// Feedback amount in the range 0.0 to 0.92.
    pub fn feedback(&self) -> f32 {
        let y = self.y.clamp(0.0, 1.0);
        match self.mode {
            XyMode::Stutter => 0.0,
            _ => (y * 0.92).clamp(0.0, 0.92),
        }
    }

    /// Wet/dry mix in the range 0.0 to 1.0.
    pub fn wet(&self) -> f32 {
        let y = self.y.clamp(0.0, 1.0);
        match self.mode {
            XyMode::Filter => 0.0,
            _ => y.clamp(0.0, 1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_and_stop_pair_into_one_region() {
        let mut cap = PerfCapture::default();
        cap.record_launch(0, 1, 4.0);
        cap.record_launch(1, 2, 4.0);
        assert_eq!(cap.open_count(), 2);

        cap.record_stop(0, 6.0);
        cap.record_stop(1, 8.5);

        let regions = cap.drain_regions(8.5);
        assert_eq!(regions.len(), 2);
        assert_eq!(
            regions[0],
            CapturedRegion {
                track: 0,
                scene: 1,
                start_beat: 4.0,
                len_beats: 2.0,
            }
        );
        assert_eq!(
            regions[1],
            CapturedRegion {
                track: 1,
                scene: 2,
                start_beat: 4.0,
                len_beats: 4.5,
            }
        );
        assert_eq!(cap.open_count(), 0);
    }

    #[test]
    fn stop_without_launch_is_ignored() {
        let mut cap = PerfCapture::default();
        cap.record_stop(3, 10.0);
        assert_eq!(cap.open_count(), 0);
        assert!(cap.drain_regions(10.0).is_empty());
    }

    #[test]
    fn open_cell_is_flushed_on_drain() {
        let mut cap = PerfCapture::default();
        cap.record_launch(2, 0, 3.0);

        let regions = cap.drain_regions(5.0);
        assert_eq!(regions.len(), 1);
        assert_eq!(
            regions[0],
            CapturedRegion {
                track: 2,
                scene: 0,
                start_beat: 3.0,
                len_beats: 2.0,
            }
        );
    }

    #[test]
    fn xy_effect_clamps_ranges() {
        let mut xy = XyEffectState::default();
        xy.set_xy(-0.5, 2.0);
        assert_eq!(xy.x, 0.0);
        assert_eq!(xy.y, 1.0);
        assert!(xy.cutoff_hz() >= 80.0 && xy.cutoff_hz() <= 18_000.0);
        assert!((0.0..=0.92).contains(&xy.feedback()));
        assert!((0.0..=1.0).contains(&xy.wet()));
    }
}
