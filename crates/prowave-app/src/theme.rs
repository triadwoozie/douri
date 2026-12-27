//! Dōri's Obsidian palette.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{OnceLock, RwLock};

use egui::{Color32, CornerRadius, Stroke};

// Primary neutral graphite/charcoal surfaces
pub const CHROME_BG: Color32 = Color32::from_rgb(0x18, 0x18, 0x1a); // #18181A window chrome & top bar
pub const CANVAS_BG: Color32 = Color32::from_rgb(0x14, 0x15, 0x18); // #141518 deep recessed arrangement & mixer canvas well
pub const CARD_BG: Color32 = Color32::from_rgb(0x26, 0x26, 0x2a); // #26262A cards, track headers, browser rows
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x30, 0x30, 0x35); // #303035 hover state
pub const BORDER: Color32 = Color32::from_rgb(0x34, 0x34, 0x39); // #343439 subtle 1px dividers
pub const GRID_LINE: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2e); // #2A2A2E beat/bar grid lines
pub const BORDER_STROKE: Stroke = Stroke {
    width: 1.0,
    color: BORDER,
};

// Aliases for DAW panels
pub const BG: Color32 = CHROME_BG;
pub const PANEL: Color32 = CARD_BG;
pub const GRID_BG: Color32 = CANVAS_BG;
// Top chrome surfaces & dividers
pub const MENU_BAR_BG: Color32 = Color32::from_rgb(0x22, 0x22, 0x25); // #222225 menu bar
pub const CONTROL_BAR_BG: Color32 = Color32::from_rgb(0x18, 0x18, 0x1a); // #18181A control bar well
pub const SUB_TOOLBAR_BG: Color32 = Color32::from_rgb(0x22, 0x22, 0x25); // #222225 sub-toolbar
pub const TOP_DIVIDER: Color32 = Color32::from_rgb(0x11, 0x11, 0x13); // 1px #111113 dividers

pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe6, 0xeb);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x8e, 0x8e, 0x93);

// Functional studio accents.
//
// The active/selection accent follows the chosen preset (see [`Preset`]): Dōri's signature
// crimson by default, or the Cobalt Dark blue. Every control that shows "on", "selected" or
// "active" draws from these four tokens, so a preset switch moves all of them together.
// Solo, mute, record arm and the level meters keep their own semantic colours.
pub const ACCENT_ACTIVE: Color32 = Color32::from_rgb(0xbe, 0x35, 0x48); // #BE3548 active fill
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xd4, 0x46, 0x5a); // #D4465A hover
pub const ACCENT_PRESSED: Color32 = Color32::from_rgb(0x9e, 0x28, 0x38); // #9E2838 pressed
pub const ACCENT_HIGHLIGHT: Color32 = Color32::from_rgb(0xe0, 0x5a, 0x6d); // #E05A6D active border / focus
pub const ACCENT_TINT: Color32 = Color32::from_rgb(0x4a, 0x19, 0x22); // #4A1922 translucent fill on dark wells
pub const ACCENT_EMERALD: Color32 = Color32::from_rgb(0x30, 0xd1, 0x58); // #30D158 play & audio level meters
/// Mute has its own semantic colour (a cool slate blue) so it stays distinct from Solo's amber
/// and Record Arm's red whatever the preset.
pub const MUTE_ON: Color32 = Color32::from_rgb(0x3a, 0x7b, 0xd5); // #3A7BD5 mute engaged
pub const ACCENT_CRIMSON: Color32 = Color32::from_rgb(0xff, 0x45, 0x3a); // #FF453A record active
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(0xff, 0xd6, 0x0a); // #FFD60A cycle loop
pub const ACCENT_VIOLET: Color32 = Color32::from_rgb(0x8b, 0x5c, 0xf6); // #8B5CF6 synth tags / signature
pub const ACCENT_CYAN: Color32 = Color32::from_rgb(0x06, 0xb6, 0xd4); // #06B6D4 bass tags
/// Alloy Sync's protocol status accent colors.
pub const ALLOY_BLUE: Color32 = Color32::from_rgb(0x12, 0x69, 0xcc);
pub const ALLOY_CYAN: Color32 = Color32::from_rgb(0x51, 0xee, 0xfc);
pub const MIDI_OUT_ARROW: Color32 = Color32::from_rgb(0xe8, 0xb4, 0x5a); // #E8B45A MIDI out direction indicator
pub const MIDI_IN_ARROW: Color32 = Color32::from_rgb(0x6f, 0xb2, 0xff); // #6FB2FF MIDI in direction indicator

