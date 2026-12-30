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

/// Optional project SMPTE View Offset mapping a musical bar to a target wall-clock timecode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmpteViewOffset {
    pub enabled: bool,
    pub bar_position: f64,
    pub offset_seconds: f64,
}

impl Default for SmpteViewOffset {
    fn default() -> Self {
        Self {
            enabled: false,
            bar_position: 1.0,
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

/// Formats `seconds` as SMPTE timecode with optional drop-frame separator and subframes.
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
    let frames = total_frames % u64::from(fps_nom);
    let total_secs = total_frames / u64::from(fps_nom);
    let secs = total_secs % 60;
    let total_mins = total_secs / 60;
    let mins = total_mins % 60;
    let hours = total_mins / 60;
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
            bar_position: 1.0,
            offset_seconds: 3600.0,
        };
        assert_eq!(effective_seconds(10.0, off), 3610.0);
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
    }
}
