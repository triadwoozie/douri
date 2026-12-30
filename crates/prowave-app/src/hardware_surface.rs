// SPDX-License-Identifier: GPL-3.0-or-later

//! Hardware surface support: 8x2 scribble strips and the SysEx / V-Pot
//! encoders used to talk to a motorized control surface.
//!
//! The surface is modelled as two rows of 56 printable ASCII characters,
//! eight channels of seven characters each. Row 0 is the channel strip,
//! row 1 is the mixer strip.

/// Number of characters in a single scribble strip row.
pub const SCRIBBLE_ROW_LEN: usize = 56;

/// Number of channels displayed on a single row.
pub const SCRIBBLE_CHANNELS: usize = 8;

/// Characters available per channel.
pub const SCRIBBLE_CHARS_PER_CHANNEL: usize = 7;

/// Number of rows on the surface.
pub const SCRIBBLE_ROWS: usize = 2;

/// Blank character used to pad short labels.
const PAD_CHAR: u8 = b' ';

/// Lowest printable ASCII code we keep.
const MIN_PRINTABLE: u8 = 0x20;

/// Highest printable ASCII code we keep.
const MAX_PRINTABLE: u8 = 0x7E;

/// Manufacturer id of the surface family this encoder targets.
const SYSEX_MANUFACTURER: u8 = 0x00;

/// Model id of the surface family this encoder targets.
const SYSEX_MODEL: u8 = 0x66;

/// Command byte for a scribble strip write.
const SYSEX_SCRIBBLE_CMD: u8 = 0x14;

/// Second parameter byte of the scribble strip command.
const SYSEX_SCRIBBLE_PARAM: u8 = 0x12;

/// SysEx start byte.
const SYSEX_START: u8 = 0xF0;

/// SysEx end byte.
const SYSEX_END: u8 = 0xF7;

/// Highest V-Pot value the surface accepts.
const VPOT_MAX_VALUE: u8 = 11;

/// Lowest V-Pot value the surface accepts.
const VPOT_MIN_VALUE: u8 = 1;

/// MIDI control number of the first V-Pot ring.
const VPOT_CC_BASE: u8 = 0x30;

/// Highest channel index the surface exposes.
const VPOT_MAX_CHANNEL: u8 = 7;

/// A pair of scribble strips, one row per display line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScribbleStrip {
    rows: [[u8; SCRIBBLE_ROW_LEN]; SCRIBBLE_ROWS],
}

impl Default for ScribbleStrip {
    fn default() -> Self {
        Self::new()
    }
}

impl ScribbleStrip {
    /// An all-blank surface.
    #[must_use]
    pub fn new() -> Self {
        Self {
            rows: [[PAD_CHAR; SCRIBBLE_ROW_LEN]; SCRIBBLE_ROWS],
        }
    }

    /// Writes `text` into channel `ch` of `row`, padded or truncated to
    /// seven printable ASCII bytes. Out of range indices are ignored.
    pub fn set_channel(&mut self, ch: usize, row: usize, text: &str) {
        if ch >= SCRIBBLE_CHANNELS || row >= SCRIBBLE_ROWS {
            return;
        }
        let start = ch * SCRIBBLE_CHARS_PER_CHANNEL;
        let end = start + SCRIBBLE_CHARS_PER_CHANNEL;
        let mut col = start;
        for &byte in text.as_bytes() {
            if col >= end {
                break;
            }
            let printable = if byte >= MIN_PRINTABLE && byte <= MAX_PRINTABLE {
                byte
            } else {
                PAD_CHAR
            };
            self.rows[row][col] = printable;
            col += 1;
        }
        while col < end {
            self.rows[row][col] = PAD_CHAR;
            col += 1;
        }
    }

    /// Raw bytes of one row. Out of range rows yield a blank row.
    #[must_use]
    pub fn row_bytes(&self, row: usize) -> &[u8; SCRIBBLE_ROW_LEN] {
        static BLANK: [u8; SCRIBBLE_ROW_LEN] = [PAD_CHAR; SCRIBBLE_ROW_LEN];
        match row {
            0 => &self.rows[0],
            1 => &self.rows[1],
            _ => &BLANK,
        }
    }