// Muted studio track colors
pub const TRACK_TEAL: Color32 = Color32::from_rgb(0x2a, 0x9d, 0x8f);
pub const TRACK_COBALT: Color32 = Color32::from_rgb(0x26, 0x46, 0x53);
pub const TRACK_INDIGO: Color32 = Color32::from_rgb(0x43, 0x61, 0xee);
pub const TRACK_VIOLET: Color32 = Color32::from_rgb(0x72, 0x09, 0xb7);
pub const TRACK_ROSE: Color32 = Color32::from_rgb(0xe6, 0x39, 0x46);
pub const TRACK_SAGE: Color32 = Color32::from_rgb(0x58, 0x81, 0x57);
pub const REGION: Color32 = Color32::from_rgb(0x1f, 0x1e, 0x1c);
pub const REGION_AUDIO: Color32 = Color32::from_rgb(0xa8, 0xa2, 0x95);

/// A studio theme preset. `Dori` (crimson) is the default; `CobaltDark` restores the earlier
/// blue accent over the same graphite surfaces; `WarmAnalog` pairs dark espresso surfaces with
/// brushed brass/amber accents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Preset {
    #[default]
    Dori,
    CobaltDark,
    WarmAnalog,
    MidnightSlate,
    ForestMoss,
    PlumDusk,
}

impl Preset {
    pub const ALL: [Preset; 6] = [
        Self::Dori,
        Self::CobaltDark,
        Self::WarmAnalog,
        Self::MidnightSlate,
        Self::ForestMoss,
        Self::PlumDusk,
    ];

