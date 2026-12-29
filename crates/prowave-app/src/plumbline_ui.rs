//! Plumbline's controls, live pitch monitor and editable scale keyboard.

use crate::daw_knob::{self, DawKnobConfig, DawKnobStyle};
use crate::fx_ui::Edit;
use crate::i18n::tr;
use crate::model::{AutoTarget, Insert, Track};
use crate::theme;
use egui::{
    pos2, vec2, Align, Align2, Color32, FontId, Id, Layout, Pos2, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, Ui,
};
use prowave_engine::plumbline::{
    apply_preset_mixer, key_scale, mixer_value_text, preset_of_mixer, yin_tracker::VOICES, PRESETS,
};
use prowave_engine::{FxKind, MAX_FX_PARAMS};

type Control = (usize, &'static str);
const GROUPS: [(&str, &[Control]); 4] = [
    (
        "Pitch",
        &[
            (0, "Key"),
            (1, "Scale"),
            (3, "Retune Speed"),
            (5, "Flex-Tune"),
        ],
    ),
    ("Dynamics", &[(4, "Humanize"), (6, "Vibrato")]),
    (
        "Formant & Voice",
        &[
            (11, "Transpose"),
            (9, "Formant"),
            (10, "Throat Size"),
            (8, "Vibrato Rate"),
        ],
    ),
    ("Output", &[(14, "Mix"), (15, "Output Gain")]),
];
const CARD_PAD: i8 = 8;
const CONTROL_H: f32 = 86.0;
const SPAN_SEMITONES: f32 = 0.8;
const BARS: usize = 48;
const SMOOTH: usize = 4;
const HISTORY: usize = 240;

#[cfg(test)]
pub(crate) fn text_keys() -> impl Iterator<Item = &'static str> {
    GROUPS.into_iter().flat_map(|(title, controls)| {
        std::iter::once(title).chain(controls.iter().map(|&(_, label)| label))
    })
}

/// A ring of readings (heard, corrected, target), swept from left to right.
#[derive(Clone)]
pub(crate) struct PitchHistory {
    slots: Vec<[f32; 3]>,
    head: usize,
}

impl PitchHistory {
    fn new() -> Self {
        Self {
            slots: vec![[f32::NAN; 3]; HISTORY],
            head: 0,
        }
    }

    fn push(&mut self, reading: [f32; 3]) {
        self.slots[self.head] = reading;
        self.head = (self.head + 1) % HISTORY;
    }

    fn newest(&self) -> usize {
        (self.head + HISTORY - 1) % HISTORY
    }
}

pub(crate) fn history(ctx: &egui::Context, id: Id, pitch: [f32; 3]) -> PitchHistory {
    ctx.data_mut(|data| {
        let ring = data.get_temp_mut_or_insert_with(id.with("history"), PitchHistory::new);
        ring.push(pitch);
        ring.clone()
    })
}

/// Populate the demo scene with readings from the effect, not a synthetic graph.
pub(crate) fn seed_history(ctx: &egui::Context, id: Id) {
    use prowave_engine::plumbline::Plumbline;
    let rate = 48_000u32;
    let mut values = FxKind::Plumbline.defaults();
    values[1] = key_scale::SCALE_CHROMATIC as f32;
    values[3] = 35.0;
    let mut fx = Plumbline::new(rate, &[]);
    fx.retune_mixer(&values);
    let block = (rate / 60) as usize;
    let mut phase = 0.0f64;
    let mut ring = PitchHistory::new();
    for frame in 0..HISTORY {
        let t = frame as f64 / 60.0;
        let semis = 0.25 * (t * 1.7).sin() + 0.12 * (t * std::f64::consts::TAU * 1.1).sin();
        let mut l = vec![0.0f32; block];
        for x in &mut l {
            phase += 220.0 * 2f64.powf(semis / 12.0) / f64::from(rate);
            let a = phase * std::f64::consts::TAU;
            *x = (0.4 * a.sin() + 0.2 * (2.0 * a).sin() + 0.1 * (3.0 * a).sin()) as f32;
        }
        let mut out_l = vec![0.0f32; block];
        let mut out_r = vec![0.0f32; block];
        fx.process((&l, &l), (&mut out_l, &mut out_r));
        ring.push(fx.reading());
    }
    ctx.data_mut(|d| d.insert_temp(id.with("history"), ring));
}

