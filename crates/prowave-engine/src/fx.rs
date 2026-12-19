//! Effects for the mixer's Audio FX slots (Channel EQ, Compressor, Space Designer, Tape
//! Delay, Chorus, Phaser, Overdrive and a filter).
//!
//! Adapted in part from bramble-apps/echoes-pro-studio (GPL-3.0): amp/cab voicings and
//! pedalboard stages. The 19 passive RC tonestack component values and their bilinear-transform
//! coefficients are original Dōri work rather than Echoes-derived code.
//!
//! An [`Fx`] is made on the UI thread (its delay lines are allocated there) and sent to the
//! audio thread inside a [`Chain`]; `process` then runs sample by sample without allocating.
//! Every effect has up to [`MAX_FX_PARAMS`] parameters in natural units (dB, Hz, ms, 0..1);
//! [`FxKind::params`] lists their names, ranges and defaults, and anything out of range or
//! not finite is clamped, so a damaged project cannot make the output blow up.
use crate::convolver::Convolver;
use crate::dustbowl::DustState;
use crate::hornet::HornetState;
use crate::kestrel_eq::KestrelState;
use crate::mosaic::MosaicState;
use crate::native_fx::NativeFx;
use crate::plugin::{BlockEffect, PluginSlot, PLUGIN_BLOCK};
use crate::plumbline::Plumbline;
use crate::pult_eq::PultState;
use crate::vortex_pulse::VortexState;
use std::f32::consts::{PI, TAU};

/// Most parameters one effect has.
pub const MAX_FX_PARAMS: usize = 48;
/// Most effects in one channel strip.
pub const MAX_INSERTS: usize = 15;

/// The kinds of effect, in the order the mixer's menu lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FxKind {
    ChannelEq,
    Compressor,
    MultiComp,
    Reverb,
    Delay,
    Chorus,
    Phaser,
    Overdrive,
    Filter,
    Gate,
    Limiter,
    MultiEq,
    Amp,
    /// A hosted LADSPA effect (see [`crate::plugin`]). Its parameters are positions from 0
    /// to 1 along each control port's range; the app names and scales them from the plug-in.
    Plugin,
    /// Pult EQ: a Pultec-style tube equaliser (see [`crate::pult_eq`]).
    PultEq,
    /// Kestrel EQ: a console-style channel EQ with an input transformer (see
    /// [`crate::kestrel_eq`]).
    KestrelEq,
    /// Mosaic Decimator: a bit-depth and sample-rate reducer (see [`crate::mosaic`]).
    Decimator,
    /// Dustbowl Lo-Fi: worn tape and dusty vinyl (see [`crate::dustbowl`]).
    LoFi,
    /// Lemon Limiter: FL Fruity Limiter recreation from Lemon Studio.
    LemonLimiter,
    /// Lemon Soft Clipper: FL Soft Clipper recreation from Lemon Studio.
    LemonClip,
    /// Lemon Fast Distortion: FL Fast Dist recreation from Lemon Studio.
    LemonDist,
    /// Lemon Transient Processor: FL Transient Processor recreation from Lemon Studio.
    LemonTransient,
    /// Lemon Delay: stereo ping-pong delay.
    LemonDelay,
    /// Lemon Reverb: algorithmic Schroeder reverb.
    LemonReverb,
    /// Bode Frequency Shifter from SoundCraft (MIT/Apache-2.0).
    FreqShifter,
    /// Auto-Pan from SoundCraft (MIT/Apache-2.0).
    AutoPan,
    /// Real-time Pitch Correction (PSOLA pitch tracking + scale quantization).
    PitchCorrection,
    /// Marbble 8-band Channel EQ (MIT, ported from JackMechem/marbble).
    MarbbleChannelEq,
    /// Marbble Linear Phase EQ (MIT, ported from JackMechem/marbble).
    MarbbleLinearPhaseEq,
    /// Marbble 5-circuit Compressor (MIT, ported from JackMechem/marbble).
    MarbbleCompressor,
    /// Marbble Lookahead Limiter (MIT, ported from JackMechem/marbble).
    MarbbleLimiter,
    /// Marbble Noise Gate (MIT, ported from JackMechem/marbble).
    MarbbleGate,
    /// Marbble De-Esser (MIT, ported from JackMechem/marbble).
    MarbbleDeEsser,
    /// Marbble FDN/Plate Reverb (MIT, ported from JackMechem/marbble).
    MarbbleReverb,
    /// Marbble Stereo/Ping-Pong Delay (MIT, ported from JackMechem/marbble).
    MarbbleDelay,
    /// Marbble Chorus (MIT, ported from JackMechem/marbble).
    MarbbleChorus,
    /// Marbble Flanger (MIT, ported from JackMechem/marbble).
    MarbbleFlanger,
    /// Marbble Phaser (MIT, ported from JackMechem/marbble).
    MarbblePhaser,
    /// Marbble Tremolo (MIT, ported from JackMechem/marbble).
    MarbbleTremolo,
    /// Marbble Overdrive (MIT, ported from JackMechem/marbble).
    MarbbleOverdrive,
    /// Marbble Distortion (MIT, ported from JackMechem/marbble).
    MarbbleDistortion,
    /// Marbble Gain & Balance (MIT, ported from JackMechem/marbble).
    MarbbleGain,
    /// Marbble Tuner (MIT, ported from JackMechem/marbble).
    MarbbleTuner,
    /// Marbble ITU-R BS.1770 Loudness Meter (MIT, ported from JackMechem/marbble).
    MarbbleLoudness,
    /// Hornet Compressor: Pro Wave's FET-style peak compressor (see [`crate::hornet`]).
    FetComp,
    /// Vortex Pulse: a compression sustainer pedal (see [`crate::vortex_pulse`]).
    VortexPulse,
    /// Plumbline: live pitch correction for a voice (see [`crate::plumbline`]).
    Plumbline,
    GuitarBoard,
    MasteringAssistant,
}

/// One parameter of an effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamInfo {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub unit: &'static str,
    /// The slider moves in equal steps of the logarithm (frequencies, times).
    pub log: bool,
}

impl ParamInfo {
    /// The value at position `n` (0..=1) along the range (equal steps of the logarithm for
    /// a `log` parameter).
    pub fn from_norm(&self, n: f32) -> f32 {
        let n = if n.is_finite() {
            n.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if self.log && self.min > 0.0 {
            self.min * (self.max / self.min).powf(n)
        } else {
            self.min + (self.max - self.min) * n
        }
    }

    /// The position (0..=1) of `v` along the range; the inverse of [`ParamInfo::from_norm`].
    pub fn to_norm(&self, v: f32) -> f32 {
        let v = if v.is_finite() {
            v.clamp(self.min, self.max)
        } else {
            self.default
        };
        let n = if self.log && self.min > 0.0 {
            (v / self.min).ln() / (self.max / self.min).ln()
        } else {
            (v - self.min) / (self.max - self.min)
        };
        n.clamp(0.0, 1.0)
    }
}

const fn p(name: &'static str, min: f32, max: f32, default: f32, unit: &'static str) -> ParamInfo {
    ParamInfo {
        name,
        min,
        max,
        default,
        unit,
        log: false,
    }
}

const fn pl(name: &'static str, min: f32, max: f32, default: f32, unit: &'static str) -> ParamInfo {
    ParamInfo {
        name,
        min,
        max,
        default,
        unit,
        log: true,
    }
}

pub const EQ_BANDS: usize = 8;

pub mod eq_idx {
    pub const HPF_ON: usize = 0;
    pub const HPF_FREQ: usize = 1;
    pub const HPF_SLOPE: usize = 2;
    pub const HPF_Q: usize = 3;

    pub const LOW_SHELF_ON: usize = 4;
    pub const LOW_SHELF_FREQ: usize = 5;
    pub const LOW_SHELF_GAIN: usize = 6;
    pub const LOW_SHELF_Q: usize = 7;

    pub const LOW_MID_ON: usize = 8;
    pub const LOW_MID_FREQ: usize = 9;
    pub const LOW_MID_GAIN: usize = 10;
    pub const LOW_MID_Q: usize = 11;

    pub const MID_ON: usize = 12;
    pub const MID_FREQ: usize = 13;
    pub const MID_GAIN: usize = 14;
    pub const MID_Q: usize = 15;

    pub const HIGH_MID_ON: usize = 16;
    pub const HIGH_MID_FREQ: usize = 17;
    pub const HIGH_MID_GAIN: usize = 18;
    pub const HIGH_MID_Q: usize = 19;

    pub const UPPER_MID_ON: usize = 20;
    pub const UPPER_MID_FREQ: usize = 21;
    pub const UPPER_MID_GAIN: usize = 22;
    pub const UPPER_MID_Q: usize = 23;

    pub const HIGH_SHELF_ON: usize = 24;
    pub const HIGH_SHELF_FREQ: usize = 25;
    pub const HIGH_SHELF_GAIN: usize = 26;
    pub const HIGH_SHELF_Q: usize = 27;

    pub const LPF_ON: usize = 28;
    pub const LPF_FREQ: usize = 29;
    pub const LPF_SLOPE: usize = 30;
    pub const LPF_Q: usize = 31;

    pub const MASTER_GAIN: usize = 32;
    pub const Q_COUPLE: usize = 33;
    pub const HQ: usize = 34;
    pub const ANALYZER: usize = 35;
    pub const PROCESSING: usize = 36;
    pub const CURVE: usize = 37;
    pub const LOW_ATTEN: usize = 38;
    pub const HIGH_ATTEN: usize = 39;
    pub const DYNAMIC: usize = 40;
    pub const DYNAMIC_THRESHOLD: usize = 46;
    pub const SIDECHAIN: usize = 47;
}

const EQ_PARAMS: [ParamInfo; 48] = [
    // 1. HPF (High Pass Filter)
    p("HPF On", 0.0, 1.0, 0.0, ""),
    pl("HPF Freq", 20.0, 20000.0, 50.0, "Hz"),
    p("HPF Slope", 0.0, 5.0, 1.0, "dB/Oct"),
    pl("HPF Q", 0.1, 10.0, 0.71, ""),
    // 2. Low Shelf
    p("Low Shelf On", 0.0, 1.0, 1.0, ""),
    pl("Low Shelf Freq", 20.0, 20000.0, 160.0, "Hz"),
    p("Low Shelf Gain", -24.0, 24.0, 0.0, "dB"),
    pl("Low Shelf Q", 0.1, 10.0, 0.71, ""),
    // 3. Low-Mid Bell
    p("Low-Mid On", 0.0, 1.0, 1.0, ""),
    pl("Low-Mid Freq", 20.0, 20000.0, 330.0, "Hz"),
    p("Low-Mid Gain", -24.0, 24.0, 0.0, "dB"),
    pl("Low-Mid Q", 0.1, 10.0, 0.71, ""),
    // 4. Mid Bell
    p("Mid On", 0.0, 1.0, 1.0, ""),
    pl("Mid Freq", 20.0, 20000.0, 1000.0, "Hz"),
    p("Mid Gain", -24.0, 24.0, 0.0, "dB"),
    pl("Mid Q", 0.1, 10.0, 0.71, ""),
    // 5. High-Mid Bell
    p("High-Mid On", 0.0, 1.0, 1.0, ""),
    pl("High-Mid Freq", 20.0, 20000.0, 2060.0, "Hz"),
    p("High-Mid Gain", -24.0, 24.0, 0.0, "dB"),
    pl("High-Mid Q", 0.1, 10.0, 0.71, ""),
    // 6. Upper-Mid Bell
    p("Upper-Mid On", 0.0, 1.0, 1.0, ""),
    pl("Upper-Mid Freq", 20.0, 20000.0, 7100.0, "Hz"),
    p("Upper-Mid Gain", -24.0, 24.0, 0.0, "dB"),
    pl("Upper-Mid Q", 0.1, 10.0, 0.71, ""),
    // 7. High Shelf
    p("High Shelf On", 0.0, 1.0, 1.0, ""),
    pl("High Shelf Freq", 20.0, 20000.0, 10000.0, "Hz"),
    p("High Shelf Gain", -24.0, 24.0, 0.0, "dB"),
    pl("High Shelf Q", 0.1, 10.0, 0.71, ""),
    // 8. LPF (Low Pass Filter)
    p("LPF On", 0.0, 1.0, 0.0, ""),
    pl("LPF Freq", 20.0, 20000.0, 20000.0, "Hz"),
    p("LPF Slope", 0.0, 5.0, 1.0, "dB/Oct"),
    pl("LPF Q", 0.1, 10.0, 0.71, ""),
    // Global
    p("Gain", -24.0, 24.0, 0.0, "dB"),
    p("Q-Couple", 0.0, 1.0, 0.0, ""),
    p("HQ", 0.0, 1.0, 1.0, ""),
    p("Analyzer", 0.0, 2.0, 0.0, ""),
    p("Processing", 0.0, 4.0, 0.0, ""),
    p("EQ Curve", 0.0, 2.0, 0.0, ""),
    p("Low Atten", 0.0, 16.0, 0.0, "dB"),
    p("High Atten", 0.0, 16.0, 0.0, "dB"),
    p("Dynamic Low Shelf", 0.0, 24.0, 0.0, "dB"),
    p("Dynamic Low-Mid", 0.0, 24.0, 0.0, "dB"),
    p("Dynamic Mid", 0.0, 24.0, 0.0, "dB"),
    p("Dynamic High-Mid", 0.0, 24.0, 0.0, "dB"),
    p("Dynamic Upper-Mid", 0.0, 24.0, 0.0, "dB"),
    p("Dynamic High Shelf", 0.0, 24.0, 0.0, "dB"),
    p("Threshold", -60.0, 0.0, -24.0, "dB"),
    p("Side Chain", 0.0, crate::MAX_BUSES as f32, 0.0, ""),
];
const COMP_PARAMS: [ParamInfo; 5] = [
    p("Threshold", -60.0, 0.0, -18.0, "dB"),
    p("Ratio", 1.0, 20.0, 3.0, ":1"),
    pl("Attack", 0.1, 100.0, 10.0, "ms"),
    pl("Release", 10.0, 1000.0, 120.0, "ms"),
    p("Make-up", 0.0, 24.0, 0.0, "dB"),
];
/// The original three bands and an optional fourth band. The first thirteen controls retain
/// their saved positions in older sessions.
const MULTICOMP_PARAMS: [ParamInfo; 18] = [
    p("Low Threshold", -60.0, 0.0, -18.0, "dB"),
    p("Low Ratio", 1.0, 20.0, 3.0, ":1"),
    p("Low Gain", 0.0, 24.0, 0.0, "dB"),
    pl("Low/Mid", 50.0, 2000.0, 250.0, "Hz"),
    p("Mid Threshold", -60.0, 0.0, -18.0, "dB"),
    p("Mid Ratio", 1.0, 20.0, 3.0, ":1"),
    p("Mid Gain", 0.0, 24.0, 0.0, "dB"),
    pl("Mid/High", 1000.0, 12000.0, 3000.0, "Hz"),
    p("High Threshold", -60.0, 0.0, -18.0, "dB"),
    p("High Ratio", 1.0, 20.0, 3.0, ":1"),
    p("High Gain", 0.0, 24.0, 0.0, "dB"),
    pl("Attack", 0.1, 100.0, 10.0, "ms"),
    pl("Release", 10.0, 1000.0, 120.0, "ms"),
    p("Four Bands", 0.0, 1.0, 0.0, ""),
    pl("Upper Crossover", 1500.0, 18000.0, 8000.0, "Hz"),
    p("Top Threshold", -60.0, 0.0, -18.0, "dB"),
    p("Top Ratio", 1.0, 20.0, 3.0, ":1"),
    p("Top Gain", 0.0, 24.0, 0.0, "dB"),
];
pub mod multicomp_idx {
    pub const FOUR_BANDS: usize = 13;
    pub const UPPER_CROSSOVER: usize = 14;
    pub const TOP_THRESHOLD: usize = 15;
    pub const TOP_RATIO: usize = 16;
    pub const TOP_GAIN: usize = 17;
}
/// Space Designer (Logic's own ranges and starting values): see [`crate::convolver::sd`] for
/// where each one sits.
const REVERB_PARAMS: [ParamInfo; 30] = [
    p("Predelay", 0.0, 500.0, 15.0, "ms"),
    pl("Length", 0.1, 10.0, 4.52, "s"),
    pl("Size", 10.0, 1000.0, 100.0, "%"),
    pl("X-Over", 200.0, 16000.0, 710.0, "Hz"),
    p("Lo Spread", 0.0, 100.0, 100.0, "%"),
    p("Hi Spread", 0.0, 200.0, 100.0, "%"),
    p("Dry", -96.0, 6.0, -12.5, "dB"),
    p("Wet", -96.0, 6.0, -7.0, "dB"),
    p("Input", -96.0, 6.0, 0.0, "dB"),
    p("Init Level", 0.0, 100.0, 100.0, "%"),
    p("Attack", 0.0, 2000.0, 122.0, "ms"),
    pl("Decay", 0.01, 10.0, 4.52, "s"),
    p("Decay Curve", 0.0, 1.0, 0.0, ""),
    p("End Level", 0.0, 100.0, 18.0, "%"),
    p("IR Offset", 0.0, 2.0, 0.0, "s"),
    p("Reverse", 0.0, 1.0, 0.0, ""),
    p("Quality", 0.0, 1.0, 1.0, ""),
    p("Output EQ", 0.0, 1.0, 1.0, ""),
    p("Filter Env", 0.0, 1.0, 0.0, ""),
    p("Volume Env", 0.0, 1.0, 1.0, ""),
    p("IR Type", 0.0, 2.0, 0.0, ""),
    p("IR", 0.0, 5.0, 0.0, ""),
    p("Density", 0.0, 1.0, 0.5, ""),
    p("Diffuse", 0.0, 1.0, 0.5, ""),
    p("Early Reflections", 0.0, 1.0, 0.5, ""),
    pl("Filter Start", 100.0, 20000.0, 20000.0, "Hz"),
    pl("Filter End", 100.0, 20000.0, 5000.0, "Hz"),
    p("Resonance", 0.0, 1.0, 0.1, ""),
    p("Output EQ Low", -12.0, 12.0, -2.0, "dB"),
    p("Output EQ High", -12.0, 12.0, -1.0, "dB"),
];
const DELAY_PARAMS: [ParamInfo; 5] = [
    pl("Time", 1.0, 2000.0, 375.0, "ms"),
    p("Feedback", 0.0, 0.95, 0.35, ""),
    pl("Tone", 500.0, 16000.0, 6000.0, "Hz"),
    p("Ping-Pong", 0.0, 1.0, 0.0, ""),
    p("Mix", 0.0, 1.0, 0.3, ""),
];
const CHORUS_PARAMS: [ParamInfo; 3] = [
    pl("Rate", 0.05, 5.0, 0.6, "Hz"),
    p("Depth", 0.0, 8.0, 3.0, "ms"),
    p("Mix", 0.0, 1.0, 0.5, ""),
];
const PHASER_PARAMS: [ParamInfo; 4] = [
    pl("Rate", 0.05, 8.0, 0.4, "Hz"),
    p("Depth", 0.0, 1.0, 0.7, ""),
    p("Feedback", 0.0, 0.9, 0.4, ""),
    p("Mix", 0.0, 1.0, 0.5, ""),
];
const DRIVE_PARAMS: [ParamInfo; 4] = [
    p("Drive", 0.0, 40.0, 6.0, "dB"),
    pl("Tone", 500.0, 16000.0, 8000.0, "Hz"),
    p("Level", -24.0, 6.0, -3.0, "dB"),
    p("Mix", 0.0, 1.0, 1.0, ""),
];
/// Mosaic Decimator's dials (see `mosaic.rs`).
const MOSAIC_PARAMS: [ParamInfo; crate::mosaic::idx::COUNT] = [
    p("Bits", 1.0, 24.0, 24.0, "bit"),
    pl("Rate", 500.0, 48_000.0, 48_000.0, "Hz"),
    p("Dither", 0.0, 100.0, 0.0, "%"),
    p("Mix", 0.0, 100.0, 100.0, "%"),
    p("Output", -24.0, 12.0, 0.0, "dB"),
];
/// Dustbowl Lo-Fi's dials (see `dustbowl.rs`): 20 Hz of Low Cut and 20 kHz of High Cut are off.
const DUSTBOWL_PARAMS: [ParamInfo; crate::dustbowl::idx::COUNT] = [
    pl("Low Cut", 20.0, 2_000.0, 90.0, "Hz"),
    pl("High Cut", 1_000.0, 20_000.0, 7_000.0, "Hz"),
    p("Wow", 0.0, 100.0, 25.0, "%"),
    p("Flutter", 0.0, 100.0, 15.0, "%"),
    p("Drive", 0.0, 100.0, 20.0, "%"),
    p("Hiss", 0.0, 100.0, 15.0, "%"),
    p("Crackle", 0.0, 100.0, 0.0, "%"),
    p("Mix", 0.0, 100.0, 100.0, "%"),
    p("Output", -24.0, 12.0, 0.0, "dB"),
];
const FILTER_PARAMS: [ParamInfo; 3] = [
    pl("Cutoff", 20.0, 20000.0, 1000.0, "Hz"),
    pl("Resonance", 0.5, 10.0, 0.7, ""),
    p("Mode", 0.0, 2.0, 0.0, ""),
];
const GATE_PARAMS: [ParamInfo; 5] = [
    p("Threshold", -80.0, 0.0, -50.0, "dB"),
    p("Range", -80.0, 0.0, -60.0, "dB"),
    pl("Attack", 0.1, 50.0, 1.0, "ms"),
    p("Hold", 0.0, 500.0, 50.0, "ms"),
    pl("Release", 5.0, 1000.0, 150.0, "ms"),
];
const LIMIT_PARAMS: [ParamInfo; 3] = [
    p("Gain", 0.0, 24.0, 0.0, "dB"),
    p("Ceiling", -12.0, 0.0, -0.3, "dB"),
    pl("Release", 10.0, 1000.0, 100.0, "ms"),
];
/// A hosted plug-in's parameters: 48 positions from 0 to 1. The app names them and shows
/// their real ranges from the plug-in's own description.
const PLUGIN_PARAMS: [ParamInfo; MAX_FX_PARAMS] = [
    p("Parameter 1", 0.0, 1.0, 0.5, ""),
    p("Parameter 2", 0.0, 1.0, 0.5, ""),
    p("Parameter 3", 0.0, 1.0, 0.5, ""),
    p("Parameter 4", 0.0, 1.0, 0.5, ""),
    p("Parameter 5", 0.0, 1.0, 0.5, ""),
    p("Parameter 6", 0.0, 1.0, 0.5, ""),
    p("Parameter 7", 0.0, 1.0, 0.5, ""),
    p("Parameter 8", 0.0, 1.0, 0.5, ""),
    p("Parameter 9", 0.0, 1.0, 0.5, ""),
    p("Parameter 10", 0.0, 1.0, 0.5, ""),
    p("Parameter 11", 0.0, 1.0, 0.5, ""),
    p("Parameter 12", 0.0, 1.0, 0.5, ""),
    p("Parameter 13", 0.0, 1.0, 0.5, ""),
    p("Parameter 14", 0.0, 1.0, 0.5, ""),
    p("Parameter 15", 0.0, 1.0, 0.5, ""),
    p("Parameter 16", 0.0, 1.0, 0.5, ""),
    p("Parameter 17", 0.0, 1.0, 0.5, ""),
    p("Parameter 18", 0.0, 1.0, 0.5, ""),
    p("Parameter 19", 0.0, 1.0, 0.5, ""),
    p("Parameter 20", 0.0, 1.0, 0.5, ""),
    p("Parameter 21", 0.0, 1.0, 0.5, ""),
    p("Parameter 22", 0.0, 1.0, 0.5, ""),
    p("Parameter 23", 0.0, 1.0, 0.5, ""),
    p("Parameter 24", 0.0, 1.0, 0.5, ""),
    p("Parameter 25", 0.0, 1.0, 0.5, ""),
    p("Parameter 26", 0.0, 1.0, 0.5, ""),
    p("Parameter 27", 0.0, 1.0, 0.5, ""),
    p("Parameter 28", 0.0, 1.0, 0.5, ""),
    p("Parameter 29", 0.0, 1.0, 0.5, ""),
    p("Parameter 30", 0.0, 1.0, 0.5, ""),
    p("Parameter 31", 0.0, 1.0, 0.5, ""),
    p("Parameter 32", 0.0, 1.0, 0.5, ""),
    p("Parameter 33", 0.0, 1.0, 0.5, ""),
    p("Parameter 34", 0.0, 1.0, 0.5, ""),
    p("Parameter 35", 0.0, 1.0, 0.5, ""),
    p("Parameter 36", 0.0, 1.0, 0.5, ""),
    p("Parameter 37", 0.0, 1.0, 0.5, ""),
    p("Parameter 38", 0.0, 1.0, 0.5, ""),
    p("Parameter 39", 0.0, 1.0, 0.5, ""),
    p("Parameter 40", 0.0, 1.0, 0.5, ""),
    p("Parameter 41", 0.0, 1.0, 0.5, ""),
    p("Parameter 42", 0.0, 1.0, 0.5, ""),
    p("Parameter 43", 0.0, 1.0, 0.5, ""),
    p("Parameter 44", 0.0, 1.0, 0.5, ""),
    p("Parameter 45", 0.0, 1.0, 0.5, ""),
    p("Parameter 46", 0.0, 1.0, 0.5, ""),
    p("Parameter 47", 0.0, 1.0, 0.5, ""),
    p("Parameter 48", 0.0, 1.0, 0.5, ""),
];
/// Pult EQ's dials (see `pult_eq.rs`): the selectors are whole numbers, the boosts and cuts run
/// 0 to 10 like the hardware's dials.
const PULT_PARAMS: [ParamInfo; crate::pult_eq::idx::COUNT] = [
    p("Mode", 0.0, 3.0, 1.0, ""),
    p("Input", -12.0, 12.0, 0.0, "dB"),
    p("Low Freq", 0.0, 3.0, 2.0, ""),
    p("Low Boost", 0.0, 10.0, 0.0, ""),
    p("Low Atten", 0.0, 10.0, 0.0, ""),
    p("High Boost", 0.0, 10.0, 0.0, ""),
    p("High Freq", 0.0, 6.0, 3.0, ""),
    p("Bandwidth", 0.0, 10.0, 5.0, ""),
    p("High Atten", 0.0, 10.0, 0.0, ""),
    p("Atten Freq", 0.0, 2.0, 1.0, ""),
    p("Drive", 0.0, 10.0, 0.0, ""),
    p("Output", -12.0, 12.0, 0.0, "dB"),
];
/// Kestrel EQ's dials (see `kestrel_eq.rs`): the selectors are whole numbers (0 is Off), the
/// gains run in dB like the console's.
const KESTREL_PARAMS: [ParamInfo; crate::kestrel_eq::idx::COUNT] = [
    p("Mode", 0.0, 3.0, 1.0, ""),
    p("Input", -24.0, 24.0, 0.0, "dB"),
    p("Drive", 0.0, 100.0, 0.0, "%"),
    p("Phase", 0.0, 1.0, 0.0, ""),
    p("HPF", 0.0, 4.0, 0.0, ""),
    p("Low Freq", 0.0, 4.0, 2.0, ""),
    p("Low Gain", -16.0, 16.0, 0.0, "dB"),
    p("Mid Freq", 0.0, 6.0, 3.0, ""),
    p("Mid Gain", -18.0, 18.0, 0.0, "dB"),
    p("High Gain", -16.0, 16.0, 0.0, "dB"),
    p("Output", -24.0, 24.0, 0.0, "dB"),
];
/// Hornet Compressor's dials (see `hornet.rs`): Attack and Release run 1 to 7 (7 the fastest),
/// Ratio is a selector (4:1, 8:1, 12:1, 20:1, All) and Stereo Link a switch.
const HORNET_PARAMS: [ParamInfo; crate::hornet::idx::COUNT] = [
    p("Input", -24.0, 24.0, 0.0, "dB"),
    p("Output", -24.0, 24.0, 0.0, "dB"),
    p("Attack", 1.0, 7.0, 4.0, ""),
    p("Release", 1.0, 7.0, 4.0, ""),
    p("Ratio", 0.0, 4.0, 0.0, ""),
    p("Mix", 0.0, 100.0, 100.0, "%"),
    p("Stereo Link", 0.0, 1.0, 1.0, ""),
];
/// Vortex Pulse's dials (see `vortex_pulse.rs`): four pots from 0 to 10, noon at 5, and the
/// VCA switch (0 is the 1986 part, 1 the later one).
const VORTEX_PARAMS: [ParamInfo; crate::vortex_pulse::idx::COUNT] = [
    p("Level", 0.0, 10.0, 5.0, ""),
    p("Tone", 0.0, 10.0, 5.0, ""),
    p("Attack", 0.0, 10.0, 5.0, ""),
    p("Sustain", 0.0, 10.0, 5.0, ""),
    p("VCA", 0.0, 1.0, 0.0, ""),
];
/// Plumbline's parameters (see `plumbline/mod.rs`; `PLUMBLINE_MAP` says which of its own they
/// are). Key and Scale start at the first named choice: the project's own key is the app's.
const PLUMBLINE_PARAMS: [ParamInfo; crate::plumbline::MIXER_PARAMS] = [
    p("Key", 1.0, 12.0, 1.0, ""),
    p("Scale", 1.0, 8.0, 1.0, ""),
    p(
        "Custom Notes",
        0.0,
        4095.0,
        crate::plumbline::C_MAJOR as f32,
        "",
    ),
    p("Retune Speed", 0.0, 400.0, 20.0, "ms"),
    p("Humanize", 0.0, 100.0, 0.0, "%"),
    p("Flex-Tune", 0.0, 200.0, 0.0, "cents"),
    p("Vibrato", 0.0, 200.0, 100.0, "%"),
    p("Add Vibrato", 0.0, 100.0, 0.0, "cents"),
    p("Vibrato Rate", 30.0, 80.0, 55.0, "Hz"),
    p("Formant", -1200.0, 1200.0, 0.0, "st"),
    p("Throat", 50.0, 200.0, 100.0, "%"),
    p("Transpose", -24.0, 24.0, 0.0, "st"),
    p("Voice", 0.0, 3.0, 1.0, ""),
    p("Amount", 0.0, 100.0, 100.0, "%"),
    p("Mix", 0.0, 100.0, 100.0, "%"),
    p("Output Gain", -24.0, 12.0, 0.0, "dB"),
];
const AMP_PARAMS: [ParamInfo; 20] = [
    p("Amp", 0.0, AMP_MODELS.len() as f32 - 1.0, 0.0, ""),
    p("Gain", 0.0, 40.0, 12.0, "dB"),
    p("Bass", -12.0, 12.0, 0.0, "dB"),
    p("Mid", -12.0, 12.0, 0.0, "dB"),
    p("Treble", -12.0, 12.0, 0.0, "dB"),
    p("Presence", 0.0, 10.0, 5.0, ""),
    p("Master", -24.0, 6.0, -6.0, "dB"),
    p("Cabinet", 0.0, 3.0, 0.0, ""),
    p("Mic", 0.0, 1.0, 0.5, ""),
    p("Mic Distance", 0.0, 100.0, 0.0, "%"),
    p("Circuit Clip", 0.0, 100.0, 0.0, "%"),
    p("Tape Saturation", 0.0, 100.0, 0.0, "%"),
    p("Tonestack", 0.0, AMP_TONESTACKS.len() as f32 - 1.0, 0.0, ""),
    p("Cab Mode", 0.0, 1.0, 0.0, ""),
    p("IR Level", -24.0, 12.0, 0.0, "dB"),
    pl("IR Low Cut", 20.0, 500.0, 80.0, "Hz"),
    pl("IR High Cut", 1_000.0, 20_000.0, 12_000.0, "Hz"),
    p("Head Mode", 0.0, 1.0, 0.0, ""),
    p("Capture Drive", -18.0, 18.0, 0.0, "dB"),
    p("Capture Level", -24.0, 12.0, 0.0, "dB"),
];
const BOARD_PARAMS: [ParamInfo;
    crate::guitar_board::CONFIG
        + crate::guitar_board::PEDALS.len() * crate::guitar_board::STRIDE
        + crate::guitar_board::EXTRA_PARAMS] = [
    p("Routing", 0.0, 2.0, 0.0, ""),
    pl("Crossover", 80.0, 8_000.0, 800.0, "Hz"),
    p("Mix", 0.0, 1.0, 0.5, ""),
    p("Bus A", -1.0, 1.0, 0.0, ""),
    p("Bus B", -1.0, 1.0, 0.0, ""),
    p("Fuzz", 0.0, 36.0, 24.0, "dB"),
    p("Routing", 0.0, 2.0, 0.0, ""),
    p("Order", 0.0, 9.0, 0.0, ""),
    p("Overdrive", 0.0, 36.0, 14.0, "dB"),
    p("Routing", 0.0, 2.0, 1.0, ""),
    p("Order", 0.0, 9.0, 1.0, ""),
    p("Wah", 0.0, 1.0, 0.4, ""),
    p("Routing", 0.0, 2.0, 0.0, ""),
    p("Order", 0.0, 9.0, 2.0, ""),
    p("Chorus", 0.0, 1.0, 0.45, ""),
    p("Routing", 0.0, 2.0, 0.0, ""),
    p("Order", 0.0, 9.0, 3.0, ""),
    p("Phaser", 0.0, 1.0, 0.55, ""),
    p("Routing", 0.0, 2.0, 0.0, ""),
    p("Order", 0.0, 9.0, 4.0, ""),
    pl("Delay", 30.0, 900.0, 255.0, "ms"),
    p("Routing", 0.0, 2.0, 0.0, ""),
    p("Order", 0.0, 9.0, 5.0, ""),
    p("Circuit Clip", 0.0, 100.0, 50.0, "%"),
    p("Routing", 0.0, 2.0, 0.0, ""),
    p("Order", 0.0, 9.0, 6.0, ""),
    p("Tape Saturation", 0.0, 100.0, 50.0, "%"),
    p("Routing", 0.0, 2.0, 0.0, ""),
    p("Order", 0.0, 9.0, 7.0, ""),
    p("Slew Drive", 0.0, 36.0, 12.0, "dB"),
    p("Routing", 0.0, 2.0, 0.0, ""),
    p("Order", 0.0, 9.0, 8.0, ""),
    p("Glitch Prob", 0.0, 100.0, 35.0, "%"),
    p("Routing", 0.0, 2.0, 0.0, ""),
    p("Order", 0.0, 9.0, 9.0, ""),
    p("Slew Limit", 0.0, 100.0, 50.0, "%"),
    pl("Slew Tone", 200.0, 16_000.0, 6_000.0, "Hz"),
    p("Slew Mix", 0.0, 100.0, 100.0, "%"),
    p("Glitch Mult", -1.0, 1.0, -1.0, ""),
    p("Glitch Mix", 0.0, 100.0, 100.0, "%"),
];
const MASTER_ASSIST_PARAMS: [ParamInfo; 15] = [
    p("Target LUFS", -24.0, -7.0, -14.0, "LUFS"),
    p("Stereo Width", 0.0, 175.0, 100.0, "%"),
    p("Ceiling", -6.0, -0.1, -1.0, "dBTP"),
    p("Auto EQ", 0.0, 100.0, 100.0, "%"),
    p("Measured LUFS", -90.0, 12.0, -90.0, "LUFS"),
    p("32 Hz", -4.0, 4.0, 0.0, "dB"),
    p("63 Hz", -4.0, 4.0, 0.0, "dB"),
    p("125 Hz", -4.0, 4.0, 0.0, "dB"),
    p("250 Hz", -4.0, 4.0, 0.0, "dB"),
    p("500 Hz", -4.0, 4.0, 0.0, "dB"),
    p("1 kHz", -4.0, 4.0, 0.0, "dB"),
    p("2 kHz", -4.0, 4.0, 0.0, "dB"),
    p("4 kHz", -4.0, 4.0, 0.0, "dB"),
    p("8 kHz", -4.0, 4.0, 0.0, "dB"),
    p("16 kHz", -4.0, 4.0, 0.0, "dB"),
];
const LEMON_LIMITER_PARAMS: [ParamInfo; 6] = [
    p("Gain", -24.0, 24.0, 0.0, "dB"),
    p("Ceiling", -24.0, 0.0, -0.2, "dB"),
    p("Threshold", -60.0, 0.0, -12.0, "dB"),
    p("Ratio", 1.0, 30.0, 4.0, ":1"),
    pl("Attack", 0.1, 100.0, 5.0, "ms"),
    pl("Release", 1.0, 1000.0, 100.0, "ms"),
];
const LEMON_CLIP_PARAMS: [ParamInfo; 2] = [
    p("Threshold", 1.0, 127.0, 100.0, ""),
    p("Post Gain", 0.0, 160.0, 128.0, ""),
];
const LEMON_DIST_PARAMS: [ParamInfo; 5] = [
    p("Pre Amp", 64.0, 192.0, 128.0, "dB"),
    p("Threshold", 1.0, 10.0, 10.0, ""),
    p("Type", 0.0, 1.0, 0.0, ""),
    p("Mix", 0.0, 128.0, 128.0, "%"),
    p("Post Gain", 0.0, 128.0, 128.0, "dB"),
];
const LEMON_TRANSIENT_PARAMS: [ParamInfo; 5] = [
    p("Attack", 0.0, 160.0, 80.0, ""),
    p("Drive", 0.0, 160.0, 0.0, ""),
    p("Release", 0.0, 160.0, 80.0, ""),
    p("Gain", 0.0, 160.0, 80.0, ""),
    p("Split", 0.0, 160.0, 80.0, ""),
];
const LEMON_DELAY_PARAMS: [ParamInfo; 5] = [
    pl("Time", 1.0, 2000.0, 250.0, "ms"),
    p("Feedback", 0.0, 0.95, 0.4, ""),
    pl("Cutoff", 500.0, 16000.0, 5000.0, "Hz"),
    p("Ping-Pong", 0.0, 1.0, 1.0, ""),
    p("Mix", 0.0, 1.0, 0.4, ""),
];
const LEMON_REVERB_PARAMS: [ParamInfo; 5] = [
    pl("Decay", 0.1, 10.0, 2.5, "s"),
    pl("Damp", 500.0, 16000.0, 6000.0, "Hz"),
    p("Width", 0.0, 1.0, 0.8, ""),
    p("Predelay", 0.0, 200.0, 20.0, "ms"),
    p("Mix", 0.0, 1.0, 0.35, ""),
];
/// Frequency shifter / ring modulator parameters, in the order of the interface's sections:
/// mode, oscillator, delay, envelope follower, LFO, output.
pub mod freq_shifter_idx {
    pub const MODE: usize = 0;
    pub const FREQUENCY: usize = 1;
    pub const EXP: usize = 2;
    pub const ENV_TO_FREQ: usize = 3;
    pub const LFO_TO_FREQ: usize = 4;