    /// The name shown in Project Settings > Appearance.
    pub fn label(self) -> &'static str {
        match self {
            Self::Dori => "Dōri (Crimson)",
            Self::CobaltDark => "Cobalt Dark (Blue)",
            Self::WarmAnalog => "Warm Analog",
            Self::MidnightSlate => "Midnight Slate",
            Self::ForestMoss => "Forest Moss",
            Self::PlumDusk => "Plum Dusk",
        }
    }

    /// Surface and accent colour tokens for this built-in preset.
    pub fn tokens(self) -> ThemeTokens {
        match self {
            Self::Dori => ThemeTokens {
                canvas_bg: CANVAS_BG,
                panel_fill: Color32::from_rgb(28, 28, 30),
                chrome_bg: CHROME_BG,
                well_bg: CARD_BG,
                accent_active: ACCENT_ACTIVE,
                accent_hover: ACCENT_HOVER,
                accent_pressed: ACCENT_PRESSED,
                accent_highlight: ACCENT_HIGHLIGHT,
                accent_tint: ACCENT_TINT,
                text_primary: TEXT,
                text_muted: TEXT_MUTED,
            },
            Self::CobaltDark => ThemeTokens {
                canvas_bg: CANVAS_BG,
                panel_fill: Color32::from_rgb(28, 28, 30),
                chrome_bg: CHROME_BG,
                well_bg: CARD_BG,
                accent_active: Color32::from_rgb(0x3a, 0x7b, 0xd5),
                accent_hover: Color32::from_rgb(0x4a, 0x8b, 0xe5),
                accent_pressed: Color32::from_rgb(0x2c, 0x5e, 0xa8),
                accent_highlight: Color32::from_rgb(0x5b, 0x9c, 0xd6),
                accent_tint: Color32::from_rgb(0x1c, 0x30, 0x50),
                text_primary: TEXT,
                text_muted: TEXT_MUTED,
            },
            Self::WarmAnalog => ThemeTokens {
                canvas_bg: Color32::from_rgb(0x15, 0x12, 0x10),
                panel_fill: Color32::from_rgb(0x20, 0x1b, 0x17),
                chrome_bg: Color32::from_rgb(0x1a, 0x16, 0x13),
                well_bg: Color32::from_rgb(0x2b, 0x24, 0x1e),
                accent_active: Color32::from_rgb(0xc8, 0x8a, 0x36),
                accent_hover: Color32::from_rgb(0xdc, 0x9d, 0x46),
                accent_pressed: Color32::from_rgb(0xa4, 0x6f, 0x26),
                accent_highlight: Color32::from_rgb(0xe6, 0xb0, 0x5c),
                accent_tint: Color32::from_rgb(0x3d, 0x2b, 0x14),
                text_primary: Color32::from_rgb(0xef, 0xe8, 0xdc),
                text_muted: Color32::from_rgb(0xa2, 0x96, 0x88),
            },
            Self::MidnightSlate => ThemeTokens {
                canvas_bg: Color32::from_rgb(0x0e, 0x13, 0x20),
                panel_fill: Color32::from_rgb(0x18, 0x20, 0x32),
                chrome_bg: Color32::from_rgb(0x13, 0x19, 0x28),
                well_bg: Color32::from_rgb(0x21, 0x2b, 0x42),
                accent_active: Color32::from_rgb(0x38, 0x98, 0xc8),
                accent_hover: Color32::from_rgb(0x4e, 0xad, 0xdc),
                accent_pressed: Color32::from_rgb(0x2a, 0x77, 0xa0),
                accent_highlight: Color32::from_rgb(0x6c, 0xc4, 0xf0),
                accent_tint: Color32::from_rgb(0x16, 0x2c, 0x44),
                text_primary: Color32::from_rgb(0xe6, 0xed, 0xf5),
                text_muted: Color32::from_rgb(0x8e, 0x9d, 0xb5),
            },
            Self::ForestMoss => ThemeTokens {
                canvas_bg: Color32::from_rgb(0x0e, 0x16, 0x12),
                panel_fill: Color32::from_rgb(0x17, 0x24, 0x1d),
                chrome_bg: Color32::from_rgb(0x12, 0x1c, 0x17),
                well_bg: Color32::from_rgb(0x20, 0x30, 0x27),
                accent_active: Color32::from_rgb(0x3a, 0x9e, 0x6c),
                accent_hover: Color32::from_rgb(0x4c, 0xb6, 0x80),
                accent_pressed: Color32::from_rgb(0x2c, 0x7d, 0x54),
                accent_highlight: Color32::from_rgb(0x6a, 0xcf, 0x9b),
                accent_tint: Color32::from_rgb(0x16, 0x35, 0x25),
                text_primary: Color32::from_rgb(0xe4, 0xf0, 0xe8),
                text_muted: Color32::from_rgb(0x8d, 0xa3, 0x95),
            },
            Self::PlumDusk => ThemeTokens {
                canvas_bg: Color32::from_rgb(0x16, 0x10, 0x1b),
                panel_fill: Color32::from_rgb(0x22, 0x19, 0x2a),
                chrome_bg: Color32::from_rgb(0x1c, 0x14, 0x23),
                well_bg: Color32::from_rgb(0x2e, 0x23, 0x38),
                accent_active: Color32::from_rgb(0x9b, 0x59, 0xb6),
                accent_hover: Color32::from_rgb(0xb0, 0x6e, 0xcc),
                accent_pressed: Color32::from_rgb(0x7c, 0x44, 0x93),
                accent_highlight: Color32::from_rgb(0xc6, 0x8b, 0xe0),
                accent_tint: Color32::from_rgb(0x34, 0x1f, 0x42),
                text_primary: Color32::from_rgb(0xef, 0xe6, 0xf4),
                text_muted: Color32::from_rgb(0xa4, 0x93, 0xb0),
            },
        }
    }

    /// Active fill: the colour of a pressed/selected pill, tab or key.
    pub fn active(self) -> Color32 {
        self.tokens().accent_active
    }

    /// Hover state of an active-coloured control.
    pub fn hover(self) -> Color32 {
        self.tokens().accent_hover
    }

    /// Pressed state, a shade under the active fill.
    pub fn pressed(self) -> Color32 {
        self.tokens().accent_pressed
    }

    /// Active borders, focus rings and selected outlines.
    pub fn highlight(self) -> Color32 {
        self.tokens().accent_highlight
    }

    /// The deeper fill used for selection backgrounds and slider trailing fills.
    pub fn selection(self) -> Color32 {
        match self {
            Self::Dori => Color32::from_rgb(0xc8, 0x3e, 0x51),
            Self::CobaltDark => Color32::from_rgb(0x12, 0x69, 0xcc),
            Self::WarmAnalog => Color32::from_rgb(0xb8, 0x7b, 0x2b),
            Self::MidnightSlate => Color32::from_rgb(0x2a, 0x7d, 0xad),
            Self::ForestMoss => Color32::from_rgb(0x2e, 0x85, 0x59),
            Self::PlumDusk => Color32::from_rgb(0x88, 0x4a, 0xa0),
        }
    }

    /// A dim wash of the accent for selected rows behind dark wells.
    pub fn tint(self) -> Color32 {
        self.tokens().accent_tint
    }
}