pub(crate) fn preset(ui: &mut Ui, insert: &mut Insert) {
    let current = preset_of_mixer(&insert.params);
    egui::ComboBox::from_id_salt("plumbline_preset")
        .width(162.0)
        .selected_text(current.map_or_else(|| tr("Custom"), |p| p.name))
        .show_ui(ui, |ui| {
            for p in &PRESETS {
                if ui
                    .selectable_label(current.is_some_and(|c| c.name == p.name), p.name)
                    .clicked()
                {
                    apply_preset_mixer(p, &mut insert.params);
                    insert.params = insert.kind.clamp_params(insert.params);
                    ui.close();
                }
            }
        });
    ui.label(
        RichText::new(tr("Preset"))
            .size(10.5)
            .color(theme::TEXT_MUTED),
    );
}

pub(crate) fn face(
    ui: &mut Ui,
    insert: &Insert,
    track: &Track,
    slot: usize,
    beat: f64,
    history: &PitchHistory,
    edits: &mut Vec<Edit>,
) {
    let controls = Controls {
        params: insert.kind.clamp_params(insert.params),
        track,
        slot,
        beat,
    };
    let cell = GROUPS
        .into_iter()
        .flat_map(|(_, controls)| controls)
        .map(|&(_, label)| {
            ui.painter()
                .layout_no_wrap(tr(label).into(), FontId::proportional(10.5), theme::TEXT)
                .size()
                .x
                + 8.0
        })
        .fold(94.0, f32::max);
    let gap = ui.spacing().item_spacing.x;
    let side = 2.0 * cell + gap + 2.0 * (f32::from(CARD_PAD) + theme::BORDER_STROKE.width);
    let center = (ui.available_width() - 2.0 * (side + gap)).max(296.0);
    let layout = Layout::top_down(Align::Min);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(side, 0.0), layout, |ui| {
            controls.card(ui, GROUPS[0], edits);
            controls.card(ui, GROUPS[1], edits);
        });
        ui.allocate_ui_with_layout(vec2(center, 0.0), layout, |ui| {
            card(ui, tr("Pitch Monitor"), |ui| {
                graph(ui, &controls.params, history)
            });
            card(ui, tr("Scale Keyboard"), |ui| {
                ui.label(
                    RichText::new(tr("Click keys to lock or unlock notes"))
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );
                keyboard(ui, &controls.params, edits);
            });
        });
        ui.allocate_ui_with_layout(vec2(side, 0.0), layout, |ui| {
            controls.card(ui, GROUPS[2], edits);
            controls.card(ui, GROUPS[3], edits);
        });
    });
}

fn card(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(theme::active_tokens().well_bg)
        .stroke(theme::BORDER_STROKE)
        .corner_radius(6)
        .inner_margin(egui::Margin::same(CARD_PAD))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).size(12.0).strong().color(theme::TEXT));
            body(ui);
        });
}

struct Controls<'a> {
    params: [f32; MAX_FX_PARAMS],
    track: &'a Track,
    slot: usize,
    beat: f64,
}