    pub const DELAY_TIME: usize = 5;
    pub const DELAY_SYNC: usize = 6;
    pub const DELAY_LEVEL: usize = 7;
    pub const DELAY_LOW_CUT: usize = 8;
    pub const DELAY_HIGH_CUT: usize = 9;

    pub const ENV_POWER: usize = 10;
    pub const ENV_SENS: usize = 11;
    pub const ENV_ATTACK: usize = 12;
    pub const ENV_DECAY: usize = 13;

    pub const LFO_POWER: usize = 14;
    pub const LFO_SYMMETRY: usize = 15;
    pub const LFO_SMOOTH: usize = 16;
    pub const LFO_RATE: usize = 17;
    pub const LFO_SYNC: usize = 18;

    pub const DRY_WET: usize = 19;
    pub const FEEDBACK: usize = 20;
    pub const STEREO_WIDTH: usize = 21;
    pub const ENV_TO_MIX: usize = 22;
    pub const LFO_TO_MIX: usize = 23;
    /// The bus the side-chain ring modulator listens to (0: none).
    pub const SIDE_CHAIN: usize = 24;
}

const FREQ_SHIFTER_PARAMS: [ParamInfo; 25] = [
    p("Mode", 0.0, 3.0, 0.0, ""),
    p("Frequency", -5000.0, 5000.0, 100.0, "Hz"),
    p("Exp", 0.0, 1.0, 0.0, ""),
    p("Env Follow", 0.0, 1.0, 0.0, ""),
    p("LFO", 0.0, 1.0, 0.0, ""),
    p("Time", 0.0, 2_000.0, 0.0, "ms"),
    p("Sync", 0.0, 1.0, 0.0, ""),
    p("Level", 0.0, 1.0, 0.0, ""),
    p("Low Cut", 20.0, 20_000.0, 20.0, "Hz"),
    p("High Cut", 20.0, 20_000.0, 20_000.0, "Hz"),
    p("Power", 0.0, 1.0, 0.0, ""),
    p("Sensitivity", -40.0, 24.0, 0.0, "dB"),
    p("Attack", 0.1, 500.0, 10.0, "ms"),
    p("Decay", 0.1, 2_000.0, 100.0, "ms"),
    p("Power", 0.0, 1.0, 0.0, ""),
    p("Symmetry", -1.0, 1.0, 0.0, ""),
    p("Smooth", 0.0, 1.0, 0.0, ""),
    p("Rate", 0.05, 20.0, 2.0, "Hz"),
    p("Sync", 0.0, 1.0, 0.0, ""),
    p("Dry/Wet", 0.0, 1.0, 0.62, ""),
    p("Feedback", 0.0, 70.0, 0.0, "%"),
    p("Stereo Width", 0.0, 1.0, 1.0, ""),
    p("Env Follow", 0.0, 1.0, 0.0, ""),
    p("LFO", 0.0, 1.0, 0.0, ""),
    p("Side Chain", 0.0, crate::routing::MAX_BUSES as f32, 0.0, ""),
];
const AUTOPAN_PARAMS: [ParamInfo; 4] = [
    pl("Rate", 0.1, 20.0, 2.0, "Hz"),
    p("Width", 0.0, 1.0, 1.0, ""),
    p("Waveform", 0.0, 4.0, 0.0, ""),
    p("Output", -24.0, 12.0, 0.0, "dB"),
];
const PITCH_CORRECTION_PARAMS: [ParamInfo; 13] = [
    p("Root Key", 0.0, 12.0, 0.0, ""),
    p("Scale", 0.0, 8.0, 7.0, ""),
    p("Response", 0.0, 400.0, 20.0, "ms"),
    p("Detune", -50.0, 50.0, 0.0, "ct"),
    p("Mix", 0.0, 100.0, 100.0, "%"),
    p("Notes Mask", 0.0, 4095.0, 4095.0, ""),
    p("Tolerance", 0.0, 100.0, 10.0, "ct"),
    p("Bypass Notes", 0.0, 4095.0, 0.0, ""),
    p("Bypass All", 0.0, 1.0, 0.0, ""),
    p("Neural Pitch", 0.0, 1.0, 1.0, ""),
    p("Pitch Range", 0.0, 1.0, 0.0, ""),
    p("Global Tuning", 0.0, 1.0, 1.0, ""),
    p("Show Pitch", 0.0, 1.0, 0.0, ""),
];

/// Amp models in saved parameter order. The last two voicings were adapted from
/// bramble-apps/echoes-pro-studio (GPL-3.0).
pub const AMP_MODELS: [&str; 7] = [
    "Clean Combo",
    "Tweed",
    "British Crunch",
    "Plexi Lead",
    "Bass Amp",
    "Glass Combo",
    "Heavy Stack",
];

/// The speaker cabinets, in the order of the "Cabinet" parameter ("Off" is a direct signal).
pub const AMP_CABS: [&str; 4] = ["1x12 Combo", "4x12 British", "4x10 Bass", "Off"];

/// Selectable 3-band passive RC tonestack circuits for Amp Designer.
///
/// Every voicing is a passive three-capacitor network: a source-slope resistor feeds a node
/// whose bass path is a variable resistor in parallel with its coupling capacitor, and whose
/// mid and treble paths are series RC shunts (`R + C` to ground). The potentiometer resistances
/// are mapped from the Bass, Mid and Treble dB controls. Rather than copying a plugin's tables,
/// the continuous-time network is assembled by nodal analysis and discretised here with the
/// bilinear (trapezoidal) transform; the component values below are original.
pub const AMP_TONESTACKS: [&str; 19] = [
    "Clean American",
    "Tweed",
    "Brown Edge",
    "Blonde Bright",
    "British Crunch",
    "British Clean",
    "British Stack",
    "British Lead",
    "Class-A Chime",
    "Class-A Top Boost",
    "Modern Rectifier",
    "High-Gain Lead",
    "Boutique Clean",
    "Boutique Crunch",
    "Boutique Lead",
    "Boutique Stack",
    "Solid-State Clean",
    "Bass Clean",
    "Bass Drive",
];

#[derive(Clone, Copy)]
struct TonestackVoice {
    r_slope: f32,
    r_load: f32,
    c_bass: f32,
    r_bass_min: f32,
    r_bass_max: f32,
    c_mid: f32,
    r_mid_min: f32,
    r_mid_max: f32,
    c_treble: f32,
    r_treble_min: f32,
    r_treble_max: f32,
    makeup: f32,
}

static AMP_TONESTACK_VOICES: [TonestackVoice; AMP_TONESTACKS.len()] = [
    // Clean American
    TonestackVoice {
        r_slope: 33000.0,
        r_load: 100000.0,
        c_bass: 1.000000e-07,
        r_bass_min: 1500.0,
        r_bass_max: 2.200000e+06,
        c_mid: 2.200000e-08,
        r_mid_min: 4000.0,
        r_mid_max: 300000.0,
        c_treble: 2.200000e-09,
        r_treble_min: 8000.0,
        r_treble_max: 500000.0,
        makeup: 3.0,
    },
    // Tweed
    TonestackVoice {
        r_slope: 56000.0,
        r_load: 100000.0,
        c_bass: 4.700000e-08,
        r_bass_min: 2000.0,
        r_bass_max: 1.500000e+06,
        c_mid: 3.300000e-08,
        r_mid_min: 5000.0,
        r_mid_max: 250000.0,
        c_treble: 1.500000e-09,
        r_treble_min: 15000.0,
        r_treble_max: 600000.0,
        makeup: 3.2,
    },
    // Brown Edge
    TonestackVoice {
        r_slope: 47000.0,
        r_load: 100000.0,
        c_bass: 6.800000e-08,
        r_bass_min: 1800.0,
        r_bass_max: 1.800000e+06,
        c_mid: 2.700000e-08,
        r_mid_min: 4500.0,
        r_mid_max: 280000.0,
        c_treble: 1.800000e-09,
        r_treble_min: 12000.0,
        r_treble_max: 550000.0,
        makeup: 3.1,
    },
    // Blonde Bright
    TonestackVoice {
        r_slope: 39000.0,
        r_load: 150000.0,
        c_bass: 8.200000e-08,
        r_bass_min: 1600.0,
        r_bass_max: 2.000000e+06,
        c_mid: 1.800000e-08,
        r_mid_min: 3500.0,
        r_mid_max: 320000.0,
        c_treble: 2.700000e-09,
        r_treble_min: 9000.0,
        r_treble_max: 450000.0,
        makeup: 2.9,
    },
    // British Crunch
    TonestackVoice {
        r_slope: 33000.0,
        r_load: 100000.0,
        c_bass: 1.000000e-07,
        r_bass_min: 1800.0,
        r_bass_max: 1.900000e+06,
        c_mid: 2.200000e-08,
        r_mid_min: 4500.0,
        r_mid_max: 240000.0,
        c_treble: 1.800000e-09,
        r_treble_min: 12000.0,
        r_treble_max: 600000.0,
        makeup: 3.1,
    },
    // British Clean
    TonestackVoice {
        r_slope: 33000.0,
        r_load: 150000.0,
        c_bass: 6.800000e-08,
        r_bass_min: 1600.0,
        r_bass_max: 1.600000e+06,
        c_mid: 1.500000e-08,
        r_mid_min: 5500.0,
        r_mid_max: 350000.0,
        c_treble: 1.200000e-09,
        r_treble_min: 18000.0,
        r_treble_max: 700000.0,
        makeup: 3.0,
    },
    // British Stack
    TonestackVoice {
        r_slope: 27000.0,
        r_load: 100000.0,
        c_bass: 1.500000e-07,
        r_bass_min: 1500.0,
        r_bass_max: 2.400000e+06,
        c_mid: 3.300000e-08,
        r_mid_min: 3500.0,
        r_mid_max: 220000.0,
        c_treble: 2.200000e-09,
        r_treble_min: 8000.0,
        r_treble_max: 400000.0,
        makeup: 3.4,
    },
    // British Lead
    TonestackVoice {
        r_slope: 22000.0,
        r_load: 82000.0,
        c_bass: 1.200000e-07,
        r_bass_min: 1400.0,
        r_bass_max: 1.800000e+06,
        c_mid: 2.700000e-08,
        r_mid_min: 3800.0,
        r_mid_max: 180000.0,
        c_treble: 3.300000e-09,
        r_treble_min: 6000.0,
        r_treble_max: 350000.0,
        makeup: 3.4,
    },
    // Class-A Chime
    TonestackVoice {
        r_slope: 68000.0,
        r_load: 220000.0,
        c_bass: 4.700000e-08,
        r_bass_min: 2400.0,
        r_bass_max: 1.200000e+06,
        c_mid: 1.200000e-08,
        r_mid_min: 6500.0,
        r_mid_max: 420000.0,
        c_treble: 1.000000e-09,
        r_treble_min: 22000.0,
        r_treble_max: 800000.0,
        makeup: 3.0,
    },
    // Class-A Top Boost
    TonestackVoice {
        r_slope: 47000.0,
        r_load: 150000.0,
        c_bass: 5.600000e-08,
        r_bass_min: 2000.0,
        r_bass_max: 1.400000e+06,
        c_mid: 1.000000e-08,
        r_mid_min: 5800.0,
        r_mid_max: 380000.0,
        c_treble: 1.200000e-09,
        r_treble_min: 18000.0,
        r_treble_max: 650000.0,
        makeup: 3.1,
    },
    // Modern Rectifier
    TonestackVoice {
        r_slope: 18000.0,
        r_load: 68000.0,
        c_bass: 1.500000e-07,
        r_bass_min: 1200.0,
        r_bass_max: 2.800000e+06,
        c_mid: 3.900000e-08,
        r_mid_min: 3000.0,
        r_mid_max: 170000.0,
        c_treble: 2.700000e-09,
        r_treble_min: 6500.0,
        r_treble_max: 320000.0,
        makeup: 3.6,
    },
    // High-Gain Lead
    TonestackVoice {
        r_slope: 15000.0,
        r_load: 68000.0,
        c_bass: 1.200000e-07,
        r_bass_min: 1100.0,
        r_bass_max: 2.200000e+06,
        c_mid: 3.300000e-08,
        r_mid_min: 3300.0,
        r_mid_max: 150000.0,
        c_treble: 3.300000e-09,
        r_treble_min: 5500.0,
        r_treble_max: 300000.0,
        makeup: 3.5,
    },
    // Boutique Clean
    TonestackVoice {
        r_slope: 39000.0,
        r_load: 180000.0,
        c_bass: 8.200000e-08,
        r_bass_min: 1900.0,
        r_bass_max: 1.700000e+06,
        c_mid: 1.500000e-08,
        r_mid_min: 5000.0,
        r_mid_max: 380000.0,
        c_treble: 1.500000e-09,
        r_treble_min: 16000.0,
        r_treble_max: 750000.0,
        makeup: 2.9,
    },
    // Boutique Crunch
    TonestackVoice {
        r_slope: 30000.0,
        r_load: 120000.0,
        c_bass: 1.000000e-07,
        r_bass_min: 1600.0,
        r_bass_max: 2.000000e+06,
        c_mid: 2.200000e-08,
        r_mid_min: 4200.0,
        r_mid_max: 260000.0,
        c_treble: 2.000000e-09,
        r_treble_min: 11000.0,
        r_treble_max: 520000.0,
        makeup: 3.1,
    },
    // Boutique Lead
    TonestackVoice {
        r_slope: 20000.0,
        r_load: 82000.0,
        c_bass: 1.300000e-07,
        r_bass_min: 1300.0,
        r_bass_max: 1.900000e+06,
        c_mid: 3.000000e-08,
        r_mid_min: 3600.0,
        r_mid_max: 170000.0,
        c_treble: 2.900000e-09,
        r_treble_min: 7000.0,
        r_treble_max: 360000.0,
        makeup: 3.4,
    },
    // Boutique Stack
    TonestackVoice {
        r_slope: 22000.0,
        r_load: 100000.0,
        c_bass: 1.600000e-07,
        r_bass_min: 1400.0,
        r_bass_max: 2.500000e+06,
        c_mid: 3.600000e-08,
        r_mid_min: 3400.0,
        r_mid_max: 190000.0,
        c_treble: 2.400000e-09,
        r_treble_min: 8000.0,
        r_treble_max: 420000.0,
        makeup: 3.5,
    },
    // Solid-State Clean
    TonestackVoice {
        r_slope: 27000.0,
        r_load: 150000.0,
        c_bass: 6.800000e-08,
        r_bass_min: 1800.0,
        r_bass_max: 1.500000e+06,
        c_mid: 1.000000e-08,
        r_mid_min: 7000.0,
        r_mid_max: 500000.0,
        c_treble: 6.800000e-10,
        r_treble_min: 25000.0,
        r_treble_max: 900000.0,
        makeup: 2.8,
    },
    // Bass Clean
    TonestackVoice {
        r_slope: 47000.0,
        r_load: 220000.0,
        c_bass: 2.200000e-07,
        r_bass_min: 1200.0,
        r_bass_max: 2.600000e+06,
        c_mid: 6.800000e-08,
        r_mid_min: 2500.0,
        r_mid_max: 120000.0,
        c_treble: 4.700000e-09,
        r_treble_min: 4500.0,
        r_treble_max: 260000.0,
        makeup: 3.3,
    },
    // Bass Drive
    TonestackVoice {
        r_slope: 33000.0,
        r_load: 150000.0,
        c_bass: 2.200000e-07,
        r_bass_min: 1100.0,
        r_bass_max: 2.200000e+06,
        c_mid: 5.600000e-08,
        r_mid_min: 2800.0,
        r_mid_max: 140000.0,
        c_treble: 6.800000e-09,
        r_treble_min: 3800.0,
        r_treble_max: 220000.0,
        makeup: 3.4,
    },
];

/// The discrete-time bilinear realisation of one passive RC tonestack, four state nodes
/// (source node, output node, mid capacitor node, treble capacitor node).
#[derive(Clone, Debug)]
struct ToneStack {
    a: [[f32; 4]; 4],
    b: [f32; 4],
    x: [f32; 4],
    u_prev: f32,
    gain: f32,
    passthrough: bool,
}

impl ToneStack {
    fn unity() -> Self {
        Self {
            a: [[0.0; 4]; 4],
            b: [0.0; 4],
            x: [0.0; 4],
            u_prev: 0.0,
            gain: 1.0,
            passthrough: true,
        }
    }

