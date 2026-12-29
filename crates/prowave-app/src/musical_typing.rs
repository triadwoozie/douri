//! Musical Typing (Window > Show Musical Typing, Cmd+K): the computer keyboard as a MIDI
//! keyboard, with a small window that shows it.
//!
//! Adapted from bramble-apps/echoes-pro-studio (GPL-3.0): the Keys | Pads mode toggle,
//! four-by-four pad grid, bottom-left-first pad key bindings and bank offset follow the
//! Play Surface drum pads.
//!
//! - **Notes:** the home row plays the white keys (A S D F G H J K L ; ' from C) and the row
//!   above plays the black ones (W E T Y U O P), 18 semitones in all.
//! - **Octave** (Z lower, X higher) and **Velocity** (C lower, V higher) are shown in the window.
//! - **Pitch Bend** (1 down, 2 up, held: it springs back to the centre) and **Modulation**
//!   (3 off, 4 to 7 steps, 8 maximum).
//! - **Sustain** (Tab, held): released keys keep sounding until it is let go.
//!
//! The typed keys become the same live notes a MIDI keyboard makes (`recorder::LiveNote`), so
//! they play the selected instrument and are recorded into the region while recording. The window
//! can also be played with the mouse. Only an instrument track is played (an audio track is not).
//! Keys are read from where they are on the keyboard (not what letter they print), and nothing is
//! taken while a text field has the focus or Ctrl, Cmd or Alt is held.

use crate::recorder::LiveNote;
use egui::{Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};

/// The semitone (from the lowest C) each note key plays.
const NOTE_KEYS: [(Key, u8); 18] = [
    (Key::A, 0),
    (Key::W, 1),
    (Key::S, 2),
    (Key::E, 3),
    (Key::D, 4),
    (Key::F, 5),
    (Key::T, 6),
    (Key::G, 7),
    (Key::Y, 8),
    (Key::H, 9),
    (Key::U, 10),
    (Key::J, 11),
    (Key::K, 12),
    (Key::O, 13),
    (Key::L, 14),
    (Key::P, 15),
    (Key::Semicolon, 16),
    (Key::Quote, 17),
];

/// Pads Mode: four rows of four keys, the bottom-left pad first (the same layout as the
/// Play Surface drum pads).
pub const PAD_KEYS: [Key; 16] = [
    Key::Z,
    Key::X,
    Key::C,
    Key::V,
    Key::A,
    Key::S,
    Key::D,
    Key::F,
    Key::Q,
    Key::W,
    Key::E,
    Key::R,
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
];

/// The letter each pad shows in the corner of its card.
const PAD_LETTERS: [&str; 16] = [
    "Z", "X", "C", "V", "A", "S", "D", "F", "Q", "W", "E", "R", "1", "2", "3", "4",
];

/// The first note of the lowest pad bank (C1: the General MIDI drum start).
pub const PAD_FIRST_KEY: u8 = 36;
/// The number of sixteen-note pad banks from C1 up to the top of the MIDI range.
pub const PAD_BANKS: u8 = 6;

/// The modulation each of the keys 3 to 8 sets (the last is the maximum).
const MODULATION: [u8; 6] = [0, 25, 51, 76, 102, 127];

/// The lowest and highest octave of the lowest C (C-2 is note 0).
pub const MIN_OCTAVE: i8 = -2;
pub const MAX_OCTAVE: i8 = 7;
/// How much a velocity key changes the velocity (steps by 5).
const VELOCITY_STEP: i16 = 5;
/// The centre of the pitch bend and its two ends.
const BEND_CENTRE: u16 = 8192;
const BEND_MAX: u16 = 16383;

/// What the Musical Typing window plays: the piano keyboard or the four-by-four pad grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// The computer keyboard as a piano keyboard.
    #[default]
    Keys,
    /// Four rows of four pads, for drums and samples.
    Pads,
}

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Plays the note this many semitones above the lowest C.
    Note(u8),
    OctaveDown,
    OctaveUp,
    VelocityDown,
    VelocityUp,
    BendDown,
    BendUp,
    /// Sets the modulation to this step (0 to 5).
    Modulation(u8),
    Sustain,
    /// Plays pad `0..16` of the current pad bank.
    Pad(u8),
    /// Moves the pad bank down or up by sixteen notes.
    BankDown,
    BankUp,
}

/// What the key `key` does, if anything.
pub fn action_of(key: Key) -> Option<Action> {
    if let Some((_, semi)) = NOTE_KEYS.iter().find(|(k, _)| *k == key) {
        return Some(Action::Note(*semi));
    }
    Some(match key {
        Key::Z => Action::OctaveDown,
        Key::X => Action::OctaveUp,
        Key::C => Action::VelocityDown,
        Key::V => Action::VelocityUp,
        Key::Num1 => Action::BendDown,
        Key::Num2 => Action::BendUp,
        Key::Num3 => Action::Modulation(0),
        Key::Num4 => Action::Modulation(1),
        Key::Num5 => Action::Modulation(2),
        Key::Num6 => Action::Modulation(3),
        Key::Num7 => Action::Modulation(4),
        Key::Num8 => Action::Modulation(5),
        Key::Tab => Action::Sustain,
        _ => return None,
    })
}

/// The name of the C that is `octave` (middle C is C3).
pub fn octave_name(octave: i8) -> String {
    format!("C{octave}")
}

/// One key or mouse press that is down: who is pressing, what it does, and for a note which
/// note it started (the octave may change while it is held).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Down {
    source: Source,
    action: Action,
    pitch: u8,
}

/// Where a press came from: a computer key, or the mouse on the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Key(Key),
    WebKey(Key),
    Mouse(Action),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WebKey {
    Down(Key),
    Up(Key),
    Focus,
    Blur,
}

impl WebKey {
    pub(crate) fn parse(message: &str) -> Option<Self> {
        if message == "blur" {
            return Some(Self::Blur);
        }
        let (edge, code) = message.split_once(' ')?;
        let key = match code {
            "Semicolon" => Key::Semicolon,
            "Quote" => Key::Quote,
            code => Key::from_name(code.strip_prefix("Key")?)?,
        };
        if !matches!(action_of(key), Some(Action::Note(_))) {
            return None;
        }
        match edge {
            "down" => Some(Self::Down(key)),
            "up" => Some(Self::Up(key)),
            _ => None,
        }
    }
}

/// The state of Musical Typing.
#[derive(Debug)]
pub struct MusicalTyping {
    /// Whether the window is shown (and the keys are taken).
    pub open: bool,
    /// The Keys | Pads toggle.
    mode: Mode,
    /// The pad bank shown in Pads Mode, 0 (C1) to [`PAD_BANKS`] - 1.
    pad_bank: u8,
    /// The names of the selected Drum Machine's pads, when it has one.
    drum_pad_labels: Option<[String; 16]>,
    /// Whether the selected track plays a Sampler (for the Pads Mode context line).
    sampler_track: bool,
    octave: i8,
    velocity: u8,
    modulation: u8,
    /// Which of the pitch bend keys are held, so both held is the centre.
    bend_down: bool,
    bend_up: bool,
    sustain: bool,
    down: Vec<Down>,
    /// Notes whose physical keys must be lifted before sounding in the newly focused window.
    suppressed_keys: u32,
    /// Notes whose key came up while Sustain was held: they end when it is let go.
    sustained: Vec<u8>,
    /// The live notes made since the app last took them.
    pending: Vec<LiveNote>,
    pub keep_touchpad_active: bool,
    /// Active track key limit `(low, high)` used to dim out-of-range keys.
    pub key_limit: (u8, u8),
}