/// Complete surface and accent colour tokens for a theme (built-in or user TOML).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeTokens {
    pub canvas_bg: Color32,
    pub panel_fill: Color32,
    pub chrome_bg: Color32,
    pub well_bg: Color32,
    pub accent_active: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub accent_highlight: Color32,
    pub accent_tint: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
}

/// A user-defined `.toml` theme loaded from `~/.config/douri/themes/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    pub tokens: ThemeTokens,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct CustomThemeToml {
    name: Option<String>,
    canvas_bg: Option<String>,
    panel_fill: Option<String>,
    chrome_bg: Option<String>,
    well_bg: Option<String>,
    accent_active: Option<String>,
    accent_hover: Option<String>,
    accent_pressed: Option<String>,
    accent_highlight: Option<String>,
    accent_tint: Option<String>,
    text_primary: Option<String>,
    text_muted: Option<String>,
}

/// Parses a `#RRGGBB`, `RRGGBB`, `#RRGGBBAA`, or `RRGGBBAA` hex string into a [`Color32`].
pub fn parse_hex_color(raw: &str) -> Option<Color32> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Color32::from_rgb(r, g, b))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(Color32::from_rgba_unmultiplied(r, g, b, a))
        }
        _ => None,
    }
}

/// Parses a custom theme TOML document, falling back to `Preset::Dori` tokens for omitted fields.
pub fn parse_custom_theme_toml(id: &str, content: &str) -> Result<CustomTheme, toml::de::Error> {
    let parsed: CustomThemeToml = toml::from_str(content)?;
    let defaults = Preset::Dori.tokens();
    let pick = |opt: Option<String>, fallback: Color32| -> Color32 {
        opt.as_deref().and_then(parse_hex_color).unwrap_or(fallback)
    };
    let name = parsed
        .name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| id.to_string());
    Ok(CustomTheme {
        id: id.to_string(),
        name,
        tokens: ThemeTokens {
            canvas_bg: pick(parsed.canvas_bg, defaults.canvas_bg),
            panel_fill: pick(parsed.panel_fill, defaults.panel_fill),
            chrome_bg: pick(parsed.chrome_bg, defaults.chrome_bg),
            well_bg: pick(parsed.well_bg, defaults.well_bg),
            accent_active: pick(parsed.accent_active, defaults.accent_active),
            accent_hover: pick(parsed.accent_hover, defaults.accent_hover),
            accent_pressed: pick(parsed.accent_pressed, defaults.accent_pressed),
            accent_highlight: pick(parsed.accent_highlight, defaults.accent_highlight),
            accent_tint: pick(parsed.accent_tint, defaults.accent_tint),
            text_primary: pick(parsed.text_primary, defaults.text_primary),
            text_muted: pick(parsed.text_muted, defaults.text_muted),
        },
    })
}

/// Returns the user custom themes directory (`~/.config/douri/themes/`).
pub fn themes_dir() -> Option<PathBuf> {
    crate::recent_files::config_dir().map(|d| d.join("themes"))
}

static CUSTOM_THEMES: OnceLock<RwLock<Vec<CustomTheme>>> = OnceLock::new();
static ACTIVE_CUSTOM: OnceLock<RwLock<Option<CustomTheme>>> = OnceLock::new();

fn custom_themes_store() -> &'static RwLock<Vec<CustomTheme>> {
    CUSTOM_THEMES.get_or_init(|| RwLock::new(Vec::new()))
}

fn active_custom_store() -> &'static RwLock<Option<CustomTheme>> {
    ACTIVE_CUSTOM.get_or_init(|| RwLock::new(None))
}