    fn retuned(self, new: Self) -> Self {
        if new.passthrough {
            new
        } else {
            let mut x = self.x;
            for slot in &mut x {
                if !slot.is_finite() {
                    *slot = 0.0;
                }
            }
            Self {
                x,
                u_prev: self.u_prev,
                ..new
            }
        }
    }

    fn clear(&mut self) {
        self.x = [0.0; 4];
        self.u_prev = 0.0;
    }

    #[inline]
    fn tick(&mut self, input: f32) -> f32 {
        if self.passthrough {
            return input;
        }
        let u = if input.is_finite() { input } else { 0.0 };
        let us = u + self.u_prev;
        let mut next = [0.0f32; 4];
        for i in 0..4 {
            let mut sum = self.b[i] * us;
            for j in 0..4 {
                sum += self.a[i][j] * self.x[j];
            }
            next[i] = if sum.is_finite() {
                sum.clamp(-64.0, 64.0)
            } else {
                0.0
            };
        }
        self.x = next;
        self.u_prev = u;
        let y = next[1] * self.gain;
        if y.is_finite() {
            y
        } else {
            0.0
        }
    }
}

fn invert4(m: [[f64; 4]; 4]) -> Option<[[f64; 4]; 4]> {
    let mut a = [[0.0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            a[r][c] = m[r][c];
        }
        a[r][4 + r] = 1.0;
    }
    for col in 0..4 {
        let mut pivot = col;
        for r in (col + 1)..4 {
            if a[r][col].abs() > a[pivot][col].abs() {
                pivot = r;
            }
        }
        if !a[pivot][col].is_finite() || a[pivot][col].abs() < 1e-30 {
            return None;
        }
        a.swap(col, pivot);
        let d = a[col][col];
        for c in 0..8 {
            a[col][c] /= d;
        }
        for r in 0..4 {
            if r != col {
                let f = a[r][col];
                if f != 0.0 {
                    for c in 0..8 {
                        a[r][c] -= f * a[col][c];
                    }
                }
            }
        }
    }
    let mut out = [[0.0f64; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = a[r][4 + c];
        }
    }
    Some(out)
}

fn mul4(a: [[f64; 4]; 4], b: [[f64; 4]; 4]) -> [[f64; 4]; 4] {
    let mut out = [[0.0f64; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[i][k] * b[k][j];
            }
            out[i][j] = sum;
        }
    }
    out
}

fn tune_tonestack(
    v: &TonestackVoice,
    bass_db: f32,
    mid_db: f32,
    treble_db: f32,
    sr: f32,
) -> ToneStack {
    let sr = if sr.is_finite() {
        sr.clamp(8_000.0, 384_000.0)
    } else {
        48_000.0
    };
    let norm = |db: f32| ((db.clamp(-12.0, 12.0) + 12.0) / 24.0) as f64;
    let log_between = |lo: f32, hi: f32, t: f64| {
        f64::from(lo) * (f64::from(hi) / f64::from(lo)).powf(t.clamp(0.0, 1.0))
    };
    let r_bass = log_between(v.r_bass_min, v.r_bass_max, 1.0 - norm(bass_db));
    let r_mid = log_between(v.r_mid_min, v.r_mid_max, norm(mid_db));
    let r_treble = log_between(v.r_treble_min, v.r_treble_max, norm(treble_db));
    let (rs, rl) = (
        f64::from(v.r_slope).max(100.0),
        f64::from(v.r_load).max(100.0),
    );
    let (cb, cm, ct) = (
        f64::from(v.c_bass).max(1e-12),
        f64::from(v.c_mid).max(1e-12),
        f64::from(v.c_treble).max(1e-12),
    );
    // Stray capacitance at the output node makes the descriptor matrix regular (the only
    // capacitance otherwise between nodes A and N would leave an algebraic common mode).
    let cl = 220e-12f64;
    let (gs, gb, gm, gt, gl) = (
        1.0 / rs,
        1.0 / r_bass,
        1.0 / r_mid,
        1.0 / r_treble,
        1.0 / rl,
    );
    let mut e = [[0.0f64; 4]; 4];
    e[0] = [cb, -cb, 0.0, 0.0];
    e[1] = [-cb, cb + cl, 0.0, 0.0];
    e[2] = [0.0, 0.0, cm, 0.0];
    e[3] = [0.0, 0.0, 0.0, ct];
    let mut g = [[0.0f64; 4]; 4];
    g[0][0] = gs + gb;
    g[0][1] = -gb;
    g[1][0] = -gb;
    g[1][1] = gb + gl + gm + gt;
    g[1][2] = -gm;
    g[1][3] = -gt;
    g[2][1] = -gm;
    g[2][2] = gm;
    g[3][1] = -gt;
    g[3][3] = gt;
    let bc_in = [gs, 0.0, 0.0, 0.0];
    let unity = ToneStack::unity();
    let Some(e_inv) = invert4(e) else {
        return unity;
    };
    let mut ac = [[0.0f64; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += e_inv[i][k] * -g[k][j];
            }
            ac[i][j] = sum;
        }
    }
    let mut bc = [0.0f64; 4];
    for i in 0..4 {
        let mut sum = 0.0;
        for k in 0..4 {
            sum += e_inv[i][k] * bc_in[k];
        }
        bc[i] = sum;
    }
    let dt = 1.0 / f64::from(sr);
    let mut m1 = [[0.0f64; 4]; 4];
    let mut m2 = [[0.0f64; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            let term = 0.5 * dt * ac[i][j];
            m1[i][j] = if i == j { 1.0 } else { 0.0 } - term;
            m2[i][j] = if i == j { 1.0 } else { 0.0 } + term;
        }
    }
    let Some(m1_inv) = invert4(m1) else {
        return unity;
    };
    let ad = mul4(m1_inv, m2);
    let mut bd = [0.0f64; 4];
    for i in 0..4 {
        let mut sum = 0.0;
        for k in 0..4 {
            sum += m1_inv[i][k] * (0.5 * dt * bc[k]);
        }
        bd[i] = sum;
    }
    let mut a = [[0.0f32; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            if !ad[i][j].is_finite() {
                return unity;
            }
            a[i][j] = ad[i][j] as f32;
        }
    }
    let mut b = [0.0f32; 4];
    for i in 0..4 {
        if !bd[i].is_finite() {
            return unity;
        }
        b[i] = bd[i] as f32;
    }
    // Guard against an unstable discretisation (the passive network is stable by construction,
    // but extreme parameter values are clamped here instead of allowed to ring away): the
    // impulse response of the state matrix must not grow.
    let mut probe = [0.0f64; 4];
    probe[1] = 1.0;
    for _ in 0..2048 {
        let mut next = [0.0f64; 4];
        for i in 0..4 {
            for j in 0..4 {
                next[i] += ad[i][j] * probe[j];
            }
        }
        probe = next;
        let norm = probe.iter().map(|z| z * z).sum::<f64>().sqrt();
        if !norm.is_finite() || norm > 4.0 {
            return unity;
        }
    }
    ToneStack {
        a,
        b,
        x: [0.0; 4],
        u_prev: 0.0,
        gain: v.makeup.clamp(0.2, 8.0),
        passthrough: false,
    }
}

/// What makes one amplifier model sound like itself: its gain structure, the filters around
/// the valves and the centres of its tone stack.
struct AmpModel {
    /// Input sensitivity: how hard the first valve is driven at 0 dB of Gain.
    input: f32,
    /// Trim of each of the four gain stages (each also gets a quarter of the Gain knob).
    stages: [f32; 4],
    /// Grid bias of every stage: the asymmetry that makes the even harmonics.
    bias: f32,
    /// Input high-pass (Hz): rumble and handling noise.
    input_hp: f32,
    /// Low-pass before the valves (Hz): the amp's own loss of the very top.
    pre_lp: f32,
    /// Inter-stage coupling capacitors (Hz): the bass does not build up in the chain.
    coupling_hz: f32,
    #[allow(dead_code)]
    bass_hz: f32,
    #[allow(dead_code)]
    mid_hz: f32,
    #[allow(dead_code)]
    mid_q: f32,
    #[allow(dead_code)]
    treble_hz: f32,
    presence_hz: f32,
    /// How strongly Presence acts (1.0 = ±6 dB).
    presence_amt: f32,
    /// Makes up the quietness of the gain structure, in dB.
    level_db: f32,
}

static AMP_VOICES: [AmpModel; AMP_MODELS.len()] = [
    AmpModel {
        input: 1.0,
        stages: [1.0, 0.9, 0.8, 0.7],
        bias: 0.05,
        input_hp: 55.0,
        pre_lp: 8_000.0,
        coupling_hz: 90.0,
        bass_hz: 110.0,
        mid_hz: 650.0,
        mid_q: 0.8,
        treble_hz: 3_000.0,
        presence_hz: 4_500.0,
        presence_amt: 0.6,
        level_db: 6.0,
    },
    AmpModel {
        input: 1.2,
        stages: [1.0, 0.85, 0.7, 0.6],
        bias: 0.12,
        input_hp: 50.0,
        pre_lp: 7_200.0,
        coupling_hz: 75.0,
        bass_hz: 120.0,
        mid_hz: 500.0,
        mid_q: 0.9,
        treble_hz: 3_100.0,
        presence_hz: 4_200.0,
        presence_amt: 0.7,
        level_db: 7.0,
    },
    AmpModel {
        input: 1.6,
        stages: [1.0, 0.8, 0.65, 0.55],
        bias: 0.1,
        input_hp: 60.0,
        pre_lp: 7_000.0,
        coupling_hz: 65.0,
        bass_hz: 100.0,
        mid_hz: 800.0,
        mid_q: 1.2,
        treble_hz: 3_300.0,
        presence_hz: 5_200.0,
        presence_amt: 1.0,
        level_db: 6.0,
    },
    AmpModel {
        input: 2.2,
        stages: [1.0, 0.8, 0.6, 0.5],
        bias: 0.16,
        input_hp: 65.0,
        pre_lp: 6_800.0,
        coupling_hz: 55.0,
        bass_hz: 90.0,
        mid_hz: 900.0,
        mid_q: 1.3,
        treble_hz: 3_500.0,
        presence_hz: 6_000.0,
        presence_amt: 1.2,
        level_db: 6.0,
    },
    AmpModel {
        input: 1.1,
        stages: [1.0, 0.9, 0.8, 0.7],
        bias: 0.08,
        input_hp: 35.0,
        pre_lp: 6_000.0,
        coupling_hz: 40.0,
        bass_hz: 80.0,
        mid_hz: 550.0,
        mid_q: 0.7,
        treble_hz: 2_600.0,
        presence_hz: 3_000.0,
        presence_amt: 0.4,
        level_db: 5.0,
    },
    AmpModel {
        input: 0.64,
        stages: [0.91, 0.9, 0.81, 0.69],
        bias: 0.037,
        input_hp: 66.0,
        pre_lp: 10_000.0,
        coupling_hz: 90.0,
        bass_hz: 108.0,
        mid_hz: 460.0,
        mid_q: 0.6,
        treble_hz: 3_900.0,
        presence_hz: 5_400.0,
        presence_amt: 0.55,
        level_db: 8.0,
    },
    AmpModel {
        input: 3.4,
        stages: [1.1, 0.77, 0.58, 0.67],
        bias: 0.095,
        input_hp: 89.0,
        pre_lp: 6_350.0,
        coupling_hz: 108.0,
        bass_hz: 96.0,
        mid_hz: 725.0,
        mid_q: 1.1,
        treble_hz: 2_900.0,
        presence_hz: 4_980.0,
        presence_amt: 1.4,
        level_db: 4.0,
    },
];

/// The colour of a speaker cabinet: its low cut, two resonances and two low-passes.
struct CabVoice {
    hp: f32,
    /// (frequency, gain, Q) of each resonance.
    peak1: [f32; 3],
    peak2: [f32; 3],
    lp1: f32,
    lp2: f32,
}

static AMP_CAB_VOICES: [CabVoice; 3] = [
    CabVoice {
        hp: 95.0,
        peak1: [120.0, 3.0, 1.2],
        peak2: [2_600.0, 2.5, 0.9],
        lp1: 5_200.0,
        lp2: 7_500.0,
    },
    CabVoice {
        hp: 80.0,
        peak1: [110.0, 4.0, 1.1],
        peak2: [2_200.0, 3.0, 1.0],
        lp1: 4_700.0,
        lp2: 6_800.0,
    },
    CabVoice {
        hp: 40.0,
        peak1: [90.0, 2.5, 1.0],
        peak2: [1_800.0, 2.0, 0.8],
        lp1: 4_200.0,
        lp2: 6_000.0,
    },
];

/// One side of the 31-tap half-band filter that doubles the sample rate around the valves
/// (Kaiser window, 8 stops at the base rate, about 45 dB down from 6 kHz). The taps are
/// symmetric, so only one side is stored; the centre is the flat half.
const HB_SIDE: [f32; 8] = [
    0.313_045_53,
    -0.091_224_81,
    0.041_536_7,
    -0.019_227_64,
    0.008_020_324,
    -0.002_734_441,
    0.000_642_254,
    -0.000_049_63,
];
const HB_CENTRE: f32 = 0.499_983_4;
/// The delay the Amp Designer's up and down half-band pair adds, in samples at the base rate:
/// measured as 14.5 samples (the impulse response splits evenly between two samples), so
/// it is reported rounded up, to keep the mix from running ahead of the amp.
const AMP_LATENCY: usize = 15;

const MULTI_PARAMS: [ParamInfo; 16] = [
    pl("Low Freq", 30.0, 400.0, 80.0, "Hz"),
    p("Low Gain", -18.0, 18.0, 0.0, "dB"),
    pl("Band 2 Freq", 60.0, 1200.0, 250.0, "Hz"),
    p("Band 2 Gain", -18.0, 18.0, 0.0, "dB"),
    pl("Band 2 Q", 0.3, 8.0, 1.0, ""),
    pl("Band 3 Freq", 200.0, 4000.0, 800.0, "Hz"),
    p("Band 3 Gain", -18.0, 18.0, 0.0, "dB"),
    pl("Band 3 Q", 0.3, 8.0, 1.0, ""),
    pl("Band 4 Freq", 500.0, 8000.0, 2500.0, "Hz"),
    p("Band 4 Gain", -18.0, 18.0, 0.0, "dB"),
    pl("Band 4 Q", 0.3, 8.0, 1.0, ""),
    pl("Band 5 Freq", 1000.0, 16000.0, 6000.0, "Hz"),
    p("Band 5 Gain", -18.0, 18.0, 0.0, "dB"),
    pl("Band 5 Q", 0.3, 8.0, 1.0, ""),
    pl("High Freq", 2000.0, 18000.0, 10000.0, "Hz"),
    p("High Gain", -18.0, 18.0, 0.0, "dB"),
];

/// How long the Limiter looks ahead, in seconds.
const LOOKAHEAD: f32 = 0.002;

/// The Limiter's look-ahead window in samples (its delay is one less).
fn limiter_len(sr: f32) -> usize {
    ((LOOKAHEAD * sr).round() as usize).max(2)
}

impl FxKind {
    pub const ALL: [FxKind; 48] = [
        FxKind::ChannelEq,
        FxKind::Compressor,
        FxKind::MultiComp,
        FxKind::Reverb,
        FxKind::Delay,
        FxKind::Chorus,
        FxKind::Phaser,
        FxKind::Overdrive,
        FxKind::Filter,
        FxKind::Gate,
        FxKind::Limiter,
        FxKind::MultiEq,
        FxKind::Amp,
        FxKind::GuitarBoard,
        FxKind::MasteringAssistant,
        FxKind::PultEq,
        FxKind::KestrelEq,
        FxKind::Decimator,
        FxKind::LoFi,
        FxKind::LemonLimiter,
        FxKind::LemonClip,
        FxKind::LemonDist,
        FxKind::LemonTransient,
        FxKind::LemonDelay,
        FxKind::LemonReverb,
        FxKind::FreqShifter,
        FxKind::AutoPan,
        FxKind::PitchCorrection,
        FxKind::MarbbleChannelEq,
        FxKind::MarbbleLinearPhaseEq,
        FxKind::MarbbleCompressor,
        FxKind::MarbbleLimiter,
        FxKind::MarbbleGate,
        FxKind::MarbbleDeEsser,
        FxKind::MarbbleReverb,
        FxKind::MarbbleDelay,
        FxKind::MarbbleChorus,
        FxKind::MarbbleFlanger,
        FxKind::MarbblePhaser,
        FxKind::MarbbleTremolo,
        FxKind::MarbbleOverdrive,
        FxKind::MarbbleDistortion,
        FxKind::MarbbleGain,
        FxKind::MarbbleTuner,
        FxKind::MarbbleLoudness,
        FxKind::FetComp,
        FxKind::VortexPulse,
        FxKind::Plumbline,
    ];

    /// If this is one of the 17 built-in effects ported from Marbble, returns its `"builtin:*"` id.
    pub const fn marbble_id(self) -> Option<&'static str> {
        match self {
            FxKind::MarbbleChannelEq => Some("builtin:channel-eq"),
            FxKind::MarbbleLinearPhaseEq => Some("builtin:linear-phase-eq"),
            FxKind::MarbbleCompressor => Some("builtin:compressor"),
            FxKind::MarbbleLimiter => Some("builtin:limiter"),
            FxKind::MarbbleGate => Some("builtin:noise-gate"),
            FxKind::MarbbleDeEsser => Some("builtin:deesser"),
            FxKind::MarbbleReverb => Some("builtin:reverb"),
            FxKind::MarbbleDelay => Some("builtin:delay"),
            FxKind::MarbbleChorus => Some("builtin:chorus"),
            FxKind::MarbbleFlanger => Some("builtin:flanger"),
            FxKind::MarbblePhaser => Some("builtin:phaser"),
            FxKind::MarbbleTremolo => Some("builtin:tremolo"),
            FxKind::MarbbleOverdrive => Some("builtin:overdrive"),
            FxKind::MarbbleDistortion => Some("builtin:distortion"),
            FxKind::MarbbleGain => Some("builtin:gain"),
            FxKind::MarbbleTuner => Some("builtin:tuner"),
            FxKind::MarbbleLoudness => Some("builtin:loudness"),
            _ => None,
        }
    }

    /// The name the mixer shows in the slot.
    pub fn name(self) -> &'static str {
        match self {
            FxKind::ChannelEq => "Channel EQ",
            FxKind::Compressor => "Compressor",
            FxKind::MultiComp => "Multi-Band Compressor",
            FxKind::Reverb => "Convolution Reverb",
            FxKind::Delay => "Tape Delay",
            FxKind::Chorus => "Chorus",
            FxKind::Phaser => "Phaser",
            FxKind::Overdrive => "Overdrive",
            FxKind::Filter => "Filter",
            FxKind::Gate => "Noise Gate",
            FxKind::Limiter => "Limiter",
            FxKind::MultiEq => "Multi-Band EQ",
            FxKind::Amp => "Guitar Amp",
            FxKind::GuitarBoard => "Guitar Board",
            FxKind::MasteringAssistant => "Mastering Assistant",
            FxKind::Plugin => "Plug-in",
            FxKind::PultEq => "Pult EQ",
            FxKind::KestrelEq => "Kestrel EQ",
            FxKind::Decimator => "Mosaic Decimator",
            FxKind::LoFi => "Dustbowl Lo-Fi",
            FxKind::LemonLimiter => "Lemon Limiter",
            FxKind::LemonClip => "Lemon Soft Clipper",
            FxKind::LemonDist => "Lemon Fast Dist",
            FxKind::LemonTransient => "Lemon Transient",
            FxKind::LemonDelay => "Lemon Delay",
            FxKind::LemonReverb => "Lemon Reverb",
            FxKind::FreqShifter => "Frequency Shifter",
            FxKind::AutoPan => "Auto-Pan",
            FxKind::PitchCorrection => "Pitch Correction",
            FxKind::MarbbleChannelEq => "Marbble Channel EQ",
            FxKind::MarbbleLinearPhaseEq => "Marbble Linear Phase EQ",
            FxKind::MarbbleCompressor => "Marbble Compressor",
            FxKind::MarbbleLimiter => "Marbble Limiter",
            FxKind::MarbbleGate => "Marbble Noise Gate",
            FxKind::MarbbleDeEsser => "Marbble De-Esser",
            FxKind::MarbbleReverb => "Marbble Reverb",
            FxKind::MarbbleDelay => "Marbble Delay",
            FxKind::MarbbleChorus => "Marbble Chorus",
            FxKind::MarbbleFlanger => "Marbble Flanger",
            FxKind::MarbblePhaser => "Marbble Phaser",
            FxKind::MarbbleTremolo => "Marbble Tremolo",
            FxKind::MarbbleOverdrive => "Marbble Overdrive",
            FxKind::MarbbleDistortion => "Marbble Distortion",
            FxKind::MarbbleGain => "Marbble Gain",
            FxKind::MarbbleTuner => "Marbble Tuner",
            FxKind::MarbbleLoudness => "Marbble Loudness",
            FxKind::FetComp => "Hornet Compressor",
            FxKind::VortexPulse => "Vortex Pulse",
            FxKind::Plumbline => "Plumbline",
        }
    }

    /// How many samples the effect delays the sound by (its look-ahead or its filters'
    /// delay), at `sample_rate`. The mixer delays every other strip by the same amount.
    pub fn latency_samples(self, sample_rate: f32) -> usize {
        match self {
            FxKind::Limiter => limiter_len(sample_rate.clamp(8_000.0, 384_000.0)) - 1,
            FxKind::LemonLimiter => {
                ((0.005 * sample_rate.clamp(8_000.0, 384_000.0)).round() as usize).max(1)
            }
            FxKind::PitchCorrection => (crate::native_fx::tune::LATENCY_SECONDS
                * f64::from(sample_rate.clamp(8_000.0, 384_000.0)))
            .round() as usize,
            FxKind::Amp => AMP_LATENCY,
            FxKind::MasteringAssistant => crate::master_assist::latency(sample_rate),
            FxKind::Plugin => PLUGIN_BLOCK,
            FxKind::Plumbline => crate::plumbline::latency_for(sample_rate),
            FxKind::Reverb => crate::convolver::BLOCK,
            _ if self.marbble_id().is_some() => PLUGIN_BLOCK,
            _ => 0,
        }
    }

    /// The kind for a name from a project file or a Library patch (several spellings).
    pub fn from_name(name: &str) -> Option<FxKind> {
        let n = name.trim().to_ascii_lowercase();
        Some(match n.as_str() {
            "channel eq" | "eq" => FxKind::ChannelEq,
            "compressor" => FxKind::Compressor,
            "multi-band compressor"
            | "multiband compressor"
            | "multi band compressor"
            | "multipressor" => FxKind::MultiComp,
            "space d" | "space designer" | "convolution reverb" | "reverb" => FxKind::Reverb,
            "tape delay" | "delay" | "echo" => FxKind::Delay,
            "chorus" => FxKind::Chorus,
            "phaser" => FxKind::Phaser,
            "overdrive" | "distortion" => FxKind::Overdrive,
            "filter" => FxKind::Filter,
            "noise gate" | "gate" => FxKind::Gate,
            "limiter" | "adaptive limiter" => FxKind::Limiter,
            "multi-band eq" | "multiband eq" | "multi band eq" => FxKind::MultiEq,
            "amp designer" | "amp" | "guitar amp" => FxKind::Amp,
            "guitar board" | "pedalboard" => FxKind::GuitarBoard,
            "mastering assistant" => FxKind::MasteringAssistant,
            "plug-in" | "plugin" | "ladspa" => FxKind::Plugin,
            "pult eq" | "pulteq" | "pultec eq" | "tube eq" => FxKind::PultEq,
            "kestrel eq" | "kestreleq" | "console eq" | "vintage console eq" => FxKind::KestrelEq,
            "mosaic decimator" | "mosaic" | "decimator" | "bitcrusher" | "bit crusher" => {
                FxKind::Decimator
            }
            "dustbowl lo-fi" | "dustbowl" | "lo-fi" | "lofi" | "lo fi" => FxKind::LoFi,
            "lemon limiter" => FxKind::LemonLimiter,
            "lemon soft clipper" | "lemon clip" | "soft clipper" => FxKind::LemonClip,
            "lemon fast dist" | "lemon fast distortion" | "fast dist" | "fast distortion" => {
                FxKind::LemonDist
            }
            "lemon transient" | "lemon transient processor" | "transient processor" => {
                FxKind::LemonTransient
            }
            "lemon delay" => FxKind::LemonDelay,
            "lemon reverb" => FxKind::LemonReverb,
            "frequency shifter" | "bode frequency shifter" | "bode shifter" | "freq shifter" => {
                FxKind::FreqShifter
            }
            "auto-pan" | "autopan" | "auto pan" => FxKind::AutoPan,
            "pitch correction" | "tune" | "dori tune" | "auto tune" => FxKind::PitchCorrection,
            "marbble channel eq" => FxKind::MarbbleChannelEq,
            "marbble linear phase eq" => FxKind::MarbbleLinearPhaseEq,
            "marbble compressor" => FxKind::MarbbleCompressor,
            "marbble limiter" => FxKind::MarbbleLimiter,
            "marbble noise gate" | "marbble gate" => FxKind::MarbbleGate,
            "marbble de-esser" | "marbble deesser" => FxKind::MarbbleDeEsser,
            "marbble reverb" => FxKind::MarbbleReverb,
            "marbble delay" => FxKind::MarbbleDelay,
            "marbble chorus" => FxKind::MarbbleChorus,
            "marbble flanger" => FxKind::MarbbleFlanger,
            "marbble phaser" => FxKind::MarbblePhaser,
            "marbble tremolo" => FxKind::MarbbleTremolo,
            "marbble overdrive" => FxKind::MarbbleOverdrive,
            "marbble distortion" => FxKind::MarbbleDistortion,
            "marbble gain" => FxKind::MarbbleGain,
            "marbble tuner" => FxKind::MarbbleTuner,
            "marbble loudness" | "marbble loudness meter" => FxKind::MarbbleLoudness,
            "hornet compressor" | "hornet" | "fet compressor" | "vintage fet" => FxKind::FetComp,
            "vortex pulse" | "vortex" | "compression sustainer" | "sustainer" => {
                FxKind::VortexPulse
            }
            "plumbline" | "pitch corrector" | "tuner" => FxKind::Plumbline,
            _ => return None,
        })
    }

    /// Names, ranges and defaults of the parameters.
    pub fn params(self) -> &'static [ParamInfo] {
        match self {
            FxKind::ChannelEq => &EQ_PARAMS,
            FxKind::Compressor => &COMP_PARAMS,
            FxKind::MultiComp => &MULTICOMP_PARAMS,
            FxKind::Reverb => &REVERB_PARAMS,
            FxKind::Delay => &DELAY_PARAMS,
            FxKind::Chorus => &CHORUS_PARAMS,
            FxKind::Phaser => &PHASER_PARAMS,
            FxKind::Overdrive => &DRIVE_PARAMS,
            FxKind::Filter => &FILTER_PARAMS,
            FxKind::Gate => &GATE_PARAMS,
            FxKind::Limiter => &LIMIT_PARAMS,
            FxKind::MultiEq => &MULTI_PARAMS,
            FxKind::Amp => &AMP_PARAMS,
            FxKind::GuitarBoard => &BOARD_PARAMS,
            FxKind::MasteringAssistant => &MASTER_ASSIST_PARAMS,
            FxKind::Plugin => &PLUGIN_PARAMS,
            FxKind::PultEq => &PULT_PARAMS,
            FxKind::KestrelEq => &KESTREL_PARAMS,
            FxKind::Decimator => &MOSAIC_PARAMS,
            FxKind::LoFi => &DUSTBOWL_PARAMS,
            FxKind::LemonLimiter => &LEMON_LIMITER_PARAMS,
            FxKind::LemonClip => &LEMON_CLIP_PARAMS,
            FxKind::LemonDist => &LEMON_DIST_PARAMS,
            FxKind::LemonTransient => &LEMON_TRANSIENT_PARAMS,
            FxKind::LemonDelay => &LEMON_DELAY_PARAMS,
            FxKind::LemonReverb => &LEMON_REVERB_PARAMS,
            FxKind::FreqShifter => &FREQ_SHIFTER_PARAMS,
            FxKind::AutoPan => &AUTOPAN_PARAMS,
            FxKind::PitchCorrection => &PITCH_CORRECTION_PARAMS,
            FxKind::FetComp => &HORNET_PARAMS,
            FxKind::VortexPulse => &VORTEX_PARAMS,
            FxKind::Plumbline => &PLUMBLINE_PARAMS,
            _ if self.marbble_id().is_some() => {
                marbble_params_for(self.marbble_id().unwrap_or_default())
            }
            _ => &[],
        }
    }

    /// The parameters of a new effect of this kind.
    pub fn defaults(self) -> [f32; MAX_FX_PARAMS] {
        let mut v = [0.0; MAX_FX_PARAMS];
        for (slot, info) in v.iter_mut().zip(self.params()) {
            *slot = info.default;
        }
        v
    }

    /// `values` with each parameter put into its range (not finite: its default); the unused
    /// ones are zero.
    pub fn clamp_params(self, values: [f32; MAX_FX_PARAMS]) -> [f32; MAX_FX_PARAMS] {
        let mut v = [0.0; MAX_FX_PARAMS];
        for ((slot, info), x) in v.iter_mut().zip(self.params()).zip(values) {
            *slot = if x.is_finite() {
                x.clamp(info.min, info.max)
            } else {
                info.default
            };
        }
        v
    }
}

