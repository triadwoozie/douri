use crate::i18n::{tr, trf};
use crate::musical_typing::MusicalTyping;
use crate::recorder::LiveNote;
use crate::{midi_in::MidiIn, studio_ui, theme};
use prowave_engine::{
    studio_instrument::{Kind, Player},
    Command, Engine, SfPlayer, PITCH_BEND_CONTROL,
};
use prowave_project::StudioInstrumentDoc;
use std::{collections::BTreeMap, time::Duration};

const KIND: Kind = Kind::Alchemist;
pub(crate) const NAME: &str = "Philosopher's Stone";

struct Standalone {
    editor: studio_ui::Editor,
    sound: StudioInstrumentDoc,
    applied: BTreeMap<u32, f32>,
    engine: Option<Engine>,
    audio_error: Option<String>,
    typing: MusicalTyping,
    midi: MidiIn,
    release_pending: bool,
}

impl Standalone {
    fn new() -> Self {
        let mut app = Self {
            editor: studio_ui::Editor::default(),
            sound: StudioInstrumentDoc {
                id: KIND.id().to_owned(),
                ..Default::default()
            },
            applied: BTreeMap::new(),
            engine: None,
            audio_error: None,
            typing: MusicalTyping::new(),
            midi: MidiIn::new(None),
            release_pending: false,
        };
        app.start_output();
        app
    }

    fn start_output(&mut self) {
        match Engine::start() {
            Ok(mut engine) => {
                let rate = engine.sample_rate();
                let player = Player::modeled(KIND, rate, &self.sound.params);
                if engine.send(Command::SetTrackSoundFont {
                    track: 0,
                    player: Some(Box::new(SfPlayer::studio(player, rate))),
                }) {
                    self.engine = Some(engine);
                    self.applied.clone_from(&self.sound.params);
                    self.release_pending = false;
                    self.audio_error = None;
                } else {
                    self.audio_error = Some(tr("Audio command queue is full").to_owned());
                }
            }
            Err(e) => self.audio_error = Some(trf("Cannot start audio: {}", &[&e])),
        }
    }

    fn send_input(&mut self) {
        let mut input = self.typing.take();
        self.midi.poll(&mut input);
        let Some(engine) = &mut self.engine else {
            return;
        };
        if self.release_pending {
            self.release_pending = !engine.send(Command::AllNotesOff { track: 0 });
            if self.release_pending {
                return;
            }
        }
        for note in input {
            let control = |number, value| Command::LiveControl {
                track: 0,
                number,
                value,
            };
            let command = match note {
                LiveNote::On { pitch, vel } => Command::NoteOn {
                    track: 0,
                    pitch,
                    vel,
                },
                LiveNote::Off { pitch } => Command::NoteOffTrack { track: 0, pitch },
                LiveNote::Bend { val } => control(PITCH_BEND_CONTROL, val),
                LiveNote::Sustain { val } => control(64, u16::from(val)),
                LiveNote::Modulation { val } => control(1, u16::from(val)),
                LiveNote::Pressure { val } => {
                    control(crate::model::CHANNEL_PRESSURE, u16::from(val))
                }
                LiveNote::Slide { val } => control(74, u16::from(val)),
                LiveNote::Channel { .. } | LiveNote::Zone { .. } => continue,
            };
            if !engine.send(command) {
                self.release_pending = true;
                break;
            }
        }
        if self.applied != self.sound.params {
            for p in KIND
                .parameters()
                .iter()
                .filter(|p| KIND.live_parameter(p.id))
            {
                let new = self.sound.params.get(&p.id).copied().unwrap_or(p.default);
                let old = self.applied.get(&p.id).copied().unwrap_or(p.default);
                if new != old
                    && engine.send(Command::SetStudioParameter {
                        track: 0,
                        id: p.id,
                        value: new,
                    })
                {
                    self.applied.insert(p.id, new);
                }
            }
            self.applied.retain(|id, &mut value| {
                self.sound.params.contains_key(id)
                    || KIND.parameter(*id).is_some_and(|p| p.default != value)
            });
        }
    }
}

impl eframe::App for Standalone {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.typing.read_keys(&ctx);
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading(tr(NAME));
                ui.toggle_value(&mut self.typing.open, tr("Musical Typing"));
                if ui.button(tr("Reset")).clicked() {
                    self.sound.params.clear();
                }
            });
            if let Some(error) = &self.audio_error {
                ui.label(egui::RichText::new(error).color(theme::ACCENT_AMBER));
                if ui.button(tr("Retry Audio")).clicked() {
                    self.start_output();
                }
            }
            egui::ScrollArea::both().show(ui, |ui| {
                studio_ui::alchemist(ui, &mut self.editor, &mut self.sound);
            });
        });
        crate::musical_typing::show(&ctx, &mut self.typing, Some(tr(NAME)));
        self.send_input();
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

pub(crate) fn run() -> eframe::Result {
    crate::init_logging();
    crate::i18n::init();
    eframe::run_native(
        tr(NAME),
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([740.0, 630.0])
                .with_min_inner_size([310.0, 240.0]),
            renderer: eframe::Renderer::Glow,
            ..Default::default()
        },
        Box::new(|cc| {
            let mut fonts = egui::FontDefinitions::default();
            crate::icons::install_fonts(&mut fonts);
            cc.egui_ctx.set_fonts(fonts);
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(Standalone::new()))
        }),
    )
}
