// SPDX-License-Identifier: GPL-3.0-or-later
//! Dōri's real-time adapter for the instrument engines from
//! bramble-apps/echoes-pro-studio (GPL-3.0, pinned in the workspace manifest).

use lg_dsp::Instrument;
use lg_synth::{alchemy, alchemy_mod, clav, efm1, ep, es1, es2, es_emp, mellotron, organ};
use lg_synth::{retro, sampler, sculpture, studio, studio_bass, studio_piano};
use std::collections::BTreeMap;
use std::path::Path;

pub use lg_dsp::{Param, Unit};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Alchemist,
    Sculptor,
    RetroPoly,
    MonoOne,
    Trio,
    Ensemble,
    BassMono,
    PolySix,
    FmTwo,
    ElectricKeys,
    Clav,
    Tonewheel,
    TapeKeys,
    Piano,
    Strings,
    Horns,
    Bass,
    PhysicalPiano,
}

impl Kind {
    pub const ALL: [Self; 18] = [
        Self::Alchemist,
        Self::Sculptor,
        Self::RetroPoly,
        Self::MonoOne,
        Self::Trio,
        Self::Ensemble,
        Self::BassMono,
        Self::PolySix,
        Self::FmTwo,
        Self::ElectricKeys,
        Self::Clav,
        Self::Tonewheel,
        Self::TapeKeys,
        Self::Piano,
        Self::Strings,
        Self::Horns,
        Self::Bass,
        Self::PhysicalPiano,
    ];