impl Default for MusicalTyping {
    fn default() -> Self {
        Self::new()
    }
}

impl MusicalTyping {
    pub fn new() -> Self {
        Self {
            open: false,
            mode: Mode::Keys,
            pad_bank: 0,
            drum_pad_labels: None,
            sampler_track: false,
            octave: 3,
            velocity: 93,
            modulation: 0,
            bend_down: false,
            bend_up: false,
            sustain: false,
            down: Vec::new(),
            suppressed_keys: 0,
            sustained: Vec::new(),
            pending: Vec::new(),
            keep_touchpad_active: cfg!(target_os = "linux"),
            key_limit: (0, 127),
        }
    }

    pub fn octave(&self) -> i8 {
        self.octave
    }

    /// The Keys | Pads mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Switches between the piano keys and the pads, letting go of whatever was held.
    pub fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.release_all();
            self.suppressed_keys = 0;
            self.mode = mode;
        }
    }

    /// The pad bank now, 0 at C1.
    pub fn pad_bank(&self) -> u8 {
        self.pad_bank
    }

    /// The first note of the pad bank now.
    pub fn pad_start_note(&self) -> u8 {
        (i32::from(PAD_FIRST_KEY) + i32::from(self.pad_bank) * 16).min(127) as u8
    }

    /// The note pad `pad` (0 is the bottom-left) plays in the current bank.
    pub fn pad_note(&self, pad: usize) -> Option<u8> {
        if pad >= PAD_KEYS.len() {
            return None;
        }
        let note = i32::from(PAD_FIRST_KEY) + i32::from(self.pad_bank) * 16 + pad as i32;
        (0..=127).contains(&note).then_some(note as u8)
    }

    /// Gives the selected track's context to Pads Mode: the Drum Machine's pad names, if any,
    /// and whether the track is a Sampler.
    pub fn set_pad_track(&mut self, drum_labels: Option<[String; 16]>, sampler_track: bool) {
        if self.drum_pad_labels != drum_labels {
            self.drum_pad_labels = drum_labels;
        }
        self.sampler_track = sampler_track;
    }

    /// Holds `pad` while a screenshot is taken, so the active-pad colour is visible.
    pub fn hold_pad_for_capture(&mut self, pad: u8) {
        let Some(pitch) = self.pad_note(pad as usize) else {
            return;
        };
        let action = Action::Pad(pad);
        self.down.push(Down {
            source: Source::Mouse(action),
            action,
            pitch,
        });
    }

    /// Whether the note `pitch` is held by a key, mouse press or pad (for lighting a pad).
    pub fn is_pad_down(&self, pitch: u8) -> bool {
        self.down
            .iter()
            .any(|d| d.pitch == pitch && matches!(d.action, Action::Note(_) | Action::Pad(_)))
    }

    /// What the key `key` does in the current mode.
    fn key_action(&self, key: Key) -> Option<Action> {
        match self.mode {
            Mode::Keys => action_of(key),
            Mode::Pads => {
                if let Some(i) = PAD_KEYS.iter().position(|k| *k == key) {
                    return Some(Action::Pad(i as u8));
                }
                Some(match key {
                    Key::Comma => Action::BankDown,
                    Key::Period => Action::BankUp,
                    Key::Minus => Action::VelocityDown,
                    Key::Equals => Action::VelocityUp,
                    Key::Tab => Action::Sustain,
                    _ => return None,
                })
            }
        }
    }

    pub fn velocity(&self) -> u8 {
        self.velocity
    }

    pub fn sustaining(&self) -> bool {
        self.sustain
    }

    /// The pitch bend now, 0 to 16383 (8192 is the centre).
    pub fn bend(&self) -> u16 {
        match (self.bend_down, self.bend_up) {
            (true, false) => 1,
            (false, true) => BEND_MAX,
            _ => BEND_CENTRE,
        }
    }

    /// The modulation now, 0 to 127.
    pub fn modulation(&self) -> u8 {
        self.modulation
    }

    /// Whether the note `semi` above the lowest C is held (for the window to light the key).
    pub fn is_down(&self, action: Action) -> bool {
        self.down.iter().any(|d| d.action == action)
    }

    /// The live notes made since the last call.
    pub fn take(&mut self) -> Vec<LiveNote> {
        std::mem::take(&mut self.pending)
    }

    /// Queues a CC64 sustain pedal event from an on-screen instrument control.
    pub(crate) fn push_sustain(&mut self, held: bool) {
        self.pending
            .push(LiveNote::Sustain { val: if held { 127 } else { 0 } });
    }

    /// The lowest note of the keyboard (the lowest C).
    fn base(&self) -> i32 {
        (i32::from(self.octave) + 2) * 12
    }

    /// A key or the mouse goes down on `action`.
    fn press(&mut self, source: Source, action: Action) {
        if self.down.iter().any(|d| d.source == source) {
            return;
        }
        let mut pitch = 0;
        match action {
            Action::Note(semi) => {
                let note = self.base() + i32::from(semi);
                if !(0..=127).contains(&note) {
                    return;
                }
                pitch = note as u8;
                // The same note again while it is held by the pedal starts it afresh.
                if let Some(i) = self.sustained.iter().position(|p| *p == pitch) {
                    self.sustained.remove(i);
                    self.pending.push(LiveNote::Off { pitch });
                }
                self.pending.push(LiveNote::On {
                    pitch,
                    vel: self.velocity,
                });
            }
            Action::Pad(index) => {
                let Some(note) = self.pad_note(usize::from(index)) else {
                    return;
                };
                pitch = note;
                if let Some(i) = self.sustained.iter().position(|p| *p == pitch) {
                    self.sustained.remove(i);
                    self.pending.push(LiveNote::Off { pitch });
                }
                self.pending.push(LiveNote::On {
                    pitch,
                    vel: self.velocity,
                });
            }
            Action::BankDown => self.pad_bank = self.pad_bank.saturating_sub(1),
            Action::BankUp => self.pad_bank = (self.pad_bank + 1).min(PAD_BANKS - 1),
            Action::OctaveDown => self.octave = (self.octave - 1).max(MIN_OCTAVE),
            Action::OctaveUp => self.octave = (self.octave + 1).min(MAX_OCTAVE),
            Action::VelocityDown => {
                self.velocity = (i16::from(self.velocity) - VELOCITY_STEP).clamp(1, 127) as u8
            }
            Action::VelocityUp => {
                self.velocity = (i16::from(self.velocity) + VELOCITY_STEP).clamp(1, 127) as u8
            }
            Action::BendDown => {
                self.bend_down = true;
                self.pending.push(LiveNote::Bend { val: self.bend() });
            }
            Action::BendUp => {
                self.bend_up = true;
                self.pending.push(LiveNote::Bend { val: self.bend() });
            }
            Action::Modulation(step) => {
                self.modulation = MODULATION[usize::from(step).min(MODULATION.len() - 1)];
                self.pending.push(LiveNote::Modulation {
                    val: self.modulation,
                });
            }
            Action::Sustain => {
                self.sustain = true;
                // The pedal itself is a live note too, so a recording keeps the CC64 moves a
                // real keyboard's pedal makes, on top of the held note-offs.
                self.pending.push(LiveNote::Sustain { val: 127 });
            }
        }
        self.down.push(Down {
            source,
            action,
            pitch,
        });
    }

    /// The key or the mouse that went down on `source` comes up.
    fn release(&mut self, source: Source) {
        let Some(i) = self.down.iter().position(|d| d.source == source) else {
            return;
        };
        let d = self.down.remove(i);
        match d.action {
            Action::Note(_) | Action::Pad(_) => {
                // Another press on the same note (key and mouse together) keeps it sounding.
                let still_held = self.down.iter().any(|o| {
                    o.pitch == d.pitch && matches!(o.action, Action::Note(_) | Action::Pad(_))
                });
                if still_held {
                    return;
                }
                if self.sustain {
                    if !self.sustained.contains(&d.pitch) {
                        self.sustained.push(d.pitch);
                    }
                } else {
                    self.pending.push(LiveNote::Off { pitch: d.pitch });
                }
            }
            Action::BendDown => {
                self.bend_down = false;
                self.pending.push(LiveNote::Bend { val: self.bend() });
            }
            Action::BendUp => {
                self.bend_up = false;
                self.pending.push(LiveNote::Bend { val: self.bend() });
            }
            Action::Sustain => {
                self.sustain = false;
                self.pending.push(LiveNote::Sustain { val: 0 });
                // The notes the pedal was holding end now, except any that are held again.
                for pitch in std::mem::take(&mut self.sustained) {
                    self.pending.push(LiveNote::Off { pitch });
                }
            }
            _ => {}
        }
    }

    /// Lets go of everything (the window closed, or the app lost the keyboard): every note ends,
    /// the bend returns to the centre and the pedal comes up.
    pub fn release_all(&mut self) {
        let sources: Vec<Source> = self.down.iter().map(|d| d.source).collect();
        self.sustain = false;
        for s in sources {
            self.release(s);
        }
        for pitch in std::mem::take(&mut self.sustained) {
            self.pending.push(LiveNote::Off { pitch });
        }
    }

    /// The bit a key-held note or pad uses in `suppressed_keys`.
    fn suppress_bit(action: Action) -> Option<u32> {
        match action {
            Action::Note(semi) => Some(1 << semi),
            Action::Pad(index) => Some(1 << (18 + index.min(15))),
            _ => None,
        }
    }

    fn release_for_focus_change(&mut self) {
        for d in &self.down {
            if matches!(d.source, Source::Key(_) | Source::WebKey(_)) {
                if let Some(bit) = Self::suppress_bit(d.action) {
                    self.suppressed_keys |= bit;
                }
            }
        }
        self.release_all();
    }

    fn press_key(&mut self, source: Source, action: Action) {
        let suppressed =
            Self::suppress_bit(action).is_some_and(|bit| self.suppressed_keys & bit != 0);
        if !suppressed {
            self.press(source, action);
        }
    }

    fn forget_released_key(&mut self, action: Action) {
        if let Some(bit) = Self::suppress_bit(action) {
            self.suppressed_keys &= !bit;
        }
    }

    /// Takes musical keys before the frame's panels and shortcuts see them.
    pub fn read_keys(&mut self, ctx: &egui::Context) {
        if !self.open {
            self.release_all();
            self.suppressed_keys = 0;
            return;
        }
        let focused = ctx.input(|i| i.focused);
        if !focused {
            self.release_root_keys();
            return;
        }
        let wants_keyboard = ctx.egui_wants_keyboard_input();
        if wants_keyboard
            || self
                .down
                .iter()
                .any(|d| matches!(d.source, Source::WebKey(_)))
        {
            self.release_for_focus_change();
        }
        if wants_keyboard {
            ctx.input(|i| {
                for event in &i.events {
                    if let egui::Event::Key {
                        key,
                        physical_key,
                        pressed: false,
                        ..
                    } = event
                    {
                        if let Some(action) = self.key_action(physical_key.unwrap_or(*key)) {
                            self.forget_released_key(action);
                        }
                    }
                }
            });
            return;
        }
        ctx.input_mut(|i| {
            let mut focused = true;
            i.events.retain(|event| match event {
                egui::Event::WindowFocused(gained) => {
                    focused = *gained;
                    if !focused {
                        self.release_for_focus_change();
                    }
                    true
                }
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers,
                } if focused => {
                    let key = physical_key.unwrap_or(*key);
                    let Some(action) = self.key_action(key) else {
                        return true;
                    };
                    let source = Source::Key(key);
                    if *pressed {
                        if modifiers.command || modifiers.alt || modifiers.ctrl || modifiers.mac_cmd
                        {
                            return true;
                        }
                        if !repeat {
                            self.press_key(source, action);
                        }
                    } else {
                        self.forget_released_key(action);
                        if !self.down.iter().any(|d| d.source == source) {
                            return true;
                        }
                        self.release(source);
                    }
                    false
                }
                _ => true,
            });
        });
    }

    fn release_root_keys(&mut self) {
        if self.sustain
            || self
                .down
                .iter()
                .any(|d| !matches!(d.source, Source::WebKey(_)))
        {
            self.release_for_focus_change();
        }
    }

    pub(crate) fn read_web_keys(
        &mut self,
        focused: bool,
        events: impl IntoIterator<Item = WebKey>,
    ) {
        if !self.open {
            return;
        }
        if !focused {
            if self
                .down
                .iter()
                .any(|d| matches!(d.source, Source::WebKey(_)))
                || events.into_iter().any(|event| event == WebKey::Focus)
            {
                self.release_for_focus_change();
            }
            return;
        }
        self.release_root_keys();
        for event in events {
            match event {
                WebKey::Down(key) => {
                    if let Some(action @ (Action::Note(_) | Action::Pad(_))) = self.key_action(key)
                    {
                        self.press_key(Source::WebKey(key), action);
                    }
                }
                WebKey::Up(key) => {
                    if let Some(action) = self.key_action(key) {
                        self.forget_released_key(action);
                    }
                    self.release(Source::WebKey(key));
                }
                WebKey::Focus | WebKey::Blur => self.release_for_focus_change(),
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The window.

const WHITE: Color32 = Color32::from_rgb(0xf4, 0xf4, 0xf4);
const BLACK: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
const KEY_W: f32 = 46.0;
const KEY_H: f32 = 118.0;
const PAD: f32 = 14.0;

/// The label a key shows (its letter).
fn key_label(key: Key) -> &'static str {
    match key {
        Key::Semicolon => ";",
        Key::Quote => "'",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Minus => "-",
        Key::Equals => "=",
        Key::Tab => "tab",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        other => other.name(),
    }
}

/// The window, while Musical Typing is open. `track_name` is the instrument that is played.
pub fn show(ctx: &egui::Context, typing: &mut MusicalTyping, track_name: Option<&str>) {
    if !typing.open {
        return;
    }
    let mut open = true;
    let title = match track_name {
        Some(n) => format!("{} - {n}", crate::i18n::tr("Musical Typing")),
        None => crate::i18n::tr("Musical Typing").to_string(),
    };
    egui::Window::new(title)
        .id(egui::Id::unique("musical_typing_window"))
        .open(&mut open)
        .resizable(false)
        .show(ctx, |ui| {
            #[cfg(target_os = "linux")]
            {
                ui.horizontal(|ui| {
                    ui.checkbox(
                        &mut typing.keep_touchpad_active,
                        format!("{} Keep Touchpad Active", phosphor_egui::regular::CURSOR),
                    )
                    .on_hover_text(
                        "Temporarily suspends desktop disable-while-typing while Musical Typing is active, allowing simultaneous keyboard play and touchpad control.",
                    );
                });
                ui.add_space(2.0);
            }
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(typing.mode() == Mode::Keys, crate::i18n::tr("Keys"))
                    .clicked()
                {
                    typing.set_mode(Mode::Keys);
                }
                if ui
                    .selectable_label(typing.mode() == Mode::Pads, crate::i18n::tr("Pads"))
                    .clicked()
                {
                    typing.set_mode(Mode::Pads);
                }
            });
            ui.separator();
            match typing.mode() {
                Mode::Keys => draw(ui, typing),
                Mode::Pads => draw_pads(ui, typing),
            }
        });
    if !open {
        typing.open = false;
        typing.release_all();
    }
}

