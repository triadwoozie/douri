//! Arrangement chords, adapted from bramble-apps/echoes-pro-studio (GPL-3.0-only).

use crate::i18n::tr;
use crate::model::{ChordBlock, Project};
use crate::{session_player::parse_chord_symbol, theme};
use egui::{pos2, Align2, FontId, Rect, Sense, Ui};

const MIN_LEN: f64 = 1.0 / 64.0;
const MAX_BEAT: f64 = 1_000_000.0;
const MAX_CHORDS: usize = 8192;

fn valid(c: &ChordBlock) -> bool {
    (0.0..MAX_BEAT).contains(&c.start_beat)
        && (MIN_LEN..=MAX_BEAT - c.start_beat).contains(&c.len_beats)
        && c.name.len() <= 16
        && parse_chord_symbol(&c.name).is_some()
}

fn overlaps(a: &ChordBlock, b: &ChordBlock) -> bool {
    a.start_beat < b.start_beat + b.len_beats - 1e-9
        && b.start_beat < a.start_beat + a.len_beats - 1e-9
}

pub(crate) fn clean(input: &[ChordBlock]) -> Vec<ChordBlock> {
    let mut chords: Vec<_> = input
        .iter()
        .filter(|c| valid(c))
        .take(MAX_CHORDS)
        .cloned()
        .collect();
    chords.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
    let mut clean = Vec::with_capacity(chords.len());
    for c in chords {
        if clean.last().is_none_or(|last| !overlaps(last, &c)) {
            clean.push(c);
        }
    }
    if clean.len() != input.len() {
        tracing::warn!(
            skipped = input.len() - clean.len(),
            "invalid or overlapping chords"
        );
    }
    clean
}

pub(crate) struct Draft {
    source: Option<ChordBlock>,
    chord: ChordBlock,
    invalid: bool,
}

impl Draft {
    fn new(p: &Project, beat: f64) -> Self {
        let bar = p.beats_to_bar(beat).floor().max(0.0);
        let end = p.bar_to_beats(bar + 1.0);
        let next = p.chords.iter().find(|c| c.start_beat > beat);
        let end = next.map_or(end, |c| end.min(c.start_beat));
        let names = [
            "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
        ];
        Self {
            source: None,
            chord: ChordBlock {
                name: names[usize::from(p.key_root % 12)].into(),
                start_beat: beat,
                len_beats: (end - beat).max(MIN_LEN),
            },
            invalid: false,
        }
    }

    fn edit(c: &ChordBlock) -> Self {
        Self {
            source: Some(c.clone()),
            chord: c.clone(),
            invalid: false,
        }
    }

    fn apply(&self, p: &mut Project) -> bool {
        let index = if let Some(source) = &self.source {
            let Some(index) = p.chords.iter().position(|c| c == source) else {
                return false;
            };
            Some(index)
        } else {
            None
        };
        let mut c = self.chord.clone();
        c.name = c.name.trim().to_owned();
        if !valid(&c)
            || (index.is_none() && p.chords.len() >= MAX_CHORDS)
            || p.chords
                .iter()
                .enumerate()
                .any(|(i, other)| Some(i) != index && overlaps(other, &c))
        {
            return false;
        }
        if let Some(i) = index {
            p.chords.remove(i);
        }
        let at = p
            .chords
            .partition_point(|other| other.start_beat < c.start_beat);
        p.chords.insert(at, c);
        p.song_rev += 1;
        true
    }
}