    /// Stable project identifier, independent of the display language.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Alchemist => "alchemist",
            Self::Sculptor => "sculptor",
            Self::RetroPoly => "retro-poly",
            Self::MonoOne => "mono-one",
            Self::Trio => "trio-synth",
            Self::Ensemble => "ensemble-synth",
            Self::BassMono => "bass-mono",
            Self::PolySix => "poly-six",
            Self::FmTwo => "fm-two",
            Self::ElectricKeys => "vintage-electric-keys",
            Self::Clav => "pickup-clav",
            Self::Tonewheel => "tonewheel",
            Self::TapeKeys => "tape-keys",
            Self::Piano => "studio-piano",
            Self::Strings => "studio-strings",
            Self::Horns => "studio-horns",
            Self::Bass => "studio-bass",
            Self::PhysicalPiano => "physical-piano",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// Parameter definitions (including hidden patch and modulation state); initializes metadata
    /// on the caller's thread the first time.
    pub fn parameters(self) -> &'static [Param] {
        match self {
            Self::Alchemist => alchemy::all_params(),
            Self::Sculptor => sculpture::params_table(),
            Self::RetroPoly => retro::PARAMS,
            Self::MonoOne => es1::PARAMS,
            Self::Trio => es2::PARAMS,
            Self::Ensemble => es_emp::PARAMS_E,
            Self::BassMono => es_emp::PARAMS_M,
            Self::PolySix => es_emp::PARAMS_P,
            Self::FmTwo => efm1::PARAMS,
            Self::ElectricKeys => ep::PARAMS,
            Self::Clav => clav::PARAMS,
            Self::Tonewheel => organ::params(),
            Self::TapeKeys => mellotron::PARAMS,
            Self::Piano => studio_piano::PARAMS,
            Self::Strings => studio::params(studio::Kind::Strings),
            Self::Horns => studio::params(studio::Kind::Horns),
            Self::Bass => studio_bass::params(),
            Self::PhysicalPiano => crate::physical_piano::PARAMS,
        }
    }

    pub fn parameter(self, id: u32) -> Option<&'static Param> {
        if let Some(id) = id.checked_sub(SAMPLE_PARAM) {
            return self
                .accepts_sample_map()
                .then(|| sample_parameters().iter().find(|p| p.id == id))
                .flatten();
        }
        self.parameters().iter().find(|p| p.id == id)
    }

    pub const fn accepts_sample_map(self) -> bool {
        matches!(
            self,
            Self::ElectricKeys
                | Self::Clav
                | Self::Tonewheel
                | Self::TapeKeys
                | Self::Piano
                | Self::Strings
                | Self::Horns
                | Self::Bass
        )
    }

    /// The installed recordings used by the studio instruments; vintage instruments also
    /// accept a user-supplied key and velocity map.
    pub const fn factory_sample(self) -> Option<&'static str> {
        match self {
            Self::Piano => Some("piano-grand"),
            Self::Strings => Some("strings-section"),
            Self::Horns => Some("brass-section"),
            Self::Bass => Some("bass-electric"),
            _ => None,
        }
    }

    pub fn factory_map(self) -> Option<(&'static str, u8)> {
        let sound = lg_sounds::find(self.factory_sample()?)?;
        Some((sound.sfz, sound.polyphony))
    }

    fn modeled(self, rate: f32) -> Box<dyn Instrument> {
        match self {
            Self::Alchemist => Box::new(alchemy::Alchemy::new(rate)),
            Self::Sculptor => Box::new(sculpture::Sculpture::new(rate)),
            Self::RetroPoly => Box::new(retro::RetroSynth::new(rate)),
            Self::MonoOne => Box::new(es1::Es1::new(rate)),
            Self::Trio => Box::new(es2::Es2::new(rate)),
            Self::Ensemble => Box::new(es_emp::EsSmall::new(es_emp::Model::E, rate)),
            Self::BassMono => Box::new(es_emp::EsSmall::new(es_emp::Model::M, rate)),
            Self::PolySix => Box::new(es_emp::EsSmall::new(es_emp::Model::P, rate)),
            Self::FmTwo => Box::new(efm1::Efm1::new(rate)),
            Self::ElectricKeys => Box::new(ep::VintageKeysEp::new(rate)),
            Self::Clav => Box::new(clav::VintageClav::new(rate)),
            Self::Tonewheel => Box::new(organ::TonewheelB3::new(rate)),
            Self::TapeKeys => Box::new(mellotron::VintageMellotron::new(rate)),
            Self::Piano => Box::new(studio_piano::StudioPianoInst::with_samples(rate, false)),
            Self::Strings => Box::new(studio::StudioSection::with_samples(
                studio::Kind::Strings,
                rate,
                false,
            )),
            Self::Horns => Box::new(studio::StudioSection::with_samples(
                studio::Kind::Horns,
                rate,
                false,
            )),
            Self::Bass => Box::new(studio_bass::StudioBassInst::with_samples(rate, false)),
            Self::PhysicalPiano => Box::new(crate::physical_piano::PhysicalPiano::build_default(
                (rate.round() as u32).max(16_000),
            )),
        }
    }

    /// Structural changes that can resize a model or prepare a wavetable stay off-thread.
    pub fn live_parameter(self, id: u32) -> bool {
        if id >= SAMPLE_PARAM {
            return self.accepts_sample_map() && id < SAMPLE_PARAM + 13;
        }
        match self {
            Self::Alchemist => {
                matches!(id, 1..=103 | 277..=280 | 293..=316)
                    || (alchemy_mod::ROUTE..alchemy_mod::ROUTE + alchemy_mod::ROUTES as u32 * 8)
                        .contains(&id)
            }
            Self::RetroPoly => !matches!(
                id,
                retro::WAVETABLE | retro::TABLE_SOURCE | retro::USER_TABLE
            ),
            // Changing the room model constructs new delay lines.
            Self::Tonewheel => id != 115,
            Self::Piano | Self::Strings | Self::Horns | Self::Bass => id != 0,
            Self::PhysicalPiano => crate::physical_piano::live_parameter(id),
            Self::Sculptor => {
                matches!(id, 9..=12 | 26 | 27 | 37 | 38 | 41 | 43..=45 | 200 | 201 | 203 | 204 | 207)
            }
            _ => true,
        }
    }
}

