//! External control settings and the project's OSC Learn bindings.
use crate::control_surface::{fx_param_count, Target};
use crate::i18n::{tr, trf};
use crate::model::{AutoTarget, Project};
use crate::{controller_profiles as midi, osc, theme, UiState};
use egui::{ComboBox, DragValue, RichText, TextEdit, Ui};
use prowave_project::OscTarget;

#[derive(Default)]
pub(crate) struct View {
    osc: Option<osc::Config>,
    midi: Option<midi::Config>,
    learn_target: Option<OscTarget>,
    save_error: Option<String>,
}

pub(crate) fn show(ui: &mut Ui, project: &mut Project, state: &mut UiState) {
    let view = &mut state.surface_settings;
    let mut save = false;
    card(ui, tr("OSC"), |ui| {
        let draft = view
            .osc
            .get_or_insert_with(|| state.app_settings.osc.clone());
        ui.checkbox(&mut draft.enabled, tr("Enable OSC"));
        egui::Grid::new("osc_endpoints")
            .spacing([12.0, 5.0])
            .show(ui, |ui| {
                ui.label(tr("Listen host and port"));
                endpoint(ui, &mut draft.listen_host, &mut draft.listen_port, 1);
                ui.end_row();
                ui.label(tr("Feedback host and port"));
                endpoint(ui, &mut draft.send_host, &mut draft.send_port, 0)
                    .on_hover_text(tr("Set the feedback port to 0 to disable feedback."));
                ui.end_row();
            });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Apply")).clicked() {
                state.app_settings.osc = draft.clone();
                state.osc.retry();
                save = true;
            }
            match &state.osc.status {
                osc::Status::Off => status(ui, tr("Off"), theme::TEXT_MUTED),
                osc::Status::Starting => status(ui, tr("Connecting…"), theme::TEXT_MUTED),
                osc::Status::Listening(addr) => {
                    status(ui, trf("Listening on {}", &[addr]), theme::ACCENT_EMERALD)
                }
                osc::Status::Error(err) => {
                    status(ui, trf("OSC error: {}", &[err]), theme::ACCENT_CRIMSON)
                }
            }
        });
        ui.separator();
        learn(ui, project, &mut state.osc, &mut view.learn_target);
    });
    ui.add_space(8.0);
    card(ui, tr("MIDI Controllers"), |ui| {
        let draft = view
            .midi
            .get_or_insert_with(|| state.app_settings.controllers.clone());
        ui.checkbox(&mut draft.enabled, tr("Enable MIDI controller"));
        egui::Grid::new("midi_controller_settings")
            .spacing([12.0, 5.0])
            .show(ui, |ui| {
                ui.label(tr("Controller Profile"));
                ui.vertical(|ui| {
                    ui.label(draft.file.as_ref().map_or_else(
                        || tr("Eight-channel surface").to_owned(),
                        |f| f.display().to_string(),
                    ));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr("Choose Profile…")).clicked() {
                            if let Some(file) = rfd::FileDialog::new()
                                .add_filter(tr("Controller Profile"), &["json", "toml"])
                                .pick_file()
                            {
                                draft.file = Some(file);
                            }
                        }
                        if ui
                            .add_enabled(
                                draft.file.is_some(),
                                egui::Button::new(tr("Use Built-in Profile")),
                            )
                            .clicked()
                        {
                            draft.file = None;
                        }
                    });
                });
                ui.end_row();
                ui.label(tr("MIDI Input"));
                port(ui, "controller_in", &mut draft.input, crate::mtc_in::ports);
                ui.end_row();
                ui.label(tr("MIDI Output"));
                port(
                    ui,
                    "controller_out",
                    &mut draft.output,
                    crate::midi_out::ports,
                );
                ui.end_row();
            });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Apply")).clicked() {
                state.app_settings.controllers = draft.clone();
                state.controllers.retry();
                save = true;
            }
            match &state.controllers.status {
                midi::Status::Off => status(ui, tr("Off"), theme::TEXT_MUTED),
                midi::Status::Connecting => status(ui, tr("Connecting…"), theme::TEXT_MUTED),
                midi::Status::Connected => status(ui, tr("Connected"), theme::ACCENT_EMERALD),
                midi::Status::NoPorts => {
                    status(ui, tr("Select a controller port"), theme::ACCENT_AMBER)
                }
                midi::Status::Unavailable(port) => status(
                    ui,
                    trf("Controller port unavailable: {}", &[port]),
                    theme::ACCENT_AMBER,
                ),
                midi::Status::InvalidProfile(err) => status(
                    ui,
                    trf("Cannot load controller profile: {}", &[err]),
                    theme::ACCENT_CRIMSON,
                ),
            }
        });
        if let Some(name) = state.controllers.profile_name() {
            ui.label(trf(
                "{} · Bank starting at track {}",
                &[
                    &if state.app_settings.controllers.file.is_none() {
                        tr("Eight-channel surface")
                    } else {
                        name
                    },
                    &(state.controllers.bank_start() + 1),
                ],
            ));
        }
    });
    if save {
        view.save_error = state
            .app_settings
            .persist()
            .err()
            .map(|err| trf("Cannot save control settings: {}", &[&err]));
    }
    if let Some(err) = &view.save_error {
        status(ui, err, theme::ACCENT_CRIMSON);
    }
    ui.add_space(14.0);
}