/// A small coloured key: its label, and a caption above it. Plays `action` with the mouse.
#[allow(clippy::too_many_arguments)]
fn small_key(
    ui: &mut Ui,
    typing: &mut MusicalTyping,
    rect: Rect,
    key: Key,
    caption: &str,
    colour: Color32,
    action: Action,
    lit: bool,
) {
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("mt_small", key.name())),
        Sense::click_and_drag(),
    );
    mouse(typing, &resp, action);
    let g = ui.painter_at(rect);
    let fill = if lit || resp.is_pointer_button_down_on() {
        colour.gamma_multiply(0.6)
    } else {
        colour
    };
    g.rect_filled(rect, 5.0, fill);
    g.text(
        rect.right_top() + egui::vec2(-6.0, 12.0),
        Align2::RIGHT_CENTER,
        caption,
        FontId::proportional(11.0),
        crate::theme::ON_DARK,
    );
    g.text(
        rect.left_bottom() + egui::vec2(8.0, -10.0),
        Align2::LEFT_CENTER,
        key_label(key),
        FontId::proportional(13.0),
        crate::theme::ON_DARK,
    );
}

/// Presses and releases `action` as the pointer goes down on and up from `resp`.
fn mouse(typing: &mut MusicalTyping, resp: &egui::Response, action: Action) {
    let source = Source::Mouse(action);
    if resp.is_pointer_button_down_on() {
        typing.press(source, action);
    } else {
        typing.release(source);
    }
}