/// One biquad filter (RBJ cookbook), per channel state in transposed direct form II.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

#[derive(Clone, Copy)]
pub(crate) enum Shape {
    LowShelf,
    HighShelf,
    Peak,
    Low,
    High,
    Band,
}

impl Biquad {
    pub(crate) fn unity() -> Self {
        Self {
            b0: 1.0,
            ..Self::default()
        }
    }

    pub(crate) fn make(shape: Shape, freq: f32, q: f32, gain_db: f32, sr: f32) -> Self {
        let f = freq.clamp(10.0, sr * 0.45);
        let w = TAU * f / sr;
        let (sin, cos) = (w.sin(), w.cos());
        let q = q.max(0.1);
        let alpha = sin / (2.0 * q);
        let a = 10f32.powf(gain_db / 40.0);
        let (b0, b1, b2, a0, a1, a2) = match shape {
            Shape::Peak => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            Shape::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - s),
                    (a + 1.0) + (a - 1.0) * cos + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - s,
                )
            }
            Shape::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - s),
                    (a + 1.0) - (a - 1.0) * cos + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - s,
                )
            }
            Shape::Low => (
                (1.0 - cos) * 0.5,
                1.0 - cos,
                (1.0 - cos) * 0.5,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            Shape::High => (
                (1.0 + cos) * 0.5,
                -(1.0 + cos),
                (1.0 + cos) * 0.5,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            Shape::Band => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            ..Self::default()
        }
    }

    /// The new filter with the old one's memory, so a knob that turns does not click.
    pub(crate) fn retuned(self, new: Biquad) -> Biquad {
        Biquad {
            z1: self.z1,
            z2: self.z2,
            ..new
        }
    }

    /// The same filter with its memory cleared.
    pub(crate) fn cleared(self) -> Self {
        Self {
            z1: 0.0,
            z2: 0.0,
            ..self
        }
    }

    #[inline]
    pub(crate) fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    /// Gain in dB at `freq`.
    pub(crate) fn response_db(&self, freq: f32, sr: f32) -> f32 {
        let w = TAU * freq.clamp(1.0, sr * 0.5) / sr;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        let num = nr * nr + ni * ni;
        let den = (dr * dr + di * di).max(1e-20);
        10.0 * (num / den).max(1e-20).log10()
    }
}

/// The Channel EQ's 14 cascaded biquad filters for `params`:
/// - 0..3: HPF (up to 4 biquads for 6/12/18/24/36/48 dB/Oct slope)
/// - 4: Low Shelf
/// - 5: Low-Mid Bell
/// - 6: Mid Bell
/// - 7: High-Mid Bell
/// - 8: Upper-Mid Bell
/// - 9: High Shelf
/// - 10..13: LPF (up to 4 biquads for 6/12/18/24/36/48 dB/Oct slope)
const EQ_FILTERS: usize = 16;

pub(crate) fn eq_filters(params: &[f32; MAX_FX_PARAMS], sr: f32) -> [Biquad; EQ_FILTERS] {
    let mut out = [Biquad::unity(); EQ_FILTERS];
    let q_couple = params[eq_idx::Q_COUPLE] > 0.5;

    // Helper to compute coupled Q for bell and shelf filters
    let couple_q = |q: f32, gain_db: f32| -> f32 {
        if q_couple {
            (q * (1.0 + (gain_db.abs() / 24.0) * 0.75)).clamp(0.1, 10.0)
        } else {
            q
        }
    };

    // Helper for slope stage count (0: 6dB, 1: 12dB, 2: 18dB, 3: 24dB, 4: 36dB, 5: 48dB)
    let slope_count = |s: f32| -> usize {
        match s.round() as i32 {
            0 => 1,
            1 => 1,
            2 => 2,
            3 => 2,
            4 => 3,
            _ => 4,
        }
    };

    // 1. HPF (slots 0..3)
    if params[eq_idx::HPF_ON] > 0.5 {
        let f = params[eq_idx::HPF_FREQ].clamp(20.0, sr * 0.49);
        let q = params[eq_idx::HPF_Q].clamp(0.1, 10.0);
        let stages = slope_count(params[eq_idx::HPF_SLOPE]);
        let b = Biquad::make(Shape::High, f, q, 0.0, sr);
        out[..stages].fill(b);
    }

    // 2. Low Shelf (slot 4)
    if params[eq_idx::LOW_SHELF_ON] > 0.5 {
        let f = params[eq_idx::LOW_SHELF_FREQ].clamp(20.0, sr * 0.49);
        let gain = params[eq_idx::LOW_SHELF_GAIN];
        let q = couple_q(params[eq_idx::LOW_SHELF_Q], gain);
        if gain.abs() > 0.01 {
            out[4] = Biquad::make(Shape::LowShelf, f, q, gain, sr);
        }
    }

    // 3. Low-Mid Bell (slot 5)
    if params[eq_idx::LOW_MID_ON] > 0.5 {
        let f = params[eq_idx::LOW_MID_FREQ].clamp(20.0, sr * 0.49);
        let gain = params[eq_idx::LOW_MID_GAIN];
        let q = couple_q(params[eq_idx::LOW_MID_Q], gain);
        if gain.abs() > 0.01 {
            out[5] = Biquad::make(Shape::Peak, f, q, gain, sr);
        }
    }

    // 4. Mid Bell (slot 6)
    if params[eq_idx::MID_ON] > 0.5 {
        let f = params[eq_idx::MID_FREQ].clamp(20.0, sr * 0.49);
        let gain = params[eq_idx::MID_GAIN];
        let q = couple_q(params[eq_idx::MID_Q], gain);
        if gain.abs() > 0.01 {
            out[6] = Biquad::make(Shape::Peak, f, q, gain, sr);
        }
    }

    // 5. High-Mid Bell (slot 7)
    if params[eq_idx::HIGH_MID_ON] > 0.5 {
        let f = params[eq_idx::HIGH_MID_FREQ].clamp(20.0, sr * 0.49);
        let gain = params[eq_idx::HIGH_MID_GAIN];
        let q = couple_q(params[eq_idx::HIGH_MID_Q], gain);
        if gain.abs() > 0.01 {
            out[7] = Biquad::make(Shape::Peak, f, q, gain, sr);
        }
    }

    // 6. Upper-Mid Bell (slot 8)
    if params[eq_idx::UPPER_MID_ON] > 0.5 {
        let f = params[eq_idx::UPPER_MID_FREQ].clamp(20.0, sr * 0.49);
        let gain = params[eq_idx::UPPER_MID_GAIN];
        let q = couple_q(params[eq_idx::UPPER_MID_Q], gain);
        if gain.abs() > 0.01 {
            out[8] = Biquad::make(Shape::Peak, f, q, gain, sr);
        }
    }

    // 7. High Shelf (slot 9)
    if params[eq_idx::HIGH_SHELF_ON] > 0.5 {
        let f = params[eq_idx::HIGH_SHELF_FREQ].clamp(20.0, sr * 0.49);
        let gain = params[eq_idx::HIGH_SHELF_GAIN];
        let q = couple_q(params[eq_idx::HIGH_SHELF_Q], gain);
        if gain.abs() > 0.01 {
            out[9] = Biquad::make(Shape::HighShelf, f, q, gain, sr);
        }
    }

    // 8. LPF (slots 10..13)
    if params[eq_idx::LPF_ON] > 0.5 {
        let f = params[eq_idx::LPF_FREQ].clamp(20.0, sr * 0.49);
        let q = params[eq_idx::LPF_Q].clamp(0.1, 10.0);
        let stages = slope_count(params[eq_idx::LPF_SLOPE]);
        let b = Biquad::make(Shape::Low, f, q, 0.0, sr);
        out[10..10 + stages].fill(b);
    }

    match params[eq_idx::CURVE].round() as u8 {
        1 => {
            for (i, on, freq, gain, shape, q) in [
                (
                    4,
                    eq_idx::LOW_SHELF_ON,
                    params[eq_idx::LOW_SHELF_FREQ],
                    eq_idx::LOW_SHELF_GAIN,
                    Shape::LowShelf,
                    0.9,
                ),
                (
                    6,
                    eq_idx::MID_ON,
                    params[eq_idx::MID_FREQ],
                    eq_idx::MID_GAIN,
                    Shape::Peak,
                    0.8,
                ),
                (
                    9,
                    eq_idx::HIGH_SHELF_ON,
                    12_000.0,
                    eq_idx::HIGH_SHELF_GAIN,
                    Shape::HighShelf,
                    0.7,
                ),
            ] {
                if params[on] > 0.5 {
                    out[i] = Biquad::make(shape, freq, q, params[gain], sr);
                }
            }
        }
        2 => {
            if params[eq_idx::LOW_SHELF_ON] > 0.5 {
                let gain = params[eq_idx::LOW_SHELF_GAIN];
                [out[4], out[14]] = crate::pult_eq::low_pair(
                    params[eq_idx::LOW_SHELF_FREQ],
                    gain.max(0.0),
                    params[eq_idx::LOW_ATTEN] + (-gain).max(0.0),
                    sr,
                );
            }
            if params[eq_idx::HIGH_SHELF_ON] > 0.5 {
                let f = params[eq_idx::HIGH_SHELF_FREQ];
                let gain = params[eq_idx::HIGH_SHELF_GAIN];
                out[9] = Biquad::make(
                    Shape::Peak,
                    f,
                    params[eq_idx::HIGH_SHELF_Q],
                    gain.max(0.0),
                    sr,
                );
                out[15] = Biquad::make(
                    Shape::HighShelf,
                    f * 0.5,
                    0.55,
                    -params[eq_idx::HIGH_ATTEN] + gain.min(0.0),
                    sr,
                );
            }
        }
        _ => {}
    }
    out
}

/// The Multi-Band EQ's six filters: a low shelf, four bells and a high shelf.
fn multi_filters(pr: &[f32; MAX_FX_PARAMS], sr: f32) -> [Biquad; 6] {
    [
        Biquad::make(Shape::LowShelf, pr[0], 0.7, pr[1], sr),
        Biquad::make(Shape::Peak, pr[2], pr[4], pr[3], sr),
        Biquad::make(Shape::Peak, pr[5], pr[7], pr[6], sr),
        Biquad::make(Shape::Peak, pr[8], pr[10], pr[9], sr),
        Biquad::make(Shape::Peak, pr[11], pr[13], pr[12], sr),
        Biquad::make(Shape::HighShelf, pr[14], 0.7, pr[15], sr),
    ]
}

/// The gain in dB of an EQ (`ChannelEq` or `MultiEq`; flat for any other kind) at each of
/// `freqs`, for drawing its curve.
pub fn response_db(kind: FxKind, params: [f32; MAX_FX_PARAMS], freqs: &[f32], sr: f32) -> Vec<f32> {
    let params = kind.clamp_params(params);
    let filters: Vec<Biquad> = match kind {
        FxKind::ChannelEq => eq_filters(&params, sr).to_vec(),
        FxKind::MultiEq => multi_filters(&params, sr).to_vec(),
        FxKind::PultEq if params[crate::pult_eq::idx::MODE].round() as i32 != 0 => {
            crate::pult_eq::filters(&params, sr).to_vec()
        }
        FxKind::KestrelEq if params[crate::kestrel_eq::idx::MODE].round() as i32 != 0 => {
            crate::kestrel_eq::filters(&params, sr).to_vec()
        }
        _ => Vec::new(),
    };
    let master_gain = if kind == FxKind::ChannelEq {
        params[eq_idx::MASTER_GAIN]
    } else {
        0.0
    };
    freqs
        .iter()
        .map(|f| filters.iter().map(|b| b.response_db(*f, sr)).sum::<f32>() + master_gain)
        .collect()
}

/// The frequency response in dB of a specific Channel EQ band (0..7).
pub fn eq_band_response_db(
    band: usize,
    params: [f32; MAX_FX_PARAMS],
    freqs: &[f32],
    sr: f32,
) -> Vec<f32> {
    let all = eq_filters(&params, sr);
    let (slice, extra) = match band {
        0 => (&all[0..4], None),
        1 => (&all[4..5], Some(&all[14])),
        2 => (&all[5..6], None),
        3 => (&all[6..7], None),
        4 => (&all[7..8], None),
        5 => (&all[8..9], None),
        6 => (&all[9..10], Some(&all[15])),
        7 => (&all[10..14], None),
        _ => (&all[0..0], None),
    };
    freqs
        .iter()
        .map(|f| {
            slice
                .iter()
                .chain(extra)
                .map(|b| b.response_db(*f, sr))
                .sum()
        })
        .collect()
}

/// The Channel EQ's gain in dB at each of `freqs` (for drawing its curve).
pub fn eq_response_db(params: [f32; MAX_FX_PARAMS], freqs: &[f32], sr: f32) -> Vec<f32> {
    response_db(FxKind::ChannelEq, params, freqs, sr)
}

/// A delay line with linear interpolation. The buffer is a power of two long.
#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub(crate) buf: Vec<f32>,
    pos: usize,
    mask: usize,
}

impl Line {
    pub(crate) fn new(max_samples: usize) -> Self {
        let len = (max_samples + 2).next_power_of_two().max(4);
        Self {
            buf: vec![0.0; len],
            pos: 0,
            mask: len - 1,
        }
    }

    #[inline]
    pub(crate) fn push(&mut self, x: f32) {
        self.pos = (self.pos + 1) & self.mask;
        self.buf[self.pos] = x;
    }

    /// Forgets the samples in the line.
    pub(crate) fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }

    /// The sample written `delay` samples ago (a fraction is interpolated).
    #[inline]
    pub(crate) fn read(&self, delay: f32) -> f32 {
        let d = delay.clamp(1.0, (self.mask - 1) as f32);
        let whole = d as usize;
        let frac = d - whole as f32;
        let a = self.buf[self.pos.wrapping_sub(whole) & self.mask];
        let b = self.buf[self.pos.wrapping_sub(whole + 1) & self.mask];
        a + (b - a) * frac
    }
}

