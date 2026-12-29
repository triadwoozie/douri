//! The Audio FX plug-in picker (Logic: the insert slot's plug-in menu): a search field, the
//! categories as submenus, and a flat result list while a search is typed.
//!
//! The categories are Logic's, in its order, so the menu reads the same as a Logic channel
//! strip's. Categories with no effect yet are shown disabled rather than hidden, which keeps
//! the list stable as effects are added. Installed third-party plug-ins follow in a submenu
//! for each format, from the catalog in `crate::hosted_plugins`.
use crate::hosted_plugins::{Format, PluginInfo, Scan};
use crate::i18n::tr;
use crate::theme;
use egui::Ui;
use prowave_engine::FxKind;

/// Logic's Audio FX categories, in the order of its menu.
pub const CATEGORIES: [&str; 14] = [
    "Amps and Pedals",
    "Delay",
    "Distortion",
    "Dynamics",
    "EQ",
    "Filter",
    "Imaging",
    "Metering",
    "Modulation",
    "Multi Effects",
    "Pitch",
    "Reverb",
    "Specialized",
    "Utility",
];

/// What the user chose in the picker.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Pick {
    Effect(FxKind),
    /// An installed third-party audio effect.
    Hosted(crate::hosted_plugins::PluginInfo),
}

/// The formats of hosted plug-ins, in the order of the picker's submenus (Logic has one,
/// "Audio Units").
const FORMATS: [Format; 5] = [
    Format::AudioUnit,
    Format::Clap,
    Format::Vst3,
    Format::Lv2,
    Format::Ladspa,
];

/// The category Logic files `kind` under.
pub fn category(kind: FxKind) -> &'static str {
    match kind {
        FxKind::Amp | FxKind::GuitarBoard => "Amps and Pedals",
        FxKind::Delay | FxKind::LemonDelay => "Delay",
        FxKind::Overdrive | FxKind::LemonDist | FxKind::Decimator | FxKind::LoFi => "Distortion",
        FxKind::Compressor
        | FxKind::MultiComp
        | FxKind::Gate
        | FxKind::Limiter
        | FxKind::LemonLimiter
        | FxKind::LemonClip
        | FxKind::LemonTransient
        | FxKind::FetComp
        | FxKind::VortexPulse
        | FxKind::MasteringAssistant => "Dynamics",
        FxKind::ChannelEq | FxKind::MultiEq | FxKind::PultEq | FxKind::KestrelEq => "EQ",
        FxKind::Filter => "Filter",
        FxKind::Chorus | FxKind::Phaser | FxKind::FreqShifter => "Modulation",
        FxKind::AutoPan => "Imaging",
        FxKind::PitchCorrection | FxKind::Plumbline => "Pitch",
        FxKind::Reverb | FxKind::LemonReverb | FxKind::MarbbleReverb => "Reverb",
        FxKind::Plugin => "Specialized",
        FxKind::MarbbleChannelEq | FxKind::MarbbleLinearPhaseEq => "EQ",
        FxKind::MarbbleCompressor
        | FxKind::MarbbleLimiter
        | FxKind::MarbbleGate
        | FxKind::MarbbleDeEsser => "Dynamics",
        FxKind::MarbbleDelay => "Delay",
        FxKind::MarbbleChorus
        | FxKind::MarbbleFlanger
        | FxKind::MarbblePhaser
        | FxKind::MarbbleTremolo => "Modulation",
        FxKind::MarbbleOverdrive | FxKind::MarbbleDistortion => "Distortion",
        FxKind::MarbbleGain => "Utility",
        FxKind::MarbbleTuner | FxKind::MarbbleLoudness => "Metering",
    }
}

/// Whether `kind` matches a search. Every space-separated word has to appear in the effect's
/// name, its shown name or its category, so "comp marb" finds the Marbble Compressor and
/// "time delay" finds the delays. Case and surrounding spaces are ignored; an empty search
/// matches everything.
pub fn matches(kind: FxKind, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let haystack = format!(
        "{} {} {}",
        kind.name(),
        crate::fx_ui::effect_name(kind),
        category(kind)
    )
    .to_lowercase();
    query.split_whitespace().all(|word| haystack.contains(word))
}

/// The tallest a list in a menu may be: about as tall as the main menu (the categories), and
/// never more than three quarters of the window. A submenu with hundreds of plug-ins (one
/// vendor's whole bundle) scrolls instead of running off the screen, and a small window gets a
/// short list rather than a cut-off one.
const LIST_HEIGHT: f32 = 360.0;

fn list_height(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().height() * 0.75).clamp(120.0, LIST_HEIGHT)
}