/// Scans `~/.config/douri/themes/*.toml` and refreshes the loaded custom theme list.
pub fn reload_custom_themes() -> Vec<CustomTheme> {
    let mut loaded = Vec::new();
    if let Some(dir) = themes_dir() {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if let Ok(content) = std::fs::read_to_string(&path) {
                    if let Ok(theme) = parse_custom_theme_toml(stem, &content) {
                        loaded.push(theme);
                    }
                }
            }
        }
    }
    loaded.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    if let Ok(mut guard) = custom_themes_store().write() {
        *guard = loaded.clone();
    }
    if let Ok(mut active_guard) = active_custom_store().write() {
        if let Some(active) = active_guard.as_ref() {
            if let Some(updated) = loaded.iter().find(|t| t.id == active.id).cloned() {
                *active_guard = Some(updated);
            } else {
                *active_guard = None;
            }
        }
    }
    loaded
}

/// Returns all currently loaded custom user themes.
pub fn custom_themes() -> Vec<CustomTheme> {
    custom_themes_store()
        .read()
        .map(|g| g.clone())
        .unwrap_or_default()
}

static HAS_CUSTOM_THEME: AtomicBool = AtomicBool::new(false);

/// Applies a loaded custom user theme by its ID (file stem). Returns `true` if found.
pub fn apply_custom_theme(ctx: &egui::Context, id: &str) -> bool {
    let found = custom_themes().into_iter().find(|t| t.id == id);
    let Some(theme) = found else {
        return false;
    };
    if let Ok(mut guard) = active_custom_store().write() {
        *guard = Some(theme);
    }
    HAS_CUSTOM_THEME.store(true, Ordering::Release);
    apply(ctx);
    true
}

static ACTIVE_PRESET: AtomicU8 = AtomicU8::new(0);

/// The preset in force. The interface draws from it every frame; [`apply`] also writes it into
/// the egui visuals.
pub fn preset() -> Preset {
    match ACTIVE_PRESET.load(Ordering::Relaxed) {
        1 => Preset::CobaltDark,
        2 => Preset::WarmAnalog,
        3 => Preset::MidnightSlate,
        4 => Preset::ForestMoss,
        5 => Preset::PlumDusk,
        _ => Preset::Dori,
    }
}

/// Switches the preset and restyles the interface.
pub fn apply_preset(ctx: &egui::Context, preset: Preset) {
    if let Ok(mut guard) = active_custom_store().write() {
        *guard = None;
    }
    HAS_CUSTOM_THEME.store(false, Ordering::Release);
    ACTIVE_PRESET.store(
        match preset {
            Preset::Dori => 0,
            Preset::CobaltDark => 1,
            Preset::WarmAnalog => 2,
            Preset::MidnightSlate => 3,
            Preset::ForestMoss => 4,
            Preset::PlumDusk => 5,
        },
        Ordering::Relaxed,
    );
    apply(ctx);
}

/// Returns the active [`ThemeTokens`] (custom theme if active, otherwise the active built-in preset).
pub fn active_tokens() -> ThemeTokens {
    if HAS_CUSTOM_THEME.load(Ordering::Acquire) {
        if let Ok(guard) = active_custom_store().read() {
            if let Some(custom) = guard.as_ref() {
                return custom.tokens;
            }
        }
    }
    preset().tokens()
}

/// The active fill for the current theme.
pub fn accent() -> Color32 {
    active_tokens().accent_active
}

/// The active border / focus colour for the current theme.
pub fn highlight() -> Color32 {
    active_tokens().accent_highlight
}

/// The selection fill for the current theme.
pub fn selection() -> Color32 {
    if let Ok(guard) = active_custom_store().read() {
        if let Some(custom) = guard.as_ref() {
            return custom.tokens.accent_active;
        }
    }
    preset().selection()
}

