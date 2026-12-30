// SPDX-License-Identifier: GPL-3.0-or-later
//! SMPTE View Offset and subframe display formatting (bits 0..=79 or milliseconds).

/// Subframe display precision appended to SMPTE timecode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SubframeFormat {
    #[default]
    None,
    /// SMPTE bits / subframes (`00..=79` per frame).
    Bits,
    /// Millisecond remainder within the current frame (`000..=999`).
    Milliseconds,
}

/// Optional additive SMPTE display offset applied to wall-clock timecode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmpteViewOffset {
    pub enabled: bool,
    pub offset_seconds: f64,
}

impl Default for SmpteViewOffset {
    fn default() -> Self {
        Self {
            enabled: false,
            offset_seconds: 0.0,
        }
    }
}

/// Applies `offset` to `pos_seconds` when enabled, clamped to non-negative time.
pub fn effective_seconds(pos_seconds: f64, offset: SmpteViewOffset) -> f64 {
    let base = if offset.enabled {
        pos_seconds + offset.offset_seconds
    } else {
        pos_seconds
    };
    base.max(0.0)
}

/// Converts a linear frame count to `(hours, mins, secs, frames)` with SMPTE 29.97 drop-frame
/// numbering (skips frames 00 and 01 at the start of each minute except every 10th minute).
pub(crate) fn frames_to_smpte_parts(total_frames: u64, fps_nom: u32, drop_frame: bool) -> (u64, u64, u64, u64) {
    let fps = u64::from(fps_nom.max(1));
    let adjusted = if drop_frame && fps_nom == 30 {
        let drop = 2u64;
        let frames_per_10_min = fps * 60 * 10 - drop * 9; // 17_982
        let frames_per_min = fps * 60 - drop; // 1_798
        let d = total_frames / frames_per_10_min;
        let m = total_frames % frames_per_10_min;
        let skipped = if m < drop {
            0
        } else {
            drop * ((m - drop) / frames_per_min)
        };
        total_frames + drop * 9 * d + skipped
    } else {
        total_frames
    };
    let frames = adjusted % fps;
    let total_secs = adjusted / fps;
    let secs = total_secs % 60;
    let total_mins = total_secs / 60;
    let mins = total_mins % 60;
    let hours = total_mins / 60;
    (hours, mins, secs, frames)
}

/// Formats `seconds` as SMPTE timecode with true drop-frame numbering and optional subframes.
pub fn format_smpte_extended(
    seconds: f64,
    fps: u32,
    drop_frame: bool,
    subframes: SubframeFormat,
) -> String {
    let fps_nom = fps.max(1);
    let exact_fps = if drop_frame && fps_nom == 30 {
        30_000.0 / 1001.0
    } else {
        f64::from(fps_nom)
    };
    let s = seconds.max(0.0);
    let total_frames_f = s * exact_fps;
    let total_frames = total_frames_f.floor() as u64;
    let frac = (total_frames_f - total_frames as f64).clamp(0.0, 0.999_999);
    let (hours, mins, secs, frames) = frames_to_smpte_parts(total_frames, fps_nom, drop_frame);
    let sep = if drop_frame { ';' } else { ':' };
    match subframes {
        SubframeFormat::None => format!("{hours:02}:{mins:02}:{secs:02}{sep}{frames:02}"),
        SubframeFormat::Bits => {
            let bits = (frac * 80.0).floor().clamp(0.0, 79.0) as u32;
            format!("{hours:02}:{mins:02}:{secs:02}{sep}{frames:02}:{bits:02}")
        }
        SubframeFormat::Milliseconds => {
            let ms = ((frac / exact_fps) * 1000.0).round().clamp(0.0, 999.0) as u32;
            format!("{hours:02}:{mins:02}:{secs:02}{sep}{frames:02}.{ms:03}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_respects_enabled_flag() {
        let off = SmpteViewOffset {
            enabled: true,
            offset_seconds: 3600.0,
        };
        assert_eq!(effective_seconds(10.0, off), 3610.0);
        let neg = SmpteViewOffset {
            enabled: true,
            offset_seconds: -5.0,
        };
        assert_eq!(effective_seconds(10.0, neg), 5.0);
        assert_eq!(effective_seconds(2.0, neg), 0.0);
        assert_eq!(
            effective_seconds(10.0, SmpteViewOffset { enabled: false, ..off }),
            10.0
        );
    }

    #[test]
    fn formats_bits_and_milliseconds() {
        assert_eq!(
            format_smpte_extended(0.0, 24, false, SubframeFormat::None),
            "00:00:00:00"
        );
        assert_eq!(
            format_smpte_extended(1.0 + 0.5 / 24.0, 24, false, SubframeFormat::Bits),
            "00:00:01:00:40"
        );
        assert_eq!(
            format_smpte_extended(1.0 + 0.015, 25, false, SubframeFormat::Milliseconds),
            "00:00:01:00.015"
        );
        assert_eq!(
            format_smpte_extended(1.0, 30, true, SubframeFormat::None),
            "00:00:00;29"
        );
        // 60.06s @ 29.97 DF = 1800 frames = 00:01:00;02 (frames 00 and 01 skipped).
        assert_eq!(
            frames_to_smpte_parts(1800, 30, true),
            (0, 1, 0, 2)
        );
    }
}
