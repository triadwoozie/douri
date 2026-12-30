//! Multi-voice score beaming and standard 6-string guitar tablature engraving helpers.

/// A single quantized note event ready for beaming or tab assignment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotationNote {
    pub tick: u64,
    pub duration_ticks: u64,
    pub midi: u8,
    pub voice: u8,
}

/// Stem direction for a beamed group or individual note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StemDir {
    Up,
    Down,
}

/// A beamed group of consecutive eighth/sixteenth/smaller notes within a beat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BeamGroup {
    pub voice: u8,
    pub indices: Vec<usize>,
    pub stem_dir: StemDir,
    pub beam_count: u8,
}

/// Returns how many flags/beams a note duration needs (0 = quarter or longer, 1 = 8th, 2 = 16th, 3 = 32nd).
pub fn beam_count_for_duration(duration_ticks: u64, ppq: u64) -> u8 {
    let ppq = ppq.max(1);
    if duration_ticks >= ppq {
        0
    } else if duration_ticks * 2 >= ppq {
        1
    } else if duration_ticks * 4 >= ppq {
        2
    } else {
        3
    }
}

/// Groups notes by voice and beat window into beamed groups.
pub fn compute_beam_groups(notes: &[NotationNote], ppq: u64) -> Vec<BeamGroup> {
    let ppq = ppq.max(1);
    let mut order: Vec<usize> = (0..notes.len()).collect();
    order.sort_by_key(|&i| (notes[i].voice, notes[i].tick));
    let mut groups: Vec<BeamGroup> = Vec::new();
    let mut current: Option<(u8, u64, Vec<usize>, u8)> = None;

    for idx in order {
        let note = &notes[idx];
        let beams = beam_count_for_duration(note.duration_ticks, ppq);
        if beams == 0 {
            if let Some((voice, _, indices, max_b)) = current.take() {
                if indices.len() >= 2 {
                    groups.push(finalize_group(notes, voice, indices, max_b));
                }
            }
            continue;
        }
        let beat = note.tick / ppq;
        match &mut current {
            Some((v, b, indices, max_b)) if *v == note.voice && *b == beat => {
                indices.push(idx);
                *max_b = (*max_b).max(beams);
            }
            _ => {
                if let Some((voice, _, indices, max_b)) = current.take() {
                    if indices.len() >= 2 {
                        groups.push(finalize_group(notes, voice, indices, max_b));
                    }
                }
                current = Some((note.voice, beat, vec![idx], beams));
            }
        }
    }
    if let Some((voice, _, indices, max_b)) = current.take() {
        if indices.len() >= 2 {
            groups.push(finalize_group(notes, voice, indices, max_b));
        }
    }
    groups
}

fn finalize_group(notes: &[NotationNote], voice: u8, indices: Vec<usize>, beam_count: u8) -> BeamGroup {
    // Voice 0 defaults stems up on multi-voice staves, voice 1+ stems down; single-voice follows B4 (71).
    let avg_midi: u32 = indices.iter().map(|&i| u32::from(notes[i].midi)).sum::<u32>()
        / indices.len().max(1) as u32;
    let stem_dir = if voice == 0 && avg_midi < 71 {
        StemDir::Up
    } else if voice >= 1 {
        StemDir::Down
    } else {
        StemDir::Down
    };
    BeamGroup {
        voice,
        indices,
        stem_dir,
        beam_count,
    }
}

/// Standard EADGBE guitar open-string MIDI pitches (string 0 = high E4, string 5 = low E2).
pub const STANDARD_TUNING: [u8; 6] = [64, 59, 55, 50, 45, 40];

/// A mapped guitar tablature position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabPosition {
    /// String index (`0` = high E, `5` = low E).
    pub string: u8,
    /// Fret number (`0..=24`).
    pub fret: u8,
}

/// Assigns the lowest-fret playable `(string, fret)` for a MIDI pitch in the given tuning.
pub fn midi_to_tab(midi: u8, tuning: &[u8; 6], max_fret: u8) -> Option<TabPosition> {
    let mut best: Option<TabPosition> = None;
    for (string_idx, &open) in tuning.iter().enumerate() {
        if midi < open {
            continue;
        }
        let fret = midi - open;
        if fret > max_fret {
            continue;
        }
        let pos = TabPosition {
            string: string_idx as u8,
            fret,
        };
        if best.is_none_or(|b| pos.fret < b.fret) {
            best = Some(pos);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_eighth_notes_per_beat_and_voice() {
        let ppq = 480;
        let notes = vec![
            NotationNote { tick: 0, duration_ticks: 240, midi: 60, voice: 0 },
            NotationNote { tick: 240, duration_ticks: 240, midi: 62, voice: 0 },
            NotationNote { tick: 480, duration_ticks: 480, midi: 64, voice: 0 },
        ];
        let groups = compute_beam_groups(&notes, ppq);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].indices, vec![0, 1]);
        assert_eq!(groups[0].beam_count, 1);
        assert_eq!(groups[0].stem_dir, StemDir::Up);
    }

    #[test]
    fn midi_to_tab_picks_lowest_fret() {
        assert_eq!(
            midi_to_tab(64, &STANDARD_TUNING, 22),
            Some(TabPosition { string: 0, fret: 0 })
        );
        assert_eq!(
            midi_to_tab(40, &STANDARD_TUNING, 22),
            Some(TabPosition { string: 5, fret: 0 })
        );
        assert_eq!(midi_to_tab(30, &STANDARD_TUNING, 22), None);
    }
}