pub fn apply(ctx: &egui::Context) {
    let tokens = active_tokens();
    let sel = selection();
    let mut v = egui::Visuals::dark();
    v.panel_fill = tokens.panel_fill;
    v.window_fill = tokens.panel_fill;
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(0x2e, 0x31, 0x38));
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 2,
        color: Color32::from_black_alpha(160),
    };
    v.extreme_bg_color = tokens.canvas_bg;
    v.faint_bg_color = tokens.well_bg;
    v.override_text_color = Some(tokens.text_primary);

    // Non-interactive widgets
    v.widgets.noninteractive.bg_fill = tokens.well_bg;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, tokens.text_primary);

    // Inactive buttons / pills / checkboxes / radios
    v.widgets.inactive.bg_fill = tokens.well_bg;
    v.widgets.inactive.weak_bg_fill = tokens.well_bg;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, tokens.text_primary);

    // Hovered states with clean neutral brightening
    v.widgets.hovered.bg_fill = CARD_HOVER;
    v.widgets.hovered.weak_bg_fill = CARD_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x42, 0x42, 0x48));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);

    // Active states: a translucent wash of the preset accent, so active keys read as "on"
    // without shouting the full fill colour.
    v.widgets.active.bg_fill = tokens.accent_active.gamma_multiply(0.75);
    v.widgets.active.weak_bg_fill = tokens.accent_active.gamma_multiply(0.75);
    v.widgets.active.bg_stroke = Stroke::new(1.0, tokens.accent_highlight);
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0xf5, 0xf5, 0xf7));

    // Selection & slider fill
    v.slider_trailing_fill = true;
    v.selection.bg_fill = sel;
    v.selection.stroke = Stroke::new(1.0, tokens.accent_active);

    // Corner radius
    let r = CornerRadius::same(6);
    v.widgets.inactive.corner_radius = r;
    v.widgets.hovered.corner_radius = r;
    v.widgets.active.corner_radius = r;

    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.window_margin = egui::Margin::same(6);
        s.text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(12.5));
        s.text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(12.5));
    });
}

/// Font face helper for UI widgets and labels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Silk,
    SilkX,
    Body,
    Bold,
    Lcd,
}

impl Face {
    pub fn font(self, size: f32) -> egui::FontId {
        egui::FontId::proportional(size)
    }
}

pub fn font(face: Face, size: f32) -> egui::FontId {
    face.font(size)
}

pub fn tracking(_face: Face) -> f32 {
    0.0
}

pub const BONE: Color32 = Color32::from_rgb(0xe9, 0xe5, 0xdb);
pub const BONE_HI: Color32 = Color32::from_rgb(0xf4, 0xf1, 0xea);
pub const BONE_TOP: Color32 = Color32::from_rgb(0xfb, 0xf9, 0xf4);
pub const BONE2: Color32 = Color32::from_rgb(0xdc, 0xd7, 0xca);
pub const BONE3: Color32 = Color32::from_rgb(0xcf, 0xc8, 0xb8);
pub const SEAM: Color32 = Color32::from_rgb(0xaf, 0xa7, 0x96);
pub const SEAM_DK: Color32 = Color32::from_rgb(0x8f, 0x88, 0x7a);
pub const KEY_EDGE: Color32 = Color32::from_rgb(0xa4, 0x9d, 0x8e);
pub const KEY_LIP: Color32 = Color32::from_rgb(0x9f, 0x98, 0x89);
pub const INK: Color32 = Color32::from_rgb(0x14, 0x14, 0x13);
pub const INK2: Color32 = Color32::from_rgb(0x2e, 0x2c, 0x29);
pub const LCD: Color32 = Color32::from_rgb(0xb2, 0xbc, 0x9f);
pub const LCD_INK: Color32 = Color32::from_rgb(0x1a, 0x20, 0x13);
pub const LCD_GHOST: Color32 = Color32::from_rgba_premultiplied(1, 2, 1, 13);
pub const CAP_TOP: Color32 = Color32::from_rgb(0x34, 0x32, 0x2f);
pub const CAP: Color32 = Color32::from_rgb(0x1d, 0x1c, 0x1a);
pub const CAP_EDGE: Color32 = Color32::from_rgb(0x0b, 0x0b, 0x0a);
pub const ON_DARK: Color32 = Color32::from_rgb(0xf5, 0xf5, 0xf7);
pub const PRINT: Color32 = Color32::from_rgb(0x8e, 0x8e, 0x93);
pub const ORANGE: Color32 = Color32::from_rgb(0xff, 0x9f, 0x0a);
pub const ORANGE_HI: Color32 = Color32::from_rgb(0xff, 0xb3, 0x40);
pub const ORANGE_DK: Color32 = Color32::from_rgb(0xd9, 0x77, 0x06);
pub const LED_OFF: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x3c);
pub const METER_WELL: Color32 = Color32::from_rgb(0x18, 0x18, 0x1a);

