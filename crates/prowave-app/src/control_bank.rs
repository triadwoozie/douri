// SPDX-License-Identifier: GPL-3.0-or-later

//! 8-channel fader bank navigation for control surfaces.

/// Number of fader strips addressed at once by a single bank page.
pub const BANK_SIZE: usize = 8;

/// Current left-most visible track index of a control surface bank.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FaderBank {
    /// Index of the first track rendered on the surface.
    pub offset: usize,
}

impl FaderBank {
    /// Steps back by one full bank, saturating at zero.
    pub fn bank_left(&mut self, total_tracks: usize) {
        self.offset = self.offset.saturating_sub(BANK_SIZE);
        self.clamp(total_tracks);
    }

    /// Steps forward by one full bank, clamped so at least one track stays visible.
    pub fn bank_right(&mut self, total_tracks: usize) {
        if total_tracks == 0 {
            self.offset = 0;
            return;
        }
        let last_page = total_tracks - 1;
        self.offset = self
            .offset
            .saturating_add(BANK_SIZE)
            .min(last_page);
    }

    /// Steps back by a single track, saturating at zero.
    pub fn nudge_left(&mut self) {
        self.offset = self.offset.saturating_sub(1);
    }

    /// Steps forward by a single track, clamped so at least one track stays visible.
    pub fn nudge_right(&mut self, total_tracks: usize) {
        if total_tracks == 0 {
            self.offset = 0;
            return;
        }
        let last_page = total_tracks - 1;
        self.offset = self.offset.saturating_add(1).min(last_page);
    }

    /// Range of track indices currently rendered on the surface.
    pub fn visible_range(&self, total_tracks: usize) -> std::ops::Range<usize> {
        let start = self.offset.min(total_tracks);
        let end = start.saturating_add(BANK_SIZE).min(total_tracks);
        start..end
    }

    /// Maps a physical strip to its global track index, if that track exists.
    pub fn global_track(&self, strip: usize, total_tracks: usize) -> Option<usize> {
        if strip >= BANK_SIZE {
            return None;
        }
        let index = self.offset.checked_add(strip)?;
        if index < total_tracks {
            Some(index)
        } else {
            None
        }
    }

    fn clamp(&mut self, total_tracks: usize) {
        if total_tracks == 0 {
            self.offset = 0;
        } else {
            self.offset = self.offset.min(total_tracks - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_bank_stays_at_zero() {
        let mut bank = FaderBank::default();
        bank.bank_right(0);
        assert_eq!(bank.offset, 0);
        bank.nudge_right(0);
        assert_eq!(bank.offset, 0);
        bank.bank_left(0);
        assert_eq!(bank.offset, 0);
        assert_eq!(bank.visible_range(0), 0..0);
        assert_eq!(bank.global_track(0, 0), None);
    }

    #[test]
    fn small_bank_clamps_to_last_track() {
        let mut bank = FaderBank::default();
        bank.bank_right(3);
        assert_eq!(bank.offset, 2);
        bank.bank_right(3);
        assert_eq!(bank.offset, 2);
        bank.nudge_right(3);
        assert_eq!(bank.offset, 2);
        bank.bank_left(3);
        assert_eq!(bank.offset, 0);
        assert_eq!(bank.visible_range(3), 0..3);
        assert_eq!(bank.global_track(1, 3), Some(1));
        assert_eq!(bank.global_track(2, 3), Some(2));
        assert_eq!(bank.global_track(3, 3), None);
    }

    #[test]
    fn twenty_four_track_navigation() {
        let mut bank = FaderBank::default();
        assert_eq!(bank.visible_range(24), 0..8);
        assert_eq!(bank.global_track(7, 24), Some(7));
        assert_eq!(bank.global_track(8, 24), None);

        bank.bank_right(24);
        assert_eq!(bank.offset, 8);
        bank.bank_right(24);
        assert_eq!(bank.offset, 16);
        bank.bank_right(24);
        assert_eq!(bank.offset, 23);

        bank.nudge_left();
        assert_eq!(bank.offset, 22);
        bank.nudge_right(24);
        assert_eq!(bank.offset, 23);

        bank.bank_left(24);
        assert_eq!(bank.offset, 15);
        assert_eq!(bank.visible_range(24), 15..23);
        assert_eq!(bank.global_track(0, 24), Some(15));
        assert_eq!(bank.global_track(7, 24), Some(22));
        assert_eq!(bank.global_track(8, 24), None);
    }
}