/// Builds Alchemist sample zones for one frame of a `.wt` wavetable. The frame is looped
/// continuously and rooted at the MIDI key matching its natural frequency at `rate`, so the
/// Sampler element plays it as a band-limited single-cycle wavetable oscillator.
fn alchemist_wavetable_zones(
    frames: &[Vec<f32>],
    frame: usize,
    source: u32,
    rate: u32,
) -> Option<lg_synth::alchemy_zones::ZoneDoc> {
    use lg_synth::alchemy_zones::{Group, ZAudio, Zone, ZoneDoc};
    let frame = frames.get(frame.min(frames.len().checked_sub(1)?))?;
    let n = frame.len();
    if n < 2 || rate == 0 {
        return None;
    }
    let root_hz = rate as f32 / n as f32;
    let key_f = 69.0 + 12.0 * (root_hz / 440.0).log2();
    let key = key_f.round().clamp(0.0, 127.0) as u8;
    let fine = ((key_f - key as f32) * 100.0).clamp(-100.0, 100.0);
    let audio = std::sync::Arc::new(ZAudio {
        ch: vec![frame.clone()],
        rate: rate as f32,
    });
    let mut zone = Zone::new("Wavetable", None, Some(audio), key);
    zone.fine = fine;
    zone.start = 0;
    zone.end = n as u32;
    zone.loop_start = 0;
    zone.loop_end = n as u32;
    let mut group = Group::new("Wavetable");
    group.zones.push(zone);
    let mut doc = ZoneDoc::default();
    doc.src[source.min(3) as usize].groups.push(group);
    Some(doc)
}

pub const SAMPLE_PARAM: u32 = 70_000;
pub fn sample_parameters() -> &'static [Param] {
    &sampler::PARAMS[..13]
}

/// Measures a single Alchemist filter with a small impulse on the calling thread.
pub fn alchemist_filter_impulse(
    filter_type: usize,
    [cutoff, resonance, drive]: [f32; 3],
    rate: u32,
    out: &mut [f32],
) {
    use lg_synth::alchemy_filter::{cutoff_hz, AFilt};
    let mut filter = AFilt::default();
    filter.set(
        filter_type,
        cutoff_hz(cutoff),
        resonance,
        drive,
        rate as f32,
    );
    const IMPULSE: f32 = 0.015625;
    for (i, sample) in out.iter_mut().enumerate() {
        *sample = filter.run(if i == 0 { IMPULSE } else { 0.0 }) / IMPULSE;
    }
}

pub const MOD_ROUTES: usize = alchemy_mod::ROUTES;

/// Target, source, enable, and depth parameter IDs for a row of the Alchemist modulation matrix.
pub fn mod_route(row: usize) -> [u32; 4] {
    [
        alchemy_mod::RT_TARGET,
        alchemy_mod::RT_SRC,
        alchemy_mod::RT_ON,
        alchemy_mod::RT_DEPTH,
    ]
    .map(|field| alchemy_mod::route(row, field))
}

pub fn mod_route_params(row: usize) -> [u32; 8] {
    std::array::from_fn(|field| alchemy_mod::route(row, field as u32))
}

pub fn mod_source(group: u32, index: usize) -> f32 {
    alchemy_mod::code(group, index)
}

pub const MOD_LFO: u32 = alchemy_mod::K_LFO;
pub const MOD_ENVELOPE: u32 = alchemy_mod::K_AHD;
pub const MOD_NOTE: u32 = alchemy_mod::K_NOTE;
pub const MOD_PERFORMANCE: u32 = alchemy_mod::K_PERF;
pub const MOD_MIDI: u32 = alchemy_mod::K_MIDI;