fn draw(ui: &mut Ui, typing: &mut MusicalTyping) {
    let top = ui.min_rect().min + egui::vec2(PAD, PAD);
    let whites = [
        Key::A,
        Key::S,
        Key::D,
        Key::F,
        Key::G,
        Key::H,
        Key::J,
        Key::K,
        Key::L,
        Key::Semicolon,
        Key::Quote,
    ];
    let width = whites.len() as f32 * KEY_W + 2.0 * PAD + 96.0;
    let height = 34.0 + 50.0 + KEY_H + 20.0 + 56.0 + PAD * 2.0;
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let origin = area.min;
    let _ = top;
    let label = |ui: &Ui, pos: Pos2, text: String| {
        ui.painter().text(
            pos,
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(12.0),
            Color32::from_gray(0xb8),
        );
    };

    // Pitch Bend (1, 2) and Modulation (3 to 8).
    let row1 = origin.y + PAD;
    label(
        ui,
        Pos2::new(origin.x + PAD, row1 + 14.0),
        format!(
            "{}: {}",
            crate::i18n::tr("Pitch Bend"),
            match typing.bend() {
                BEND_MAX => "+".to_string(),
                1 => "-".to_string(),
                _ => "0".to_string(),
            }
        ),
    );
    let small = egui::vec2(48.0, 42.0);
    let blue = Color32::from_rgb(0x1e, 0x6f, 0xc8);
    let purple = Color32::from_rgb(0x8a, 0x2b, 0xc2);
    let mut x = origin.x + 96.0 + PAD;
    for (key, caption, action) in [
        (Key::Num1, "-", Action::BendDown),
        (Key::Num2, "+", Action::BendUp),
    ] {
        let lit = typing.is_down(action);
        small_key(
            ui,
            typing,
            Rect::from_min_size(Pos2::new(x, row1 + 26.0), small),
            key,
            caption,
            blue,
            action,
            lit,
        );
        x += small.x + 2.0;
    }
    x += 10.0;
    for (n, key) in [
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
    ]
    .into_iter()
    .enumerate()
    {
        let caption = match n {
            0 => "off",
            5 => "max",
            _ => "",
        };
        let action = Action::Modulation(n as u8);
        let lit = typing.modulation() == MODULATION[n];
        small_key(
            ui,
            typing,
            Rect::from_min_size(Pos2::new(x, row1 + 26.0), small),
            key,
            caption,
            purple,
            action,
            lit,
        );
        x += small.x + 2.0;
    }
    label(
        ui,
        Pos2::new(x + 8.0, row1 + 40.0),
        crate::i18n::tr("Modulation").to_string(),
    );

    // Sustain and the piano.
    let piano_y = row1 + 26.0 + small.y + 14.0;
    let green = Color32::from_rgb(0x1d, 0x8a, 0x3a);
    let sustain_rect = Rect::from_min_size(
        Pos2::new(origin.x + PAD, piano_y + 30.0),
        egui::vec2(76.0, 50.0),
    );
    {
        let lit = typing.sustaining();
        small_key(
            ui,
            typing,
            sustain_rect,
            Key::Tab,
            crate::i18n::tr("sustain"),
            green,
            Action::Sustain,
            lit,
        );
    }
    let piano_x = origin.x + 96.0 + PAD;
    // White keys first, then the black keys on top.
    let white_semis = [0u8, 2, 4, 5, 7, 9, 11, 12, 14, 16, 17];
    for (i, key) in whites.iter().enumerate() {
        let rect = Rect::from_min_size(
            Pos2::new(piano_x + i as f32 * KEY_W, piano_y),
            egui::vec2(KEY_W - 1.0, KEY_H),
        );
        piano_key(ui, typing, rect, *key, white_semis[i], false);
    }
    // Black keys sit between white ones: after C, D, F, G, A, C, D.
    let blacks = [
        (Key::W, 1u8, 0usize),
        (Key::E, 3, 1),
        (Key::T, 6, 3),
        (Key::Y, 8, 4),
        (Key::U, 10, 5),
        (Key::O, 13, 7),
        (Key::P, 15, 8),
    ];
    for (key, semi, after) in blacks {
        let rect = Rect::from_min_size(
            Pos2::new(
                piano_x + (after as f32 + 1.0) * KEY_W - KEY_W * 0.3,
                piano_y,
            ),
            egui::vec2(KEY_W * 0.6, KEY_H * 0.62),
        );
        piano_key(ui, typing, rect, key, semi, true);
    }

    // Octave and Velocity.
    let row3 = piano_y + KEY_H + 18.0;
    let gold = Color32::from_rgb(0xcf, 0x9a, 0x0a);
    let orange = Color32::from_rgb(0xd1, 0x5a, 0x0a);
    label(
        ui,
        Pos2::new(origin.x + PAD, row3 + 20.0),
        format!(
            "{}: {}",
            crate::i18n::tr("Octave"),
            octave_name(typing.octave())
        ),
    );
    let mut x = origin.x + 96.0 + PAD;
    for (key, caption, action) in [
        (Key::Z, "-", Action::OctaveDown),
        (Key::X, "+", Action::OctaveUp),
    ] {
        let lit = typing.is_down(action);
        small_key(
            ui,
            typing,
            Rect::from_min_size(Pos2::new(x, row3), small),
            key,
            caption,
            gold,
            action,
            lit,
        );
        x += small.x + 2.0;
    }
    x += 14.0;
    for (key, caption, action) in [
        (Key::C, "-", Action::VelocityDown),
        (Key::V, "+", Action::VelocityUp),
    ] {
        let lit = typing.is_down(action);
        small_key(
            ui,
            typing,
            Rect::from_min_size(Pos2::new(x, row3), small),
            key,
            caption,
            orange,
            action,
            lit,
        );
        x += small.x + 2.0;
    }
    label(
        ui,
        Pos2::new(x + 14.0, row3 + 20.0),
        format!("{}: {}", crate::i18n::tr("Velocity"), typing.velocity()),
    );
}

