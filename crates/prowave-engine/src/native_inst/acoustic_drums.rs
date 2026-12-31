// SPDX-License-Identifier: GPL-3.0-or-later

//! Acoustic Drum Kit: wraps [`prowave_drumkit::AcousticKit`] as a zero-allocation
//! [`NativeInst`] with four microphones (Close, Overhead, Room, Bleed), velocity layers,
//! round-robin takes, hi-hat choke groups, and Studio/Rock/Jazz/Dry kit presets.

#![deny(clippy::unwrap_used, clippy::expect_used)]

use super::NativeInst;
use crate::native_fx::NativeParam;
use prowave_drumkit::{AcousticKit, KitPreset, MicSettings, PIECES};

pub const ID: &str = "prowave:acoustic-drums";
pub const NAME: &str = "Acoustic Drum Kit";

pub const PRESET: usize = 0;
pub const CLOSE_DB: usize = 1;
pub const OVERHEAD_DB: usize = 2;
pub const ROOM_DB: usize = 3;
pub const BLEED_DB: usize = 4;
pub const ROOM_SIZE: usize = 5;
pub const OH_HEIGHT: usize = 6;
pub const TUNE: usize = 7;
pub const DAMPING: usize = 8;
pub const COUNT: usize = 9;

const PRESET_NAMES: [&str; 4] = ["Studio", "Rock", "Jazz", "Dry"];

pub const PARAMS: [NativeParam; COUNT] = [
    NativeParam {
        name: "Kit",
        min: 0.0,
        max: 3.0,
        default: 0.0,
        unit: "",
        choices: &PRESET_NAMES,
        integer: true,
        live: true,
    },
    NativeParam {
        name: "Close",
        min: -60.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
        choices: &[],
        integer: true,
        live: true,
    },
    NativeParam {
        name: "Overhead",
        min: -60.0,
        max: 6.0,
        default: -6.0,
        unit: "dB",
        choices: &[],
        integer: true,
        live: true,
    },
    NativeParam {
        name: "Room",
        min: -60.0,
        max: 6.0,
        default: -12.0,
        unit: "dB",
        choices: &[],
        integer: true,
        live: true,
    },
    NativeParam {
        name: "Bleed",
        min: -60.0,
        max: 6.0,
        default: -18.0,
        unit: "dB",
        choices: &[],
        integer: true,
        live: true,
    },
    NativeParam {
        name: "Room Size",
        min: 0.0,
        max: 100.0,
        default: 40.0,
        unit: "%",
        choices: &[],
        integer: true,
        live: true,
    },
    NativeParam {
        name: "OH Height",
        min: 0.0,
        max: 100.0,
        default: 50.0,
        unit: "%",
        choices: &[],
        integer: true,
        live: true,
    },
    NativeParam {
        name: "Tune",
        min: -6.0,
        max: 6.0,
        default: 0.0,
        unit: "st",
        choices: &[],
        integer: true,
        live: true,
    },
    NativeParam {
        name: "Damping",
        min: 0.0,
        max: 100.0,
        default: 15.0,
        unit: "%",
        choices: &[],
        integer: true,
        live: true,
    },
];

pub fn value_text(index: usize, value: i32) -> String {
    match index {
        PRESET => PRESET_NAMES
            .get(value.clamp(0, 3) as usize)
            .copied()
            .unwrap_or("Studio")
            .to_string(),
        CLOSE_DB | OVERHEAD_DB | ROOM_DB | BLEED_DB => {
            if value <= -60 {
                "Off".to_string()
            } else {
                format!("{value:+} dB")
            }
        }
        ROOM_SIZE | OH_HEIGHT | DAMPING => format!("{value}%"),
        TUNE => format!("{value:+} st"),
        _ => format!("{value}"),
    }
}

fn preset_of(v: i32) -> KitPreset {
    match v.clamp(0, 3) {
        1 => KitPreset::Rock,
        2 => KitPreset::Jazz,
        3 => KitPreset::Dry,
        _ => KitPreset::Studio,
    }
}

pub struct AcousticDrums {
    kit: AcousticKit,
    values: [i32; COUNT],
}