/// Decodes the embedded text preset to native parameter IDs. Asset and plug-in references are
/// not opened: additive and spectral sources use their prepared factory banks.
pub fn alchemist_patch(state: &[u8]) -> Option<BTreeMap<u32, f32>> {
    use lg_synth::logic_state::{self, Kind as PatchKind, LogicState};
    let marker = b"<alchemypreset>";
    let start = state
        .windows(marker.len())
        .position(|bytes| bytes == marker)?;
    let text = &state[start..];
    let mut synth = Kind::Alchemist.modeled(48_000.0);
    {
        let synth = std::cell::RefCell::new(synth.as_mut());
        LogicState::load(
            PatchKind::Alchemy,
            text,
            |id, value| synth.borrow_mut().set(id, value),
            |id| synth.borrow().get(id),
        );
        lg_synth::logic_alch::load(text, &mut |id, value| synth.borrow_mut().set(id, value));
        // Saved wave filenames identify an oscillator shape, not a file to open.
        for source in 0..4 {
            if let Some(name) = logic_state::text_value(text, "SVAShpe", source) {
                let stem = name.rsplit(['/', '\\']).next().unwrap_or(&name);
                let wave = stem.rsplit_once('.').map_or(stem, |(stem, _)| stem);
                if let Some(index) = alchemy::VA_SHAPES
                    .iter()
                    .position(|name| name.eq_ignore_ascii_case(wave))
                {
                    synth.borrow_mut().set(301 + source as u32, index as f32);
                }
            }
        }
    }
    let params = synth
        .params()
        .iter()
        .filter_map(|p| {
            let value = synth.get(p.id);
            (value.is_finite() && value != p.default).then_some((p.id, value))
        })
        .collect();
    Some(params)
}

const BLOCK: usize = 16;

/// Owns all scratch space and voices before it is sent to the audio thread. Rendered blocks
/// are shared by live audition and the offline transport, with at most 15 frames of lookahead.
pub struct Player {
    kind: Kind,
    inst: Box<dyn Instrument>,
    held: [bool; 128],
    expression_held: [Option<u8>; 16],
    left: [f32; BLOCK],
    right: [f32; BLOCK],
    frame: usize,
    bpm: f64,
    sampled: bool,
}

impl Player {
    pub fn modeled(kind: Kind, rate: u32, values: &BTreeMap<u32, f32>) -> Self {
        Self::modeled_with_wavetable(kind, rate, values, None)
    }

    /// Builds a modeled instrument, optionally seeding Alchemist's Sampler element with one
    /// frame of an imported `.wt` wavetable (looped as a single-cycle oscillator).
    pub fn modeled_with_wavetable(
        kind: Kind,
        rate: u32,
        values: &BTreeMap<u32, f32>,
        wavetable: Option<(&[Vec<f32>], usize, u32)>,
    ) -> Self {
        let mut inst: Box<dyn Instrument> = if kind == Kind::Alchemist {
            let mut alchemy = alchemy::Alchemy::new(rate as f32);
            if let Some((frames, frame, source)) = wavetable {
                if let Some(zones) = alchemist_wavetable_zones(frames, frame, source, rate) {
                    alchemy.set_zones(std::sync::Arc::new(zones));
                }
            }
            Box::new(alchemy)
        } else {
            kind.modeled(rate as f32)
        };
        for (&id, &value) in values {
            if id < SAMPLE_PARAM
                && value.is_finite()
                && !(kind == Kind::RetroPoly
                    && matches!(id, retro::TABLE_SOURCE | retro::USER_TABLE))
            {
                if let Some(p) = kind.parameter(id) {
                    inst.set(id, value.clamp(p.min, p.max));
                }
            }
        }
        Self::new(kind, inst, false)
    }