/// The Pads Mode window: a four-by-four grid, bottom-left first, with the bank and velocity
/// keys under it. The selected Drum Machine's pads are named when it has one.
fn draw_pads(ui: &mut Ui, typing: &mut MusicalTyping) {
    let gap = 6.0;
    let pw = 118.0;
    let ph = 58.0;
    let width = 4.0 * pw + 3.0 * gap + 2.0 * PAD;
    let height = 34.0 + 4.0 * ph + 3.0 * gap + 46.0 + 2.0 * PAD;
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let origin = area.min;
    let muted = crate::theme::TEXT_MUTED;
    let start = typing.pad_start_note();
    let last = (u16::from(start) + 15).min(127) as u8;

    let context = if typing.drum_pad_labels.is_some() {
        crate::i18n::tr("Drum Machine")
    } else if typing.sampler_track {
        crate::i18n::tr("Sampler")
    } else {
        crate::i18n::tr("Instrument")
    };
    ui.painter().text(
        Pos2::new(origin.x + PAD, origin.y + 12.0),
        Align2::LEFT_CENTER,
        format!(
            "{context}  {} {}/{}  {} - {}",
            crate::i18n::tr("Bank"),
            typing.pad_bank() + 1,
            PAD_BANKS,
            crate::step_editor::note_name(start),
            crate::step_editor::note_name(last),
        ),
        FontId::proportional(12.0),
        muted,
    );

    let grid_top = origin.y + 30.0;
    for pad in 0..PAD_KEYS.len() {
        let col = pad % 4;
        let row_from_bottom = pad / 4;
        let rect = Rect::from_min_size(
            Pos2::new(
                origin.x + PAD + col as f32 * (pw + gap),
                grid_top + (3 - row_from_bottom) as f32 * (ph + gap),
            ),
            egui::vec2(pw, ph),
        );
        let action = Action::Pad(pad as u8);
        let resp = ui.interact(
            rect,
            ui.scope_id().with(("mt_pad", pad)),
            Sense::click_and_drag(),
        );
        mouse(typing, &resp, action);
        let note = typing.pad_note(pad);
        let lit = note.is_some_and(|n| typing.is_pad_down(n));
        let in_range = note.is_some();
        let name = match (typing.pad_bank(), &typing.drum_pad_labels) {
            (0, Some(labels)) => labels[pad].clone(),
            _ => note
                .map(crate::step_editor::note_name)
                .unwrap_or_else(|| "-".to_string()),
        };
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                lit,
                format!(
                    "{} {}",
                    name,
                    note.map_or_else(String::new, crate::step_editor::note_name)
                ),
            )
        });
        let g = ui.painter_at(rect);
        let fill = if lit || resp.is_pointer_button_down_on() {
            crate::theme::accent()
        } else {
            crate::theme::active_tokens().well_bg
        };
        let fill = if in_range {
            fill
        } else {
            fill.gamma_multiply(0.38)
        };
        g.rect_filled(rect, 6.0, fill);
        g.rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0, crate::theme::active_tokens().border),
            StrokeKind::Inside,
        );
        let text = if in_range {
            crate::theme::TEXT
        } else {
            crate::theme::TEXT_MUTED
        };
        g.text(
            rect.left_top() + egui::vec2(9.0, 16.0),
            Align2::LEFT_CENTER,
            &name,
            FontId::proportional(12.5),
            text,
        );
        if let Some(note) = note {
            g.text(
                rect.left_bottom() + egui::vec2(9.0, -13.0),
                Align2::LEFT_CENTER,
                crate::step_editor::note_name(note),
                FontId::proportional(10.5),
                crate::theme::TEXT_MUTED,
            );
        }
        g.text(
            rect.right_top() + egui::vec2(-9.0, 16.0),
            Align2::RIGHT_CENTER,
            PAD_LETTERS[pad],
            FontId::proportional(11.0),
            crate::theme::TEXT_MUTED,
        );
    }

    // Bank ( , . ) and velocity ( - = ) keys, and the sustain pedal (Tab).
    let row_y = grid_top + 4.0 * ph + 3.0 * gap + 12.0;
    let small = egui::vec2(48.0, 34.0);
    let mut x = origin.x + PAD;
    for (key, caption, action) in [
        (Key::Comma, "-", Action::BankDown),
        (Key::Period, "+", Action::BankUp),
    ] {
        small_key(
            ui,
            typing,
            Rect::from_min_size(Pos2::new(x, row_y), small),
            key,
            caption,
            crate::theme::selection(),
            action,
            typing.is_down(action),
        );
        x += small.x + 2.0;
    }
    ui.painter().text(
        Pos2::new(x + 8.0, row_y + small.y * 0.5),
        Align2::LEFT_CENTER,
        format!(
            "{}: {}/{}",
            crate::i18n::tr("Bank"),
            typing.pad_bank() + 1,
            PAD_BANKS
        ),
        FontId::proportional(12.0),
        muted,
    );
    x += 104.0;
    for (key, caption, action) in [
        (Key::Minus, "-", Action::VelocityDown),
        (Key::Equals, "+", Action::VelocityUp),
    ] {
        small_key(
            ui,
            typing,
            Rect::from_min_size(Pos2::new(x, row_y), small),
            key,
            caption,
            crate::theme::selection(),
            action,
            typing.is_down(action),
        );
        x += small.x + 2.0;
    }
    ui.painter().text(
        Pos2::new(x + 8.0, row_y + small.y * 0.5),
        Align2::LEFT_CENTER,
        format!("{}: {}", crate::i18n::tr("Velocity"), typing.velocity()),
        FontId::proportional(12.0),
        muted,
    );
    x += 96.0;
    let sustain_rect = Rect::from_min_size(Pos2::new(x, row_y), egui::vec2(76.0, 34.0));
    small_key(
        ui,
        typing,
        sustain_rect,
        Key::Tab,
        crate::i18n::tr("sustain"),
        crate::theme::selection(),
        Action::Sustain,
        typing.sustaining(),
    );
}