    /// One row rendered as a UTF-8 string. Non printable bytes become
    /// the replacement character so the result is always valid UTF-8.
    #[must_use]
    pub fn row_str(&self, row: usize) -> String {
        let bytes = self.row_bytes(row);
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Builds a scribble strip SysEx message for one display line.
///
/// The payload is `[0xF0, 0x00, 0x00, 0x66, 0x14, 0x12, offset, ascii..., 0xF7]`
/// where `offset` selects the first character of the row. Text is clamped so
/// the message never exceeds the row length, and each byte is sanitized to
/// 7-bit printable ASCII (`< 0x80`).
#[must_use]
pub fn encode_lcd_sysex(row: u8, col: u8, text: &str) -> Vec<u8> {
    let clamped_col = col.min(55) as usize;
    let offset = row.min(1) as usize * SCRIBBLE_ROW_LEN + clamped_col;
    let room = SCRIBBLE_ROW_LEN - clamped_col;
    let mut out = Vec::with_capacity(7 + room + 1);
    out.push(SYSEX_START);
    out.push(0x00);
    out.push(SYSEX_MANUFACTURER);
    out.push(SYSEX_MODEL);
    out.push(SYSEX_SCRIBBLE_CMD);
    out.push(SYSEX_SCRIBBLE_PARAM);
    out.push(offset as u8);
    for &byte in text.as_bytes().iter().take(room) {
        let safe = if (MIN_PRINTABLE..=MAX_PRINTABLE).contains(&byte) {
            byte
        } else {
            PAD_CHAR
        };
        out.push(safe);
    }
    out.push(SYSEX_END);
    out
}

/// Maps a normalised V-Pot position to a control change pair.
///
/// Returns the control number `0x30 + channel` together with a value in
/// `1..=11` (single/pan mode) or with the boost/cut mode bit (`0x20`) set
/// when `boost_cut` is true.
#[must_use]
pub fn vpot_ring_cc(channel: u8, norm: f32, boost_cut: bool) -> (u8, u8) {
    let cc = VPOT_CC_BASE + channel.min(VPOT_MAX_CHANNEL);
    let clamped = if norm.is_nan() {
        0.0
    } else {
        norm.clamp(0.0, 1.0)
    };
    let span = f32::from(VPOT_MAX_VALUE - VPOT_MIN_VALUE + 1);
    let scaled = (clamped * (span - 1.0)).round();
    let ring = VPOT_MIN_VALUE
        + (scaled as i32).clamp(0, i32::from(VPOT_MAX_VALUE - VPOT_MIN_VALUE)) as u8;
    let value = if boost_cut { ring | 0x20 } else { ring };
    (cc, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sysex_framing_is_exact() {
        let msg = encode_lcd_sysex(0, 0, "ABC");
        assert_eq!(msg.len(), 11);
        assert_eq!(msg[0], SYSEX_START);
        assert_eq!(msg[1], 0x00);
        assert_eq!(msg[2], SYSEX_MANUFACTURER);
        assert_eq!(msg[3], SYSEX_MODEL);
        assert_eq!(msg[4], SYSEX_SCRIBBLE_CMD);
        assert_eq!(msg[5], SYSEX_SCRIBBLE_PARAM);
        assert_eq!(msg[6], 0);
        assert_eq!(&msg[7..10], b"ABC");
        assert_eq!(msg[10], SYSEX_END);
    }

    #[test]
    fn sysex_offset_tracks_row_and_column() {
        let msg = encode_lcd_sysex(1, 10, "");
        assert_eq!(msg[6], 66);
        assert_eq!(msg.len(), 8);
        let msg = encode_lcd_sysex(9, 200, "");
        assert_eq!(msg[6], 111);
    }

    #[test]
    fn sysex_clamps_text_to_row_length() {
        let long = "X".repeat(200);
        let msg = encode_lcd_sysex(0, 0, &long);
        assert_eq!(msg.len(), 7 + SCRIBBLE_ROW_LEN + 1);
        assert_eq!(msg[7..msg.len() - 1].len(), SCRIBBLE_ROW_LEN);
        let msg = encode_lcd_sysex(0, 50, &long);
        assert_eq!(msg[7..msg.len() - 1].len(), 6);
        let non_ascii = encode_lcd_sysex(0, 0, "A\u{00E9}B");
        assert!(non_ascii[7..non_ascii.len() - 1].iter().all(|&b| b < 0x80));
    }

    #[test]
    fn set_channel_pads_and_truncates() {
        let mut strip = ScribbleStrip::new();
        strip.set_channel(0, 0, "Mix");
        assert_eq!(&strip.row_bytes(0)[0..7], b"Mix    ");
        strip.set_channel(1, 0, "Channel 123");
        assert_eq!(&strip.row_bytes(0)[7..14], b"Channel");
        strip.set_channel(7, 1, "M");
        assert_eq!(&strip.row_bytes(1)[49..56], b"M      ");
        assert_eq!(strip.row_str(0).chars().count(), SCRIBBLE_ROW_LEN);
    }

    #[test]
    fn set_channel_ignores_out_of_range() {
        let mut strip = ScribbleStrip::new();
        strip.set_channel(SCRIBBLE_CHANNELS, 0, "nope");
        strip.set_channel(0, SCRIBBLE_ROWS, "nope");
        assert_eq!(strip.row_bytes(0).len(), 56);
        assert_eq!(strip.row_str(2).len(), SCRIBBLE_ROW_LEN);
    }

    #[test]
    fn vpot_range_is_bounded() {
        for ch in 0..=255 {
            for step in 0..=100 {
                let norm = step as f32 / 100.0;
                for boost in [false, true] {
                    let (cc, value) = vpot_ring_cc(ch, norm, boost);
                    assert_eq!(cc, 0x30 + ch.min(7));
                    let ring = if boost { value & !0x20 } else { value };
                    assert!((VPOT_MIN_VALUE..=VPOT_MAX_VALUE).contains(&ring));
                    assert_eq!((value & 0x20) != 0, boost);
                }
            }
        }
    }

    #[test]
    fn vpot_extremes_and_nan() {
        assert_eq!(vpot_ring_cc(0, 0.0, false).1, VPOT_MIN_VALUE);
        assert_eq!(vpot_ring_cc(0, 1.0, false).1, VPOT_MAX_VALUE);
        assert_eq!(vpot_ring_cc(0, 1.0, true).1, VPOT_MAX_VALUE | 0x20);
        assert_eq!(vpot_ring_cc(0, f32::NAN, false).1, VPOT_MIN_VALUE);
        assert_eq!(vpot_ring_cc(0, -5.0, false).1, VPOT_MIN_VALUE);
    }
}