impl Controls<'_> {
    fn card(&self, ui: &mut Ui, (title, controls): (&str, &[Control]), edits: &mut Vec<Edit>) {
        card(ui, tr(title), |ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
            for pair in controls.chunks(2) {
                ui.horizontal_top(|ui| {
                    for &control in pair {
                        self.control(ui, width, control, edits);
                    }
                });
            }
        });
    }

    fn control(&self, ui: &mut Ui, width: f32, (param, label): Control, edits: &mut Vec<Edit>) {
        let info = &FxKind::Plumbline.params()[param];
        let target = AutoTarget::Fx {
            slot: self.slot as u8,
            param: param as u8,
        };
        let played = self.track.auto.played(target, self.beat);
        let value = played.map_or(self.params[param], |n| info.from_norm(n));
        let locked = played.is_some() || !crate::automation::editable(self.track, target);
        let id = ui.make_persistent_id(("plumbline_control", param));
        let change = ui
            .add_enabled_ui(!locked, |ui| {
                if let Some(names) = match param {
                    0 => Some(key_scale::KEYS.as_slice()),
                    1 => Some(key_scale::SCALES.as_slice()),
                    _ => None,
                } {
                    let mut selected = value.round() as usize;
                    ui.allocate_ui_with_layout(
                        vec2(width, CONTROL_H),
                        Layout::top_down(Align::Center),
                        |ui| {
                            ui.set_min_size(vec2(width, CONTROL_H));
                            ui.add_space(7.0);
                            ui.label(RichText::new(tr(label)).size(10.5));
                            ui.add_space(10.0);
                            egui::ComboBox::from_id_salt(id)
                                .width(width - 8.0)
                                .selected_text(names[selected])
                                .show_ui(ui, |ui| {
                                    let first = info.min as usize;
                                    for (i, &name) in
                                        names[first..=info.max as usize].iter().enumerate()
                                    {
                                        ui.selectable_value(&mut selected, first + i, name);
                                    }
                                });
                        },
                    );
                    return (selected != value.round() as usize).then_some((selected as f32, true));
                }

                let (cell, _) = ui.allocate_exact_size(vec2(width, CONTROL_H), Sense::hover());
                let painter = ui.painter_at(cell);
                let res = daw_knob::draw_with_readout(
                    ui,
                    &painter,
                    cell,
                    DawKnobConfig {
                        id,
                        label: tr(label),
                        help_id: "",
                        style: DawKnobStyle::Continuous,
                        min: info.min,
                        max: info.max,
                        default: info.default,
                        log: info.log,
                        bipolar: info.min < 0.0 && info.min == -info.max,
                        accent: false,
                        unit: info.unit,
                        diameter: 40.0,
                    },
                    value,
                    |v| mixer_value_text(param, v),
                );
                let ended = res.response.drag_stopped();
                let dragged = res.response.dragged();
                if !self.track.auto.lane(target).is_empty() {
                    res.response.on_hover_text(tr("Automated"));
                }
                (res.changed || ended).then_some((res.value, ended || !dragged))
            })
            .inner;
        if let Some((value, ended)) = change.filter(|_| !locked) {
            edits.push(Edit {
                param,
                value,
                ended,
            });
        }
    }
}