pub(crate) fn show(
    ui: &mut Ui,
    p: &mut Project,
    draft: &mut Option<Draft>,
    (header, lane): (Rect, Rect),
    x_of: impl Fn(f64) -> f32,
    beat_of: impl Fn(f32) -> f64,
    snap: impl Fn(f64) -> f64,
) {
    let g = ui.painter_at(header);
    g.rect_filled(header, 0, theme::active_tokens().well_bg);
    g.line_segment(
        [header.left_bottom(), header.right_bottom()],
        theme::BORDER_STROKE,
    );
    g.text(
        pos2(header.left() + 12.0, header.center().y),
        Align2::LEFT_CENTER,
        tr("Chords"),
        FontId::proportional(12.0),
        theme::TEXT,
    );
    let g = ui.painter_at(lane);
    g.rect_filled(lane, 0, theme::active_tokens().canvas_bg);
    g.line_segment(
        [lane.left_bottom(), lane.right_bottom()],
        theme::BORDER_STROKE,
    );
    let resp = ui.interact(lane, ui.scope_id().with("chord_lane"), Sense::click());
    let hit = resp
        .interact_pointer_pos()
        .map(|pos| beat_of(pos.x).max(0.0));
    for c in &p.chords {
        let r = Rect::from_min_max(
            pos2(x_of(c.start_beat), lane.top()),
            pos2(x_of(c.start_beat + c.len_beats), lane.bottom()),
        )
        .intersect(lane)
        .shrink2(egui::vec2(1.0, 2.0));
        if r.is_positive() {
            let hovered = ui.rect_contains_pointer(r);
            let painter = ui.painter_at(r);
            painter.rect_filled(
                r,
                4,
                if hovered {
                    theme::active_tokens().card_hover
                } else {
                    theme::active_tokens().well_bg
                },
            );
            painter.rect_stroke(r, 4, theme::BORDER_STROKE, egui::StrokeKind::Inside);
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                &c.name,
                FontId::proportional(11.0),
                theme::TEXT,
            );
        }
    }
    let at = |p: &Project, beat| {
        p.chords
            .iter()
            .position(|c| beat >= c.start_beat && beat < c.start_beat + c.len_beats)
    };
    if resp.double_clicked() {
        if let Some(beat) = hit {
            *draft = Some(match at(p, beat) {
                Some(i) => Draft::edit(&p.chords[i]),
                None => Draft::new(p, snap(beat).max(0.0)),
            });
        }
    }
    let menu_beat = hit.unwrap_or(p.position_beats);
    let menu_id = resp.id.with("chord_context_beat");
    if resp.secondary_clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(menu_id, menu_beat));
    }
    let menu_beat = ui
        .ctx()
        .data(|d| d.get_temp::<f64>(menu_id))
        .unwrap_or(menu_beat);
    resp.context_menu(|ui| {
        if let Some(i) = at(p, menu_beat) {
            if ui.button(tr("Edit Chord")).clicked() {
                *draft = Some(Draft::edit(&p.chords[i]));
                ui.close();
            }
            if ui.button(tr("Delete")).clicked() {
                p.chords.remove(i);
                p.song_rev += 1;
                ui.close();
            }
        } else if ui.button(tr("Add Chord")).clicked() {
            *draft = Some(Draft::new(p, snap(menu_beat).max(0.0)));
            ui.close();
        }
    });
    let Some(edit) = draft.as_mut() else { return };
    let (mut open, mut finished) = (true, false);
    let title = if edit.source.is_some() {
        tr("Edit Chord")
    } else {
        tr("Add Chord")
    };
    egui::Window::new(title)
        .id(egui::Id::unique("chord_track_edit"))
        .open(&mut open)
        .resizable(false)
        .show(ui.ctx(), |ui| {
            ui.label(tr("Chord Symbol"));
            ui.text_edit_singleline(&mut edit.chord.name);
            ui.horizontal(|ui| {
                ui.label(tr("Start (beats)"));
                ui.add(
                    egui::DragValue::new(&mut edit.chord.start_beat)
                        .speed(0.125)
                        .range(0.0..=MAX_BEAT),
                );
            });
            ui.horizontal(|ui| {
                ui.label(tr("Length (beats)"));
                ui.add(
                    egui::DragValue::new(&mut edit.chord.len_beats)
                        .speed(0.125)
                        .range(MIN_LEN..=MAX_BEAT),
                );
            });
            if edit.invalid {
                ui.colored_label(
                    theme::ACCENT_CRIMSON,
                    tr("Chord is invalid or overlaps another block"),
                );
            }
            ui.horizontal(|ui| {
                if ui.button(tr("Apply")).clicked() {
                    finished = edit.apply(p);
                    edit.invalid = !finished;
                }
                finished |= ui.button(tr("Cancel")).clicked();
            });
        });
    if !open || finished {
        *draft = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_reject_overlaps_and_keep_chords_sorted() {
        let mut p = Project::empty();
        assert!(Draft::new(&p, 4.0).apply(&mut p));
        assert!(Draft::new(&p, 0.0).apply(&mut p));
        assert!(!Draft::new(&p, 2.0).apply(&mut p));
        let mut edit = Draft::edit(&p.chords[0]);
        edit.chord.start_beat = 8.0;
        edit.chord.name = "Bbmaj7".into();
        assert!(edit.apply(&mut p));
        assert_eq!(
            p.chords.iter().map(|c| c.start_beat).collect::<Vec<_>>(),
            [4.0, 8.0]
        );
        assert_eq!(clean(&p.chords), p.chords);
    }
}