fn card(ui: &mut Ui, title: &str, f: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(theme::active_tokens().well_bg)
        .stroke(theme::BORDER_STROKE)
        .inner_margin(10)
        .corner_radius(6)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).color(theme::TEXT).strong());
            ui.add_space(3.0);
            f(ui);
        });
}

fn status(ui: &mut Ui, text: impl Into<String>, color: egui::Color32) {
    ui.label(RichText::new(text.into()).color(color));
}

fn endpoint(ui: &mut Ui, host: &mut String, port: &mut u16, min_port: u16) -> egui::Response {
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(host)
                .char_limit(255)
                .desired_width(150.0),
        );
        ui.add(DragValue::new(port).range(min_port..=u16::MAX));
    })
    .response
}

fn port(ui: &mut Ui, name: &str, port: &mut Option<String>, ports: fn() -> Vec<String>) {
    ComboBox::from_id_salt(name)
        .width(200.0)
        .selected_text(port.as_deref().unwrap_or(tr("Off")))
        .show_ui(ui, |ui| {
            ui.selectable_value(port, None, tr("Off"));
            for name in ports() {
                ui.selectable_value(port, Some(name.clone()), name);
            }
        });
}

fn target_track(target: OscTarget) -> usize {
    match target {
        OscTarget::Macro { track, .. } | OscTarget::Fx { track, .. } => track,
    }
}

fn target_name(project: &Project, target: OscTarget) -> String {
    match target {
        OscTarget::Macro { knob, .. } => trf("Macro {}", &[&(u16::from(knob) + 1)]),
        OscTarget::Fx { track, slot, param } => project.tracks.get(track).map_or_else(
            || tr("None").to_owned(),
            |t| crate::automation::lane_label(t, AutoTarget::Fx { slot, param }),
        ),
    }
}

fn learn(ui: &mut Ui, project: &mut Project, osc: &mut osc::State, target: &mut Option<OscTarget>) {
    ui.label(RichText::new(tr("OSC Learn")).color(theme::TEXT).strong());
    let mut track = target.map_or(project.selected_track, target_track);
    if track >= project.tracks.len() {
        track = project.selected_track;
    }
    ui.horizontal_wrapped(|ui| {
        ComboBox::from_id_salt("osc_track")
            .width(130.0)
            .selected_text(
                project
                    .tracks
                    .get(track)
                    .map_or(tr("None"), |t| t.name.as_str()),
            )
            .show_ui(ui, |ui| {
                for (i, t) in project.tracks.iter().enumerate() {
                    ui.selectable_value(&mut track, i, format!("{}  {}", i + 1, t.name));
                }
            });
        let default = OscTarget::Macro { track, knob: 0 };
        if target.is_none_or(|item| target_track(item) != track) {
            *target = Some(default);
        }
        let mut choice = target.unwrap_or(default);
        ComboBox::from_id_salt("osc_target")
            .width(150.0)
            .selected_text(target_name(project, choice))
            .show_ui(ui, |ui| {
                for knob in 0..8 {
                    let item = OscTarget::Macro { track, knob };
                    ui.selectable_value(&mut choice, item, target_name(project, item));
                }
                if let Some(t) = project.tracks.get(track) {
                    for slot in 0..t.inserts.len().min(prowave_engine::MAX_INSERTS) {
                        for param in 0..fx_param_count(t, slot) {
                            let item = OscTarget::Fx {
                                track,
                                slot: slot as u8,
                                param: param as u8,
                            };
                            ui.selectable_value(&mut choice, item, target_name(project, item));
                        }
                    }
                }
            });
        *target = Some(choice);
        let usable = matches!(osc.status, osc::Status::Listening(_))
            && Target::from(choice).value(project).is_some();
        if osc.learn.is_some() {
            if ui.button(tr("Cancel")).clicked() {
                osc.learn = None;
            }
        } else if ui
            .add_enabled(usable, egui::Button::new(tr("Learn")))
            .clicked()
        {
            osc.learn = Some(choice);
            osc.learn_notice = None;
        }
    });
    if osc.learn.is_some() {
        status(
            ui,
            tr("Move an OSC control to learn its address."),
            theme::accent(),
        );
    }
    if let Some(notice) = osc.learn_notice {
        status(ui, notice, theme::ACCENT_AMBER);
    }
    let mut remove = None;
    for (address, &binding) in &project.osc_bindings {
        ui.push_id(address, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button(tr("Remove")).clicked() {
                    remove = Some(address.clone());
                }
                ui.monospace(address);
                let track = target_track(binding);
                ui.label(format!(
                    "{} · {}",
                    track.saturating_add(1),
                    target_name(project, binding)
                ));
            });
        });
    }
    if let Some(address) = remove {
        project.osc_bindings.remove(&address);
    }
}