/// One piano key: its letter at the bottom; it lights while played, by key or mouse.
fn piano_key(ui: &mut Ui, typing: &mut MusicalTyping, rect: Rect, key: Key, semi: u8, black: bool) {
    let action = Action::Note(semi);
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("mt_key", key.name())),
        Sense::click_and_drag(),
    );
    mouse(typing, &resp, action);
    let lit = typing.is_down(action);
    let note = (i32::from(typing.octave) + 2) * 12 + i32::from(semi);
    let in_range = note >= i32::from(typing.key_limit.0) && note <= i32::from(typing.key_limit.1);
    let g = ui.painter_at(rect.expand(1.0));
    let base_fill = if lit {
        crate::theme::accent()
    } else if black {
        BLACK
    } else {
        WHITE
    };
    g.rect_filled(
        rect,
        3.0,
        if in_range {
            base_fill
        } else {
            base_fill.gamma_multiply(0.38)
        },
    );
    g.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0, Color32::from_gray(0x55)),
        StrokeKind::Inside,
    );
    let text_col = if black || lit {
        Color32::WHITE
    } else {
        Color32::from_gray(0x33)
    };
    g.text(
        rect.center_bottom() + egui::vec2(0.0, -14.0),
        Align2::CENTER_CENTER,
        key_label(key),
        FontId::proportional(14.0),
        if in_range {
            text_col
        } else {
            text_col.gamma_multiply(0.42)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typing() -> MusicalTyping {
        let mut t = MusicalTyping::new();
        t.open = true;
        t
    }

    fn on(pitch: u8, vel: u8) -> LiveNote {
        LiveNote::On { pitch, vel }
    }

    #[test]
    fn the_home_row_plays_the_white_keys_and_the_row_above_the_black_ones() {
        let semis: Vec<u8> = [
            Key::A,
            Key::S,
            Key::D,
            Key::F,
            Key::G,
            Key::H,
            Key::J,
            Key::K,
            Key::L,
            Key::Semicolon,
            Key::Quote,
        ]
        .into_iter()
        .filter_map(action_of)
        .map(|a| if let Action::Note(s) = a { s } else { 255 })
        .collect();
        // C D E F G A B C D E F: the white keys.
        assert_eq!(semis, vec![0, 2, 4, 5, 7, 9, 11, 12, 14, 16, 17]);
        let blacks: Vec<u8> = [Key::W, Key::E, Key::T, Key::Y, Key::U, Key::O, Key::P]
            .into_iter()
            .filter_map(action_of)
            .map(|a| if let Action::Note(s) = a { s } else { 255 })
            .collect();
        assert_eq!(blacks, vec![1, 3, 6, 8, 10, 13, 15]);
        // Every note key is a different semitone and nothing else is.
        let mut all: Vec<u8> = NOTE_KEYS.iter().map(|(_, s)| *s).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 18);
        assert_eq!(action_of(Key::Q), None);
        assert_eq!(action_of(Key::Space), None, "Space stays the transport's");
        assert_eq!(action_of(Key::Z), Some(Action::OctaveDown));
        assert_eq!(action_of(Key::Tab), Some(Action::Sustain));
    }

    #[test]
    fn a_key_plays_a_note_at_the_octave_and_velocity_and_ends_it_when_it_comes_up() {
        let mut t = typing();
        t.press(Source::Key(Key::A), Action::Note(0));
        // Octave 3 is middle C (60); the default velocity is 93.
        assert_eq!(t.take(), vec![on(60, 93)]);
        t.press(Source::Key(Key::J), Action::Note(11));
        assert_eq!(t.take(), vec![on(71, 93)]);
        t.release(Source::Key(Key::A));
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 60 }]);
        // A key held down does not start again, and one that was never down ends nothing.
        t.press(Source::Key(Key::J), Action::Note(11));
        t.release(Source::Key(Key::Q));
        assert!(t.take().is_empty());
    }

    #[test]
    fn the_child_keyboard_plays_with_root_unfocused_and_flushes_without_disarming() {
        let mut t = typing();
        t.press(Source::Key(Key::J), Action::Note(11));
        assert_eq!(t.take(), vec![on(71, 93)]);
        t.read_web_keys(
            true,
            [WebKey::Focus, WebKey::Down(Key::J), WebKey::Down(Key::A)],
        );
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 71 }, on(60, 93)]);
        t.read_web_keys(
            true,
            [WebKey::Up(Key::J), WebKey::Down(Key::J), WebKey::Up(Key::J)],
        );
        assert_eq!(t.take(), vec![on(71, 93), LiveNote::Off { pitch: 71 }]);
        let ctx = egui::Context::default();
        ctx.begin_pass(egui::RawInput {
            focused: false,
            ..Default::default()
        });
        t.read_keys(&ctx);
        assert!(
            t.take().is_empty(),
            "root blur must not end a child note every frame"
        );
        t.read_web_keys(false, [WebKey::Blur, WebKey::Down(Key::J)]);
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 60 }]);
        assert!(t.open);
        t.read_web_keys(true, WebKey::parse("down Semicolon"));
        t.read_web_keys(true, WebKey::parse("up Semicolon"));
        assert_eq!(t.take(), vec![on(76, 93), LiveNote::Off { pitch: 76 }]);
        assert_eq!(WebKey::parse("down KeyQ"), None);
        assert_eq!(WebKey::parse("down Tab"), None);
        let mut output = ctx.end_pass();
        output.textures_delta.clear();
    }

    #[test]
    fn the_octave_keys_move_the_keyboard_and_a_held_note_ends_on_the_note_it_started() {
        let mut t = typing();
        t.press(Source::Key(Key::A), Action::Note(0));
        t.take();
        t.press(Source::Key(Key::X), Action::OctaveUp);
        t.release(Source::Key(Key::X));
        assert_eq!(t.octave(), 4);
        t.release(Source::Key(Key::A));
        assert_eq!(
            t.take(),
            vec![LiveNote::Off { pitch: 60 }],
            "the note that started is the one that ends"
        );
        t.press(Source::Key(Key::A), Action::Note(0));
        assert_eq!(t.take(), vec![on(72, 93)]);
        for _ in 0..20 {
            t.press(Source::Key(Key::X), Action::OctaveUp);
            t.release(Source::Key(Key::X));
        }
        assert_eq!(t.octave(), MAX_OCTAVE);
        for _ in 0..20 {
            t.press(Source::Key(Key::Z), Action::OctaveDown);
            t.release(Source::Key(Key::Z));
        }
        assert_eq!(t.octave(), MIN_OCTAVE);
        // At the top a key past note 127 plays nothing; at the bottom note 0 is the first.
        t.release(Source::Key(Key::A));
        t.take();
        t.press(Source::Key(Key::A), Action::Note(0));
        assert_eq!(t.take(), vec![on(0, 93)]);
        for _ in 0..20 {
            t.press(Source::Key(Key::X), Action::OctaveUp);
            t.release(Source::Key(Key::X));
        }
        t.take();
        t.press(Source::Key(Key::Quote), Action::Note(17));
        assert_eq!(
            t.take(),
            vec![on(125, 93)],
            "C7 and 17 semitones is still note 125"
        );
        assert_eq!(octave_name(3), "C3");
        assert_eq!(octave_name(-2), "C-2");
    }

    #[test]
    fn the_velocity_keys_step_within_one_to_127() {
        let mut t = typing();
        for _ in 0..30 {
            t.press(Source::Key(Key::V), Action::VelocityUp);
            t.release(Source::Key(Key::V));
        }
        assert_eq!(t.velocity(), 127);
        for _ in 0..30 {
            t.press(Source::Key(Key::C), Action::VelocityDown);
            t.release(Source::Key(Key::C));
        }
        assert_eq!(t.velocity(), 1);
        t.press(Source::Key(Key::V), Action::VelocityUp);
        assert_eq!(t.velocity(), 6);
        t.release(Source::Key(Key::V));
        t.press(Source::Key(Key::A), Action::Note(0));
        assert_eq!(t.take(), vec![on(60, 6)]);
    }

    #[test]
    fn sustain_holds_released_notes_until_it_is_let_go_and_a_note_struck_again_starts_afresh() {
        let mut t = typing();
        t.press(Source::Key(Key::Tab), Action::Sustain);
        assert!(t.sustaining());
        t.press(Source::Key(Key::A), Action::Note(0));
        t.press(Source::Key(Key::S), Action::Note(2));
        t.release(Source::Key(Key::A));
        t.release(Source::Key(Key::S));
        assert_eq!(
            t.take(),
            vec![LiveNote::Sustain { val: 127 }, on(60, 93), on(62, 93)],
            "no note ended: the pedal is down (and the pedal itself is a live note)"
        );
        // The held note is struck again: it ends and starts.
        t.press(Source::Key(Key::A), Action::Note(0));
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 60 }, on(60, 93)]);
        t.release(Source::Key(Key::A));
        assert!(t.take().is_empty());
        t.release(Source::Key(Key::Tab));
        let taken = t.take();
        assert_eq!(
            taken.first(),
            Some(&LiveNote::Sustain { val: 0 }),
            "the pedal comes up before the notes it held end"
        );
        let mut ended: Vec<u8> = taken
            .into_iter()
            .filter_map(|n| {
                if let LiveNote::Off { pitch } = n {
                    Some(pitch)
                } else {
                    None
                }
            })
            .collect();
        ended.sort_unstable();
        assert_eq!(ended, vec![60, 62]);
        assert!(!t.sustaining());
        // A note held when the pedal comes up is not cut.
        t.press(Source::Key(Key::Tab), Action::Sustain);
        t.press(Source::Key(Key::D), Action::Note(4));
        t.take();
        t.release(Source::Key(Key::Tab));
        assert_eq!(
            t.take(),
            vec![LiveNote::Sustain { val: 0 }],
            "only the pedal comes up: the key is still down"
        );
        t.release(Source::Key(Key::D));
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 64 }]);
    }

    #[test]
    fn pitch_bend_springs_back_and_both_keys_are_the_centre_and_modulation_sets_its_steps() {
        let mut t = typing();
        t.press(Source::Key(Key::Num2), Action::BendUp);
        assert_eq!(t.take(), vec![LiveNote::Bend { val: 16383 }]);
        t.press(Source::Key(Key::Num1), Action::BendDown);
        assert_eq!(t.take(), vec![LiveNote::Bend { val: 8192 }]);
        t.release(Source::Key(Key::Num2));
        assert_eq!(t.take(), vec![LiveNote::Bend { val: 1 }]);
        t.release(Source::Key(Key::Num1));
        assert_eq!(t.take(), vec![LiveNote::Bend { val: 8192 }]);
        assert_eq!(t.bend(), 8192);
        let mut got = Vec::new();
        for (key, step) in [(Key::Num4, 1), (Key::Num8, 5), (Key::Num3, 0)] {
            t.press(Source::Key(key), Action::Modulation(step));
            t.release(Source::Key(key));
            got.extend(t.take());
        }
        assert_eq!(
            got,
            vec![
                LiveNote::Modulation { val: 25 },
                LiveNote::Modulation { val: 127 },
                LiveNote::Modulation { val: 0 }
            ]
        );
    }

    #[test]
    fn the_mouse_plays_the_same_actions_and_key_and_mouse_on_one_note_keep_it_sounding() {
        let mut t = typing();
        t.press(Source::Mouse(Action::Note(0)), Action::Note(0));
        t.press(Source::Key(Key::A), Action::Note(0));
        assert_eq!(t.take(), vec![on(60, 93), on(60, 93)]);
        t.release(Source::Mouse(Action::Note(0)));
        assert!(t.take().is_empty(), "the key still holds it");
        t.release(Source::Key(Key::A));
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 60 }]);
    }

    #[test]
    fn releasing_everything_ends_every_note_the_bend_and_the_pedal() {
        let mut t = typing();
        t.press(Source::Key(Key::Tab), Action::Sustain);
        t.press(Source::Key(Key::A), Action::Note(0));
        t.press(Source::Key(Key::S), Action::Note(2));
        t.release(Source::Key(Key::A));
        t.press(Source::Key(Key::Num2), Action::BendUp);
        t.take();
        t.release_all();
        let out = t.take();
        assert!(
            out.contains(&LiveNote::Off { pitch: 60 })
                && out.contains(&LiveNote::Off { pitch: 62 }),
            "{out:?}"
        );
        assert!(out.contains(&LiveNote::Bend { val: 8192 }));
        assert!(!t.sustaining());
        assert_eq!(t.bend(), 8192);
        assert!(!t.is_down(Action::Note(2)));
    }

    /// A frame of events through a real egui context.
    fn key_event(key: Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn keys_from_egui_play_while_open_and_nothing_is_taken_when_closed_or_with_ctrl() {
        let mut h = crate::ui_test::Harness::new(400.0, 300.0);
        let mut t = MusicalTyping::new();
        // Closed: a key does nothing.
        h.frame(vec![key_event(Key::A, true, egui::Modifiers::NONE)], |ui| {
            t.read_keys(ui.ctx())
        });
        assert!(t.take().is_empty());
        h.frame(
            vec![key_event(Key::A, false, egui::Modifiers::NONE)],
            |ui| t.read_keys(ui.ctx()),
        );
        t.open = true;
        h.frame(vec![key_event(Key::A, true, egui::Modifiers::NONE)], |ui| {
            t.read_keys(ui.ctx())
        });
        assert_eq!(t.take(), vec![on(60, 93)]);
        h.frame(
            vec![key_event(Key::A, false, egui::Modifiers::NONE)],
            |ui| t.read_keys(ui.ctx()),
        );
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 60 }]);
        // Ctrl+A is the app's own command, not a note.
        h.frame(vec![key_event(Key::S, true, egui::Modifiers::CTRL)], |ui| {
            t.read_keys(ui.ctx())
        });
        assert!(t.take().is_empty());
        // The window closes with a key down: it is let go.
        h.frame(vec![key_event(Key::D, true, egui::Modifiers::NONE)], |ui| {
            t.read_keys(ui.ctx())
        });
        t.take();
        t.open = false;
        h.frame(vec![], |ui| t.read_keys(ui.ctx()));
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 64 }]);
    }

    #[test]
    fn native_focus_loss_releases_held_notes_without_disarming_and_reentry_plays() {
        let mut h = crate::ui_test::Harness::new(400.0, 300.0);
        let mut t = typing();
        let key = |key, pressed| key_event(key, pressed, egui::Modifiers::NONE);
        h.frame(
            vec![key(Key::A, true), key(Key::Tab, true), key(Key::A, false)],
            |ui| {
                t.read_keys(ui.ctx());
            },
        );
        assert_eq!(
            t.take(),
            vec![on(60, 93), LiveNote::Sustain { val: 127 }],
            "the pedal is recorded alongside the held note"
        );
        let _ = h.ctx.run_ui(
            egui::RawInput {
                focused: false,
                events: vec![egui::Event::WindowFocused(false)],
                ..Default::default()
            },
            |ui| t.read_keys(ui.ctx()),
        );
        assert_eq!(
            t.take(),
            vec![LiveNote::Sustain { val: 0 }, LiveNote::Off { pitch: 60 }]
        );
        assert!(t.open);
        h.frame(
            vec![egui::Event::WindowFocused(true), key(Key::S, true)],
            |ui| t.read_keys(ui.ctx()),
        );
        assert_eq!(t.take(), vec![on(62, 93)]);
    }

    #[test]
    fn physical_binding_survives_a_different_logical_key_and_does_not_eat_shortcuts() {
        let mut h = crate::ui_test::Harness::new(400.0, 300.0);
        let mut t = typing();
        let ctrl = key_event(Key::A, true, egui::Modifiers::CTRL);
        h.frame(
            vec![
                egui::Event::Key {
                    key: Key::Q,
                    physical_key: Some(Key::A),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                ctrl.clone(),
            ],
            |ui| {
                t.read_keys(ui.ctx());
                assert!(ui.input(|i| i.events.contains(&ctrl)));
            },
        );
        assert_eq!(t.take(), vec![on(60, 93)]);
        h.frame(
            vec![key_event(Key::A, false, egui::Modifiers::NONE)],
            |ui| t.read_keys(ui.ctx()),
        );
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 60 }]);
    }

    #[test]
    fn the_window_draws_with_and_without_an_instrument_and_looking_plays_nothing() {
        let mut h = crate::ui_test::Harness::new(900.0, 600.0);
        let mut t = typing();
        for name in [Some("Inst 1"), None] {
            for _ in 0..3 {
                h.frame(vec![], |ui| show(ui.ctx(), &mut t, name));
            }
        }
        assert!(t.open, "it stays open");
        assert!(t.take().is_empty());
        t.open = false;
        h.frame(vec![], |ui| show(ui.ctx(), &mut t, Some("Inst 1")));
    }

    #[test]
    fn pads_mode_plays_bottom_left_first_with_bank_offset_and_velocity() {
        let mut t = typing();
        t.set_mode(Mode::Pads);
        assert_eq!(t.pad_note(0), Some(PAD_FIRST_KEY));
        assert_eq!(t.pad_note(15), Some(51));
        // The Echoes Play Surface drum key layout, bottom-left pad first.
        for (key, pad, note) in [
            (Key::Z, 0u8, 36u8),
            (Key::X, 1, 37),
            (Key::V, 3, 39),
            (Key::A, 4, 40),
            (Key::F, 7, 43),
            (Key::Q, 8, 44),
            (Key::R, 11, 47),
            (Key::Num1, 12, 48),
            (Key::Num4, 15, 51),
        ] {
            assert_eq!(t.key_action(key), Some(Action::Pad(pad)));
            t.press(Source::Key(key), Action::Pad(pad));
            assert_eq!(t.take(), vec![on(note, 93)]);
            t.release(Source::Key(key));
            assert_eq!(t.take(), vec![LiveNote::Off { pitch: note }]);
        }
        // Bank up and down by sixteen notes, clamped to the MIDI range.
        t.press(Source::Key(Key::Period), Action::BankUp);
        t.release(Source::Key(Key::Period));
        assert_eq!(t.pad_bank(), 1);
        assert_eq!(t.pad_note(0), Some(52));
        t.press(Source::Key(Key::A), Action::Pad(4));
        assert_eq!(t.take(), vec![on(56, 93)]);
        t.release(Source::Key(Key::A));
        t.take();
        for _ in 0..10 {
            t.press(Source::Key(Key::Period), Action::BankUp);
            t.release(Source::Key(Key::Period));
        }
        assert_eq!(t.pad_bank(), PAD_BANKS - 1);
        assert_eq!(t.pad_note(11), Some(127));
        assert_eq!(t.pad_note(12), None, "past the top of the MIDI range");
        for _ in 0..10 {
            t.press(Source::Key(Key::Comma), Action::BankDown);
            t.release(Source::Key(Key::Comma));
        }
        assert_eq!(t.pad_bank(), 0);
        // Velocity keys are - and = while the pads are showing.
        t.press(Source::Key(Key::Minus), Action::VelocityDown);
        t.release(Source::Key(Key::Minus));
        assert_eq!(t.velocity(), 88);
        t.press(Source::Key(Key::Equals), Action::VelocityUp);
        t.release(Source::Key(Key::Equals));
        assert_eq!(t.velocity(), 93);
        t.press(Source::Key(Key::Z), Action::Pad(0));
        assert_eq!(t.take(), vec![on(36, 93)]);
        // Switching mode lets go of the held pad and clears its suppression.
        t.set_mode(Mode::Keys);
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 36 }]);
        assert_eq!(t.key_action(Key::Z), Some(Action::OctaveDown));
    }

    #[test]
    fn pads_keep_sustain_recording_and_ignore_repeat_and_release_on_focus_loss() {
        let mut t = typing();
        t.set_mode(Mode::Pads);
        t.press(Source::Key(Key::Tab), Action::Sustain);
        t.press(Source::Key(Key::A), Action::Pad(4));
        t.release(Source::Key(Key::A));
        assert_eq!(
            t.take(),
            vec![LiveNote::Sustain { val: 127 }, on(40, 93)],
            "the pedal is recorded as a live note in Pads Mode too"
        );
        t.release(Source::Key(Key::Tab));
        assert_eq!(
            t.take(),
            vec![LiveNote::Sustain { val: 0 }, LiveNote::Off { pitch: 40 }]
        );

        let mut h = crate::ui_test::Harness::new(900.0, 600.0);
        let mut t = typing();
        t.set_mode(Mode::Pads);
        let press = egui::Event::Key {
            key: Key::Z,
            physical_key: Some(Key::Z),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let repeat = egui::Event::Key {
            key: Key::Z,
            physical_key: Some(Key::Z),
            pressed: true,
            repeat: true,
            modifiers: egui::Modifiers::NONE,
        };
        h.frame(vec![press, repeat.clone(), repeat], |ui| {
            t.read_keys(ui.ctx())
        });
        assert_eq!(
            t.take(),
            vec![on(36, 93)],
            "Wayland key repeats must not retrigger a held pad"
        );
        let _ = h.ctx.run_ui(
            egui::RawInput {
                focused: false,
                events: vec![egui::Event::WindowFocused(false)],
                ..Default::default()
            },
            |ui| t.read_keys(ui.ctx()),
        );
        assert_eq!(t.take(), vec![LiveNote::Off { pitch: 36 }]);
        assert!(t.open);
        assert!(!t.is_pad_down(36));
        // Re-entry after the focus loss needs a fresh key press: the still-held key is
        // suppressed until it comes up.
        h.frame(
            vec![
                egui::Event::WindowFocused(true),
                egui::Event::Key {
                    key: Key::Z,
                    physical_key: Some(Key::Z),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ui| t.read_keys(ui.ctx()),
        );
        assert!(t.take().is_empty());
        h.frame(
            vec![egui::Event::Key {
                key: Key::Z,
                physical_key: Some(Key::Z),
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ui| t.read_keys(ui.ctx()),
        );
        h.frame(
            vec![egui::Event::Key {
                key: Key::Z,
                physical_key: Some(Key::Z),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ui| t.read_keys(ui.ctx()),
        );
        assert_eq!(t.take(), vec![on(36, 93)]);
    }

    #[test]
    fn the_pads_window_draws_with_drum_names_and_plays_nothing_on_hover() {
        let mut h = crate::ui_test::Harness::new(900.0, 700.0);
        let mut t = typing();
        t.set_mode(Mode::Pads);
        t.set_pad_track(
            Some(std::array::from_fn(|i| format!("Pad {}", i + 1))),
            false,
        );
        for _ in 0..3 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut t, Some("Drums")));
        }
        assert_eq!(t.mode(), Mode::Pads);
        assert!(t.take().is_empty());
        t.set_mode(Mode::Keys);
        t.set_pad_track(None, true);
        h.frame(vec![], |ui| show(ui.ctx(), &mut t, Some("Sampler")));
        assert!(t.take().is_empty());
    }
}
