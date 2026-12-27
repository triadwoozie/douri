//! Take folders, as in Logic: recording with the Cycle on makes a new take on every pass, and
//! the passes are kept together in one region. A comp says which take plays in each stretch
//! (the last take everywhere to begin with); the notes of the comp are copied into the
//! region's own `notes`, so the engine, the Piano Roll and the Event list need no special case.
//! Audio take lanes adapted from bramble-apps/echoes-pro-studio (GPL-3.0).

use crate::model::{AudioRegion, CompSegment, Control, Note, Project, Region, Take, TakeFolder};

const EPS: f32 = 1e-4;

/// A source window aligned to beats within an audio take folder.
#[derive(Clone)]
pub struct AudioTake {
    pub start: f32,
    pub end: f32,
    pub audio: AudioRegion,
}

impl std::fmt::Debug for AudioTake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioTake")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("path", &self.audio.file.path)
            .field("frames", &self.audio.part())
            .finish()
    }
}

impl PartialEq for AudioTake {
    fn eq(&self, other: &Self) -> bool {
        self.start == other.start
            && self.end == other.end
            && self.audio.file.path == other.audio.file.path
            && self.audio.part() == other.audio.part()
    }
}

impl AudioTake {
    pub fn span(&self, from: f32, to: f32) -> Option<(f32, f32, prowave_engine::FileSpan)> {
        let (start, end) = (self.start.max(from), self.end.min(to));
        if end - start < EPS {
            return None;
        }
        let (offset, len) = self.audio.part();
        let at = |beat: f32| {
            let fraction = f64::from(beat - self.start) / f64::from(self.end - self.start);
            (fraction.clamp(0.0, 1.0) * len as f64).round() as u64
        };
        let (first, past) = (at(start), at(end));
        if past <= first {
            return None;
        }
        Some((
            start,
            end,
            prowave_engine::FileSpan {
                start: offset + first,
                len: Some(past - first),
            },
        ))
    }

    pub fn window(&self, from: f32, to: f32) -> Option<Self> {
        let (start, end, span) = self.span(from, to)?;
        let mut audio = self.audio.clone();
        audio.start_frame = span.start;
        audio.len_frames = span.len;
        Some(Self { start, end, audio })
    }
}

/// Curve-aware pass boundaries in a continuously captured file. Keep one source file so
/// cycling does not close/reopen the capture stream at each wrap.
pub fn from_cycle(
    p: &Project,
    audio: &AudioRegion,
    recorded_at: f64,
    from: f64,
    to: f64,
) -> Option<TakeFolder> {
    let map = p.tempo_map();
    let (offset, frames) = audio.part();
    let rate = f64::from(audio.file.sample_rate);
    let cycle = map.seconds_at(to) - map.seconds_at(from);
    let first = map.seconds_at(to) - map.seconds_at(recorded_at);
    if !((from..to).contains(&recorded_at) && cycle > 0.0 && first > 0.0 && rate > 0.0) {
        return None;
    }
    const MAX_TAKES: usize = 256;
    let mut takes = Vec::new();
    let mut pos = 0;
    for i in 0..MAX_TAKES {
        if pos >= frames {
            break;
        }
        let start = if i == 0 { recorded_at } else { from };
        let boundary = ((first + i as f64 * cycle) * rate).round() as u64;
        let past = frames.min(boundary);
        if past <= pos {
            return None;
        }
        let end = if past == boundary {
            to
        } else {
            map.advance(start, (past - pos) as f64 / rate).min(to)
        };
        if end - start >= f64::from(EPS) {
            let mut clip = audio.clone();
            clip.start_frame = offset + pos;
            clip.len_frames = Some(past - pos);
            takes.push(Take {
                audio: vec![AudioTake {
                    start: (start - from) as f32,
                    end: (end - from) as f32,
                    audio: clip,
                }],
                ..Take::default()
            });
        }
        pos = past;
    }
    if pos < frames {
        tracing::warn!("cycle recording exceeded {MAX_TAKES} takes; keeping the full audio region");
        return None;
    }
    if takes.len() < 2 {
        return None;
    }
    let bounds: Vec<_> = takes
        .iter()
        .map(|t| (t.audio[0].start, t.audio[0].end))
        .collect();
    let mut folder = TakeFolder::new(takes, (to - from) as f32);
    for (i, (start, end)) in bounds.into_iter().enumerate() {
        folder.swipe(i, start, end);
    }
    Some(folder)
}