/// The track colour palette: 24 hues in three rows of eight, as the Colors window shows them.
/// The first 16 entries keep their old order, so a saved project or a zone that names an index
/// still gets the colour it did before; the eight after them widen the range.
pub const TRACK_PALETTE: [Color32; 24] = [
    // Row 1: the original sixteen, in their original order.
    TRACK_TEAL,
    TRACK_COBALT,
    TRACK_INDIGO,
    TRACK_VIOLET,
    TRACK_ROSE,
    TRACK_SAGE,
    ACCENT_ACTIVE,
    ACCENT_EMERALD,
    ACCENT_CRIMSON,
    ACCENT_AMBER,
    ACCENT_VIOLET,
    ACCENT_CYAN,
    Color32::from_rgb(0xd8, 0x5a, 0x9a),
    Color32::from_rgb(0xe6, 0x7e, 0x22),
    Color32::from_rgb(0x1a, 0xbc, 0x9c),
    Color32::from_rgb(0x9b, 0x59, 0xb6),
    // Row 3: eight more hues: lime, ocean, slate blue, copper, magenta, sky, olive, wine.
    Color32::from_rgb(0xa3, 0xd1, 0x4e),
    Color32::from_rgb(0x2f, 0x86, 0x9a),
    Color32::from_rgb(0x5b, 0x74, 0xc9),
    Color32::from_rgb(0xc9, 0x6a, 0x3d),
    Color32::from_rgb(0xd4, 0x54, 0x8a),
    Color32::from_rgb(0x5f, 0xb0, 0xe6),
    Color32::from_rgb(0x8a, 0x93, 0x3f),
    Color32::from_rgb(0x9c, 0x3d, 0x52),
];

#[derive(Clone, Copy, Debug)]
pub struct RegionLook {
    pub header: Color32,
    pub header_ink: Color32,
    pub body: Color32,
    pub print: Color32,
    pub outline: Color32,
}

pub fn region_look(track: Color32, _audio: bool, selected: bool, muted: bool) -> RegionLook {
    let sel = accent();
    if muted {
        return RegionLook {
            header: Color32::from_rgb(0x2a, 0x2a, 0x2e),
            header_ink: TEXT_MUTED,
            body: Color32::from_rgb(0x1e, 0x1e, 0x21),
            print: TEXT_MUTED,
            outline: if selected { sel } else { BORDER },
        };
    }
    let header = if selected { sel } else { track };
    RegionLook {
        header,
        header_ink: Color32::WHITE,
        body: CARD_BG,
        print: TEXT,
        outline: if selected { sel } else { BORDER },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_have_distinct_accents() {
        assert_ne!(Preset::Dori.active(), Preset::CobaltDark.active());
        assert_ne!(Preset::Dori.selection(), Preset::CobaltDark.selection());
        // The default is the crimson Dōri preset.
        assert_eq!(Preset::default(), Preset::Dori);
        assert_eq!(Preset::Dori.active(), ACCENT_ACTIVE);
    }

    #[test]
    fn switching_preset_moves_the_accent() {
        let before = accent();
        ACTIVE_PRESET.store(1, Ordering::Relaxed);
        assert_eq!(accent(), Preset::CobaltDark.active());
        ACTIVE_PRESET.store(2, Ordering::Relaxed);
        assert_eq!(accent(), Preset::WarmAnalog.active());
        ACTIVE_PRESET.store(0, Ordering::Relaxed);
        assert_eq!(accent(), before);
    }

    #[test]
    fn custom_toml_theme_parses_and_falls_back() {
        let toml = r##"
            name = "Midnight Brass"
            canvas_bg = "#101216"
            accent_active = "#d49b38"
        "##;
        let theme = parse_custom_theme_toml("midnight_brass", toml).expect("valid toml");
        assert_eq!(theme.name, "Midnight Brass");
        assert_eq!(theme.tokens.canvas_bg, Color32::from_rgb(0x10, 0x12, 0x16));
        assert_eq!(
            theme.tokens.accent_active,
            Color32::from_rgb(0xd4, 0x9b, 0x38)
        );
        // Omitted fields fall back to default Dori tokens
        let defaults = Preset::Dori.tokens();
        assert_eq!(theme.tokens.panel_fill, defaults.panel_fill);
        assert_eq!(theme.tokens.text_primary, defaults.text_primary);
    }
}