fn finite_or_zero(x: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

/// The linear gains of the Dry, Wet and Input settings of Space Designer (-96 dB is off).
fn space_gains(pr: &[f32]) -> [f32; 3] {
    use crate::convolver::sd;
    let db = |x: f32| {
        if x <= -95.9 {
            0.0
        } else {
            10f32.powf(x / 20.0)
        }
    };
    [db(pr[sd::DRY]), db(pr[sd::WET]), db(pr[sd::INPUT])]
}

/// The Output EQ of Space Designer: low shelf at 100 Hz, high shelf at 10 kHz.
fn space_eq(pr: &[f32], sr: f32) -> [Biquad; 2] {
    use crate::convolver::sd;
    [
        Biquad::make(Shape::LowShelf, 100.0, 0.707, pr[sd::OUT_LO], sr),
        Biquad::make(Shape::HighShelf, 10_000.0, 0.707, pr[sd::OUT_HI], sr),
    ]
}

/// Space Designer: the convolver and what goes around it. The response itself is made off
/// the audio thread and handed over with [`Fx::set_convolver`].
#[derive(Clone, Debug)]
struct SpaceState {
    conv: Box<Convolver>,
    /// The input before the convolver is delayed by the Predelay; the dry sound by what the
    /// convolver delays, so the two stay in time.
    pre: [Line; 2],
    dry: [Line; 2],
    /// The Output EQ on the reverb only: a low shelf at 100 Hz and a high shelf at 10 kHz.
    eq: [[Biquad; 2]; 2],
    /// The input level (linear, falls slowly), for the Input meter.
    in_peak: f32,
    /// The gain the Dry, Wet and Input settings make (linear), smoothed so a move does not
    /// click.
    gains: [f32; 3],
}

impl SpaceState {
    fn new(sr: f32, params: &[f32; MAX_FX_PARAMS]) -> Self {
        let pre_max = (0.5 * sr) as usize + 4;
        let eq = |_: usize| space_eq(params, sr);
        Self {
            conv: Box::new(Convolver::for_params(params, sr)),
            pre: [Line::new(pre_max), Line::new(pre_max)],
            dry: [
                Line::new(crate::convolver::BLOCK + 4),
                Line::new(crate::convolver::BLOCK + 4),
            ],
            eq: [eq(0), eq(1)],
            gains: space_gains(params),
            in_peak: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
struct CompState {
    /// The smoothed gain reduction, in dB (0 or more).
    reduction: f32,
    att_k: f32,
    rel_k: f32,
}

/// The Multi-Band Compressor's filters and one gain reduction per band. Each crossover is
/// Linkwitz-Riley 4th order (two Butterworth sections), so the three bands add back to the
/// input when no band compresses.
#[derive(Clone, Debug)]
struct MultiCompState {
    /// Low band: two low-pass sections at the low/mid crossover, per channel.
    low: [[Biquad; 2]; 2],
    /// Mid band: two high-pass sections at the low/mid crossover, then two low-pass sections
    /// at the mid/high crossover, per channel.
    mid: [[Biquad; 4]; 2],
    /// High band: two high-pass sections at the mid/high crossover, per channel.
    high: [[Biquad; 2]; 2],
    four: FourBand,
    reduction: [f32; 4],
    att_k: f32,
    rel_k: f32,
}

impl MultiCompState {
    fn new() -> Self {
        Self {
            low: [[Biquad::unity(); 2]; 2],
            mid: [[Biquad::unity(); 4]; 2],
            high: [[Biquad::unity(); 2]; 2],
            four: FourBand::default(),
            reduction: [0.0; 4],
            att_k: 0.0,
            rel_k: 0.0,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Crossover([[Biquad; 4]; 2]);

impl Crossover {
    fn tune(&mut self, hz: f32, sr: f32) {
        let q = std::f32::consts::FRAC_1_SQRT_2;
        let lo = Biquad::make(Shape::Low, hz, q, 0.0, sr);
        let hi = Biquad::make(Shape::High, hz, q, 0.0, sr);
        for channel in &mut self.0 {
            for (old, next) in channel.iter_mut().zip([lo, lo, hi, hi]) {
                *old = old.retuned(next);
            }
        }
    }

    fn split(&mut self, x: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let mut lo = [0.0; 2];
        let mut hi = [0.0; 2];
        for (ch, [lo_a, lo_b, hi_a, hi_b]) in self.0.iter_mut().enumerate() {
            lo[ch] = lo_b.tick(lo_a.tick(x[ch]));
            hi[ch] = hi_b.tick(hi_a.tick(x[ch]));
        }
        (lo, hi)
    }

    fn allpass(&mut self, x: [f32; 2]) -> [f32; 2] {
        let (lo, hi) = self.split(x);
        [lo[0] + hi[0], lo[1] + hi[1]]
    }

    fn reset(&mut self) {
        self.0.iter_mut().flatten().for_each(|b| *b = b.cleared());
    }
}

#[derive(Clone, Debug, Default)]
struct FourBand {
    crossover: [Crossover; 3],
    phase: [Crossover; 3],
    enabled: bool,
}

impl FourBand {
    fn tune(&mut self, p: &[f32; MAX_FX_PARAMS], sr: f32) {
        let enabled = p[multicomp_idx::FOUR_BANDS] >= 0.5;
        if enabled != self.enabled {
            self.reset();
            self.enabled = enabled;
        }
        if !enabled {
            return;
        }
        let top = sr * 0.45;
        let a = p[3].min(top * 0.9);
        let b = p[7].clamp(a * 1.04, top * 0.95);
        let c = p[multicomp_idx::UPPER_CROSSOVER].clamp(b * 1.04, top);
        for (filter, hz) in self.crossover.iter_mut().zip([a, b, c]) {
            filter.tune(hz, sr);
        }
        for (filter, hz) in self.phase.iter_mut().zip([b, c, c]) {
            filter.tune(hz, sr);
        }
    }

    fn split(&mut self, signal: [f32; 2]) -> [[f32; 2]; 4] {
        let (low, tail) = self.crossover[0].split(signal);
        let (mid, tail) = self.crossover[1].split(tail);
        let (high, top) = self.crossover[2].split(tail);
        // Give bands removed early the phase rotation of the later stages.
        let low = self.phase[0].allpass(low);
        [
            self.phase[1].allpass(low),
            self.phase[2].allpass(mid),
            high,
            top,
        ]
    }

    fn reset(&mut self) {
        self.crossover
            .iter_mut()
            .chain(&mut self.phase)
            .for_each(Crossover::reset);
    }
}

/// The crossover filters of the Multi-Band Compressor at its two split frequencies.
fn multicomp_filters(
    pr: &[f32; MAX_FX_PARAMS],
    sr: f32,
) -> ([Biquad; 2], [Biquad; 4], [Biquad; 2]) {
    // A 4th-order Linkwitz-Riley crossover: two Butterworth (Q = 0.71) sections in a row.
    let q = std::f32::consts::FRAC_1_SQRT_2;
    let top = sr * 0.45;
    let low = pr[3].min(top / 1.05);
    let high = pr[7].clamp(low * 1.05, top);
    let low_pass = Biquad::make(Shape::Low, low, q, 0.0, sr);
    let low_high_pass = Biquad::make(Shape::High, low, q, 0.0, sr);
    let high_pass = Biquad::make(Shape::High, high, q, 0.0, sr);
    let high_low_pass = Biquad::make(Shape::Low, high, q, 0.0, sr);
    (
        [low_pass, low_pass],
        [low_high_pass, low_high_pass, high_low_pass, high_low_pass],
        [high_pass, high_pass],
    )
}

/// The gain reduction a compressor takes for a level, in dB, with Logic's 6 dB soft knee.
#[inline]
fn compression_reduction(level_db: f32, threshold: f32, ratio: f32) -> f32 {
    let over = level_db - threshold;
    let knee = 6.0;
    let slope = 1.0 - 1.0 / ratio.max(1.0);
    if over <= -knee / 2.0 {
        0.0
    } else if over >= knee / 2.0 {
        over * slope
    } else {
        let x = over + knee / 2.0;
        slope * x * x / (2.0 * knee)
    }
}

#[derive(Clone, Debug)]
struct DelayState {
    lines: [Line; 2],
    tone: [f32; 2],
}

#[derive(Clone, Debug)]
struct ChorusState {
    lines: [Line; 2],
    phase: f32,
    tone_coeff: f32,
}

#[derive(Clone, Debug)]
struct PhaserState {
    // First-order allpass memory per stage and channel, and the last output for feedback.
    x1: [[f32; 4]; 2],
    y1: [[f32; 4]; 2],
    last: [f32; 2],
    phase: f32,
}

#[derive(Clone, Debug)]
struct DriveState {
    tone: [f32; 2],
    // One-pole DC blocker per channel.
    dc_in: [f32; 2],
    dc_out: [f32; 2],
    drive: f32,
    level: f32,
    tone_coeff: f32,
}

#[derive(Clone, Debug)]
struct GateState {
    /// Level follower, linear.
    env: f32,
    open: bool,
    hold_left: u32,
    gain: f32,
    open_at: f32,
    floor: f32,
    att_k: f32,
    rel_k: f32,
}

#[derive(Clone, Debug)]
struct LimiterState {
    /// The sound delayed by the look-ahead, per channel.
    delay: [Vec<f32>; 2],
    /// The gain each of the last samples needed, and the same after the sliding minimum
    /// and the moving average (which make the gain ramp down before the peak arrives).
    needs: Vec<f32>,
    avg: Vec<f32>,
    avg_sum: f32,
    pos: usize,
    /// The gain after the release.
    gain: f32,
    gain_in: f32,
    ceiling: f32,
    release: f32,
}

impl LimiterState {
    fn new(sr: f32) -> Self {
        let n = limiter_len(sr);
        Self {
            delay: [vec![0.0; n], vec![0.0; n]],
            needs: vec![1.0; n],
            avg: vec![1.0; n],
            avg_sum: n as f32,
            pos: 0,
            gain: 1.0,
            gain_in: 1.0,
            ceiling: 1.0,
            release: 0.0,
        }
    }
}

/// A 31-tap half-band filter, one run per channel: doubles or halves the rate with about
/// 45 dB of image and alias rejection.
#[derive(Clone, Copy, Debug, Default)]
struct Halfband {
    buf: [f32; 32],
    /// Where the newest sample went.
    pos: usize,
}

impl Halfband {
    /// One sample in, one sample out.
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        self.pos = (self.pos + 1) & 31;
        self.buf[self.pos] = x;
        let at = |d: usize| self.buf[(self.pos + 32 - d) & 31];
        // The centre tap is the middle of the window, fifteen samples back.
        let mut y = HB_CENTRE * at(15);
        for (i, w) in HB_SIDE.iter().enumerate() {
            let k = 2 * i + 1;
            y += w * (at(15 - k) + at(15 + k));
        }
        y
    }

    fn clear(&mut self) {
        *self = Self::default();
    }
}

/// The Amp Designer: four valve stages that clip softly (with a little asymmetry for the even
/// harmonics), the model's tone stack, a speaker cabinet and a microphone position. The
/// valves run at twice the sample rate, through a half-band filter, so the harmonics they
/// make do not fold back into the audible range.
#[derive(Clone, Debug)]
struct AmpState {
    input_hp: [Biquad; 2],
    pre_lp: [Biquad; 2],
    coupling: [[Biquad; 3]; 2],
    tonestack: [ToneStack; 2],
    presence: [Biquad; 2],
    cab: [[Biquad; 5]; 2],
    mic: [Biquad; 2],
    proximity: [Biquad; 2],
    ir_conv: Option<Box<Convolver>>,
    ir_hp: [Biquad; 2],
    ir_lp: [Biquad; 2],
    ir_gain: f32,
    ir_active: bool,
    nam: Option<Box<crate::nam_a2::NamModel>>,
    nam_drive: f32,
    nam_level: f32,
    nam_active: bool,
    up: [Halfband; 2],
    down: [Halfband; 2],
    dc_in: [f32; 2],
    dc_out: [f32; 2],
    /// Gain of each valve stage, from the Gain knob and the model.
    stage_gain: [f32; 4],
    bias: f32,
    bias_dc: f32,
    master: f32,
    clip: crate::guitar_saturation::DiodeClip,
    tape: crate::guitar_saturation::Tape,
    saturation: [f32; 2],
}

impl AmpState {
    fn new() -> Self {
        Self {
            input_hp: [Biquad::unity(); 2],
            pre_lp: [Biquad::unity(); 2],
            coupling: [[Biquad::unity(); 3]; 2],
            tonestack: [ToneStack::unity(), ToneStack::unity()],
            presence: [Biquad::unity(); 2],
            cab: [[Biquad::unity(); 5]; 2],
            mic: [Biquad::unity(); 2],
            proximity: [Biquad::unity(); 2],
            ir_conv: None,
            ir_hp: [Biquad::unity(); 2],
            ir_lp: [Biquad::unity(); 2],
            ir_gain: 1.0,
            ir_active: false,
            nam: None,
            nam_drive: 1.0,
            nam_level: 1.0,
            nam_active: false,
            up: [Halfband::default(); 2],
            down: [Halfband::default(); 2],
            dc_in: [0.0; 2],
            dc_out: [0.0; 2],
            stage_gain: [1.0; 4],
            bias: 0.0,
            bias_dc: 0.0,
            master: 1.0,
            clip: Default::default(),
            tape: Default::default(),
            saturation: [0.0; 2],
        }
    }

    /// One sample through the four valve stages, at twice the sample rate.
    #[inline]
    fn distort(&mut self, ch: usize, mut x: f32) -> f32 {
        x = self.clip.tick(ch, x, self.saturation[0]);
        for stage in 0..4 {
            // The coupling capacitor between the valves takes out the DC the bias adds.
            if stage > 0 {
                x = self.coupling[ch][stage - 1].tick(x);
            }
            x = (x * self.stage_gain[stage] + self.bias).tanh() - self.bias_dc;
        }
        self.tape.tick(ch, x, self.saturation[1])
    }
}

#[derive(Clone, Debug)]
struct LemonLimiterState {
    line: Line,
    envelope: f32,
    reduction: f32,
}

impl LemonLimiterState {
    fn new(sr: f32) -> Self {
        let look = (0.005 * sr).round() as usize;
        Self {
            line: Line::new(look.max(2)),
            envelope: 0.0,
            reduction: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, pr: &[f32], l: f32, r: f32, sr: f32) -> (f32, f32) {
        let gain_db = pr[0];
        let ceil_db = pr[1];
        let thres_db = pr[2];
        let ratio = pr[3];
        let att_ms = pr[4];
        let rel_ms = pr[5];

        let pre_gain = 10.0f32.powf(gain_db / 20.0);
        let ceiling = 10.0f32.powf(ceil_db / 20.0);
        let inl = l * pre_gain;
        let inr = r * pre_gain;

        let peak = inl.abs().max(inr.abs());
        let att_k = 1.0 - (-1.0 / (att_ms.max(0.1) * 0.001 * sr)).exp();
        let rel_k = 1.0 - (-1.0 / (rel_ms.max(1.0) * 0.001 * sr)).exp();
        let k = if peak > self.envelope { att_k } else { rel_k };
        self.envelope += (peak - self.envelope) * k;

        let env_db = 20.0 * self.envelope.max(1e-6).log10();
        let mut target_red = 0.0f32;
        if env_db > thres_db {
            target_red += (env_db - thres_db) * (1.0 - 1.0 / ratio.max(1.0));
        }
        let post_db = env_db - target_red;
        if post_db > ceil_db {
            target_red += post_db - ceil_db;
        }
        self.reduction = target_red;
        let g = 10.0f32.powf(-self.reduction / 20.0);

        let delay_s = self.line.buf.len().saturating_sub(1) as f32;
        self.line.push(inl);
        let dl = self.line.read(delay_s);
        let out_l = (dl * g).clamp(-ceiling, ceiling);
        let out_r = (inr * g).clamp(-ceiling, ceiling);
        (out_l, out_r)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct LemonClipState {
    threshold: i32,
    post: i32,
}

impl LemonClipState {
    fn new(params: &[f32]) -> Self {
        Self {
            threshold: params.first().map(|v| v.round() as i32).unwrap_or(100),
            post: params.get(1).map(|v| v.round() as i32).unwrap_or(128),
        }
    }

    #[inline]
    fn process(&self, l: f32, r: f32) -> (f32, f32) {
        let (t, k, r_const) = crate::native_fx::lemon_soft_clipper::constants(self.threshold);
        let gain = crate::native_fx::lemon_soft_clipper::post_gain(self.post);
        let out_l = crate::native_fx::lemon_soft_clipper::clip(l, t, k, r_const) * gain;
        let out_r = crate::native_fx::lemon_soft_clipper::clip(r, t, k, r_const) * gain;
        (out_l, out_r)
    }
}

#[derive(Clone, Debug)]
struct LemonDistState {
    node: crate::native_fx::lemon_fast_distortion::LemonFastDistortion,
}

impl LemonDistState {
    fn new(sr: f32, params: &[f32]) -> Self {
        Self {
            node: crate::native_fx::lemon_fast_distortion::LemonFastDistortion::new(
                sr as u32, params,
            ),
        }
    }

    #[inline]
    fn process(&self, l: f32, r: f32) -> (f32, f32) {
        (self.node.sample(l), self.node.sample(r))
    }
}

#[derive(Clone, Debug)]
struct LemonTransientState {
    node: crate::native_fx::lemon_transient_processor::LemonTransientProcessor,
}

impl LemonTransientState {
    fn new(sr: f32, params: &[f32]) -> Self {
        Self {
            node: crate::native_fx::lemon_transient_processor::LemonTransientProcessor::new(
                sr as u32, params,
            ),
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.node.frame(l, r)
    }
}

struct PitchCorrectionState {
    node: crate::native_fx::tune::ProWaveTune,
    sr: u32,
    bypass_all: bool,
}

impl Clone for PitchCorrectionState {
    fn clone(&self) -> Self {
        Self {
            node: crate::native_fx::tune::ProWaveTune::new(self.sr, &[]),
            sr: self.sr,
            bypass_all: self.bypass_all,
        }
    }
}

impl std::fmt::Debug for PitchCorrectionState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PitchCorrectionState")
            .field("sr", &self.sr)
            .finish()
    }
}

impl PitchCorrectionState {
    fn new(sr: f32, pr: &[f32]) -> Self {
        let mut s = Self {
            node: crate::native_fx::tune::ProWaveTune::new(sr.round() as u32, &[]),
            sr: sr.round() as u32,
            bypass_all: false,
        };
        s.apply_params(pr);
        s
    }

    fn apply_params(&mut self, pr: &[f32]) {
        use crate::native_fx::tune;
        use crate::native_fx::NativeFx;
        self.node.set_param(tune::KEY, pr[0].round());
        self.node.set_param(tune::SCALE, pr[1].round());
        self.node.set_param(tune::RETUNE, pr[2]);
        self.node.set_param(tune::MIX, pr[4]);
        let notes = (pr[5].round() as u16) & !(pr[7].round() as u16);
        self.node.set_param(tune::NOTES, f32::from(notes));
        self.node.set_param(tune::FLEX, pr[6]);
        self.bypass_all = pr[8] >= 0.5;
        let voice = if pr[9] < 0.5 && pr[10] >= 0.5 {
            0.0
        } else {
            1.0
        };
        self.node.set_param(tune::VOICE, voice);
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.bypass_all {
            return (l, r);
        }
        use crate::plugin_track::BlockProcessor;
        let il = [l];
        let ir = [r];
        let mut ol = [0.0_f32];
        let mut or = [0.0_f32];
        self.node.process((&il, &ir), (&mut ol, &mut or));
        (ol[0], or[0])
    }
}

#[derive(Clone, Debug)]
struct LemonDelayState {
    lines: [Line; 2],
    tone: [f32; 2],
}

impl LemonDelayState {
    fn new(sr: f32) -> Self {
        Self {
            lines: [
                Line::new((2.05 * sr) as usize),
                Line::new((2.05 * sr) as usize),
            ],
            tone: [0.0; 2],
        }
    }

    #[inline]
    fn process(&mut self, pr: &[f32], l: f32, r: f32, sr: f32) -> (f32, f32) {
        let time_ms = pr[0];
        let fb = pr[1].clamp(0.0, 0.98);
        let cutoff = pr[2];
        let ping_pong = pr[3] >= 0.5;
        let mix = pr[4].clamp(0.0, 1.0);

        let d = (time_ms * 0.001 * sr).max(1.0);
        let alpha = 1.0 - (-TAU * cutoff / sr).exp();

        let (dl, dr) = (self.lines[0].read(d), self.lines[1].read(d));
        let (fl, fr) = if ping_pong { (dr, dl) } else { (dl, dr) };

        self.tone[0] += (fl - self.tone[0]) * alpha;
        self.tone[1] += (fr - self.tone[1]) * alpha;

        self.lines[0].push(l + self.tone[0] * fb);
        self.lines[1].push(r + self.tone[1] * fb);

        (l * (1.0 - mix) + dl * mix, r * (1.0 - mix) + dr * mix)
    }
}

#[derive(Clone, Debug)]
struct LemonReverbState {
    combs: [[Line; 4]; 2],
    comb_damp: [[f32; 4]; 2],
    allpass: [[Line; 2]; 2],
    predelay: [Line; 2],
}

impl LemonReverbState {
    fn new(sr: f32) -> Self {
        let comb_lens = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        let allpass_lens = [225, 341, 441, 556];
        let scale = sr / 44100.0;
        let c0 = [
            Line::new((comb_lens[0] as f32 * scale) as usize + 2),
            Line::new((comb_lens[1] as f32 * scale) as usize + 2),
            Line::new((comb_lens[2] as f32 * scale) as usize + 2),
            Line::new((comb_lens[3] as f32 * scale) as usize + 2),
        ];
        let c1 = [
            Line::new((comb_lens[4] as f32 * scale) as usize + 2),
            Line::new((comb_lens[5] as f32 * scale) as usize + 2),
            Line::new((comb_lens[6] as f32 * scale) as usize + 2),
            Line::new((comb_lens[7] as f32 * scale) as usize + 2),
        ];
        let ap0 = [
            Line::new((allpass_lens[0] as f32 * scale) as usize + 2),
            Line::new((allpass_lens[1] as f32 * scale) as usize + 2),
        ];
        let ap1 = [
            Line::new((allpass_lens[2] as f32 * scale) as usize + 2),
            Line::new((allpass_lens[3] as f32 * scale) as usize + 2),
        ];
        Self {
            combs: [c0, c1],
            comb_damp: [[0.0; 4]; 2],
            allpass: [ap0, ap1],
            predelay: [
                Line::new((0.25 * sr) as usize + 2),
                Line::new((0.25 * sr) as usize + 2),
            ],
        }
    }

    #[inline]
    fn process(&mut self, pr: &[f32], l: f32, r: f32, sr: f32) -> (f32, f32) {
        let decay = pr[0];
        let damp_hz = pr[1];
        let width = pr[2];
        let pre_ms = pr[3];
        let mix = pr[4].clamp(0.0, 1.0);

        let pre_s = (pre_ms * 0.001 * sr).max(1.0);
        self.predelay[0].push(l);
        self.predelay[1].push(r);
        let inl = self.predelay[0].read(pre_s);
        let inr = self.predelay[1].read(pre_s);

        let fb = (1.0 - 1.0 / (decay.max(0.1) * 15.0)).clamp(0.5, 0.98);
        let damp = 1.0 - (-TAU * damp_hz / sr).exp();

        let mut out = [0.0f32; 2];
        for ch in 0..2 {
            let input = if ch == 0 { inl } else { inr };
            let mut comb_sum = 0.0f32;
            for i in 0..4 {
                let d = self.combs[ch][i].buf.len() as f32 - 1.0;
                let c_out = self.combs[ch][i].read(d);
                self.comb_damp[ch][i] += (c_out - self.comb_damp[ch][i]) * damp;
                self.combs[ch][i].push(input + self.comb_damp[ch][i] * fb);
                comb_sum += c_out;
            }
            comb_sum *= 0.25;
            let mut ap_sig = comb_sum;
            for ap in &mut self.allpass[ch] {
                let d = ap.buf.len() as f32 - 1.0;
                let buf = ap.read(d);
                let ap_out = -ap_sig + buf;
                ap.push(ap_sig + buf * 0.5);
                ap_sig = ap_out;
            }
            out[ch] = ap_sig;
        }

        let mid = (out[0] + out[1]) * 0.5;
        let side = (out[1] - out[0]) * 0.5 * width;
        let wl = mid - side;
        let wr = mid + side;

        (l * (1.0 - mix) + wl * mix, r * (1.0 - mix) + wr * mix)
    }
}

#[derive(Clone, Debug)]
struct DynamicBand {
    detector: [Biquad; 2],
    filter: [Biquad; 2],
    amount: f32,
    envelope: f32,
    gain_db: f32,
    hz: f32,
    q: f32,
}

impl Default for DynamicBand {
    fn default() -> Self {
        Self {
            detector: [Biquad::unity(); 2],
            filter: [Biquad::unity(); 2],
            amount: 0.0,
            envelope: 0.0,
            gain_db: 0.0,
            hz: 1000.0,
            q: 0.71,
        }
    }
}

fn eq_dynamic_shape(i: usize) -> (Shape, Shape) {
    match i {
        0 => (Shape::Low, Shape::LowShelf),
        5 => (Shape::High, Shape::HighShelf),
        _ => (Shape::Band, Shape::Peak),
    }
}

#[derive(Clone, Debug)]
pub struct EqState {
    pub(crate) filters: [[Biquad; EQ_FILTERS]; 2],
    pub(crate) gain: f32,
    pub(crate) mode: usize,
    dynamic: [DynamicBand; 6],
    dynamic_on: bool,
    attack: f32,
    release: f32,
    frame: u32,
}

impl EqState {
    pub(crate) fn new() -> Self {
        Self {
            filters: [[Biquad::unity(); EQ_FILTERS]; 2],
            gain: 1.0,
            mode: 0,
            dynamic: std::array::from_fn(|_| DynamicBand::default()),
            dynamic_on: false,
            attack: 0.0,
            release: 0.0,
            frame: 0,
        }
    }

    fn tune_detector(&mut self, p: &[f32; MAX_FX_PARAMS], sr: f32) {
        self.attack = 1.0 - (-1.0 / (0.008 * sr)).exp();
        self.release = 1.0 - (-1.0 / (0.100 * sr)).exp();
        self.dynamic_on = false;
        for (i, band) in self.dynamic.iter_mut().enumerate() {
            let on = eq_idx::LOW_SHELF_ON + i * 4;
            let amount = if p[on] > 0.5 {
                p[eq_idx::DYNAMIC + i]
            } else {
                0.0
            };
            if amount <= 0.0 {
                if band.amount > 0.0 {
                    *band = DynamicBand::default();
                }
                continue;
            }
            self.dynamic_on = true;
            let hz = p[on + 1];
            let q = p[on + 3];
            let (shape, filter) = eq_dynamic_shape(i);
            if band.hz != hz || band.q != q || band.amount == 0.0 {
                band.hz = hz;
                band.q = q;
                let detector = Biquad::make(shape, hz, q, 0.0, sr);
                let cut = Biquad::make(filter, hz, q, band.gain_db, sr);
                for ch in 0..2 {
                    band.detector[ch] = band.detector[ch].retuned(detector);
                    band.filter[ch] = band.filter[ch].retuned(cut);
                }
            }
            band.amount = amount;
        }
    }

    fn follow_key(&mut self, left: f32, right: f32, threshold: f32, sr: f32) {
        if !self.dynamic_on {
            return;
        }
        let retune = self.frame.is_multiple_of(32);
        self.frame = self.frame.wrapping_add(1);
        for (i, band) in self
            .dynamic
            .iter_mut()
            .enumerate()
            .filter(|(_, b)| b.amount > 0.0)
        {
            let amplitude = band.detector[0]
                .tick(left)
                .abs()
                .max(band.detector[1].tick(right).abs());
            let speed = if amplitude > band.envelope {
                self.attack
            } else {
                self.release
            };
            band.envelope += (amplitude - band.envelope) * speed;
            if retune {
                let above = 20.0 * band.envelope.max(1.0e-8).log10() - threshold;
                let gain = -(0.65 * above.max(0.0)).min(band.amount);
                if (gain - band.gain_db).abs() >= 0.02 || (gain == 0.0 && band.gain_db != 0.0) {
                    band.gain_db = gain;
                    let cut = Biquad::make(eq_dynamic_shape(i).1, band.hz, band.q, gain, sr);
                    band.filter.iter_mut().for_each(|b| *b = b.retuned(cut));
                }
            }
        }
    }

    #[inline]
    fn tick(&mut self, channel: usize, input: f32) -> f32 {
        let mut out = self.filters[channel]
            .iter_mut()
            .fold(input, |x, f| f.tick(x));
        if self.dynamic_on {
            for band in self.dynamic.iter_mut().filter(|b| b.amount > 0.0) {
                out = band.filter[channel].tick(out);
            }
        }
        out * self.gain
    }
}

#[derive(Clone, Debug)]
enum State {
    MultiEq(Box<[[Biquad; 6]; 2]>),
    Gate(GateState),
    Limiter(Box<LimiterState>),
    Eq(Box<EqState>),
    Comp(CompState),
    MultiComp(Box<MultiCompState>),
    Reverb(Box<SpaceState>),
    Delay(Box<DelayState>),
    Chorus(Box<ChorusState>),
    Phaser(Box<PhaserState>),
    Drive(DriveState),
    Filter([Biquad; 2]),
    Amp(Box<AmpState>),
    GuitarBoard(Box<crate::guitar_board::GuitarBoard>),
    Mastering(Box<crate::master_assist::Mastering>),
    Plugin(Box<PluginSlot>),
    PultEq(Box<PultState>),
    KestrelEq(Box<KestrelState>),
    Mosaic(Box<MosaicState>),
    Dust(Box<DustState>),
    LemonLimiter(Box<LemonLimiterState>),
    LemonClip(LemonClipState),
    LemonDist(Box<LemonDistState>),
    LemonTransient(Box<LemonTransientState>),
    LemonDelay(Box<LemonDelayState>),
    LemonReverb(Box<LemonReverbState>),
    FreqShifter(Box<crate::freq_shifter::FreqShifterNode>),
    AutoPan(Box<crate::auto_pan::AutoPanNode>),
    PitchCorrection(Box<PitchCorrectionState>),
    Marbble(Box<MarbbleState>),
    Hornet(Box<HornetState>),
    Vortex(Box<VortexState>),
    Plumb(Box<Plumbline>),
}

fn marbble_params_for(id: &str) -> &'static [ParamInfo] {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Vec<(&'static str, &'static [ParamInfo])>> = OnceLock::new();
    let table = CACHE.get_or_init(|| {
        marbble_dsp::fx::registry()
            .into_iter()
            .map(|info| {
                let items: Vec<ParamInfo> = info
                    .params
                    .iter()
                    .map(|spec| {
                        let unit = match spec.unit {
                            marbble_dsp::fx::Unit::Db => "dB",
                            marbble_dsp::fx::Unit::Ms => "ms",
                            marbble_dsp::fx::Unit::Hz => "Hz",
                            marbble_dsp::fx::Unit::Ratio => ":1",
                            marbble_dsp::fx::Unit::Percent => "%",
                            marbble_dsp::fx::Unit::Semitones => "st",
                            marbble_dsp::fx::Unit::Degrees => "deg",
                            marbble_dsp::fx::Unit::None | marbble_dsp::fx::Unit::Note => "",
                        };
                        ParamInfo {
                            name: spec.name,
                            min: spec.min,
                            max: spec.max,
                            default: spec.default,
                            unit,
                            log: spec.log && spec.min > 0.0,
                        }
                    })
                    .collect();
                let leaked: &'static [ParamInfo] = Box::leak(items.into_boxed_slice());
                (info.id, leaked)
            })
            .collect()
    });
    table
        .iter()
        .find(|(k, _)| *k == id)
        .map_or(&[], |(_, v)| *v)
}

struct MarbbleState {
    id: &'static str,
    sr: f32,
    node: crate::marbble_fx::MarbbleFxNode,
    in_l: [f32; PLUGIN_BLOCK],
    in_r: [f32; PLUGIN_BLOCK],
    out_l: [f32; PLUGIN_BLOCK],
    out_r: [f32; PLUGIN_BLOCK],
    pos: usize,
    last: [f32; MAX_FX_PARAMS],
}

impl std::fmt::Debug for MarbbleState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarbbleState")
            .field("id", &self.id)
            .field("sr", &self.sr)
            .finish()
    }
}

impl Clone for MarbbleState {
    fn clone(&self) -> Self {
        let mut s = Self::new(self.id, self.sr, &self.last);
        s.last = self.last;
        s
    }
}

impl MarbbleState {
    fn new(id: &'static str, sr: f32, params: &[f32; MAX_FX_PARAMS]) -> Self {
        use crate::plugin_track::BlockProcessor;
        let mut node = crate::marbble_fx::MarbbleFxNode::open(id, sr).unwrap_or_else(|| {
            // Fallback to gain if an unknown id is passed (unreachable for FxKind::marbble_id).
            #[allow(clippy::expect_used)]
            crate::marbble_fx::MarbbleFxNode::open("builtin:gain", sr).expect("builtin:gain")
        });
        for (idx, &v) in params.iter().enumerate() {
            node.set_parameter(idx, v);
        }
        Self {
            id,
            sr,
            node,
            in_l: [0.0; PLUGIN_BLOCK],
            in_r: [0.0; PLUGIN_BLOCK],
            out_l: [0.0; PLUGIN_BLOCK],
            out_r: [0.0; PLUGIN_BLOCK],
            pos: 0,
            last: *params,
        }
    }

    #[inline]
    fn process(&mut self, pr: &[f32; MAX_FX_PARAMS], l: f32, r: f32) -> (f32, f32) {
        use crate::plugin_track::BlockProcessor;
        for (idx, (&v, prev)) in pr.iter().zip(self.last.iter_mut()).enumerate() {
            if (v - *prev).abs() > 1e-6 {
                *prev = v;
                self.node.set_parameter(idx, v);
            }
        }
        let i = self.pos;
        self.in_l[i] = l;
        self.in_r[i] = r;
        let out = (self.out_l[i], self.out_r[i]);
        self.pos += 1;
        if self.pos >= PLUGIN_BLOCK {
            self.pos = 0;
            self.node
                .process((&self.in_l, &self.in_r), (&mut self.out_l, &mut self.out_r));
        }
        out
    }

    fn reset(&mut self) {
        self.node.reset();
        self.in_l.fill(0.0);
        self.in_r.fill(0.0);
        self.out_l.fill(0.0);
        self.out_r.fill(0.0);
        self.pos = 0;
    }
}

/// One effect with its state. Make it with [`Fx::new`] off the audio thread.
#[derive(Clone, Debug)]
pub struct Fx {
    kind: FxKind,
    sr: f32,
    /// What is played now, and what the user set (automation moves the first and
    /// [`Fx::restore`] goes back to the second).
    params: [f32; MAX_FX_PARAMS],
    base: [f32; MAX_FX_PARAMS],
    bypass: bool,
    state: State,
}

impl Fx {
    pub fn new(kind: FxKind, params: [f32; MAX_FX_PARAMS], bypass: bool, sample_rate: f32) -> Self {
        let sr = if sample_rate.is_finite() {
            sample_rate.clamp(8_000.0, 384_000.0)
        } else {
            48_000.0
        };
        let state = match kind {
            FxKind::ChannelEq => State::Eq(Box::new(EqState::new())),
            FxKind::Compressor => State::Comp(CompState {
                reduction: 0.0,
                att_k: 0.0,
                rel_k: 0.0,
            }),
            FxKind::MultiComp => State::MultiComp(Box::new(MultiCompState::new())),
            FxKind::Reverb => {
                State::Reverb(Box::new(SpaceState::new(sr, &kind.clamp_params(params))))
            }
            FxKind::Delay => State::Delay(Box::new(DelayState {
                lines: [
                    Line::new((2.05 * sr) as usize),
                    Line::new((2.05 * sr) as usize),
                ],
                tone: [0.0; 2],
            })),
            FxKind::Chorus => State::Chorus(Box::new(ChorusState {
                lines: [
                    Line::new((0.05 * sr) as usize),
                    Line::new((0.05 * sr) as usize),
                ],
                phase: 0.0,
                tone_coeff: 0.0,
            })),
            FxKind::Phaser => State::Phaser(Box::new(PhaserState {
                x1: [[0.0; 4]; 2],
                y1: [[0.0; 4]; 2],
                last: [0.0; 2],
                phase: 0.0,
            })),
            FxKind::Overdrive => State::Drive(DriveState {
                tone: [0.0; 2],
                dc_in: [0.0; 2],
                dc_out: [0.0; 2],
                drive: 1.0,
                level: 1.0,
                tone_coeff: 0.0,
            }),
            FxKind::Filter => State::Filter([Biquad::unity(); 2]),
            FxKind::Gate => State::Gate(GateState {
                env: 0.0,
                open: false,
                hold_left: 0,
                gain: 0.0,
                open_at: 0.0,
                floor: 0.0,
                att_k: 0.0,
                rel_k: 0.0,
            }),
            FxKind::Limiter => State::Limiter(Box::new(LimiterState::new(sr))),
            FxKind::MultiEq => State::MultiEq(Box::new([[Biquad::unity(); 6]; 2])),
            FxKind::Amp => State::Amp(Box::new(AmpState::new())),
            FxKind::GuitarBoard => {
                State::GuitarBoard(Box::new(crate::guitar_board::GuitarBoard::new(sr)))
            }
            FxKind::MasteringAssistant => {
                State::Mastering(Box::new(crate::master_assist::Mastering::new(sr)))
            }
            FxKind::Plugin => State::Plugin(Box::new(PluginSlot::empty())),
            FxKind::PultEq => State::PultEq(Box::new(PultState::new())),
            FxKind::KestrelEq => State::KestrelEq(Box::new(KestrelState::new())),
            FxKind::Decimator => State::Mosaic(Box::new(MosaicState::new())),
            FxKind::LoFi => State::Dust(Box::new(DustState::new(sr))),
            FxKind::LemonLimiter => State::LemonLimiter(Box::new(LemonLimiterState::new(sr))),
            FxKind::LemonClip => State::LemonClip(LemonClipState::new(&params)),
            FxKind::LemonDist => State::LemonDist(Box::new(LemonDistState::new(sr, &params))),
            FxKind::LemonTransient => {
                State::LemonTransient(Box::new(LemonTransientState::new(sr, &params)))
            }
            FxKind::LemonDelay => State::LemonDelay(Box::new(LemonDelayState::new(sr))),
            FxKind::LemonReverb => State::LemonReverb(Box::new(LemonReverbState::new(sr))),
            FxKind::FreqShifter => {
                State::FreqShifter(Box::new(crate::freq_shifter::FreqShifterNode::new(sr)))
            }
            FxKind::AutoPan => State::AutoPan(Box::new(crate::auto_pan::AutoPanNode::new(sr))),
            FxKind::PitchCorrection => {
                State::PitchCorrection(Box::new(PitchCorrectionState::new(sr, &params)))
            }
            FxKind::FetComp => State::Hornet(Box::new(HornetState::new(sr))),
            FxKind::VortexPulse => State::Vortex(Box::new(VortexState::new(sr))),
            FxKind::Plumbline => State::Plumb(Box::new(Plumbline::new(sr as u32, &[]))),
            _ => {
                if let Some(id) = kind.marbble_id() {
                    State::Marbble(Box::new(MarbbleState::new(id, sr, &params)))
                } else {
                    State::Plugin(Box::new(PluginSlot::empty()))
                }
            }
        };
        let mut fx = Self {
            kind,
            sr,
            params: kind.defaults(),
            base: kind.defaults(),
            bypass,
            state,
        };
        fx.set(params, bypass);
        fx
    }

    pub fn kind(&self) -> FxKind {
        self.kind
    }

    /// New parameter values (put into range here) and bypass. Cheap and allocation free, so
    /// it can run on the audio thread while the effect plays.
    pub fn set(&mut self, params: [f32; MAX_FX_PARAMS], bypass: bool) {
        self.base = self.kind.clamp_params(params);
        self.params = self.base;
        self.bypass = bypass;
        self.apply();
    }

    /// Moves parameter `i` to `value` (put into range) without changing what the user set:
    /// this is what automation does. Out of range indexes do nothing.
    pub fn set_param(&mut self, i: usize, value: f32) {
        if let Some(info) = self.kind.params().get(i) {
            if value.is_finite() {
                self.params[i] = value.clamp(info.min, info.max);
                self.apply();
            }
        }
    }

    /// Goes back to the parameters the user set (automation stopped).
    pub fn restore(&mut self) {
        if self.params != self.base {
            self.params = self.base;
            self.apply();
        }
    }

    /// Space Designer: puts a new response in place (made with [`Convolver::for_params`] off the
    /// audio thread) and returns the old one, to be freed off that thread. Any other effect
    /// returns `conv` at once.
    pub fn set_convolver(&mut self, conv: Box<Convolver>) -> Box<Convolver> {
        match &mut self.state {
            State::Reverb(s) => std::mem::replace(&mut s.conv, conv),
            _ => conv,
        }
    }

    /// Amp Designer: swaps in a pre-built cabinet IR convolver (allocated off the audio thread)
    /// and returns the previous one so it can be retired off-thread without dropping in `process`.
    /// Passing `None` clears the custom IR and falls back safely to the modeled cabinet path.
    pub fn set_amp_convolver(&mut self, conv: Option<Box<Convolver>>) -> Option<Box<Convolver>> {
        match &mut self.state {
            State::Amp(s) => {
                let old = std::mem::replace(&mut s.ir_conv, conv);
                s.ir_active = self.params[13] >= 0.5 && s.ir_conv.is_some();
                old
            }
            _ => conv,
        }
    }

    /// Amp Designer: swaps in a pre-built NAM A2 capture model (allocated and prewarmed off the
    /// audio thread) and returns the previous one to be dropped off-thread. Passing `None` falls
    /// back safely to the modeled amp head.
    pub fn set_amp_nam(
        &mut self,
        nam: Option<Box<crate::nam_a2::NamModel>>,
    ) -> Option<Box<crate::nam_a2::NamModel>> {
        match &mut self.state {
            State::Amp(s) => {
                let old = std::mem::replace(&mut s.nam, nam);
                s.nam_active = self.params[17] >= 0.5 && s.nam.is_some();
                old
            }
            _ => nam,
        }
    }

    /// Space Designer: the level of the sound going into the convolver (linear, 0 for any other
    /// effect or while bypassed), for the Input meter.
    pub fn input_level(&self) -> f32 {
        match &self.state {
            State::Reverb(s) if !self.bypass => s.in_peak,
            _ => 0.0,
        }
    }

    /// A hosted-plug-in effect ([`FxKind::Plugin`]): puts the plug-in in place (made off the
    /// audio thread) and gives it the current parameters. Any other effect drops `plugin` at
    /// once, so call this off the audio thread.
    pub fn set_plugin(&mut self, plugin: Box<dyn BlockEffect>) {
        if let State::Plugin(s) = &mut self.state {
            s.set_plugin(plugin);
            self.apply();
        }
    }

    /// Passes offline rendering on to a hosted plug-in (see [`BlockEffect::set_offline`]).
    pub fn set_offline(&mut self, offline: bool) {
        if let State::Plugin(s) = &mut self.state {
            s.set_offline(offline);
        }
    }

    /// Tells a hosted plug-in where the song is at the first frame of the next buffer (see
    /// [`BlockEffect::set_position`]); any other effect ignores it. The frequency shifter's
    /// synced delay and LFO take the tempo from it.
    pub fn set_clock(&mut self, clock: &crate::plugin::HostPosition, rate: f32) {
        match &mut self.state {
            State::Plugin(s) => s.set_clock(clock, rate),
            State::FreqShifter(s) => s.set_tempo(clock.tempo as f32),
            _ => {}
        }
    }

    /// Whether this is a [`FxKind::Plugin`] effect with its plug-in loaded.
    pub fn has_plugin(&self) -> bool {
        matches!(&self.state, State::Plugin(s) if s.has_plugin())
    }

    /// The parameter values being played.
    pub fn current(&self) -> [f32; MAX_FX_PARAMS] {
        self.params
    }

    /// The delay this effect puts on the sound now, in samples (none while bypassed).
    pub fn latency_samples(&self) -> usize {
        if self.bypass {
            0
        } else if let State::Plugin(s) = &self.state {
            PLUGIN_BLOCK + s.reported_latency()
        } else {
            self.kind.latency_samples(self.sr)
        }
    }

    /// Recomputes the filters from `params`, keeping their memory so a moving knob does not
    /// click.
    fn apply(&mut self) {
        let pr = self.params;
        let sr = self.sr;
        match &mut self.state {
            State::Eq(s) => {
                let new = eq_filters(&pr, sr);
                for ch in s.filters.iter_mut() {
                    for (old, n) in ch.iter_mut().zip(new) {
                        // Keep the memory so changing a knob does not click.
                        *old = Biquad {
                            z1: old.z1,
                            z2: old.z2,
                            ..n
                        };
                    }
                }
                s.gain = 10.0f32.powf(pr[eq_idx::MASTER_GAIN] / 20.0);
                s.mode = pr[eq_idx::PROCESSING].clamp(0.0, 4.0).round() as usize;
                s.tune_detector(&pr, sr);
            }
            State::Reverb(s) => {
                let new = space_eq(&pr, sr);
                for ch in s.eq.iter_mut() {
                    for (old, n) in ch.iter_mut().zip(new) {
                        *old = old.retuned(n);
                    }
                }
            }
            State::MultiEq(f) => {
                let new = multi_filters(&pr, sr);
                for ch in f.iter_mut() {
                    for (old, n) in ch.iter_mut().zip(new) {
                        *old = Biquad {
                            z1: old.z1,
                            z2: old.z2,
                            ..n
                        };
                    }
                }
            }
            State::Comp(c) => {
                c.att_k = 1.0 - (-1.0 / (pr[2].max(0.1) * 0.001 * sr)).exp();
                c.rel_k = 1.0 - (-1.0 / (pr[3].max(1.0) * 0.001 * sr)).exp();
            }
            State::MultiComp(s) => {
                let (low, mid, high) = multicomp_filters(&pr, sr);
                for ch in 0..2 {
                    for (old, n) in s.low[ch].iter_mut().zip(low) {
                        *old = Biquad {
                            z1: old.z1,
                            z2: old.z2,
                            ..n
                        };
                    }
                    for (old, n) in s.mid[ch].iter_mut().zip(mid) {
                        *old = Biquad {
                            z1: old.z1,
                            z2: old.z2,
                            ..n
                        };
                    }
                    for (old, n) in s.high[ch].iter_mut().zip(high) {
                        *old = Biquad {
                            z1: old.z1,
                            z2: old.z2,
                            ..n
                        };
                    }
                }
                s.att_k = 1.0 - (-1.0 / (pr[11].max(0.1) * 0.001 * sr)).exp();
                s.rel_k = 1.0 - (-1.0 / (pr[12].max(1.0) * 0.001 * sr)).exp();
                if s.four.enabled != (pr[multicomp_idx::FOUR_BANDS] >= 0.5) {
                    s.reduction = [0.0; 4];
                }
                s.four.tune(&pr, sr);
            }
            State::Filter(f) => {
                let shape = match pr[2].round() as i32 {
                    1 => Shape::High,
                    2 => Shape::Band,
                    _ => Shape::Low,
                };
                let n = Biquad::make(shape, pr[0], pr[1], 0.0, sr);
                for old in f.iter_mut() {
                    *old = Biquad {
                        z1: old.z1,
                        z2: old.z2,
                        ..n
                    };
                }
            }
            State::Plugin(s) => s.apply_settings(&pr),
            State::PultEq(s) => s.retune(&pr, sr),
            State::KestrelEq(s) => s.retune(&pr, sr),
            State::Mosaic(s) => s.retune(&pr, sr),
            State::Dust(s) => s.retune(&pr, sr),
            State::Hornet(s) => s.retune(&pr, sr),
            State::Vortex(s) => s.retune(&pr, sr),
            State::Plumb(s) => s.retune_mixer(&pr),
            State::GuitarBoard(s) => s.retune(&pr, sr),
            State::Mastering(s) => s.retune(&pr, sr),
            State::Amp(s) => {
                let model = &AMP_VOICES[pr[0].round() as usize];
                // The Gain knob is spread over the four valves, so each one clips in turn.
                let drive = (10f32.powf(pr[1] / 20.0) * model.input).max(1e-6);
                for (stage, trim) in s.stage_gain.iter_mut().zip(model.stages) {
                    *stage = (drive.powf(0.25) * trim).max(1e-3);
                }
                s.bias = model.bias;
                s.bias_dc = model.bias.tanh();
                s.master = 10f32.powf((pr[6] + model.level_db) / 20.0);
                let mic = pr[8];
                // The coupling capacitors sit between valves, so they run at the doubled rate.
                let sr2 = sr * 2.0;
                s.clip.retune(sr2);
                s.tape.retune(sr2);
                s.saturation = [pr[10] * 0.01, pr[11] * 0.01];
                let input_hp = Biquad::make(Shape::High, model.input_hp, 0.7, 0.0, sr);
                let pre_lp = Biquad::make(Shape::Low, model.pre_lp, 0.7, 0.0, sr);
                let coupling = [Biquad::make(Shape::High, model.coupling_hz, 0.7, 0.0, sr2); 3];
                let presence = ((pr[5] - 5.0) / 5.0 * 6.0 * model.presence_amt).clamp(-12.0, 12.0);
                let ts_index =
                    pr[12].round().clamp(0.0, (AMP_TONESTACKS.len() - 1) as f32) as usize;
                let ts = &AMP_TONESTACK_VOICES[ts_index];
                let tone = tune_tonestack(ts, pr[2], pr[3], pr[4], sr);
                let presence_filter =
                    Biquad::make(Shape::HighShelf, model.presence_hz, 0.7, presence, sr);
                let cab_index = pr[7].round().clamp(0.0, 3.0) as usize;
                let cab = if cab_index == 3 {
                    [Biquad::unity(); 5]
                } else {
                    let c = &AMP_CAB_VOICES[cab_index];
                    // Towards the edge of the cone the microphone hears less of the top.
                    let edge = 0.6 + 0.4 * mic;
                    let off_axis = (mic - 0.5) * 2.0;
                    [
                        Biquad::make(Shape::High, c.hp, 0.7, 0.0, sr),
                        Biquad::make(Shape::Peak, c.peak1[0], c.peak1[2], c.peak1[1], sr),
                        Biquad::make(
                            Shape::Peak,
                            c.peak2[0],
                            c.peak2[2],
                            c.peak2[1] + off_axis,
                            sr,
                        ),
                        Biquad::make(Shape::Low, c.lp1 * edge, 0.75, 0.0, sr),
                        Biquad::make(Shape::Low, c.lp2 * edge, 0.6, 0.0, sr),
                    ]
                };
                let distance = if cab_index == 3 { 0.0 } else { pr[9] * 0.01 };
                let mic_shelf = Biquad::make(
                    Shape::HighShelf,
                    3_500.0,
                    0.7,
                    -4.0 + 6.0 * mic - 2.0 * distance,
                    sr,
                );
                let proximity = Biquad::make(Shape::LowShelf, 250.0, 0.7, -5.0 * distance, sr);
                let ir_hp = Biquad::make(Shape::High, pr[15].clamp(20.0, 500.0), 0.707, 0.0, sr);
                let ir_lp =
                    Biquad::make(Shape::Low, pr[16].clamp(1_000.0, 20_000.0), 0.707, 0.0, sr);
                s.ir_gain = 10f32.powf(pr[14].clamp(-24.0, 12.0) / 20.0);
                s.ir_active = pr[13] >= 0.5 && s.ir_conv.is_some();
                s.nam_drive = 10f32.powf(pr[18].clamp(-18.0, 18.0) / 20.0);
                s.nam_level = 10f32.powf(pr[19].clamp(-24.0, 12.0) / 20.0);
                s.nam_active = pr[17] >= 0.5 && s.nam.is_some();
                for ch in 0..2 {
                    // Keep each filter's memory so a moving knob does not click.
                    s.input_hp[ch] = s.input_hp[ch].retuned(input_hp);
                    s.pre_lp[ch] = s.pre_lp[ch].retuned(pre_lp);
                    for (old, n) in s.coupling[ch].iter_mut().zip(&coupling) {
                        *old = old.retuned(*n);
                    }
                    s.tonestack[ch] = s.tonestack[ch].clone().retuned(tone.clone());
                    s.presence[ch] = s.presence[ch].retuned(presence_filter);
                    for (old, n) in s.cab[ch].iter_mut().zip(cab) {
                        *old = old.retuned(n);
                    }
                    s.mic[ch] = s.mic[ch].retuned(mic_shelf);
                    s.proximity[ch] = s.proximity[ch].retuned(proximity);
                    s.ir_hp[ch] = s.ir_hp[ch].retuned(ir_hp);
                    s.ir_lp[ch] = s.ir_lp[ch].retuned(ir_lp);
                }
            }
            State::LemonClip(s) => {
                s.threshold = pr[0].round() as i32;
                s.post = pr[1].round() as i32;
            }
            State::LemonDist(s) => {
                for (k, val) in pr[..5].iter().enumerate() {
                    s.node.set_param(k, *val);
                }
            }
            State::LemonTransient(s) => {
                for (k, val) in pr[..5].iter().enumerate() {
                    s.node.set_param(k, *val);
                }
            }
            State::PitchCorrection(s) => {
                s.apply_params(&pr);
            }
            State::Chorus(s) => {
                s.tone_coeff = 1.0 - (-std::f32::consts::TAU * pr[2] / sr).exp();
            }
            State::Drive(s) => {
                s.drive = 10f32.powf(pr[0] / 20.0);
                s.level = 10f32.powf(pr[2] / 20.0);
                s.tone_coeff = 1.0 - (-std::f32::consts::TAU * pr[1] / sr).exp();
            }
            State::Gate(s) => {
                s.open_at = 10f32.powf(pr[0] / 20.0);
                s.floor = 10f32.powf(pr[1] / 20.0);
                s.att_k = 1.0 - (-1.0 / (pr[2].max(0.1) * 0.001 * sr)).exp();
                s.rel_k = 1.0 - (-1.0 / (pr[4].max(1.0) * 0.001 * sr)).exp();
            }
            State::Limiter(s) => {
                s.gain_in = 10f32.powf(pr[0] / 20.0);
                s.ceiling = 10f32.powf(pr[1] / 20.0);
                s.release = 1.0 - (-1.0 / (pr[2].max(0.1) * 0.001 * sr)).exp();
            }
            _ => {}
        }
    }

    pub fn bypassed(&self) -> bool {
        self.bypass
    }

    /// Gain reduction in dB (0 or more) of a compressor, gate or limiter, else 0.
    pub fn reduction_db(&self) -> f32 {
        let db = |g: f32| (-20.0 * g.max(1e-6).log10()).max(0.0);
        match &self.state {
            State::Comp(c) if !self.bypass => c.reduction,
            State::MultiComp(c) if !self.bypass => c.reduction.iter().fold(0.0, |m, r| m.max(*r)),
            State::Gate(g) if !self.bypass => db(g.gain),
            State::Limiter(l) if !self.bypass => db(l.gain),
            State::Mastering(s) if !self.bypass => db(s.gain()),
            State::LemonLimiter(l) if !self.bypass => l.reduction,
            State::Marbble(m) if !self.bypass => m.node.meters()[0].max(0.0),
            State::Hornet(h) if !self.bypass => h.reduction_db(),
            State::Vortex(v) if !self.bypass => v.reduction_db(),
            _ => 0.0,
        }
    }

    /// What a pitch corrector last heard and made, for its window: the pitch heard, the pitch
    /// made and the note aimed at (MIDI notes with a fraction; NaN while not voiced). `None` for
    /// any other effect, or while it is bypassed.
    pub fn pitch_reading(&self) -> Option<[f32; 3]> {
        match &self.state {
            State::Plumb(p) if !self.bypass => Some(p.reading()),
            _ => None,
        }
    }

    /// One stereo sample through the effect.
    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.process_with_buses(l, r, &[])
    }

    fn process_with_buses(&mut self, l: f32, r: f32, keys: &[[f32; 2]]) -> (f32, f32) {
        if self.bypass {
            return (l, r);
        }
        let pr = self.params;
        let sr = self.sr;
        let (ol, or) = match &mut self.state {
            State::Eq(s) => {
                let bus = pr[eq_idx::SIDECHAIN].round() as usize;
                let [key_l, key_r] = bus
                    .checked_sub(1)
                    .map_or([l, r], |i| keys.get(i).copied().unwrap_or([0.0; 2]));
                s.follow_key(key_l, key_r, pr[eq_idx::DYNAMIC_THRESHOLD], sr);
                match s.mode {
                    // 0: Stereo
                    0 => (s.tick(0, l), s.tick(1, r)),
                    // 1: Left only
                    1 => (s.tick(0, l), r),
                    // 2: Right only
                    2 => (l, s.tick(1, r)),
                    // 3: Mid only
                    3 => {
                        let mid = (l + r) * 0.5;
                        let side = (l - r) * 0.5;
                        let mid_filtered = s.tick(0, mid);
                        (mid_filtered + side, mid_filtered - side)
                    }
                    // 4: Side only
                    4 => {
                        let mid = (l + r) * 0.5;
                        let side = (l - r) * 0.5;
                        let side_filtered = s.tick(1, side);
                        (mid + side_filtered, mid - side_filtered)
                    }
                    _ => (l, r),
                }
            }
            State::Comp(c) => {
                let level = l.abs().max(r.abs()).max(1e-6);
                let target = compression_reduction(20.0 * level.log10(), pr[0], pr[1]);
                // Attack when the reduction grows, release when it falls.
                let k = if target > c.reduction {
                    c.att_k
                } else {
                    c.rel_k
                };
                c.reduction += (target - c.reduction) * k;
                let g = 10f32.powf((pr[4] - c.reduction) / 20.0);
                (l * g, r * g)
            }
            State::MultiComp(s) => {
                let bands = if s.four.enabled {
                    s.four.split([l, r])
                } else {
                    let [ll, lr] = &mut s.low;
                    let [ml, mr] = &mut s.mid;
                    let [hl, hr] = &mut s.high;
                    [
                        [
                            ll.iter_mut().fold(l, |v, f| f.tick(v)),
                            lr.iter_mut().fold(r, |v, f| f.tick(v)),
                        ],
                        [
                            ml.iter_mut().fold(l, |v, f| f.tick(v)),
                            mr.iter_mut().fold(r, |v, f| f.tick(v)),
                        ],
                        [
                            hl.iter_mut().fold(l, |v, f| f.tick(v)),
                            hr.iter_mut().fold(r, |v, f| f.tick(v)),
                        ],
                        [0.0; 2],
                    ]
                };
                let mut out = [0.0f32; 2];
                let count = if s.four.enabled { 4 } else { 3 };
                for (band, [left, right]) in bands[..count].iter().enumerate() {
                    let (threshold, ratio, make_up) = match band {
                        0 => (pr[0], pr[1], pr[2]),
                        1 => (pr[4], pr[5], pr[6]),
                        2 => (pr[8], pr[9], pr[10]),
                        _ => (
                            pr[multicomp_idx::TOP_THRESHOLD],
                            pr[multicomp_idx::TOP_RATIO],
                            pr[multicomp_idx::TOP_GAIN],
                        ),
                    };
                    // Both channels share one reduction, so the stereo image holds.
                    let level = left.abs().max(right.abs()).max(1e-6);
                    let target = compression_reduction(20.0 * level.log10(), threshold, ratio);
                    let k = if target > s.reduction[band] {
                        s.att_k
                    } else {
                        s.rel_k
                    };
                    s.reduction[band] += (target - s.reduction[band]) * k;
                    let g = 10f32.powf((make_up - s.reduction[band]) / 20.0);
                    out[0] += left * g;
                    out[1] += right * g;
                }
                (out[0], out[1])
            }
            State::Reverb(s) => {
                use crate::convolver::sd;
                // Smooth the three gains (about 5 ms).
                let target = space_gains(&pr);
                let k = 1.0 - (-1.0 / (0.005 * sr)).exp();
                for (g, t) in s.gains.iter_mut().zip(target) {
                    *g += (t - *g) * k;
                }
                let (in_g, wet_g, dry_g) = (s.gains[2], s.gains[1], s.gains[0]);
                // A damaged input must not get into the convolver, where it would stay.
                let (l, r) = (finite_or_zero(l), finite_or_zero(r));
                s.in_peak = (s.in_peak * 0.99997)
                    .max((l * in_g).abs())
                    .max((r * in_g).abs());
                s.pre[0].push(l * in_g);
                s.pre[1].push(r * in_g);
                let d = (pr[sd::PREDELAY] * 0.001 * sr).max(1.0);
                let (wl, wr) = s.conv.tick(s.pre[0].read(d), s.pre[1].read(d));
                let (mut wl, mut wr) = (wl, wr);
                if pr[sd::OUTPUT_EQ] >= 0.5 {
                    for b in s.eq[0].iter_mut() {
                        wl = b.tick(wl);
                    }
                    for b in s.eq[1].iter_mut() {
                        wr = b.tick(wr);
                    }
                }
                s.dry[0].push(l);
                s.dry[1].push(r);
                let lat = crate::convolver::BLOCK as f32;
                (
                    s.dry[0].read(lat) * dry_g + wl * wet_g,
                    s.dry[1].read(lat) * dry_g + wr * wet_g,
                )
            }
            State::Delay(s) => {
                let d = (pr[0] * 0.001 * sr).max(1.0);
                let tone = 1.0 - (-TAU * pr[2] / sr).exp();
                let (dl, dr) = (s.lines[0].read(d), s.lines[1].read(d));
                // Ping-pong sends each repeat to the other side.
                let (fl, fr) = (
                    dl * (1.0 - pr[3]) + dr * pr[3],
                    dr * (1.0 - pr[3]) + dl * pr[3],
                );
                s.tone[0] += (fl - s.tone[0]) * tone;
                s.tone[1] += (fr - s.tone[1]) * tone;
                s.lines[0].push(l + s.tone[0] * pr[1]);
                s.lines[1].push(r + s.tone[1] * pr[1]);
                (l + dl * pr[4], r + dr * pr[4])
            }
            State::Chorus(s) => {
                s.phase += pr[0] / sr;
                if s.phase >= 1.0 {
                    s.phase -= 1.0;
                }
                let base = 0.012 * sr;
                let depth = pr[1] * 0.001 * sr;
                let mod_l = (s.phase * TAU).sin();
                let mod_r = ((s.phase + 0.25) * TAU).sin();
                s.lines[0].push(l);
                s.lines[1].push(r);
                let wl = s.lines[0].read(base + depth * mod_l);
                let wr = s.lines[1].read(base + depth * mod_r);
                (
                    l * (1.0 - pr[2] * 0.5) + wl * pr[2],
                    r * (1.0 - pr[2] * 0.5) + wr * pr[2],
                )
            }
            State::Phaser(s) => {
                s.phase += pr[0] / sr;
                if s.phase >= 1.0 {
                    s.phase -= 1.0;
                }
                // The notch sweeps between 300 Hz and 3 kHz, in equal musical steps.
                let sweep = 0.5 + 0.5 * (s.phase * TAU).sin();
                let hz = 300.0 * 10f32.powf(sweep * pr[1]);
                let t = (PI * hz / sr).tan();
                let a = (t - 1.0) / (t + 1.0);
                let input = [l, r];
                let mut out = [0f32; 2];
                for ch in 0..2 {
                    let mut x = input[ch] + s.last[ch] * pr[2];
                    for st in 0..4 {
                        let y = a * x + s.x1[ch][st] - a * s.y1[ch][st];
                        s.x1[ch][st] = x;
                        s.y1[ch][st] = y;
                        x = y;
                    }
                    s.last[ch] = x;
                    out[ch] = input[ch] * (1.0 - pr[3] * 0.5) + x * pr[3] * 0.5;
                }
                (out[0], out[1])
            }
            State::Drive(s) => {
                let drive = s.drive;
                let level = s.level;
                let tone = s.tone_coeff;
                let input = [l, r];
                let mut out = [0f32; 2];
                for ch in 0..2 {
                    let shaped = (input[ch] * drive).tanh();
                    // Remove the DC the shaping can add.
                    let dc = shaped - s.dc_in[ch] + 0.995 * s.dc_out[ch];
                    s.dc_in[ch] = shaped;
                    s.dc_out[ch] = dc;
                    s.tone[ch] += (dc - s.tone[ch]) * tone;
                    out[ch] = input[ch] * (1.0 - pr[3]) + s.tone[ch] * level * pr[3];
                }
                (out[0], out[1])
            }
            State::Filter(f) => (f[0].tick(l), f[1].tick(r)),
            State::Plugin(s) => s.tick(l, r),
            State::PultEq(s) => s.process(&pr, l, r),
            State::KestrelEq(s) => s.process(&pr, l, r),
            State::Mosaic(s) => s.process(l, r),
            State::Dust(s) => s.process(l, r),
            State::Hornet(s) => s.process(l, r),
            State::Vortex(s) => s.process(l, r),
            State::Plumb(s) => s.process_frame(l, r),
            State::GuitarBoard(s) => s.process(l, r),
            State::Mastering(s) => s.process(l, r),
            State::Amp(s) => {
                let input = [l, r];
                let mut pre = [0f32; 2];
                if s.nam_active {
                    if let Some(nam) = s.nam.as_mut() {
                        let mono = 0.5 * (input[0] + input[1]) * s.nam_drive;
                        let y = nam.process_sample(mono) * s.nam_level;
                        pre = [y, y];
                    }
                } else {
                    for ch in 0..2 {
                        let filtered = s.input_hp[ch].tick(input[ch]);
                        let x = s.pre_lp[ch].tick(filtered);
                        // Twice the rate around the valves, so their harmonics fold back far
                        // above what is heard. The half-band filter restores the level.
                        let u0 = s.up[ch].tick(x) * 2.0;
                        let u1 = s.up[ch].tick(0.0) * 2.0;
                        let y0 = s.distort(ch, u0);
                        let y1 = s.distort(ch, u1);
                        let _ = s.down[ch].tick(y0);
                        let mut y = s.down[ch].tick(y1);
                        y = s.tonestack[ch].tick(y);
                        pre[ch] = s.presence[ch].tick(y);
                    }
                }
                let mut post = pre;
                if s.ir_active {
                    if let Some(conv) = s.ir_conv.as_mut() {
                        let (cl, cr) = conv.tick(
                            if pre[0].is_finite() { pre[0] } else { 0.0 },
                            if pre[1].is_finite() { pre[1] } else { 0.0 },
                        );
                        post[0] = s.ir_lp[0].tick(s.ir_hp[0].tick(cl)) * s.ir_gain;
                        post[1] = s.ir_lp[1].tick(s.ir_hp[1].tick(cr)) * s.ir_gain;
                    }
                } else {
                    for ch in 0..2 {
                        let mut y = pre[ch];
                        for f in s.cab[ch].iter_mut() {
                            y = f.tick(y);
                        }
                        y = s.mic[ch].tick(y);
                        post[ch] = s.proximity[ch].tick(y);
                    }
                }
                let mut out = [0f32; 2];
                for ch in 0..2 {
                    let y = post[ch];
                    // The output coupling capacitor: no DC leaves the amplifier.
                    let dc = y - s.dc_in[ch] + 0.995 * s.dc_out[ch];
                    s.dc_in[ch] = y;
                    s.dc_out[ch] = dc;
                    out[ch] = dc * s.master;
                }
                (out[0], out[1])
            }
            State::MultiEq(f) => {
                let [left, right] = f.as_mut();
                let a = left.iter_mut().fold(l, |x, filter| filter.tick(x));
                let b = right.iter_mut().fold(r, |x, filter| filter.tick(x));
                (a, b)
            }
            State::Gate(s) => {
                // About 5 ms of memory in the level, so one low sample of a wave does not
                // close the gate.
                s.env = l.abs().max(r.abs()).max(s.env * (1.0 - 200.0 / sr));
                let open_at = s.open_at;
                if s.env > open_at {
                    s.open = true;
                    s.hold_left = (pr[3] * 0.001 * sr) as u32;
                } else if s.open && s.env < open_at * 0.708 {
                    if s.hold_left > 0 {
                        s.hold_left -= 1;
                    } else {
                        s.open = false;
                    }
                }
                let target = if s.open { 1.0 } else { s.floor };
                let k = if target > s.gain { s.att_k } else { s.rel_k };
                s.gain += (target - s.gain) * k;
                (l * s.gain, r * s.gain)
            }
            State::Limiter(s) => {
                let gain_in = s.gain_in;
                let ceiling = s.ceiling;
                let n = s.needs.len();
                let (xl, xr) = (l * gain_in, r * gain_in);
                let peak = xl.abs().max(xr.abs());
                let need = if peak > ceiling { ceiling / peak } else { 1.0 };
                let pos = s.pos;
                s.needs[pos] = need;
                // The gain the loudest of the last n samples asks for, averaged over n
                // samples: it is reached before that loudest sample comes out.
                let lowest = s.needs.iter().fold(1.0f32, |m, v| m.min(*v));
                s.avg_sum += lowest - s.avg[pos];
                s.avg[pos] = lowest;
                let smooth = (s.avg_sum / n as f32).clamp(0.0, 1.0);
                let release = s.release;
                if smooth < s.gain {
                    s.gain = smooth;
                } else {
                    s.gain += (smooth - s.gain) * release;
                }
                s.delay[0][pos] = xl;
                s.delay[1][pos] = xr;
                s.pos = (pos + 1) % n;
                // The sound that went in n - 1 samples ago.
                let (dl, dr) = (s.delay[0][s.pos], s.delay[1][s.pos]);
                (
                    (dl * s.gain).clamp(-ceiling, ceiling),
                    (dr * s.gain).clamp(-ceiling, ceiling),
                )
            }
            State::LemonLimiter(s) => s.process(&pr, l, r, sr),
            State::LemonClip(s) => s.process(l, r),
            State::LemonDist(s) => s.process(l, r),
            State::LemonTransient(s) => s.process(l, r),
            State::LemonDelay(s) => s.process(&pr, l, r, sr),
            State::LemonReverb(s) => s.process(&pr, l, r, sr),
            State::FreqShifter(s) => {
                let bus = pr[freq_shifter_idx::SIDE_CHAIN].round().max(0.0) as usize;
                let key = bus
                    .checked_sub(1)
                    .and_then(|i| keys.get(i))
                    .copied()
                    .unwrap_or([0.0; 2]);
                s.process_frame(l, r, key, &pr[..FREQ_SHIFTER_PARAMS.len()])
            }
            State::AutoPan(s) => s.process_frame(l, r, pr[0], pr[1], pr[2].round() as usize, pr[3]),
            State::PitchCorrection(s) => s.process(l, r),
            State::Marbble(s) => s.process(&pr, l, r),
        };
        // A bad sample (NaN, infinity) never travels on: it becomes silence and the
        // effect's memory is dropped by the caller's next reset.
        if ol.is_finite() && or.is_finite() {
            (ol, or)
        } else {
            self.reset();
            (0.0, 0.0)
        }
    }

    /// Clears the effect's memory (tails, filter state).
    pub fn reset(&mut self) {
        let sr = self.sr;
        match &mut self.state {
            State::Eq(s) => {
                s.filters
                    .iter_mut()
                    .flatten()
                    .for_each(|b| *b = b.cleared());
                s.dynamic = std::array::from_fn(|_| DynamicBand::default());
                s.tune_detector(&self.params, sr);
            }
            State::Filter(f) => f.iter_mut().for_each(|b| *b = b.cleared()),
            State::MultiEq(f) => f.iter_mut().flatten().for_each(|b| *b = b.cleared()),
            State::Gate(g) => {
                g.env = 0.0;
                g.open = false;
                g.hold_left = 0;
                g.gain = 0.0;
            }
            State::Limiter(l) => **l = LimiterState::new(sr),
            State::Comp(c) => c.reduction = 0.0,
            State::FreqShifter(s) => s.reset(),
            State::MultiComp(c) => {
                c.reduction = [0.0; 4];
                c.four.reset();
                for b in c
                    .low
                    .iter_mut()
                    .flatten()
                    .chain(c.mid.iter_mut().flatten())
                    .chain(c.high.iter_mut().flatten())
                {
                    *b = b.cleared();
                }
            }
            State::Reverb(s) => {
                s.conv.clear();
                for b in s.eq.iter_mut().flatten() {
                    *b = b.cleared();
                }
                for l in s.pre.iter_mut().chain(s.dry.iter_mut()) {
                    l.buf.fill(0.0);
                }
            }
            State::Delay(s) => {
                s.lines.iter_mut().for_each(|l| l.buf.fill(0.0));
                s.tone = [0.0; 2];
            }
            State::Chorus(s) => s.lines.iter_mut().for_each(|l| l.buf.fill(0.0)),
            State::Phaser(s) => {
                s.x1 = [[0.0; 4]; 2];
                s.y1 = [[0.0; 4]; 2];
                s.last = [0.0; 2];
            }
            State::Drive(s) => {
                s.tone = [0.0; 2];
                s.dc_in = [0.0; 2];
                s.dc_out = [0.0; 2];
            }
            State::Plugin(s) => s.reset(),
            State::Marbble(s) => s.reset(),
            State::PultEq(s) => s.reset(),
            State::KestrelEq(s) => s.reset(),
            State::Mosaic(s) => s.reset(),
            State::Dust(s) => s.reset(),
            State::Hornet(s) => s.reset(),
            State::Vortex(s) => s.reset(),
            State::Plumb(s) => s.reset(),
            State::GuitarBoard(s) => s.reset(),
            State::Mastering(s) => s.reset(),
            State::Amp(s) => {
                s.input_hp.iter_mut().for_each(|b| *b = b.cleared());
                s.pre_lp.iter_mut().for_each(|b| *b = b.cleared());
                s.coupling
                    .iter_mut()
                    .flatten()
                    .for_each(|b| *b = b.cleared());
                s.tonestack.iter_mut().for_each(ToneStack::clear);
                s.presence.iter_mut().for_each(|b| *b = b.cleared());
                s.cab.iter_mut().flatten().for_each(|b| *b = b.cleared());
                s.mic.iter_mut().for_each(|b| *b = b.cleared());
                s.proximity.iter_mut().for_each(|b| *b = b.cleared());
                s.up.iter_mut().for_each(Halfband::clear);
                s.down.iter_mut().for_each(Halfband::clear);
                s.clip.reset();
                s.tape.reset();
                s.dc_in = [0.0; 2];
                s.dc_out = [0.0; 2];
            }
            _ => {}
        }
    }
}

/// The effects of one channel strip, in order.
#[derive(Clone, Debug, Default)]
pub struct Chain {
    pub fx: Vec<Fx>,
}

impl Chain {
    /// A chain of at most [`MAX_INSERTS`] effects.
    pub fn new(mut fx: Vec<Fx>) -> Self {
        fx.truncate(MAX_INSERTS);
        Self { fx }
    }

    /// Tells every hosted plug-in in the chain where the song is at the first frame of the next
    /// buffer, at sample rate `rate`.
    pub fn set_clock(&mut self, clock: &crate::plugin::HostPosition, rate: f32) {
        for fx in self.fx.iter_mut() {
            fx.set_clock(clock, rate);
        }
    }

    /// Offline rendering on or off for every hosted plug-in in the chain.
    pub fn set_offline(&mut self, offline: bool) {
        for f in self.fx.iter_mut() {
            f.set_offline(offline);
        }
    }

    #[inline]
    pub fn process(&mut self, mut l: f32, mut r: f32) -> (f32, f32) {
        for f in self.fx.iter_mut() {
            (l, r) = f.process(l, r);
        }
        (l, r)
    }

    #[inline]
    pub(crate) fn process_with_buses(
        &mut self,
        mut l: f32,
        mut r: f32,
        keys: &[[f32; 2]],
    ) -> (f32, f32) {
        for f in &mut self.fx {
            (l, r) = f.process_with_buses(l, r, keys);
        }
        (l, r)
    }

    /// The largest gain reduction of the compressors in the chain, in dB.
    pub fn reduction_db(&self) -> f32 {
        self.fx.iter().map(Fx::reduction_db).fold(0.0, f32::max)
    }

    /// The first pitch corrector's reading (see [`Fx::pitch_reading`]), NaN when there is none.
    pub fn pitch_reading(&self) -> [f32; 3] {
        self.fx
            .iter()
            .find_map(Fx::pitch_reading)
            .unwrap_or([f32::NAN; 3])
    }

    /// The loudest Space Designer input level in the chain (linear).
    pub fn input_level(&self) -> f32 {
        self.fx.iter().map(Fx::input_level).fold(0.0, f32::max)
    }

    /// Whether any effect in the chain is a hosted plug-in (which must keep being
    /// fed blocks while stopped so it hears the song position).
    pub fn has_hosted_plugin(&self) -> bool {
        self.fx.iter().any(|f| f.has_plugin())
    }

    /// The delay of the whole chain, in samples.
    pub fn latency_samples(&self) -> usize {
        self.fx.iter().map(Fx::latency_samples).sum()
    }

    /// Automation: moves parameter `param` of effect `slot` (no effect there: nothing).
    pub fn set_param(&mut self, slot: usize, param: usize, value: f32) {
        if let Some(fx) = self.fx.get_mut(slot) {
            fx.set_param(param, value);
        }
    }

    /// Automation: moves parameter `param` of effect `slot` to position `norm` (0..=1) along
    /// the parameter's range.
    pub fn set_param_norm(&mut self, slot: usize, param: usize, norm: f32) {
        if let Some(fx) = self.fx.get_mut(slot) {
            if let State::Plugin(s) = &mut fx.state {
                // A hosted plug-in takes any of its own parameters, not only the generic ones.
                s.set_param(param, norm);
            } else if let Some(info) = fx.kind().params().get(param) {
                fx.set_param(param, info.from_norm(norm));
            }
        }
    }

    /// Puts every effect back to the parameters the user set.
    pub fn restore(&mut self) {
        self.fx.iter_mut().for_each(Fx::restore);
    }
}

/// The compensation delays of one strip (see `EngineCore`): `before` delays the sound
/// ahead of the strip's sends and fader, `after` the sound that goes to the mix. Both are
/// made off the audio thread, with their exact lengths.
#[derive(Clone, Debug, Default)]
pub struct Pdc {
    before: [Line; 2],
    after: [Line; 2],
    before_len: usize,
    after_len: usize,
}

impl Default for Line {
    fn default() -> Self {
        Line::new(1)
    }
}

impl Pdc {
    /// Delays of `before` and `after` samples (at most 192 000 each, 4 s at 48 kHz).
    pub fn new(before: usize, after: usize) -> Self {
        let (before, after) = (before.min(192_000), after.min(192_000));
        Self {
            before: [Line::new(before), Line::new(before)],
            after: [Line::new(after), Line::new(after)],
            before_len: before,
            after_len: after,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.before_len == 0 && self.after_len == 0
    }

    pub fn lengths(&self) -> (usize, usize) {
        (self.before_len, self.after_len)
    }

    #[inline]
    pub fn delay_before(&mut self, l: f32, r: f32) -> (f32, f32) {
        Self::through(&mut self.before, self.before_len, l, r)
    }

    #[inline]
    pub fn delay_after(&mut self, l: f32, r: f32) -> (f32, f32) {
        Self::through(&mut self.after, self.after_len, l, r)
    }

    #[inline]
    fn through(lines: &mut [Line; 2], len: usize, l: f32, r: f32) -> (f32, f32) {
        if len == 0 {
            return (l, r);
        }
        lines[0].push(l);
        lines[1].push(r);
        (lines[0].read(len as f32), lines[1].read(len as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn sine(hz: f32, secs: f32, amp: f32) -> Vec<f32> {
        (0..(secs * SR) as usize)
            .map(|i| (i as f32 * TAU * hz / SR).sin() * amp)
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }

    fn run(fx: &mut Fx, input: &[f32]) -> Vec<f32> {
        input.iter().map(|x| fx.process(*x, *x).0).collect()
    }

    fn with(kind: FxKind, set: &[(usize, f32)]) -> Fx {
        let mut p = kind.defaults();
        for (i, v) in set {
            p[*i] = *v;
        }
        Fx::new(kind, p, false, SR)
    }

    #[test]
    fn every_kind_has_names_and_consistent_defaults() {
        for k in FxKind::ALL {
            assert_eq!(FxKind::from_name(k.name()), Some(k), "{k:?}");
            let d = k.defaults();
            assert_eq!(k.clamp_params(d), d, "{k:?}");
            for info in k.params() {
                assert!(info.min < info.max && (info.min..=info.max).contains(&info.default));
                assert!(!info.log || info.min > 0.0);
            }
            assert!(k.params().len() <= MAX_FX_PARAMS);
        }
        assert_eq!(FxKind::from_name("Space Designer"), Some(FxKind::Reverb));
        assert_eq!(FxKind::from_name("MultiMeter"), None);
    }

    #[test]
    fn wild_parameters_are_put_into_range() {
        for k in FxKind::ALL {
            let bad = [f32::NAN, f32::INFINITY, -1e30, 1e30, f32::NEG_INFINITY, 7.0];
            let wild: [f32; MAX_FX_PARAMS] = std::array::from_fn(|i| bad[i % bad.len()]);
            let fixed = k.clamp_params(wild);
            for (v, info) in fixed.iter().zip(k.params()) {
                assert!((info.min..=info.max).contains(v), "{k:?} {v}");
            }
            let mut fx = Fx::new(k, wild, false, SR);
            let out = run(&mut fx, &sine(440.0, 0.3, 0.8));
            assert!(out.iter().all(|x| x.is_finite() && x.abs() < 40.0), "{k:?}");
        }
    }

    #[test]
    fn a_bypassed_effect_passes_the_sound_through() {
        for k in FxKind::ALL {
            let mut fx = Fx::new(k, k.defaults(), true, SR);
            assert_eq!(fx.process(0.25, -0.5), (0.25, -0.5), "{k:?}");
        }
    }

    #[test]
    fn the_multiband_compressor_leaves_the_sound_alone_when_no_band_compresses() {
        // A 0 dB threshold with a ratio of 1 reduces nothing, so the three bands must add back
        // to the input (the crossovers are Linkwitz-Riley, which sums flat).
        let mut fx = with(
            FxKind::MultiComp,
            &[(0, 0.0), (1, 1.0), (4, 0.0), (5, 1.0), (8, 0.0), (9, 1.0)],
        );
        let input = sine(440.0, 0.5, 0.5);
        let out = run(&mut fx, &input);
        let settled = 4_800..;
        let ratio = rms(&out[settled.clone()]) / rms(&input[settled]);
        assert!((ratio - 1.0).abs() < 0.02, "{ratio}");
        assert!(out.iter().all(|x| x.is_finite()));
    }

    #[test]
    fn the_multiband_compressor_turns_down_only_the_band_over_its_threshold() {
        // Only the low band compresses, hard.
        let only_low = &[
            (0, -60.0),
            (1, 20.0),
            (4, 0.0),
            (5, 1.0),
            (8, 0.0),
            (9, 1.0),
        ];
        let level = |hz: f32| {
            let mut fx = with(FxKind::MultiComp, only_low);
            let input = sine(hz, 0.6, 0.5);
            let out = run(&mut fx, &input);
            rms(&out[9_600..]) / rms(&input[9_600..])
        };
        assert!(level(60.0) < 0.3, "{}", level(60.0));
        assert!((level(8_000.0) - 1.0).abs() < 0.05, "{}", level(8_000.0));
    }

    #[test]
    fn four_band_crossover_recombines_flat_and_independently_compresses_the_top_band() {
        use multicomp_idx::*;
        let level = |hz: f32, top_ratio| {
            let mut fx = with(
                FxKind::MultiComp,
                &[
                    (FOUR_BANDS, 1.0),
                    (TOP_THRESHOLD, -42.0),
                    (TOP_RATIO, top_ratio),
                    (1, 1.0),
                    (5, 1.0),
                    (9, 1.0),
                ],
            );
            let input = sine(hz, 0.5, 0.5);
            let mut output = vec![0.0; input.len()];
            assert_no_alloc::assert_no_alloc(|| {
                for (&x, y) in input.iter().zip(&mut output) {
                    *y = fx.process(x, x).0;
                }
            });
            rms(&output[4800..]) / rms(&input[4800..])
        };
        for f in [100.0, 250.0, 1100.0, 3000.0, 8000.0, 14000.0] {
            let gain = level(f, 1.0);
            assert!((gain - 1.0).abs() < 0.015, "{f} Hz: {gain}");
        }
        assert!(level(14_000.0, 20.0) < 0.5);
        assert!((level(150.0, 20.0) - 1.0).abs() < 0.015);
    }

    #[test]
    fn dynamic_eq_uses_only_the_selected_key_and_cuts_only_the_enabled_band() {
        let mut fx = with(
            FxKind::ChannelEq,
            &[
                (eq_idx::DYNAMIC + 2, 18.0),
                (eq_idx::DYNAMIC_THRESHOLD, -30.0),
                (eq_idx::MID_Q, 4.0),
                (eq_idx::SIDECHAIN, 2.0),
            ],
        );
        let key = sine(1000.0, 0.6, 0.9);
        let run_keyed = |fx: &mut Fx, hz, selected_bus_has_audio| {
            fx.reset();
            let input = sine(hz, 0.6, 0.25);
            let mut out = vec![0.0; input.len()];
            assert_no_alloc::assert_no_alloc(|| {
                for ((&x, &k), y) in input.iter().zip(&key).zip(&mut out) {
                    let buses = [
                        [k, k],
                        if selected_bus_has_audio {
                            [k, k]
                        } else {
                            [0.0, 0.0]
                        },
                    ];
                    *y = fx.process_with_buses(x, x, &buses).0;
                }
            });
            rms(&out[12_000..]) / rms(&input[12_000..])
        };
        assert!(run_keyed(&mut fx, 1000.0, true) < 0.45);
        assert!((run_keyed(&mut fx, 1000.0, false) - 1.0).abs() < 0.02);
        assert!((run_keyed(&mut fx, 250.0, true) - 1.0).abs() < 0.04);
    }

    #[test]
    fn passive_eq_keeps_boost_and_attenuation_independent() {
        let mut eq = FxKind::ChannelEq.defaults();
        eq[eq_idx::CURVE] = 2.0;
        eq[eq_idx::LOW_SHELF_FREQ] = 60.0;
        eq[eq_idx::LOW_SHELF_GAIN] = 8.0;
        eq[eq_idx::LOW_ATTEN] = 8.0;
        let gains = eq_response_db(eq, &[25.0, 100.0, 1000.0], SR);
        assert!(gains[1] < gains[0] - 2.0, "{gains:?}");
        assert!(gains[2].abs() < 0.5, "{gains:?}");
    }

    #[test]
    fn the_eq_boosts_and_cuts_where_asked() {
        let mut up = with(
            FxKind::ChannelEq,
            &[(eq_idx::MID_GAIN, 12.0), (eq_idx::MID_FREQ, 1000.0)],
        );
        let tone = sine(1000.0, 0.5, 0.1);
        let boosted = rms(&run(&mut up, &tone)[12_000..]) / rms(&tone[12_000..]);
        assert!((boosted - 4.0).abs() < 0.3, "{boosted}");
        let mut far = with(
            FxKind::ChannelEq,
            &[
                (eq_idx::MID_GAIN, 12.0),
                (eq_idx::MID_FREQ, 1000.0),
                (eq_idx::MID_Q, 4.0),
            ],
        );
        let low = sine(100.0, 0.5, 0.1);
        let ratio = rms(&run(&mut far, &low)[12_000..]) / rms(&low[12_000..]);
        assert!((ratio - 1.0).abs() < 0.1, "{ratio}");
        // The drawn curve agrees with the sound.
        let curve = eq_response_db(
            with(
                FxKind::ChannelEq,
                &[(eq_idx::MID_GAIN, 12.0), (eq_idx::MID_FREQ, 1000.0)],
            )
            .params,
            &[1000.0, 50.0],
            SR,
        );
        assert!(
            (curve[0] - 12.0).abs() < 0.5 && curve[1].abs() < 1.5,
            "{curve:?}"
        );
        // A flat EQ changes nothing.
        let mut flat = with(FxKind::ChannelEq, &[]);
        let same = run(&mut flat, &tone);
        assert!(same.iter().zip(&tone).all(|(a, b)| (a - b).abs() < 1e-5));
    }

    #[test]
    fn the_compressor_reduces_loud_sound_and_leaves_quiet_alone() {
        let set = [(0, -20.0), (1, 4.0), (2, 1.0), (3, 50.0)];
        let mut c = with(FxKind::Compressor, &set);
        let loud = sine(440.0, 1.0, 0.8); // -2 dB
        let out = run(&mut c, &loud);
        let reduction = 20.0 * (rms(&loud[30_000..]) / rms(&out[30_000..])).log10();
        // 18 dB over a 4:1 ratio leaves 4.5 dB, so about 13.5 dB are taken away.
        assert!((reduction - 13.5).abs() < 1.5, "{reduction}");
        assert!(c.reduction_db() > 10.0);
        let mut quiet = with(FxKind::Compressor, &set);
        let soft = sine(440.0, 0.5, 0.01);
        let out = run(&mut quiet, &soft);
        assert!((rms(&out) / rms(&soft) - 1.0).abs() < 0.02);
        let mut makeup = with(FxKind::Compressor, &[(0, 0.0), (4, 6.0)]);
        let out = run(&mut makeup, &soft);
        assert!((rms(&out) / rms(&soft) - 2.0).abs() < 0.1);
    }

    #[test]
    fn the_delay_repeats_and_the_reverb_rings_out() {
        let mut d = with(FxKind::Delay, &[(0, 100.0), (1, 0.5), (4, 1.0)]);
        let mut hits = Vec::new();
        for i in 0..(0.5 * SR) as usize {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let (l, _) = d.process(x, x);
            if l.abs() > 0.05 && i > 10 {
                hits.push(i);
            }
        }
        // Repeats 100 ms apart (4800 samples), each about half as loud as the one before.
        assert!(
            hits.iter().any(|i| (*i as i32 - 4800).abs() < 5),
            "{hits:?}"
        );
        assert!(
            hits.iter().any(|i| (*i as i32 - 9600).abs() < 5),
            "{hits:?}"
        );
    }

    /// Space Designer's first sample of sound in the left output for an impulse, and the
    /// loudest sample after `after` samples.
    fn space_response(settings: &[(usize, f32)], secs: f32, after: usize) -> (Option<usize>, f32) {
        let mut rv = with(FxKind::Reverb, settings);
        let (mut first, mut tail) = (None, 0.0f32);
        for i in 0..(secs * SR) as usize {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let (l, _) = rv.process(x, x);
            if first.is_none() && l.abs() > 2e-4 {
                first = Some(i);
            }
            if i > after {
                tail = tail.max(l.abs());
            }
        }
        (first, tail)
    }

    #[test]
    fn space_designer_is_a_convolution_reverb_with_dry_wet_and_predelay() {
        use crate::convolver::{sd, BLOCK};
        // Dry only: the impulse comes out as late as the convolver, so dry and wet line up.
        let dry_only = [(sd::DRY, 0.0), (sd::WET, -96.0)];
        let (first, tail) = space_response(&dry_only, 1.0, BLOCK + 8);
        assert_eq!(
            first,
            Some(BLOCK),
            "the dry sound is delayed by the latency"
        );
        assert!(tail < 1e-4, "no reverb when Wet is off: {tail}");
        assert_eq!(FxKind::Reverb.latency_samples(SR), BLOCK);

        // Wet only: a tail that is there after half a second and has died after four.
        let wet_only = [(sd::DRY, -96.0), (sd::WET, 0.0), (sd::LENGTH, 3.0)];
        let (_, tail) = space_response(&wet_only, 1.0, 24_000);
        assert!(tail > 5e-6, "no tail: {tail}");
        let (_, late) = space_response(&wet_only, 4.0, 3 * SR as usize + 4000);
        assert!(late < 1e-3, "the tail does not die: {late}");

        // Output EQ: a big cut of the high shelf makes the reverb quieter in the highs, and the
        // dry sound is not touched by it.
        let mut eq_a = wet_only.to_vec();
        eq_a.push((sd::OUTPUT_EQ, 1.0));
        eq_a.push((sd::OUT_HI, 0.0));
        eq_a.push((sd::OUT_LO, 0.0));
        let mut eq_b = eq_a.clone();
        eq_b.push((sd::OUT_HI, -12.0));
        let energy = |settings: &[(usize, f32)]| {
            let mut rv = with(FxKind::Reverb, settings);
            let mut prev = 0.0f32;
            let mut e = 0.0f32;
            for i in 0..(0.5 * SR) as usize {
                let (l, _) = rv.process(if i == 0 { 1.0 } else { 0.0 }, 0.0);
                e += (l - prev) * (l - prev);
                prev = l;
            }
            e
        };
        assert!(
            energy(&eq_b) < energy(&eq_a) * 0.6,
            "the high shelf does nothing"
        );

        // Predelay moves the start of the reverb.
        let mut a = wet_only.to_vec();
        a.push((sd::PREDELAY, 0.0));
        a.push((sd::VOLUME_ENV, 0.0));
        a.push((sd::OUTPUT_EQ, 0.0));
        let mut b = a.clone();
        b.push((sd::PREDELAY, 100.0));
        let (fa, _) = space_response(&a, 0.6, 0);
        let (fb, _) = space_response(&b, 0.6, 0);
        let (fa, fb) = (fa.unwrap_or(0), fb.unwrap_or(0));
        assert!(
            (fb as f32 - fa as f32 - 0.1 * SR).abs() < 400.0,
            "predelay 100 ms: {fa} -> {fb}"
        );

        // Reset silences it at once.
        let mut rv = with(FxKind::Reverb, &wet_only);
        for i in 0..4000 {
            rv.process(if i == 0 { 1.0 } else { 0.0 }, 0.0);
        }
        rv.reset();
        assert_eq!(rv.process(0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn a_new_response_replaces_the_old_one_and_the_old_one_is_handed_back() {
        use crate::convolver::{sd, Convolver};
        let mut params = FxKind::Reverb.defaults();
        let mut rv = Fx::new(FxKind::Reverb, params, false, SR);
        params[sd::REVERSE] = 1.0;
        let old = rv.set_convolver(Box::new(Convolver::for_params(&params, SR)));
        assert!(old.partitions() > 1);
        // Another kind of effect gives it straight back.
        let mut filter = Fx::new(FxKind::Filter, FxKind::Filter.defaults(), false, SR);
        let n = old.partitions();
        assert_eq!(filter.set_convolver(old).partitions(), n);
    }

    #[test]
    fn filter_overdrive_chorus_and_phaser_do_what_they_say() {
        let hi = sine(8000.0, 0.3, 0.5);
        let lo = sine(100.0, 0.3, 0.5);
        let mut lp = with(FxKind::Filter, &[(0, 500.0)]);
        assert!(rms(&run(&mut lp, &hi)[5000..]) < 0.02);
        let mut lp = with(FxKind::Filter, &[(0, 500.0)]);
        assert!(rms(&run(&mut lp, &lo)[5000..]) > 0.3);
        let mut hp = with(FxKind::Filter, &[(0, 2000.0), (2, 1.0)]);
        assert!(rms(&run(&mut hp, &lo)[5000..]) < 0.02);

        // Overdrive squashes the peaks: the output is flatter than a plain gain would be.
        let mut od = with(FxKind::Overdrive, &[(0, 30.0), (1, 16000.0), (2, 0.0)]);
        let out = run(&mut od, &sine(200.0, 0.3, 0.5));
        let peak = out[5000..].iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(peak < 1.3 && rms(&out[5000..]) > 0.5, "{peak}");

        let mut ch = with(FxKind::Chorus, &[]);
        let out = run(&mut ch, &sine(440.0, 0.5, 0.5));
        assert!(rms(&out[10_000..]) > 0.1);
        let mut ph = with(FxKind::Phaser, &[]);
        let out = run(&mut ph, &sine(440.0, 0.5, 0.5));
        assert!(rms(&out[10_000..]) > 0.1 && out.iter().all(|x| x.abs() < 3.0));
    }

    #[test]
    fn changing_a_knob_does_not_click_and_a_chain_runs_in_order() {
        let mut fx = with(FxKind::ChannelEq, &[(eq_idx::MID_GAIN, 6.0)]);
        let tone = sine(300.0, 0.4, 0.5);
        let mut last = 0.0f32;
        let mut worst = 0.0f32;
        for (i, x) in tone.iter().enumerate() {
            if i == 9000 {
                let mut p = fx.params;
                p[eq_idx::MID_GAIN] = -12.0;
                fx.set(p, false);
            }
            let y = fx.process(*x, *x).0;
            worst = worst.max((y - last).abs());
            last = y;
        }
        assert!(worst < 0.2, "{worst}");

        let mut chain = Chain::new(vec![
            with(FxKind::Compressor, &[(0, -30.0), (1, 10.0)]),
            with(FxKind::ChannelEq, &[]),
        ]);
        let mut peak = 0f32;
        for (i, x) in sine(440.0, 0.5, 0.9).into_iter().enumerate() {
            let y = chain.process(x, x).0.abs();
            if i > 2000 {
                peak = peak.max(y);
            }
        }
        assert!(peak < 0.5 && chain.reduction_db() > 5.0, "{peak}");
        let many = Chain::new((0..20).map(|_| with(FxKind::Chorus, &[])).collect());
        assert_eq!(many.fx.len(), MAX_INSERTS);
    }

    #[test]
    fn the_gate_closes_on_quiet_sound_and_opens_on_loud_sound() {
        let mut g = with(
            FxKind::Gate,
            &[(0, -30.0), (1, -60.0), (2, 0.5), (3, 20.0), (4, 30.0)],
        );
        // Noise at -50 dB is shut out: -60 dB range means a thousandth of the level.
        let quiet = sine(300.0, 0.5, 0.003);
        let out = run(&mut g, &quiet);
        assert!(
            rms(&out[20_000..]) < rms(&quiet) * 0.02,
            "{}",
            rms(&out[20_000..])
        );
        assert!(g.reduction_db() > 40.0);
        // A loud tone opens it.
        let loud = sine(300.0, 0.3, 0.5);
        let out = run(&mut g, &loud);
        assert!((rms(&out[6_000..]) / rms(&loud[6_000..]) - 1.0).abs() < 0.05);
        assert!(g.reduction_db() < 1.0);
        // It stays open for the hold time and then closes again.
        let silence = vec![0.0f32; 48_000];
        let out = run(&mut g, &silence);
        assert!(out.iter().all(|x| x.is_finite()));
        let mut quiet_again = with(FxKind::Gate, &[(0, -30.0), (1, -80.0)]);
        run(&mut quiet_again, &loud);
        let tail = run(&mut quiet_again, &sine(300.0, 0.4, 0.003));
        assert!(rms(&tail[12_000..]) < 0.0005);
    }

    #[test]
    fn the_limiter_never_passes_the_ceiling_and_delays_by_its_look_ahead() {
        let mut lim = with(FxKind::Limiter, &[(1, -6.0), (2, 50.0)]);
        let loud = sine(200.0, 0.5, 1.5);
        let out = run(&mut lim, &loud);
        let ceiling = 10f32.powf(-6.0 / 20.0);
        assert!(
            out.iter().all(|x| x.abs() <= ceiling + 1e-5),
            "{}",
            out.iter().fold(0f32, |m, x| m.max(x.abs()))
        );
        // It does limit: the tone is pushed down to the ceiling, not cut away.
        assert!(rms(&out[20_000..]) > 0.3);
        assert!(lim.reduction_db() > 6.0);
        // Quiet sound passes at its own level, a look-ahead late.
        let mut lim = with(FxKind::Limiter, &[]);
        let delay = FxKind::Limiter.latency_samples(SR);
        assert_eq!(delay, lim.latency_samples());
        assert!(delay > 50 && delay < 200, "{delay}");
        let mut got = Vec::new();
        for i in 0..2000 {
            let x = if i == 100 { 0.25 } else { 0.0 };
            got.push(lim.process(x, x).0);
        }
        let at = got.iter().position(|v| v.abs() > 0.01);
        assert_eq!(
            at,
            Some(100 + delay),
            "the click comes out one look-ahead later"
        );
        assert!((got[100 + delay] - 0.25).abs() < 1e-5);
        // A bypassed limiter adds no delay.
        let mut off = Fx::new(FxKind::Limiter, FxKind::Limiter.defaults(), true, SR);
        assert_eq!(off.latency_samples(), 0);
        assert_eq!(off.process(0.5, 0.5), (0.5, 0.5));
        // A single sharp peak is held to the ceiling too (the gain is down before it comes).
        let mut lim = with(FxKind::Limiter, &[(1, -3.0), (2, 20.0)]);
        let mut peak = 0f32;
        for i in 0..4000 {
            let x = if i == 2000 { 4.0 } else { 0.05 };
            peak = peak.max(lim.process(x, -x).0.abs());
        }
        assert!(peak <= 10f32.powf(-3.0 / 20.0) + 1e-5, "{peak}");
    }

    #[test]
    fn the_multi_band_eq_has_six_bands_and_the_curve_follows_them() {
        let mut pr = FxKind::MultiEq.defaults();
        pr[1] = 9.0; // low shelf up
        pr[5] = 800.0;
        pr[6] = -12.0; // a notch at 800 Hz
        pr[7] = 2.0;
        pr[15] = 6.0; // high shelf up
        let curve = response_db(FxKind::MultiEq, pr, &[30.0, 800.0, 17_000.0, 2_000.0], SR);
        assert!(curve[0] > 6.0, "{curve:?}");
        assert!((curve[1] + 12.0).abs() < 1.5, "{curve:?}");
        assert!(curve[2] > 4.0, "{curve:?}");
        assert!(curve[3].abs() < 4.0);
        // The sound agrees with the curve.
        let mut fx = Fx::new(FxKind::MultiEq, pr, false, SR);
        let tone = sine(800.0, 0.5, 0.2);
        let out = run(&mut fx, &tone);
        let db = 20.0 * (rms(&out[12_000..]) / rms(&tone[12_000..])).log10();
        assert!((db + 12.0).abs() < 1.5, "{db}");
        // A flat one changes nothing, and it does not click when a band moves.
        let mut flat = Fx::new(FxKind::MultiEq, FxKind::MultiEq.defaults(), false, SR);
        let same = run(&mut flat, &tone);
        assert!(same.iter().zip(&tone).all(|(a, b)| (a - b).abs() < 1e-4));
        assert_eq!(response_db(FxKind::Reverb, pr, &[1000.0], SR), [0.0]);
    }

    #[test]
    fn automation_moves_a_parameter_and_restore_puts_the_users_value_back() {
        let mut fx = with(FxKind::ChannelEq, &[(eq_idx::MID_GAIN, 6.0)]);
        let tone = sine(1000.0, 0.4, 0.1);
        let base = rms(&run(&mut fx, &tone)[10_000..]);
        fx.set_param(eq_idx::MID_GAIN, -12.0);
        assert_eq!(fx.current()[eq_idx::MID_GAIN], -12.0);
        let moved = rms(&run(&mut fx, &tone)[10_000..]);
        assert!(moved < base * 0.4, "{moved} {base}");
        fx.set_param(eq_idx::MID_GAIN, 500.0);
        assert_eq!(fx.current()[eq_idx::MID_GAIN], 24.0, "put into range");
        fx.set_param(99, 1.0);
        fx.set_param(0, f32::NAN);
        fx.restore();
        assert_eq!(fx.current()[eq_idx::MID_GAIN], 6.0);
        // Setting new base values forgets an automated one.
        fx.set_param(eq_idx::MID_GAIN, 0.0);
        let mut p = fx.current();
        p[eq_idx::MID_GAIN] = 3.0;
        fx.set(p, false);
        assert_eq!(fx.current()[eq_idx::MID_GAIN], 3.0);
        let mut chain = Chain::new(vec![fx]);
        chain.set_param(0, eq_idx::MID_GAIN, -3.0);
        chain.set_param(7, eq_idx::MID_GAIN, -3.0);
        chain.restore();
        assert_eq!(chain.fx[0].current()[eq_idx::MID_GAIN], 3.0);
    }

    /// Amplitude of the sine at `hz` in `x` (a one-bin DFT).
    fn tone_amp(x: &[f32], hz: f32) -> f32 {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for (i, v) in x.iter().enumerate() {
            let a = TAU * hz * i as f32 / SR;
            re += v * a.cos();
            im -= v * a.sin();
        }
        2.0 * (re * re + im * im).sqrt() / x.len().max(1) as f32
    }

    #[test]
    fn the_halfband_filter_has_unity_gain_and_keeps_a_tone() {
        // Sum of the taps is one: a steady level stays the same.
        let mut hb = Halfband::default();
        let mut y = 0.0;
        for _ in 0..64 {
            y = hb.tick(1.0);
        }
        assert!((y - 1.0).abs() < 0.01, "{y}");
        // Doubling the rate and halving it again returns the tone at its own level.
        let tone = sine(1000.0, 0.5, 0.5);
        let mut up = Halfband::default();
        let mut down = Halfband::default();
        let mut out = Vec::new();
        for x in &tone {
            let u0 = up.tick(*x) * 2.0;
            let u1 = up.tick(0.0) * 2.0;
            let _ = down.tick(u0);
            out.push(down.tick(u1));
        }
        let level = rms(&out[10_000..]) / rms(&tone[10_000..]);
        assert!((level - 1.0).abs() < 0.01, "{level}");
    }

    #[test]
    fn passive_tonestack_voicings_are_stable_distinct_and_respond_to_the_three_bands() {
        let gain_at = |v: &TonestackVoice, bass: f32, mid: f32, treble: f32, hz: f32| {
            let mut ts = tune_tonestack(v, bass, mid, treble, SR);
            assert!(!ts.passthrough, "tonestack fell back to passthrough");
            let n = 12_000usize;
            let mut sum = 0.0f32;
            for i in 0..n * 2 {
                let x = (TAU * hz * i as f32 / SR).sin();
                let y = ts.tick(x);
                assert!(y.is_finite());
                if i >= n {
                    sum += y * y;
                }
            }
            (sum / n as f32).sqrt()
        };
        // Every voicing is stable across sample rates and every knob combination.
        for v in &AMP_TONESTACK_VOICES {
            for sr in [8_000.0f32, 44_100.0, 48_000.0, 96_000.0, 384_000.0] {
                let mut ts = tune_tonestack(v, 12.0, -12.0, 12.0, sr);
                assert!(!ts.passthrough);
                for i in 0..4_000 {
                    let x = if i == 0 { 0.5 } else { 0.0 };
                    let y = ts.tick(x);
                    assert!(y.is_finite() && y.abs() < 8.0, "{y}");
                }
            }
        }
        let v = &AMP_TONESTACK_VOICES[0];
        let low_hi = gain_at(v, 12.0, 0.0, 0.0, 70.0);
        let low_lo = gain_at(v, -12.0, 0.0, 0.0, 70.0);
        assert!(low_hi > low_lo * 1.1, "bass {low_hi} vs {low_lo}");
        let mid_hi = gain_at(v, 0.0, 12.0, 0.0, 700.0);
        let mid_lo = gain_at(v, 0.0, -12.0, 0.0, 700.0);
        assert!(mid_hi > mid_lo * 1.05, "mid {mid_hi} vs {mid_lo}");
        let top_hi = gain_at(v, 0.0, 0.0, 12.0, 6_000.0);
        let top_lo = gain_at(v, 0.0, 0.0, -12.0, 6_000.0);
        assert!(top_hi > top_lo * 1.05, "treble {top_hi} vs {top_lo}");
        // All nineteen voicings have different responses.
        let responses: Vec<f32> = AMP_TONESTACK_VOICES
            .iter()
            .map(|v| gain_at(v, 0.0, 0.0, 0.0, 1_000.0))
            .collect();
        for (a, x) in responses.iter().enumerate() {
            for (b, y) in responses.iter().enumerate().skip(a + 1) {
                assert!((x - y).abs() > 1e-4, "voicings {a} and {b}: {x} vs {y}");
            }
        }
    }

    #[test]
    fn the_amp_designer_saturates_harder_as_the_gain_goes_up() {
        let input = sine(200.0, 0.5, 0.3);
        let thd = |gain: f32| {
            // Plexi Lead, flat tone, cabinet off, master up so only the valves shape it.
            let mut fx = with(
                FxKind::Amp,
                &[
                    (0, 3.0),
                    (1, gain),
                    (2, 0.0),
                    (3, 0.0),
                    (4, 0.0),
                    (5, 5.0),
                    (6, -6.0),
                    (7, 3.0),
                    (8, 0.5),
                ],
            );
            let out = run(&mut fx, &input);
            let out = &out[12_000..];
            let fundamental = tone_amp(out, 200.0);
            let rest = (rms(out).powi(2) - 0.5 * fundamental * fundamental)
                .max(0.0)
                .sqrt();
            let peak = out.iter().fold(0f32, |m, x| m.max(x.abs()));
            // The valves keep the peaks in hand instead of letting the gain blow them up.
            assert!(peak < 3.0, "gain {gain}: peak {peak}");
            rest / fundamental.max(1e-6)
        };
        let clean = thd(0.0);
        let crunch = thd(18.0);
        let lead = thd(36.0);
        assert!(clean < 0.1, "clean: {clean}");
        assert!(crunch > clean * 2.0, "{clean} -> {crunch}");
        assert!(lead > crunch, "{crunch} -> {lead}");
    }

    #[test]
    fn the_amp_designer_models_and_cabinets_sound_different() {
        // The same hot input through each model: no two make the same sound.
        let input = sine(220.0, 0.4, 0.4);
        let sound = |model: f32| {
            let mut fx = with(FxKind::Amp, &[(0, model), (1, 24.0), (7, 3.0)]);
            run(&mut fx, &input)[12_000..].to_vec()
        };
        let all: Vec<Vec<f32>> = (0..AMP_MODELS.len()).map(|m| sound(m as f32)).collect();
        for (a, x) in all.iter().enumerate() {
            for (b, y) in all.iter().enumerate().skip(a + 1) {
                let different = x.iter().zip(y).any(|(p, q)| (p - q).abs() > 1e-3);
                assert!(different, "models {a} and {b} sound alike");
            }
        }
        // A cabinet takes the top off; Off leaves it alone.
        let high = sine(8000.0, 0.4, 0.05);
        let through = |cab: f32| {
            let mut fx = with(
                FxKind::Amp,
                &[(0, 0.0), (1, 0.0), (6, 0.0), (7, cab), (8, 0.5)],
            );
            rms(&run(&mut fx, &high)[12_000..])
        };
        let combo = through(0.0);
        let off = through(3.0);
        assert!(combo < off * 0.2, "combo {combo}, off {off}");
        // The microphone position matters too: the edge is duller than on-axis.
        let edge = {
            let mut fx = with(
                FxKind::Amp,
                &[(0, 0.0), (1, 0.0), (6, 0.0), (7, 0.0), (8, 0.0)],
            );
            rms(&run(&mut fx, &high)[12_000..])
        };
        let centre = {
            let mut fx = with(
                FxKind::Amp,
                &[(0, 0.0), (1, 0.0), (6, 0.0), (7, 0.0), (8, 1.0)],
            );
            rms(&run(&mut fx, &high)[12_000..])
        };
        assert!(edge < centre * 0.7, "edge {edge}, centre {centre}");

        let low = sine(110.0, 0.4, 0.05);
        let mic = |cab: f32, distance: f32| {
            let mut fx = with(FxKind::Amp, &[(1, 0.0), (7, cab), (9, distance)]);
            rms(&run(&mut fx, &low)[12_000..])
        };
        assert!(mic(0.0, 100.0) < mic(0.0, 0.0) * 0.8);
        assert_eq!(mic(3.0, 100.0), mic(3.0, 0.0));
    }

    #[test]
    fn the_amp_designer_reports_its_oversampling_delay_and_reset_silences_it() {
        // The up and down half-band pair delays the sound by about 14.5 samples; the amp
        // reports it rounded up (see AMP_LATENCY).
        let mut up = Halfband::default();
        let mut down = Halfband::default();
        let mut pair = Vec::new();
        for i in 0..120 {
            let x = if i == 50 { 1.0 } else { 0.0 };
            let u0 = up.tick(x) * 2.0;
            let u1 = up.tick(0.0) * 2.0;
            let _ = down.tick(u0);
            pair.push(down.tick(u1));
        }
        let centre = pair
            .iter()
            .enumerate()
            .map(|(i, v)| (i as f32) * v.abs())
            .sum::<f32>()
            / pair.iter().map(|v| v.abs()).sum::<f32>();
        let measured = centre - 50.0;
        assert!((measured - 14.5).abs() < 0.2, "delay {measured}");
        let reported = FxKind::Amp.latency_samples(SR);
        assert_eq!(reported, 15);
        assert!(reported as f32 >= measured && (reported as f32) - measured < 1.0);

        let mut fx = with(FxKind::Amp, &[(0, 3.0), (1, 30.0)]);
        assert_eq!(fx.latency_samples(), 15);
        run(&mut fx, &sine(200.0, 0.2, 0.5));
        fx.reset();
        assert_eq!(fx.process(0.0, 0.0), (0.0, 0.0));
        // A bypassed amp passes the sound straight through, so it adds no delay.
        let bypassed = Fx::new(FxKind::Amp, FxKind::Amp.defaults(), true, SR);
        assert_eq!(bypassed.latency_samples(), 0);
    }

    #[test]
    fn delay_compensation_lines_delay_exactly() {
        let mut pdc = Pdc::new(10, 25);
        assert_eq!(pdc.lengths(), (10, 25));
        assert!(!pdc.is_empty() && Pdc::new(0, 0).is_empty());
        let mut a = Vec::new();
        let mut b = Vec::new();
        for i in 0..80 {
            let x = if i == 3 { 1.0 } else { 0.0 };
            a.push(pdc.delay_before(x, -x).0);
            b.push(pdc.delay_after(x, -x).1);
        }
        assert_eq!(a.iter().position(|v| *v == 1.0), Some(13));
        assert_eq!(b.iter().position(|v| *v == -1.0), Some(28));
        let mut none = Pdc::new(0, 0);
        assert_eq!(none.delay_before(0.5, 0.25), (0.5, 0.25));
        assert_eq!(Pdc::new(usize::MAX, 0).lengths().0, 192_000);
    }

    #[test]
    fn pitch_correction_processes_without_allocating() {
        let mut params = FxKind::PitchCorrection.defaults();
        params[0] = 1.0; // C
        params[1] = 1.0; // Major
        params[2] = 10.0; // 10 ms response
        let mut fx = Fx::new(FxKind::PitchCorrection, params, false, 48_000.0);
        assert_no_alloc::assert_no_alloc(|| {
            for i in 0..2048 {
                let s = (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5;
                let (l, r) = fx.process(s, s);
                assert!(l.is_finite() && r.is_finite());
            }
        });
    }

    #[test]
    fn plumbline_insert_does_not_allocate() {
        let kind = FxKind::Plumbline;
        let mut fx = Fx::new(kind, kind.defaults(), false, SR);
        assert_eq!(fx.latency_samples(), crate::plumbline::latency_for(SR));

        assert_no_alloc::assert_no_alloc(|| {
            fx.set_param(3, 0.0);
            let mut peak = 0.0f32;
            for i in 0..8192 {
                let s = (i as f32 * 427.0 * TAU / SR).sin() * 0.5;
                let (l, r) = fx.process(s, s);
                assert!(l.is_finite() && r.is_finite());
                peak = peak.max(l.abs());
            }
            assert!(peak > 0.1);
            fx.reset();
        });
    }
}