/// The look of the picker's menus: egui's menu style, but with no space above the first row and
/// below the last. A submenu opens with its top at the top of the row that opened it, so with
/// the usual 6-point margin its first row sat 7 points lower than the name it belongs to.
pub fn popup_style(style: &mut egui::Style) {
    egui::containers::menu::menu_style(style);
    style.visuals.window_fill = theme::active_tokens().well_bg;
    style.visuals.panel_fill = theme::active_tokens().well_bg;
    style.visuals.window_stroke = theme::BORDER_STROKE;
    style.visuals.window_corner_radius = egui::CornerRadius::same(6);
    style.visuals.selection.bg_fill = theme::selection();
    style.visuals.widgets.hovered.bg_fill = theme::preset().hover();
    style.visuals.widgets.active.bg_fill = theme::accent();
    style.spacing.menu_margin = egui::Margin::same(4);
    style.spacing.item_spacing = egui::vec2(0.0, 1.0);
    // Overlap submenu by 2px so diagonal pointer movement never hits a dead gap.
    style.spacing.menu_spacing = -2.0;
    style.spacing.interact_size.y = 24.0;
}

/// The popup of a slot's plug-in menu: it closes when the user clicks outside it or chooses
/// something (the caller closes it then), not when the user clicks inside, which used to close
/// it as soon as the search field was clicked.
pub fn popup(slot: &egui::Response) -> egui::Popup<'_> {
    egui::Popup::menu(slot)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .style(popup_style)
}

/// Runs `add_rows` inside a vertical scroll area as tall as the window allows. The area
/// shrinks to its content, so a short list is as tall as its rows.
fn scrolled<R>(ui: &mut Ui, add_rows: impl FnOnce(&mut Ui) -> R) -> R {
    let height = list_height(ui);
    egui::ScrollArea::vertical()
        .max_height(height)
        .auto_shrink([true, true])
        .show(ui, add_rows)
        .inner
}

/// Keyboard state of one picker popup, kept in egui's temporary data so it lives only as
/// long as the popup does.
#[derive(Clone, Copy, Default)]
struct PickerNav {
    last_frame: Option<u64>,
    highlight: usize,
}