impl TakeFolder {
    /// A folder of `takes` over `len` beats whose comp plays the last take throughout.
    pub fn new(takes: Vec<Take>, len: f32) -> Self {
        let last = takes.len().saturating_sub(1);
        Self {
            comp: vec![CompSegment {
                start: 0.0,
                end: len,
                take: last,
            }],
            takes,
            len,
            open: false,
        }
    }

    /// The notes and controllers the comp plays: each take contributes what starts inside
    /// the stretches that use it.
    pub fn flatten(&self) -> (Vec<Note>, Vec<Control>) {
        let mut notes = Vec::new();
        let mut controls = Vec::new();
        for seg in &self.comp {
            let Some(take) = self.takes.get(seg.take) else {
                continue;
            };
            let inside = |start: f32| start >= seg.start - EPS && start < seg.end - EPS;
            notes.extend(take.notes.iter().filter(|n| inside(n.start)).copied());
            controls.extend(take.controls.iter().filter(|c| inside(c.start)).copied());
        }
        notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
        controls.sort_by(|a, b| a.start.total_cmp(&b.start));
        (notes, controls)
    }

    /// Copies the comp into a region's own notes and controllers.
    pub fn apply(&self, notes: &mut Vec<Note>, controls: &mut Vec<Control>) {
        (*notes, *controls) = self.flatten();
    }

    pub fn has_audio(&self) -> bool {
        self.takes.iter().any(|take| !take.audio.is_empty())
    }

    pub fn audio_parts(&self) -> impl Iterator<Item = (&AudioTake, f32, f32)> {
        self.comp.iter().flat_map(|part| {
            self.takes
                .get(part.take)
                .into_iter()
                .flat_map(|take| &take.audio)
                .map(|clip| (clip, part.start, part.end))
        })
    }