fn graph(ui: &mut Ui, params: &[f32; MAX_FX_PARAMS], hist: &PitchHistory) {
    let input = theme::TEXT_MUTED;
    let output = theme::accent().lerp_to_gamma(theme::TEXT_MUTED, 0.24);
    let latest = (0..HISTORY)
        .map(|k| hist.slots[(hist.newest() + HISTORY - k) % HISTORY])
        .find(|r| r[0].is_finite() && r[2].is_finite());
    let (target, deviation) = if let Some(r) = latest {
        (
            format!(
                "{} ({:.0} Hz)",
                key_scale::note_name(r[2].round() as i32),
                key_scale::midi_to_hz(r[2], 440.0),
            ),
            format!("{:+.0} Cents", ((r[0] - r[2]) * 100.0).round() + 0.0),
        )
    } else {
        ("—".into(), "—".into())
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(tr("Target"))
                .size(10.5)
                .color(theme::TEXT_MUTED),
        );
        ui.label(RichText::new(target).size(11.0).color(theme::TEXT));
        ui.add_space(5.0);
        ui.label(
            RichText::new(tr("Deviation"))
                .size(10.5)
                .color(theme::TEXT_MUTED),
        );
        ui.label(RichText::new(deviation).size(11.0).color(theme::TEXT));
    });

    let (well, _) = ui.allocate_exact_size(vec2(ui.available_width(), 166.0), Sense::hover());
    let g = ui.painter_at(well);
    g.rect_filled(well, 4.0, theme::active_tokens().canvas_bg);
    g.rect_stroke(well, 4.0, theme::BORDER_STROKE, StrokeKind::Inside);
    let inner = well.shrink2(vec2(4.0, 6.0));
    let x_of = |slot: usize| inner.left() + inner.width() * (slot as f32 + 0.5) / HISTORY as f32;
    let mid = inner.center().y;
    let y_of =
        |dev: f32| mid - (dev / SPAN_SEMITONES).clamp(-1.0, 1.0) * (inner.height() / 2.0 - 2.0);

    let per_bar = HISTORY / BARS;
    let mean = |bar: usize| {
        hist.slots[bar * per_bar..(bar + 1) * per_bar]
            .iter()
            .filter(|r| r[0].is_finite() && r[1].is_finite())
            .map(|r| (r[1] - r[0]).abs())
            .sum::<f32>()
            / per_bar as f32
    };
    let bar_w = inner.width() / BARS as f32;
    for b in 0..BARS {
        let level =
            (0.25 * mean(b.saturating_sub(1)) + 0.5 * mean(b) + 0.25 * mean((b + 1).min(BARS - 1)))
                / 0.6;
        let height = inner.height() * 0.7 * level.clamp(0.0, 1.0);
        let left = inner.left() + bar_w * b as f32;
        g.rect_filled(
            Rect::from_min_size(
                pos2(left, inner.bottom() - height),
                vec2(bar_w - 1.0, height),
            ),
            0.0,
            theme::active_tokens().grid_line,
        );
    }
    g.line_segment(
        [pos2(inner.left(), mid), pos2(inner.right(), mid)],
        theme::BORDER_STROKE,
    );

    let order = |n: usize| (hist.head + n) % HISTORY;
    let reading = |n: usize, col: usize| {
        let r = hist.slots[order(n)];
        (r[col].is_finite() && r[2].is_finite()).then_some((r[col] - r[2], r[2]))
    };
    let smooth = |n: usize, col: usize, note: f32| -> f32 {
        let (mut sum, mut count) = (0.0, 0.0);
        for m in n.saturating_sub(SMOOTH)..=(n + SMOOTH).min(HISTORY - 1) {
            if let Some((d, t)) = reading(m, col) {
                if (t - note).abs() < 0.01 {
                    sum += d;
                    count += 1.0;
                }
            }
        }
        sum / count
    };
    for (col, stroke) in [Stroke::new(1.5, input), Stroke::new(1.8, output)]
        .into_iter()
        .enumerate()
    {
        let mut run = Vec::new();
        let mut last_target = f32::NAN;
        let flush = |run: &mut Vec<Pos2>| {
            if run.len() > 1 {
                g.add(Shape::line(std::mem::take(run), stroke));
            }
            run.clear();
        };
        for n in 0..HISTORY {
            if let Some((_, note)) = reading(n, col) {
                if order(n) == 0 || (last_target - note).abs() >= 0.01 {
                    flush(&mut run);
                }
                run.push(pos2(x_of(order(n)), y_of(smooth(n, col, note))));
                last_target = note;
            } else {
                flush(&mut run);
            }
        }
        flush(&mut run);
    }
    if let Some((_, note)) = reading(HISTORY - 1, 1) {
        let p = pos2(x_of(hist.newest()), y_of(smooth(HISTORY - 1, 1, note)));
        g.circle_filled(p, 2.4, output);
    }

    let (_, lo, hi) = VOICES[(params[12].round() as usize).min(VOICES.len() - 1)];
    let range = |label, hz| {
        let note = key_scale::hz_to_midi(hz, 440.0).round() as i32;
        RichText::new(format!(
            "{label}: {} ({hz:.1} Hz)",
            key_scale::note_name(note)
        ))
        .size(10.5)
        .color(theme::TEXT_MUTED)
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(range(tr("Min"), lo));
        ui.label(RichText::new(tr("Input")).size(10.5).color(input));
        ui.label(RichText::new(tr("Output")).size(10.5).color(output));
        ui.label(range(tr("Max"), hi));
    });
}