/// Draws the picker into `ui` and returns the choice, if the user made one. `search` is kept
/// by the caller so the field survives the frames the menu is open.
pub fn show(ui: &mut Ui, search: &mut String, master: bool) -> Option<Pick> {
    // The first time a picker opens, the installed plug-ins are listed in the background.
    crate::hosted_plugins::scan(false);
    let catalog = crate::hosted_plugins::catalog_effects();
    ui.set_min_width(196.0);
    ui.set_max_width(210.0);

    // Focus the Search box once, on the frame the popup opens: asking every frame would
    // take focus back from the list whenever the user clicks a row or presses Escape.
    let frame = ui.ctx().cumulative_frame_nr();
    let nav_id = ui.scope_id().with("picker_nav");
    let mut nav: PickerNav = ui.data(|d| d.get_temp(nav_id).unwrap_or_default());
    let opening = nav.last_frame != Some(frame.saturating_sub(1)) && nav.last_frame != Some(frame);
    if opening {
        nav.highlight = 0;
    }
    nav.last_frame = Some(frame);

    // Take the navigation keys before the text field sees them: a single-line TextEdit
    // consumes Enter as its return key and uses Up/Down to move the caret.
    let search_id = ui.scope_id().with("picker_search");
    let focused = ui.memory(|m| m.has_focus(search_id));
    let (down, up, enter, escape) = if focused {
        ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        })
    } else {
        (false, false, false, false)
    };
    if escape {
        ui.memory_mut(|m| m.surrender_focus(search_id));
        ui.close();
        ui.data_mut(|d| d.insert_temp(nav_id, nav));
        return None;
    }
    let search_resp = ui.add_sized(
        egui::vec2(ui.available_width(), 26.0),
        egui::TextEdit::singleline(search)
            .id(search_id)
            .hint_text(tr("Search"))
            .align(egui::Align2::LEFT_CENTER)
            .margin(egui::Margin::symmetric(8, 5))
            .desired_width(f32::INFINITY),
    );
    if opening {
        search_resp.request_focus();
    }
    if search_resp.changed() {
        nav.highlight = 0;
    }

    ui.add_space(3.0);
    let mut picked = None;
    let kinds = FxKind::ALL
        .into_iter()
        .filter(|&k| master || k != FxKind::MasteringAssistant);
    if search.trim().is_empty() {
        for name in CATEGORIES {
            let kinds: Vec<FxKind> = kinds
                .clone()
                .filter(|kind| category(*kind) == name)
                .collect();
            ui.add_enabled_ui(!kinds.is_empty(), |ui| {
                ui.menu_button(tr(name), |ui| {
                    scrolled(ui, |ui| {
                        for kind in kinds {
                            if ui.button(crate::fx_ui::effect_name(kind)).clicked() {
                                picked = Some(Pick::Effect(kind));
                            }
                        }
                    });
                });
            });
        }
        hosted_menus(ui, &catalog, &mut picked);
    } else {
        let hidden = crate::plugins::hidden();
        let ratings = crate::plugin_ratings::ratings();
        // Every match is listed, in a list that scrolls: a bundle of hundreds of plug-ins
        // must not hide the ones past the first few.
        let mut entries: Vec<(Pick, String, Option<String>)> = Vec::new();
        for kind in kinds {
            if !hidden.hides(&crate::plugins::builtin_fx_id(kind), "Dori") && matches(kind, search)
            {
                entries.push((
                    Pick::Effect(kind),
                    crate::fx_ui::effect_name(kind).to_string(),
                    None,
                ));
            }
        }
        for info in catalog.iter().filter(|info| {
            !hidden.hides(&info.id, &info.vendor)
                && crate::plugin_ratings::matches(
                    search,
                    &info.name,
                    &info.vendor,
                    ratings.of(&info.id, None),
                )
        }) {
            let rated = ratings.of(&info.id, None);
            let (shown_name, _) = crate::plugin_ratings::shown(&info.name, &info.vendor, rated);
            let label = format!("{shown_name} ({})", info.format.name());
            let why = rated.filter(|r| !r.why.is_empty()).map(|r| r.why.clone());
            entries.push((Pick::Hosted(info.clone()), label, why));
        }
        let count = entries.len();
        let delta = isize::from(down) - isize::from(up);
        nav.highlight = nav
            .highlight
            .saturating_add_signed(delta)
            .min(count.saturating_sub(1));
        let moved = delta != 0 || search_resp.changed();
        if enter {
            if let Some((pick, _, _)) = entries.get(nav.highlight.min(count.saturating_sub(1))) {
                picked = Some(pick.clone());
            }
        }
        let mut clicked_idx = None;
        scrolled(ui, |ui| {
            for (idx, (pick, label, tip)) in entries.iter().enumerate() {
                let resp = ui.add(egui::Button::selectable(idx == nav.highlight, label));
                let resp = match tip {
                    Some(why) => resp.on_hover_text(why),
                    None => resp,
                };
                if idx == nav.highlight && moved {
                    resp.scroll_to_me(None);
                }
                if resp.clicked() {
                    clicked_idx = Some(idx);
                }
            }
        });
        if let Some(idx) = clicked_idx {
            picked = entries.get(idx).map(|(pick, _, _)| pick.clone());
        }
        if count > 0 {
            ui.add_space(2.0);
            ui.weak(crate::i18n::trf("{} matches", &[&count]));
        } else {
            ui.weak(tr("No plug-ins match"));
        }
    }
    if picked.is_some() {
        ui.memory_mut(|m| m.surrender_focus(search_id));
    }
    ui.data_mut(|d| d.insert_temp(nav_id, nav));
    picked
}