    /// Decodes samples and builds voices before publication. This is a loading-thread call.
    pub fn sampled(
        kind: Kind,
        rate: u32,
        text: &str,
        base: &Path,
        voices: u8,
    ) -> std::io::Result<Self> {
        use lg_dsp::Plugin;
        let zones = sampler::parse_sfz(text, base)?;
        if zones.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "no playable sample zones",
            ));
        }
        let mut inst = sampler::Sampler::new(zones, rate as f32);
        inst.set(13, f32::from(voices));
        Ok(Self::new(kind, Box::new(inst), true))
    }

    pub fn load_sample_controls(&mut self, values: &BTreeMap<u32, f32>) {
        for (&id, &value) in values.range(SAMPLE_PARAM..) {
            self.set_parameter(id, value);
        }
    }

    fn new(kind: Kind, mut inst: Box<dyn Instrument>, sampled: bool) -> Self {
        inst.set_tempo(120.0);
        let mpe = match kind {
            Kind::Alchemist => Some((alchemy::MONO_MODE, alchemy::MONO_BEND)),
            Kind::Sculptor => Some((sculpture::MONO_MODE, sculpture::MONO_BEND)),
            _ => None,
        };
        if let Some((mode, bend)) = mpe {
            inst.set(mode, 1.0);
            inst.set(bend, 48.0);
        }
        Self {
            kind,
            inst,
            held: [false; 128],
            expression_held: [None; 16],
            left: [0.0; BLOCK],
            right: [0.0; BLOCK],
            frame: BLOCK,
            bpm: 120.0,
            sampled,
        }
    }

    /// Changes a live-safe parameter without allocating.
    pub fn set_parameter(&mut self, id: u32, value: f32) {
        if !value.is_finite() || !self.kind.live_parameter(id) {
            return;
        }
        match (self.sampled, id.checked_sub(SAMPLE_PARAM)) {
            (true, Some(id)) => self.inst.set(id, value),
            (false, None) => self.inst.set(id, value),
            _ => {}
        }
    }

    /// Sets the tempo used by tempo-synced modulation.
    pub fn set_tempo(&mut self, bpm: f64) {
        if self.bpm != bpm {
            self.bpm = bpm;
            self.inst.set_tempo(bpm);
        }
    }

    pub(crate) fn note_on(&mut self, pitch: u8, velocity: u8) {
        let pitch = pitch.min(127);
        self.held[usize::from(pitch)] = true;
        self.inst.note_on(pitch, velocity.clamp(1, 127));
    }

    pub(crate) fn note_off(&mut self, pitch: u8) {
        let pitch = pitch.min(127);
        self.held[usize::from(pitch)] = false;
        self.inst.note_off(pitch);
    }

    pub(crate) fn supports_note_expression(&self) -> bool {
        matches!(self.kind, Kind::Alchemist | Kind::Sculptor)
    }

    /// Starts or releases a note on a reserved expression channel.
    pub fn expression_note(&mut self, on: bool, channel: u8, pitch: u8, velocity: u8) {
        let Some(slot) = self.expression_held.get_mut(usize::from(channel)) else {
            return;
        };
        if on {
            *slot = Some(pitch);
            self.inst.note_on_ch(channel, pitch, velocity.clamp(1, 127));
        } else {
            *slot = None;
            self.inst.note_off_ch(channel, pitch);
        }
    }

    /// Updates pitch (cents), slide, and pressure independently on a member channel.
    pub fn note_expression(&mut self, channel: u8, [pitch, slide, pressure]: [Option<i16>; 3]) {
        if let Some(cents) = pitch {
            let bend = (i32::from(cents) * 8192 / 4800).clamp(-8192, 8191) as i16;
            self.inst.pitch_bend_ch(channel, bend);
        }
        if let Some(slide) = slide {
            self.inst
                .controller_ch(channel, 74, slide.clamp(0, 127) as u8);
        }
        if let Some(pressure) = pressure {
            self.inst.pressure_ch(channel, pressure.clamp(0, 127) as u8);
        }
    }

    /// Applies a live MIDI controller, including note resets.
    pub fn control(&mut self, number: u8, value: u16) {
        match number {
            crate::soundfont::PITCH_BEND_CONTROL => {
                self.inst.pitch_bend(value.min(16383) as i16 - 8192)
            }
            120 => {
                self.inst.reset();
                self.held.fill(false);
                self.expression_held.fill(None);
                self.frame = BLOCK;
            }
            123 => self.all_notes_off(),
            0..=127 => self.inst.controller(number, value.min(127) as u8),
            _ => {}
        }
    }

    pub(crate) fn all_notes_off(&mut self) {
        self.inst.controller(64, 0);
        for (channel, note) in self.expression_held.iter_mut().enumerate() {
            if let Some(note) = note.take() {
                self.inst.note_off_ch(channel as u8, note);
            }
        }
        for (note, down) in self.held.iter_mut().enumerate() {
            if std::mem::take(down) {
                self.inst.note_off(note as u8);
            }
        }
    }

    /// Renders the next stereo frame using the player's preallocated scratch space.
    pub fn render(&mut self) -> (f32, f32) {
        if self.frame == BLOCK {
            self.left.fill(0.0);
            self.right.fill(0.0);
            self.inst.render(&mut self.left, &mut self.right);
            self.frame = 0;
        }
        let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
        let out = (clean(self.left[self.frame]), clean(self.right[self.frame]));
        self.frame += 1;
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn exercise(mut player: Player) {
        let peak = assert_no_alloc::assert_no_alloc(|| {
            player.note_on(55, 95);
            player.note_on(60, 115);
            player.note_on(67, 78);
            player.control(1, 45);
            player.control(64, 127);
            player.control(crate::soundfont::PITCH_BEND_CONTROL, 9000);
            player.set_tempo(98.0);
            let mut peak = 0.0f32;
            for _ in 0..4096 {
                let (l, r) = player.render();
                peak = peak.max(l.abs()).max(r.abs());
            }
            player.note_off(60);
            player.all_notes_off();
            player.control(120, 0);
            peak
        });
        assert!(peak > 1e-4, "{} did not sound", player.kind.id());
    }

    #[test]
    fn studio_instrument_playback_does_not_allocate() {
        for kind in Kind::ALL {
            exercise(Player::modeled(kind, 48_000, &BTreeMap::new()));
            let mut player = Player::modeled(kind, 48_000, &BTreeMap::new());
            let params = kind.parameters();
            assert_no_alloc::assert_no_alloc(|| {
                player.note_on(60, 90);
                for param in params
                    .iter()
                    .filter(|p| !p.hidden && kind.live_parameter(p.id))
                {
                    player.set_parameter(param.id, param.max);
                    for _ in 0..BLOCK {
                        let _ = player.render();
                    }
                    player.set_parameter(param.id, param.default);
                }
                player.control(120, 0);
            });
        }
    }

    #[test]
    fn alchemist_modes_and_performance_controls_does_not_allocate() {
        let mut fingerprints = Vec::new();
        for mode in [293, 297, 309, 313] {
            let mut player = Player::modeled(
                Kind::Alchemist,
                48_000,
                &BTreeMap::from([
                    (278, 0.0),
                    (279, 0.0),
                    (280, 0.0),
                    (293, 0.0),
                    (297, 0.0),
                    (309, 0.0),
                    (313, 0.0),
                    (mode, 1.0),
                ]),
            );
            let audio = assert_no_alloc::assert_no_alloc(|| {
                let [target, source, on, depth] = mod_route(0);
                player.set_parameter(target, 91.0);
                player.set_parameter(source, mod_source(MOD_PERFORMANCE, 8));
                player.set_parameter(on, 1.0);
                player.set_parameter(depth, 0.4);
                player.set_parameter(9, 0.8);
                player.set_parameter(10, 0.3);
                player.note_on(60, 100);
                let mut audio = [0.0f32; 1024];
                for frame in &mut audio {
                    *frame = player.render().0;
                }
                audio
            });
            assert!(
                audio.iter().any(|frame| frame.abs() > 1e-4),
                "silent mode {mode}"
            );
            assert!(
                !fingerprints.contains(&audio),
                "duplicate waveform for {mode}"
            );
            fingerprints.push(audio);
            exercise(player);
        }
    }

    #[test]
    fn saved_alchemist_patch_maps_performance_and_source_controls() {
        let patch =
            b"\0<alchemypreset>\nName = Glass\n<perform>\n_Contrl1 = 0.37\n_XyPad1x = 0.775\n\
            <source>\nSOn = 1\nSAdOn = 1\nSSpOn = 0\nSGrOn = 0\nSVAShpe = Basic\\Triangle.raw\n\
            <source>\nSOn = 1\nSAdOn = 0\nSSpOn = 1\nSGrOn = 1\nSFile = Missing.wav\n\
            <filters>\nF1Cut = 0.55 0 1\nType = 6\nId = 8\nModMap = 0\nDepth = 0.7\n";
        let params = alchemist_patch(patch).unwrap();
        assert_eq!(params.get(&1), Some(&0.37));
        assert_eq!(params.get(&9), Some(&0.775));
        assert_eq!(params.get(&293), Some(&1.0));
        assert_eq!((params[&310], params[&314]), (1.0, 1.0));
        assert_eq!(params.get(&301), Some(&3.0));
        let [target, source, enabled, amount] = mod_route(0);
        assert_eq!(params.get(&target), Some(&85.0));
        assert_eq!(params.get(&source), Some(&mod_source(MOD_PERFORMANCE, 8)));
        let on = params
            .get(&enabled)
            .copied()
            .or_else(|| Kind::Alchemist.parameter(enabled).map(|p| p.default));
        assert_eq!(on, Some(1.0));
        assert!((params[&amount] - 0.4).abs() < 1e-6);
        assert!(alchemist_patch(b"not a patch").is_none());
    }

    #[test]
    fn sfz_velocity_layers_and_controls_does_not_allocate() {
        let store = tempfile::tempdir().unwrap();
        for (name, sign) in [("low.wav", 1.0f32), ("high.wav", -1.0)] {
            let path = store.path().join(name);
            crate::flex::write_wav(&path, &[sign * 0.5; 8192], 48_000).unwrap();
        }
        let map = "<region> sample=low.wav key=60 lovel=1 hivel=63\n\
                   <region> sample=high.wav key=60 lovel=64 hivel=127";
        let mut player =
            Player::sampled(Kind::ElectricKeys, 48_000, map, store.path(), 32).unwrap();
        let (low, high, out_of_range) = assert_no_alloc::assert_no_alloc(|| {
            let mut play = |note, vel, gain| {
                player.control(120, 0);
                player.set_parameter(SAMPLE_PARAM, gain);
                player.note_on(note, vel);
                (0..1024).map(|_| player.render().0).sum::<f32>()
            };
            (play(60, 40, -6.0), play(60, 110, 0.0), play(62, 110, 0.0))
        });
        assert!(low > 1.0 && high < -1.0);
        assert_eq!(out_of_range, 0.0);
    }

    #[test]
    fn alchemist_wavetable_frame_plays_without_allocating() {
        let mut values = BTreeMap::new();
        for (id, value) in [
            (277u32, 1.0f32), // Enabled A
            (19, 1.0),        // Volume A
            (99, 1.0),        // Master Volume
            (32_000, 1.0),    // Sampler On A
            (32_004, 1.0),    // Sampler Volume A
            (32_016, 1.0),    // Loop Mode A = Continuous
        ] {
            values.insert(id, value);
        }
        let frame = vec![0.0, 0.5, 1.0, 0.5, 0.0, -0.5, -1.0, -0.5];
        let mut player = Player::modeled_with_wavetable(
            Kind::Alchemist,
            48_000,
            &values,
            Some((std::slice::from_ref(&frame), 0, 0)),
        );
        let peak = assert_no_alloc::assert_no_alloc(|| {
            player.note_on(60, 100);
            let mut peak = 0.0f32;
            for _ in 0..4096 {
                let (l, r) = player.render();
                assert!(l.is_finite() && r.is_finite());
                peak = peak.max(l.abs()).max(r.abs());
            }
            peak
        });
        assert!(peak > 1e-4, "wavetable frame reaches Alchemist output");
    }
}