    pub fn audio_comp(&self) -> impl Iterator<Item = AudioTake> + '_ {
        self.audio_parts()
            .filter_map(|(clip, start, end)| clip.window(start, end))
    }

    pub fn materialize_audio(
        &self,
        project: &Project,
        region: &Region,
        clips: impl IntoIterator<Item = AudioTake>,
    ) -> Vec<Region> {
        let origin = project.region_start_beats(region);
        let mut template = region.clone();
        template.folder = None;
        template.params.loop_beats = 0.0;
        clips
            .into_iter()
            .map(|clip| {
                let start = project.beats_to_bar(origin + f64::from(clip.start));
                let end = project.beats_to_bar(origin + f64::from(clip.end));
                Region {
                    start_bar: 1.0 + start as f32,
                    len_bars: (end - start) as f32,
                    audio: Some(clip.audio),
                    ..template.clone()
                }
            })
            .collect()
    }

    /// Split at Playhead on a take folder, `at` beats from its start: each take is cut as a MIDI
    /// region is (see `region_edit::cut_notes`) and the comp is cut too, so the two folders play
    /// the same passage on either side of the cut.
    pub fn split(&self, at: f32) -> (TakeFolder, TakeFolder) {
        let at = at.clamp(0.0, self.len);
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for take in &self.takes {
            let (ln, lc, rn, rc) = crate::region_edit::cut_notes(&take.notes, &take.controls, at);
            left.push(Take {
                notes: ln,
                controls: lc,
                audio: take
                    .audio
                    .iter()
                    .filter_map(|c| c.window(0.0, at))
                    .collect(),
            });
            right.push(Take {
                notes: rn,
                controls: rc,
                audio: take
                    .audio
                    .iter()
                    .filter_map(|c| {
                        let mut right = c.window(at, self.len)?;
                        right.start -= at;
                        right.end -= at;
                        Some(right)
                    })
                    .collect(),
            });
        }
        let (mut left_comp, mut right_comp) = (Vec::new(), Vec::new());
        for seg in &self.comp {
            if seg.start < at - EPS {
                left_comp.push(CompSegment {
                    end: seg.end.min(at),
                    ..*seg
                });
            }
            if seg.end > at + EPS {
                right_comp.push(CompSegment {
                    start: seg.start.max(at) - at,
                    end: seg.end - at,
                    take: seg.take,
                });
            }
        }
        (
            TakeFolder {
                takes: left,
                comp: left_comp,
                len: at,
                open: self.open,
            },
            TakeFolder {
                takes: right,
                comp: right_comp,
                len: self.len - at,
                open: self.open,
            },
        )
    }

    /// Joins `right` after `left`, where the two are next to each other: take N of `right`
    /// follows take N of `left`, and the comp follows too (neighbours of one take join up). Only
    /// folders with the same number of takes join; `None` for any other.
    pub fn joined(left: &TakeFolder, right: &TakeFolder) -> Option<TakeFolder> {
        if left.takes.len() != right.takes.len() {
            return None;
        }
        let off = left.len;
        let takes = left
            .takes
            .iter()
            .zip(&right.takes)
            .map(|(a, b)| Take {
                notes: a
                    .notes
                    .iter()
                    .copied()
                    .chain(b.notes.iter().map(|n| Note {
                        start: n.start + off,
                        ..*n
                    }))
                    .collect(),
                controls: a
                    .controls
                    .iter()
                    .copied()
                    .chain(b.controls.iter().map(|c| Control {
                        start: c.start + off,
                        ..*c
                    }))
                    .collect(),
                audio: a
                    .audio
                    .iter()
                    .cloned()
                    .chain(b.audio.iter().cloned().map(|mut clip| {
                        clip.start += off;
                        clip.end += off;
                        clip
                    }))
                    .collect(),
            })
            .collect();
        let mut comp = left.comp.clone();
        for seg in &right.comp {
            let seg = CompSegment {
                start: seg.start + off,
                end: seg.end + off,
                take: seg.take,
            };
            match comp.last_mut() {
                Some(prev) if prev.take == seg.take && (seg.start - prev.end).abs() < EPS => {
                    prev.end = seg.end;
                }
                _ => comp.push(seg),
            }
        }
        Some(TakeFolder {
            takes,
            comp,
            len: left.len + right.len,
            open: left.open,
        })
    }

    /// Logic's swipe on a take: the stretch `a..b` (beats) now plays `take`. The rest of the
    /// comp keeps what it had, and neighbouring stretches of the same take join up.
    pub fn swipe(&mut self, take: usize, a: f32, b: f32) {
        if take >= self.takes.len() {
            return;
        }
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let (a, b) = (a.clamp(0.0, self.len), b.clamp(0.0, self.len));
        if b - a < EPS {
            return;
        }
        let mut out: Vec<CompSegment> = Vec::new();
        for seg in &self.comp {
            if seg.start < a - EPS {
                out.push(CompSegment {
                    end: seg.end.min(a),
                    ..*seg
                });
            }
            if seg.end > b + EPS {
                out.push(CompSegment {
                    start: seg.start.max(b),
                    ..*seg
                });
            }
        }
        out.push(CompSegment {
            start: a,
            end: b,
            take,
        });
        out.sort_by(|x, y| x.start.total_cmp(&y.start));
        let mut merged: Vec<CompSegment> = Vec::new();
        for seg in out {
            match merged.last_mut() {
                Some(prev) if prev.take == seg.take && (seg.start - prev.end).abs() < EPS => {
                    prev.end = seg.end;
                }
                _ => merged.push(seg),
            }
        }
        self.comp = merged;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_takes_keep_partial_passes_and_play_only_the_swiped_frames() {
        let mut p = Project::empty();
        p.tempo = 120.0;
        let audio = AudioRegion::whole(
            prowave_engine::AudioFile {
                path: "take.wav".into(),
                sample_rate: 48000,
                frames: 6 * 24000,
                channels: 1,
            },
            Default::default(),
        );
        let mut f = from_cycle(&p, &audio, 3.0, 0.0, 4.0).expect("one partial, full, partial");
        let span = |c: &AudioTake| (c.start, c.end, c.audio.part());
        assert_eq!(
            f.takes
                .iter()
                .map(|t| span(&t.audio[0]))
                .collect::<Vec<_>>(),
            [
                (3.0, 4.0, (0, 24000)),
                (0.0, 4.0, (24000, 96000)),
                (0.0, 1.0, (120000, 24000))
            ]
        );
        f.swipe(0, 3.5, 4.0);
        assert_eq!(
            f.audio_comp().map(|c| span(&c)).collect::<Vec<_>>(),
            [
                (0.0, 1.0, (120000, 24000)),
                (1.0, 3.5, (48000, 60000)),
                (3.5, 4.0, (12000, 12000))
            ]
        );
        let (l, r) = f.split(2.0);
        let joined = TakeFolder::joined(&l, &r).unwrap();
        assert_eq!(
            joined.audio_comp().map(|c| c.audio.part().1).sum::<u64>(),
            96000
        );
    }

    fn note(start: f32) -> Note {
        Note {
            start,
            len: 0.5,
            pitch: 60,
            vel: 100,
            mute: false,
            lyric: crate::lyrics::Lyric::default(),
            phoneme: crate::lyrics::Lyric::NONE,
            aria_id: None,
            expression: Default::default(),
        }
    }

    fn folder() -> TakeFolder {
        // Take 0 plays at 0, 2, 5; take 1 at 1, 3, 6. Eight beats long.
        let take = |starts: &[f32]| Take {
            notes: starts.iter().map(|&s| note(s)).collect(),
            controls: Vec::new(),
            ..Take::default()
        };
        TakeFolder::new(vec![take(&[0.0, 2.0, 5.0]), take(&[1.0, 3.0, 6.0])], 8.0)
    }

    fn starts(f: &TakeFolder) -> Vec<f32> {
        f.flatten().0.iter().map(|n| n.start).collect()
    }

    #[test]
    fn the_last_take_plays_everywhere_to_begin_with() {
        let f = folder();
        assert_eq!(f.comp.len(), 1);
        assert_eq!(starts(&f), vec![1.0, 3.0, 6.0]);
    }

    #[test]
    fn a_swipe_takes_over_only_its_stretch() {
        let mut f = folder();
        f.swipe(0, 1.5, 5.5);
        assert_eq!(
            f.comp
                .iter()
                .map(|s| (s.start, s.end, s.take))
                .collect::<Vec<_>>(),
            vec![(0.0, 1.5, 1), (1.5, 5.5, 0), (5.5, 8.0, 1)]
        );
        assert_eq!(starts(&f), vec![1.0, 2.0, 5.0, 6.0]);
    }

    #[test]
    fn swiping_backwards_and_past_the_ends_is_fine() {
        let mut f = folder();
        f.swipe(0, 20.0, -3.0);
        assert_eq!(f.comp.len(), 1);
        assert_eq!(f.comp[0].take, 0);
        assert_eq!(starts(&f), vec![0.0, 2.0, 5.0]);
    }

    #[test]
    fn neighbouring_stretches_of_one_take_join_up() {
        let mut f = folder();
        f.swipe(0, 2.0, 4.0);
        f.swipe(0, 4.0, 6.0);
        assert_eq!(f.comp.len(), 3);
        assert_eq!((f.comp[1].start, f.comp[1].end), (2.0, 6.0));
        // Swiping the same take back over everything leaves one stretch.
        f.swipe(1, 0.0, 8.0);
        assert_eq!(f.comp.len(), 1);
    }

    #[test]
    fn a_tiny_or_unknown_swipe_changes_nothing() {
        let mut f = folder();
        let before = f.clone();
        f.swipe(0, 3.0, 3.0);
        f.swipe(9, 0.0, 4.0);
        assert_eq!(f, before);
    }

    #[test]
    fn controllers_follow_the_comp_too() {
        let mut f = folder();
        f.takes[0].controls.push(Control {
            start: 0.0,
            num: 64,
            val: 127,
        });
        f.takes[1].controls.push(Control {
            start: 0.0,
            num: 64,
            val: 0,
        });
        assert_eq!(f.flatten().1[0].val, 0);
        f.swipe(0, 0.0, 4.0);
        assert_eq!(f.flatten().1[0].val, 127);
    }

    #[test]
    fn a_split_folder_plays_each_side_of_the_cut_and_joins_back_to_the_same_folder() {
        let mut f = folder();
        f.swipe(0, 1.5, 5.5);
        let (left, right) = f.split(4.0);
        assert_eq!((left.len, right.len), (4.0, 4.0));
        // The comp is cut: take 1 then take 0 on the left, take 0 then take 1 on the right.
        assert_eq!(
            right
                .comp
                .iter()
                .map(|s| (s.start, s.end, s.take))
                .collect::<Vec<_>>(),
            vec![(0.0, 1.5, 0), (1.5, 4.0, 1)]
        );
        assert_eq!(starts(&left), vec![1.0, 2.0]);
        assert_eq!(starts(&right), vec![1.0, 2.0]);
        let joined = TakeFolder::joined(&left, &right).unwrap();
        assert_eq!(joined, f, "the two pieces make the folder again");
    }

    #[test]
    fn folders_join_only_with_the_same_number_of_takes() {
        let f = folder();
        let (left, _) = f.split(4.0);
        let mut other = f.clone();
        other.takes.pop();
        assert!(TakeFolder::joined(&left, &other).is_none());
        assert!(TakeFolder::joined(&other, &left).is_none());
    }

    #[test]
    fn new_take_and_delete_take_manage_folder_passes() {
        let mut p = Project::demo();
        let t = 0;
        let r = 0;
        let before_notes = p.tracks[t].regions[r].notes.clone();
        assert!(add_new_take(&mut p, t, r));
        let folder = p.tracks[t].regions[r].folder.as_ref().unwrap();
        assert_eq!(folder.takes.len(), 2);
        assert_eq!(folder.takes[0].notes, before_notes);
        assert!(folder.takes[1].notes.is_empty());
        assert!(delete_active_take(&mut p, t, r, 0.0));
        let folder = p.tracks[t].regions[r].folder.as_ref().unwrap();
        assert_eq!(folder.takes.len(), 1);
        assert_eq!(p.tracks[t].regions[r].notes, before_notes);
        assert!(!delete_active_take(&mut p, t, r, 0.0), "cannot delete last take");
    }
}