/// The installed plug-ins below the categories: a submenu for each format, then one for each
/// manufacturer, as Logic's "Audio Units" submenu has.
fn hosted_menus(ui: &mut Ui, catalog: &[PluginInfo], picked: &mut Option<Pick>) {
    if matches!(crate::hosted_plugins::scan_status(), Scan::Running(..)) {
        ui.separator();
        ui.weak(tr("Scanning plug-ins…"));
    }
    if catalog.is_empty() {
        return;
    }
    ui.separator();
    let hidden = crate::plugins::hidden();
    let ratings = crate::plugin_ratings::ratings();
    for format in FORMATS {
        let of_format: Vec<&PluginInfo> = catalog
            .iter()
            .filter(|i| i.format == format && !hidden.hides(&i.id, &i.vendor))
            .collect();
        if of_format.is_empty() {
            continue;
        }
        ui.menu_button(format.name(), |ui| {
            // The catalog is sorted by manufacturer, so each one's plug-ins are together.
            scrolled(ui, |ui| {
                for group in of_format.chunk_by(|a, b| a.vendor.eq_ignore_ascii_case(&b.vendor)) {
                    let vendor = match group[0].vendor.as_str() {
                        "" => "—",
                        vendor => vendor,
                    };
                    ui.menu_button(vendor, |ui| {
                        // One manufacturer can have hundreds (a whole bundle): scroll them.
                        scrolled(ui, |ui| {
                            for info in group {
                                let rated = ratings.of(&info.id, None);
                                let (shown_name, _) =
                                    crate::plugin_ratings::shown(&info.name, &info.vendor, rated);
                                let mut resp = ui.button(&shown_name);
                                if let Some(r) = rated.filter(|r| !r.why.is_empty()) {
                                    resp = resp.on_hover_text(&r.why);
                                }
                                if resp.clicked() {
                                    *picked = Some(Pick::Hosted((*info).clone()));
                                }
                            }
                        });
                    });
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_is_in_a_category_of_the_menu() {
        for kind in FxKind::ALL {
            assert!(
                CATEGORIES.contains(&category(kind)),
                "{kind:?} is in {:?}, which the menu does not show",
                category(kind)
            );
        }
    }

    #[test]
    fn the_categories_follow_logics_menu() {
        assert_eq!(CATEGORIES[0], "Amps and Pedals");
        assert_eq!(CATEGORIES[1], "Delay");
        assert_eq!(CATEGORIES[4], "EQ");
        assert_eq!(CATEGORIES[11], "Reverb");
    }

    #[test]
    fn typing_a_search_lists_the_matching_effects() {
        use crate::ui_test::Harness;
        let mut h = Harness::new(400.0, 600.0);
        let mut search = String::new();
        let mut picked = None;
        let keep = |ui: &mut Ui, search: &mut String, picked: &mut Option<Pick>| {
            if let Some(found) = show(ui, search, false) {
                *picked = Some(found);
            }
        };
        h.frame(vec![], |ui| keep(ui, &mut search, &mut picked));
        // The search field is the first widget, at the top left.
        h.click(egui::pos2(80.0, 12.0), |ui| {
            keep(ui, &mut search, &mut picked)
        });
        h.frame(vec![egui::Event::Text("channel".to_string())], |ui| {
            keep(ui, &mut search, &mut picked)
        });
        assert_eq!(search, "channel", "the field keeps what was typed");
        assert_eq!(picked, None, "nothing is chosen yet");
        // The one result is the first row below the field; its exact band depends on the
        // text style, so try the few rows it can occupy.
        for y in [26.0, 30.0, 34.0, 38.0, 42.0, 46.0] {
            h.click(egui::pos2(80.0, y), |ui| keep(ui, &mut search, &mut picked));
            if picked.is_some() {
                break;
            }
        }
        assert_eq!(picked, Some(Pick::Effect(FxKind::ChannelEq)));
    }

    #[test]
    fn search_matches_a_name_ignoring_case_and_spaces() {
        assert!(matches(FxKind::ChannelEq, " channel "));
        assert!(matches(FxKind::ChannelEq, "EQ"));
        assert!(matches(FxKind::MultiComp, "band"));
        assert!(!matches(FxKind::Delay, "reverb"));
        assert!(matches(FxKind::Delay, ""), "an empty search shows all");
    }

    #[test]
    fn search_words_match_in_any_order_and_include_the_category() {
        // Both words, in either order, and from the name and the category.
        assert!(matches(FxKind::MarbbleCompressor, "marb comp"));
        assert!(matches(FxKind::MarbbleCompressor, "comp marb"));
        assert!(matches(FxKind::MarbbleDelay, "delay marb"));
        assert!(matches(FxKind::MarbbleReverb, "reverb marb"));
        assert!(!matches(FxKind::MarbbleCompressor, "marb reverb"));
    }

    #[test]
    fn a_long_list_scrolls_instead_of_running_off_the_screen() {
        use crate::ui_test::Harness;
        // A bundle with hundreds of plug-ins (issue #163) in a 768-point-tall window.
        let mut h = Harness::new(1366.0, 768.0);
        let mut height = 0.0;
        h.settle(|ui| {
            let before = ui.cursor().top();
            scrolled(ui, |ui| {
                for n in 0..500 {
                    let _ = ui.button(format!("Plug-in {n}"));
                }
            });
            height = ui.cursor().top() - before;
        });
        assert!(
            height <= 768.0 * 0.75 + 8.0,
            "500 rows take {height} points, more than the window allows"
        );
        assert!(
            height > 300.0,
            "the list is still tall enough to use ({height})"
        );
    }

    #[test]
    fn a_short_list_is_only_as_tall_as_its_rows() {
        use crate::ui_test::Harness;
        let mut h = Harness::new(1366.0, 768.0);
        let mut height = 0.0;
        h.settle(|ui| {
            let before = ui.cursor().top();
            scrolled(ui, |ui| {
                for n in 0..3 {
                    let _ = ui.button(format!("Plug-in {n}"));
                }
            });
            height = ui.cursor().top() - before;
        });
        assert!(height < 120.0, "three rows take {height} points");
    }

    #[test]
    #[allow(deprecated)]
    fn opening_the_picker_focuses_search_and_keys_navigate_results() {
        use crate::ui_test::Harness;
        let mut h = Harness::new(400.0, 600.0);
        let mut search = String::new();
        let mut picked = None;
        let mut shown = 0u32;
        let frame =
            |ui: &mut Ui, search: &mut String, picked: &mut Option<Pick>, shown: &mut u32| {
                let slot = ui.interact(
                    egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(120.0, 20.0)),
                    egui::Id::new("picker_slot"),
                    egui::Sense::click(),
                );
                popup(&slot).show(|ui| {
                    *shown += 1;
                    if let Some(found) = show(ui, search, false) {
                        *picked = Some(found);
                    }
                });
            };
        h.click(egui::pos2(60.0, 30.0), |ui| {
            frame(ui, &mut search, &mut picked, &mut shown)
        });
        h.settle(|ui| frame(ui, &mut search, &mut picked, &mut shown));
        assert!(shown > 0, "the picker opened");
        // The Search box took focus on the opening frame, so typing goes straight into it.
        h.frame(vec![egui::Event::Text("channel".into())], |ui| {
            frame(ui, &mut search, &mut picked, &mut shown)
        });
        assert_eq!(search, "channel");
        h.key(egui::Key::Enter, |ui| {
            frame(ui, &mut search, &mut picked, &mut shown)
        });
        assert_eq!(picked, Some(Pick::Effect(FxKind::ChannelEq)));

        // Escape closes the menu and gives up focus.
        let mut search = String::new();
        let mut picked = None;
        let mut shown = 0u32;
        let mut h = Harness::new(400.0, 600.0);
        h.click(egui::pos2(60.0, 30.0), |ui| {
            frame(ui, &mut search, &mut picked, &mut shown)
        });
        h.settle(|ui| frame(ui, &mut search, &mut picked, &mut shown));
        h.key(egui::Key::Escape, |ui| {
            frame(ui, &mut search, &mut picked, &mut shown)
        });
        shown = 0;
        h.settle(|ui| frame(ui, &mut search, &mut picked, &mut shown));
        assert_eq!(shown, 0, "Escape closed the picker");
    }

    #[test]
    fn audio_fx_insert_menu_screenshot() {
        let Some(dir) = std::env::var_os("PROWAVE_UI_PNG_DIR") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("shot_plugin_picker.png");
        let mut search = String::from("comp");
        crate::ui_test::render_png(
            420.0,
            520.0,
            1.0,
            theme::active_tokens().canvas_bg,
            |ui| {
                let slot = ui.interact(
                    egui::Rect::from_min_size(egui::pos2(16.0, 16.0), egui::vec2(120.0, 22.0)),
                    ui.make_persistent_id("picker_shot_slot"),
                    egui::Sense::click(),
                );
                popup(&slot).open(true).show(|ui| {
                    let _ = show(ui, &mut search, false);
                });
            },
            &out,
        )
        .unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 5_000);
    }

    #[test]
    #[allow(deprecated)]
    fn clicking_the_search_field_keeps_the_menu_open() {
        use crate::ui_test::Harness;
        let mut h = Harness::new(600.0, 600.0);
        let mut search = String::new();
        let mut shown = 0;
        let frame = |ui: &mut Ui, search: &mut String, shown: &mut u32| {
            let slot = ui.interact(
                egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(120.0, 20.0)),
                egui::Id::new("slot"),
                egui::Sense::click(),
            );
            popup(&slot).show(|ui| {
                *shown += 1;
                ui.add(egui::TextEdit::singleline(search).desired_width(f32::INFINITY));
            });
        };
        h.click(egui::pos2(60.0, 30.0), |ui| {
            frame(ui, &mut search, &mut shown)
        });
        h.settle(|ui| frame(ui, &mut search, &mut shown));
        assert!(shown > 0, "the click on the slot opens the menu");
        // The field is the first row of the menu, just under the slot.
        for y in [46.0, 52.0, 58.0] {
            h.click(egui::pos2(70.0, y), |ui| frame(ui, &mut search, &mut shown));
        }
        shown = 0;
        h.settle(|ui| frame(ui, &mut search, &mut shown));
        assert!(shown > 0, "clicking inside the menu left it open");
    }
}