fn keyboard(ui: &mut Ui, params: &[f32; MAX_FX_PARAMS], edits: &mut Vec<Edit>) {
    let mask = key_scale::mask(
        params[0].round() as i32,
        params[1].round() as i32,
        params[2].round() as u16,
        0,
        false,
    );
    let (well, _) = ui.allocate_exact_size(vec2(ui.available_width(), 82.0), Sense::hover());
    let g = ui.painter_at(well);
    g.rect_filled(well, 4.0, theme::active_tokens().canvas_bg);
    g.rect_stroke(well, 4.0, theme::BORDER_STROKE, StrokeKind::Inside);
    let inner = well.shrink(4.0);
    let w = inner.width() / 7.0;
    let mut pressed = None;

    // Paint and register the black keys last so they sit above the whites.
    let mut key = |pc: usize, rect: Rect, black: bool| {
        let response = ui.interact(
            rect,
            ui.make_persistent_id(("plumbline_key", pc)),
            Sense::click(),
        );
        let on = mask & (1 << pc) != 0;
        let (fill, ink) = match (black, on) {
            (false, true) => (theme::TEXT, theme::active_tokens().canvas_bg),
            (false, false) => (
                theme::TEXT_MUTED.lerp_to_gamma(theme::active_tokens().well_bg, 0.44),
                theme::TEXT,
            ),
            (true, true) => (
                theme::active_tokens().card_hover.lerp_to_gamma(theme::TEXT_MUTED, 0.28),
                theme::TEXT,
            ),
            (true, false) => (theme::active_tokens().chrome_bg, theme::TEXT_MUTED),
        };
        let fill = if response.hovered() {
            fill.lerp_to_gamma(theme::accent(), 0.2)
        } else {
            fill
        };
        g.rect_filled(rect, 3.0, fill);
        g.rect_stroke(rect, 3.0, theme::BORDER_STROKE, StrokeKind::Inside);
        g.text(
            rect.center_bottom() - vec2(0.0, 5.0),
            Align2::CENTER_BOTTOM,
            key_scale::NAMES[pc],
            FontId::proportional(10.5),
            ink,
        );
        if response.clicked() {
            pressed = Some(pc);
        }
    };
    for (i, pc) in [0, 2, 4, 5, 7, 9, 11].into_iter().enumerate() {
        let left = inner.left() + w * i as f32;
        key(
            pc,
            Rect::from_min_size(pos2(left + 1.0, inner.top()), vec2(w - 2.0, inner.height())),
            false,
        );
    }
    for (pc, boundary) in [(1, 1.0), (3, 2.0), (6, 4.0), (8, 5.0), (10, 6.0)] {
        let left = inner.left() + w * (boundary - 0.3);
        key(
            pc,
            Rect::from_min_size(
                pos2(left, inner.top()),
                vec2(w * 0.60, inner.height() * 0.62),
            ),
            true,
        );
    }
    if let Some(pc) = pressed {
        let notes = mask ^ (1 << pc);
        // An empty scale would leave nothing to sing to.
        let notes = if notes == 0 {
            key_scale::ALL_NOTES
        } else {
            notes
        };
        edits.push(Edit {
            param: 2,
            value: f32::from(notes),
            ended: true,
        });
        edits.push(Edit {
            param: 1,
            value: key_scale::SCALE_CUSTOM as f32,
            ended: true,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_test::Harness;

    fn rack() -> (Insert, Track) {
        let mut p = crate::model::Project::empty();
        let mut ins = Insert::new(FxKind::Plumbline);
        ins.params[0] = 10.0; // A
        ins.params[1] = 2.0; // minor
        p.tracks[0].inserts = vec![ins];
        (ins, p.tracks.remove(0))
    }

    #[test]
    fn the_face_draws_through_a_full_sweep_and_silence() {
        let (ins, track) = rack();
        let mut h = Harness::new(1000.0, 700.0);
        let id = Id::unique("plumbline_test");
        for k in 0..300 {
            let t = k as f32 / 20.0;
            let pitch = if k < 270 {
                [57.0 + 0.6 * t.sin(), 57.0 + 0.1 * t.sin(), 57.0]
            } else {
                [f32::NAN; 3]
            };
            h.frame(vec![], |ui| {
                let mut edits = Vec::new();
                ui.set_width(872.0);
                let history = history(ui.ctx(), id, pitch);
                face(ui, &ins, &track, 0, 0.0, &history, &mut edits);
                assert!(edits.is_empty(), "looking changes nothing");
            });
        }
    }

    #[test]
    fn white_and_black_keys_toggle_only_their_note_and_make_the_scale_custom() {
        let (ins, _) = rack();
        let mut h = Harness::new(440.0, 140.0);
        let mut ids = [Id::NULL; 2];
        let mut params = ins.params;
        h.settle(|ui| {
            ids = [4usize, 1].map(|pc| ui.make_persistent_id(("plumbline_key", pc)));
            keyboard(ui, &params, &mut Vec::new());
        });
        let mut mask = key_scale::mask(10, 2, 0, 0, false);
        for (pc, id) in [4, 1, 1].into_iter().zip([ids[0], ids[1], ids[1]]) {
            let key = h.ctx.read_response(id).unwrap().rect;
            let pos = if pc == 1 {
                // This part of C-sharp is above the adjacent white key.
                key.center() + vec2(4.0, 0.0)
            } else {
                key.center()
            };
            h.click(pos, |ui| {
                let mut edits = Vec::new();
                keyboard(ui, &params, &mut edits);
                for edit in edits {
                    params[edit.param] = edit.value;
                }
            });
            mask ^= 1 << pc;
            assert_eq!(params[2], f32::from(mask));
            assert_eq!(params[1], key_scale::SCALE_CUSTOM as f32);
        }
    }

    #[test]
    fn native_knob_edits_retune_speed_and_double_click_resets_it() {
        let (ins, track) = rack();
        let mut h = Harness::new(320.0, 180.0);
        let mut params = ins.params;
        let mut id = Id::NULL;
        h.settle(|ui| {
            id = ui.make_persistent_id(("plumbline_control", 3usize));
            Controls {
                params,
                track: &track,
                slot: 0,
                beat: 0.0,
            }
            .control(ui, 94.0, GROUPS[0].1[2], &mut Vec::new());
        });
        let center = h.ctx.read_response(id).unwrap().rect.center();
        let retune = |ui: &mut Ui, params: &mut [f32; MAX_FX_PARAMS]| {
            let mut edits = Vec::new();
            Controls {
                params: *params,
                track: &track,
                slot: 0,
                beat: 0.0,
            }
            .control(ui, 94.0, GROUPS[0].1[2], &mut edits);
            for edit in edits {
                assert_eq!(edit.param, 3);
                params[edit.param] = edit.value;
            }
        };
        h.drag(
            &[center, center - vec2(0.0, 30.0)],
            egui::PointerButton::Primary,
            |ui| retune(ui, &mut params),
        );
        assert!(params[3] > ins.params[3]);
        h.time_passes(0.5);
        h.click(center, |ui| retune(ui, &mut params));
        h.click(center, |ui| retune(ui, &mut params));
        assert_eq!(params[3], ins.params[3]);
    }
}