/// Converts a plain MIDI region into a take folder (if needed) and appends a new empty take pass,
/// switching the comp to the newest take.
pub(crate) fn add_new_take(p: &mut Project, ti: usize, ri: usize) -> bool {
    let Some(r) = p.tracks.get(ti).and_then(|t| t.regions.get(ri)) else {
        return false;
    };
    if r.audio.is_some() || r.generated.is_some() {
        return false;
    }
    let len = p.region_len_beats(r) as f32;
    let region = &mut p.tracks[ti].regions[ri];
    if let Some(folder) = &mut region.folder {
        let idx = folder.takes.len();
        folder.takes.push(Take::default());
        folder.comp = vec![CompSegment {
            start: 0.0,
            end: folder.len,
            take: idx,
        }];
        folder.apply(&mut region.notes, &mut region.controls);
    } else {
        let first = Take {
            notes: region.notes.clone(),
            controls: region.controls.clone(),
            audio: Vec::new(),
        };
        let mut folder = TakeFolder::new(vec![first, Take::default()], len.max(0.25));
        folder.apply(&mut region.notes, &mut region.controls);
        region.folder = Some(folder);
    }
    p.song_rev += 1;
    true
}

/// Removes the take playing at `local_beat` inside a take folder (when more than one take exists),
/// re-indexes remaining comp segments, and flattens the folder back into `region.notes`.
pub(crate) fn delete_active_take(p: &mut Project, ti: usize, ri: usize, local_beat: f32) -> bool {
    let Some(region) = p.tracks.get_mut(ti).and_then(|t| t.regions.get_mut(ri)) else {
        return false;
    };
    let Some(folder) = &mut region.folder else {
        return false;
    };
    if folder.takes.len() <= 1 {
        return false;
    }
    let victim = folder
        .comp
        .iter()
        .find(|s| local_beat >= s.start && local_beat < s.end)
        .map(|s| s.take)
        .unwrap_or(folder.takes.len() - 1)
        .min(folder.takes.len() - 1);
    folder.takes.remove(victim);
    let max_idx = folder.takes.len() - 1;
    for seg in &mut folder.comp {
        if seg.take == victim {
            seg.take = victim.min(max_idx);
        } else if seg.take > victim {
            seg.take -= 1;
        }
    }
    folder.apply(&mut region.notes, &mut region.controls);
    p.song_rev += 1;
    true
}