impl AcousticDrums {
    pub fn new(sample_rate: u32, initial: &[f32]) -> Self {
        let values = super::stored(&PARAMS, initial);
        let preset = preset_of(values[PRESET]);
        let mut settings = preset.settings();
        settings.mics = MicSettings {
            close_db: values[CLOSE_DB] as f32,
            overhead_db: values[OVERHEAD_DB] as f32,
            room_db: values[ROOM_DB] as f32,
            bleed_db: values[BLEED_DB] as f32,
            room_size: values[ROOM_SIZE] as f32 / 100.0,
            overhead_height: values[OH_HEIGHT] as f32 / 100.0,
        };
        let tune = values[TUNE] as f32;
        let damping = values[DAMPING] as f32 / 100.0;
        for p in &mut settings.pieces {
            p.tune = tune;
            p.damping = damping;
        }
        let kit = AcousticKit::new(&settings, sample_rate as f32);
        Self { kit, values }
    }

    fn apply_mics(&mut self) {
        self.kit.set_mics(MicSettings {
            close_db: self.values[CLOSE_DB] as f32,
            overhead_db: self.values[OVERHEAD_DB] as f32,
            room_db: self.values[ROOM_DB] as f32,
            bleed_db: self.values[BLEED_DB] as f32,
            room_size: self.values[ROOM_SIZE] as f32 / 100.0,
            overhead_height: self.values[OH_HEIGHT] as f32 / 100.0,
        });
    }

    fn apply_pieces(&mut self) {
        let tune = self.values[TUNE] as f32;
        let damping = self.values[DAMPING] as f32 / 100.0;
        for i in 0..PIECES {
            let mut p = self.kit.settings().pieces[i];
            p.tune = tune;
            p.damping = damping;
            self.kit.set_piece(i, p);
        }
    }
}

impl NativeInst for AcousticDrums {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(p) = PARAMS.get(index) else {
            return;
        };
        let v = if value.is_finite() {
            value.round().clamp(p.min, p.max) as i32
        } else {
            p.default.round() as i32
        };
        self.values[index] = v;
        match index {
            PRESET => {
                // Apply preset mic/piece voicing without allocating on the audio thread.
                let preset = preset_of(v).settings();
                self.values[CLOSE_DB] = preset.mics.close_db.round() as i32;
                self.values[OVERHEAD_DB] = preset.mics.overhead_db.round() as i32;
                self.values[ROOM_DB] = preset.mics.room_db.round() as i32;
                self.values[BLEED_DB] = preset.mics.bleed_db.round() as i32;
                self.values[ROOM_SIZE] = (preset.mics.room_size * 100.0).round() as i32;
                self.values[OH_HEIGHT] = (preset.mics.overhead_height * 100.0).round() as i32;
                self.values[TUNE] = preset.pieces[0].tune.round() as i32;
                self.values[DAMPING] = (preset.pieces[0].damping * 100.0).round() as i32;
                self.kit.set_mics(preset.mics);
                for i in 0..PIECES {
                    self.kit.set_piece(i, preset.pieces[i]);
                }
            }
            CLOSE_DB | OVERHEAD_DB | ROOM_DB | BLEED_DB | ROOM_SIZE | OH_HEIGHT => {
                self.apply_mics();
            }
            TUNE | DAMPING => self.apply_pieces(),
            _ => {}
        }
    }

    fn param(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or(0) as f32
    }

    fn note_on(&mut self, note: u8, velocity: u8) {
        self.kit.note_on(note, velocity);
    }

    fn note_off(&mut self, _note: u8) {
        // Acoustic drums ring naturally on note-off (hi-hat choke handled on closed/pedal hit).
    }

    fn all_notes_off(&mut self) {
        self.kit.all_notes_off();
    }

    fn all_sound_off(&mut self) {
        self.kit.all_notes_off();
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let (dl, dr) = self.kit.render();
            *l = dl;
            *r = dr;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acoustic_drums_renders_finite_signal_and_is_rt_safe() {
        let mut drums = AcousticDrums::new(48_000, &[]);
        drums.note_on(36, 110); // Kick
        drums.note_on(38, 100); // Snare
        let mut left = [0.0f32; 512];
        let mut right = [0.0f32; 512];
        assert_no_alloc::assert_no_alloc(|| {
            drums.render(&mut left, &mut right);
        });
        let peak = left
            .iter()
            .chain(right.iter())
            .fold(0.0f32, |m, &s| m.max(s.abs()));
        assert!(peak.is_finite() && peak > 0.01, "expected audible kick+snare, got peak {peak}");
    }
}
