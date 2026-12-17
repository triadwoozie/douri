//! The third-party plug-ins of the session (Logic: Audio Units): the list of what is installed,
//! and the ones a channel strip uses.
//!
//! `prowave-plugin-host` does the hosting. This module keeps what the app needs around it:
//!
//! - The **catalog**: installed CLAP, VST3, Audio Unit, LV2 and LADSPA plug-ins, for the Audio FX
//!   picker and the Plug-in Manager. Listing a file can run its code, so each file is scanned
//!   in a child process (`prowave --scan-plugin`): a plug-in that crashes or hangs there costs
//!   one file, not the session. The result is kept in the configuration folder and a file is
//!   scanned again only when it changes. Every start reads that cache at once, so the menus
//!   list the last run's plug-ins before the scan has looked at anything, then the scan adds
//!   the new files, redoes the changed ones and drops the removed ones.
//! - A plug-in runs in a **process of its own** (`prowave --plugin-host`, served by the host
//!   crate): one that crashes while playing leaves its slot passing the sound, and [`again`]
//!   starts it afresh with the state put aside a few seconds before.
//! - The **rack**: the plug-ins in use. An `Insert` holds a number; the rack holds the loaded
//!   plug-in behind it. A plug-in is loaded the first time the engine needs it (the engine
//!   knows the sample rate) and stays loaded while the app runs, so Undo can bring a removed
//!   plug-in back with its settings.
//! - **Plug-in Manager hiding/filtering**: adapted from `bramble-apps/echoes-pro-studio`
//!   (`crates/lg-host/src/scan.rs`, GPL-3.0, Bramble Office). Hidden plug-ins are persisted to
//!   `plugin-manager.txt` and excluded from the picker menus while remaining visible in the
//!   Plug-in Manager.
use prowave_engine::{BlockEffect, Fx, PluginInstrument, PLUGIN_BLOCK};
use prowave_plugin_host as host;
pub use prowave_plugin_host::{Format, Instance, PluginCategory, PluginInfo};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// The command-line flag of the scanning child process: `--scan-plugin <format> <path>`.
pub const SCAN_ARG: &str = "--scan-plugin";
/// The longest one file may take to list its plug-ins.
#[cfg(not(test))]
const SCAN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// One plug-in a channel strip uses (or used: see the module comment).
struct Slot {
    info: PluginInfo,
    /// The name the Mixer shows, kept for the life of the app (an `Insert` gives its name as
    /// `&'static str`, like the built-in effects).
    name: &'static str,
    instance: Option<Instance>,
    /// The sample rate `instance` was loaded at.
    rate: f32,
    /// The state from a project file, until the plug-in is loaded (and for good if it is not
    /// installed here, so saving the project keeps it).
    saved: Option<Vec<u8>>,
    /// Why the plug-in could not be loaded.
    error: Option<String>,
    /// The catalog generation (see [`Rack::generation`]) at which a missing plug-in was last
    /// found installed and tried: it is not tried again until the catalog changes.
    checked: Option<u64>,
}

/// How far the scan of the installed plug-ins is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Scan {
    #[default]
    NotStarted,
    /// Files done, files in all.
    Running(usize, usize),
    Done,
}

#[derive(Default)]
struct Rack {
    slots: Vec<Slot>,
    /// The installed plug-ins the menus list, sorted (see [`Rack::rebuild`]).
    catalog: Vec<PluginInfo>,
    /// The plug-in files the catalog is built from: the cache's, then each one as it is scanned.
    files: Vec<Scanned>,
    /// The Audio Units of the system's own list, as the last scan found them.
    audio_units: Vec<PluginInfo>,
    /// Counts the changes to `catalog`: a missing plug-in is looked for again after one.
    generation: u64,
    /// Counts the slots that became loadable again: the engine rebuilds the chains that use
    /// them (see [`revision`]).
    revision: u64,
    scan: Scan,
    /// Asks for a new picture when the catalog changes, since the scan runs on another thread.
    repaint: Option<egui::Context>,
}

impl Rack {
    /// Puts the catalog together again from the Audio Units and the files, and when it changed,
    /// counts the change and asks for a new picture.
    fn rebuild(&mut self) {
        let mut catalog = self.audio_units.clone();
        catalog.extend(self.files.iter().flat_map(|f| f.plugins.iter().cloned()));
        sort(&mut catalog);
        if catalog != self.catalog {
            self.catalog = catalog;
            self.generation += 1;
            self.wake();
        }
    }

    fn wake(&self) {
        if let Some(ctx) = &self.repaint {
            ctx.request_repaint();
        }
    }

    /// Whether `slot` is in use but not installed here. Only once the scan has finished: while it
    /// still looks, a plug-in that is about to be found is not shown as missing.
    fn is_missing(&self, slot: &Slot) -> bool {
        self.scan == Scan::Done
            && slot.error.is_some()
            && installed_in(&self.catalog, &slot.info).is_none()
    }

    /// Finds again the missing plug-ins that are installed now: such a slot takes the installed
    /// entry and is loaded afresh by the engine, with the state the project gave it. A plug-in
    /// that was found but would not load is not tried again until the catalog changes, so that
    /// a broken one is not loaded at every frame.
    fn retry(&mut self) {
        let generation = self.generation;
        let mut resolved = false;
        for slot in &mut self.slots {
            if slot.instance.is_some() || slot.error.is_none() || slot.checked == Some(generation) {
                continue;
            }
            let Some(found) = installed_in(&self.catalog, &slot.info) else {
                continue;
            };
            slot.checked = Some(generation);
            slot.info = found;
            slot.error = None;
            resolved = true;
        }
        if resolved {
            self.revision += 1;
            self.wake();
        }
    }
}

fn rack() -> MutexGuard<'static, Rack> {
    static RACK: OnceLock<Mutex<Rack>> = OnceLock::new();
    RACK.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The installed plug-in that `info` names: the catalog's entry with the same format and id,
/// else (for a file) the file itself when it is still at its path. An Audio Unit
/// is only found in the catalog: the system finds it, not a path.
fn installed_in(catalog: &[PluginInfo], info: &PluginInfo) -> Option<PluginInfo> {
    find_in(catalog, info.format, &info.id)
        .cloned()
        .or_else(|| {
            (info.format != Format::AudioUnit && info.path.exists()).then(|| {
                let mut info = info.clone();
                info.format = format_for_id(info.format, &info.id);
                info
            })
        })
}

/// The catalog entry for `id`, by format and id, else by id alone. The id namespaces do not
/// overlap (a VST3 class id is 16 bytes in hex, an LV2 id is a URI, a CLAP id a reverse-domain
/// name), so an id found under another format is that plug-in with a mislabelled format —
/// as a damaged plug-in cache or a project saved from one can produce — and the catalog's
/// entry, with the right format and path, is the repair.
fn find_in<'a>(catalog: &'a [PluginInfo], format: Format, id: &str) -> Option<&'a PluginInfo> {
    catalog
        .iter()
        .find(|c| c.format == format && c.id == id)
        .or_else(|| catalog.iter().find(|c| c.id == id))
}

/// Whether `id` can name a plug-in of `format`. A VST3 class id is exactly 32 hex digits and
/// an LV2 id is a URI (it carries a scheme); CLAP and Audio Unit ids are left unchecked.
fn id_belongs_to(format: Format, id: &str) -> bool {
    match format {
        Format::Vst3 => id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
        Format::Lv2 => {
            id.contains(':')
                && !id_belongs_to(Format::Vst3, id)
                && !id_belongs_to(Format::Ladspa, id)
        }
        // A LADSPA id is `<unique id>:<label>`.
        Format::Ladspa => id.split_once(':').is_some_and(|(number, label)| {
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) && !label.is_empty()
        }),
        Format::Clap | Format::AudioUnit => true,
    }
}

/// `format` repaired from the shape of `id` when it cannot name a plug-in of that format: a
/// 32-digit hex id is a VST3 class id and a URI is an LV2 id. Anything else keeps `format`.
pub(crate) fn format_for_id(format: Format, id: &str) -> Format {
    if id_belongs_to(format, id) {
        return format;
    }
    if id_belongs_to(Format::Vst3, id) {
        Format::Vst3
    } else if id_belongs_to(Format::Lv2, id) {
        Format::Lv2
    } else {
        format
    }
}

/// A hosted plug-in as the engine's effect: the engine's trait on the host's processor.
pub(crate) struct Hosted(pub(crate) host::Processor, pub(crate) bool);

impl BlockEffect for Hosted {
    fn set_param(&mut self, index: usize, norm: f32) {
        self.0.set_param_norm(index, norm);
    }

    fn process(&mut self, in_l: &[f32], in_r: &[f32], out_l: &mut [f32], out_r: &mut [f32]) {
        // The plug-in works in place.
        out_l.copy_from_slice(in_l);
        out_r.copy_from_slice(in_r);
        self.0.process(out_l, out_r);
    }

    fn set_position(&mut self, pos: &prowave_engine::HostPosition) {
        self.0.set_position(&host::SongPosition {
            playing: pos.playing,
            recording: pos.recording,
            beat: pos.beat,
            seconds: pos.seconds,
            tempo: pos.tempo,
            sig_num: pos.sig_num,
            sig_den: pos.sig_den,
            bar_start: pos.bar_start,
            bar_number: pos.bar_number,
            cycle: pos.cycle,
        });
    }

    fn latency_samples(&self) -> usize {
        self.0.latency_samples()
    }

    fn reset(&mut self) {
        self.0.reset();
    }

    /// Hosted inserts keep their own settings. Legacy LADSPA inserts store them in the project.
    fn takes_settings(&self) -> bool {
        self.1
    }

    fn boxed_clone(&self) -> Option<Box<dyn BlockEffect>> {
        Some(Box::new(Hosted(self.0.clone(), self.1)))
    }

    fn set_offline(&mut self, offline: bool) {
        self.0.set_offline(offline);
    }
}

/// Puts `info` in the rack, with the state a project file had for it, and returns its number
/// for an `Insert`. The plug-in is loaded when the engine first plays it.
pub fn add(info: &PluginInfo, saved: Option<Vec<u8>>) -> u32 {
    let mut rack = rack();
    rack.slots.push(Slot {
        info: info.clone(),
        name: Box::leak(info.name.clone().into_boxed_str()),
        instance: None,
        rate: 0.0,
        saved,
        error: None,
        checked: None,
    });
    rack.slots.len() as u32
}

fn with_slot<T>(plugin: u32, f: impl FnOnce(&mut Slot) -> T) -> Option<T> {
    let index = (plugin as usize).checked_sub(1)?;
    rack().slots.get_mut(index).map(f)
}

/// The name of plug-in `plugin` ("Plug-in" for a number the rack does not have).
pub fn name(plugin: u32) -> &'static str {
    with_slot(plugin, |slot| slot.name).unwrap_or("Plug-in")
}

pub fn info(plugin: u32) -> Option<PluginInfo> {
    with_slot(plugin, |slot| slot.info.clone())
}

/// The loaded plug-in, for its window (none until the engine played it, or if it failed).
pub fn instance(plugin: u32) -> Option<Instance> {
    with_slot(plugin, |slot| slot.instance.clone()).flatten()
}

/// Why plug-in `plugin` could not be loaded, if it could not.
pub fn error(plugin: u32) -> Option<String> {
    with_slot(plugin, |slot| slot.error.clone()).flatten()
}

/// The plug-in's state for a project file: from the plug-in when it is loaded, else what the
/// project file it came from had.
pub fn state(plugin: u32) -> Option<Vec<u8>> {
    // A plug-in that crashed has no answer: what was last put aside stands in.
    let (instance, saved) = with_slot(plugin, |slot| (slot.instance.clone(), slot.saved.clone()))?;
    instance.and_then(|i| i.save_state()).or(saved)
}

/// The delay plug-in `plugin` puts on the sound, in samples: its own and the block the engine
/// feeds it in (the block counts before the plug-in is loaded, and when it cannot be).
pub fn latency_samples(plugin: u32) -> usize {
    let own = with_slot(plugin, |slot| {
        slot.instance.as_ref().map_or(0, |i| i.latency_samples())
    })
    .unwrap_or(0);
    PLUGIN_BLOCK + own
}

/// Plug-in `plugin` as an effect the engine can run at `sample_rate`, loading it the first time
/// (and again, keeping its settings, when the sample rate changed). A plug-in that cannot be
/// loaded gives an effect that passes the sound through.
pub fn fx(plugin: u32, bypass: bool, sample_rate: f32) -> Fx {
    let loaded = with_slot(plugin, |slot| {
        if slot.instance.is_none() || slot.rate != sample_rate {
            let state = match &slot.instance {
                Some(old) => old.save_state().or_else(|| slot.saved.clone()),
                None => slot.saved.clone(),
            };
            match load(&slot.info, sample_rate) {
                Ok(instance) => {
                    if let Some(state) = &state {
                        instance.load_state(state);
                    }
                    slot.instance = Some(instance);
                    slot.error = None;
                }
                Err(error) => {
                    tracing::warn!(plugin = %slot.info.name, %error, "plug-in not loaded");
                    slot.instance = None;
                    slot.saved = state;
                    slot.error = Some(error.to_string());
                }
            }
            slot.rate = sample_rate;
        }
        slot.instance.as_ref().map(Instance::processor)
    })
    .flatten();
    let mut fx = Fx::new(
        prowave_engine::FxKind::Plugin,
        [0.0; prowave_engine::MAX_FX_PARAMS],
        bypass,
        sample_rate,
    );
    if let Some(processor) = loaded {
        fx.set_plugin(Box::new(Hosted(processor, false)));
    }
    fx
}

/// A hosted instrument plug-in as the engine's track player.
struct HostedInstrument {
    processor: host::Processor,
    clap: bool,
    members: [Option<u8>; 16],
    out_l: [f32; PLUGIN_BLOCK],
    out_r: [f32; PLUGIN_BLOCK],
    pos: usize,
    midi_queue: [prowave_plugin_host::MidiEvent; 128],
    midi_count: usize,
}

impl HostedInstrument {
    fn enqueue(&mut self, event: host::MidiEvent) {
        if let Some(slot) = self.midi_queue.get_mut(self.midi_count) {
            *slot = event;
            self.midi_count += 1;
        }
    }
}

impl PluginInstrument for HostedInstrument {
    fn note_on(&mut self, pitch: u8, vel: u8) {
        if self.midi_count < 128 {
            self.midi_queue[self.midi_count] = prowave_plugin_host::MidiEvent::NoteOn {
                time: 0,
                channel: 0,
                note: pitch,
                velocity: vel,
            };
            self.midi_count += 1;
        }
    }

    fn note_off(&mut self, pitch: u8) {
        if self.midi_count < 128 {
            self.midi_queue[self.midi_count] = prowave_plugin_host::MidiEvent::NoteOff {
                time: 0,
                channel: 0,
                note: pitch,
                velocity: 0,
            };
            self.midi_count += 1;
        }
    }

    fn supports_note_expression(&self) -> bool {
        self.clap
    }

    fn expression_note(&mut self, on: bool, channel: u8, pitch: u8, velocity: u8) {
        let Some(member) = self.members.get_mut(usize::from(channel)) else {
            return;
        };
        if on {
            if self.midi_count < self.midi_queue.len() - 16 {
                *member = Some(pitch);
                self.enqueue(host::MidiEvent::NoteOn {
                    time: 0,
                    channel,
                    note: pitch,
                    velocity,
                });
            }
        } else if member.take() == Some(pitch) {
            self.enqueue(host::MidiEvent::NoteOff {
                time: 0,
                channel,
                note: pitch,
                velocity: 0,
            });
        }
    }

    fn note_expression(&mut self, channel: u8, pitch: u8, values: [Option<i16>; 3]) {
        use host::NoteExpressionKind::*;
        if self.members.get(usize::from(channel)) != Some(&Some(pitch)) {
            return;
        }
        for (kind, value) in [Tuning, Brightness, Pressure].into_iter().zip(values) {
            if let Some(value) = value.filter(|_| self.midi_count < self.midi_queue.len() - 16) {
                self.enqueue(host::MidiEvent::NoteExpression {
                    time: 0,
                    channel,
                    note: pitch,
                    kind,
                    value,
                });
            }
        }
    }

    fn control(&mut self, number: u8, value: u16) {
        if self.midi_count < 128 {
            let ev = if number == prowave_engine::PITCH_BEND_CONTROL {
                prowave_plugin_host::MidiEvent::PitchBend {
                    time: 0,
                    channel: 0,
                    value,
                }
            } else {
                prowave_plugin_host::MidiEvent::ControlChange {
                    time: 0,
                    channel: 0,
                    controller: number,
                    value: (value.min(127)) as u8,
                }
            };
            self.midi_queue[self.midi_count] = ev;
            self.midi_count += 1;
        }
    }

    fn all_notes_off(&mut self) {
        for channel in 1..self.members.len() {
            if let Some(note) = self.members[channel] {
                self.expression_note(false, channel as u8, note, 0);
            }
        }
        if self.midi_count < 128 {
            self.midi_queue[self.midi_count] = prowave_plugin_host::MidiEvent::ControlChange {
                time: 0,
                channel: 0,
                controller: 123,
                value: 0,
            };
            self.midi_count += 1;
        }
    }

    fn render(&mut self) -> (f32, f32) {
        if self.pos >= PLUGIN_BLOCK {
            self.out_l.fill(0.0);
            self.out_r.fill(0.0);
            self.processor.process_events(
                &mut self.out_l,
                &mut self.out_r,
                &self.midi_queue[..self.midi_count],
            );
            self.midi_count = 0;
            self.members.fill(None);
            self.pos = 0;
        }
        let frame = (self.out_l[self.pos], self.out_r[self.pos]);
        self.pos += 1;
        frame
    }

    fn set_param(&mut self, index: usize, norm: f32) {
        self.processor.set_param_norm(index, norm);
    }

    fn reset(&mut self) {
        self.processor.reset();
        self.out_l.fill(0.0);
        self.out_r.fill(0.0);
        self.pos = PLUGIN_BLOCK;
        self.midi_count = 0;
    }

    fn boxed_clone(&self) -> Option<Box<dyn PluginInstrument>> {
        Some(Box::new(HostedInstrument {
            processor: self.processor.clone(),
            clap: self.clap,
            members: [None; 16],
            out_l: [0.0; PLUGIN_BLOCK],
            out_r: [0.0; PLUGIN_BLOCK],
            pos: PLUGIN_BLOCK,
            midi_queue: [prowave_plugin_host::MidiEvent::NoteOff {
                time: 0,
                channel: 0,
                note: 0,
                velocity: 0,
            }; 128],
            midi_count: 0,
        }))
    }
}

/// Plug-in `plugin` as an instrument player the engine can run at `sample_rate`.
pub fn instrument_player(plugin: u32, sample_rate: f32) -> Option<Box<dyn PluginInstrument>> {
    let (processor, clap) = with_slot(plugin, |slot| {
        if slot.instance.is_none() || slot.rate != sample_rate {
            let state = match &slot.instance {
                Some(old) => old.save_state(),
                None => slot.saved.clone(),
            };
            match load(&slot.info, sample_rate) {
                Ok(instance) => {
                    if let Some(state) = &state {
                        instance.load_state(state);
                    }
                    slot.instance = Some(instance);
                    slot.error = None;
                }
                Err(error) => {
                    tracing::warn!(plugin = %slot.info.name, %error, "plug-in instrument not loaded");
                    slot.instance = None;
                    slot.saved = state;
                    slot.error = Some(error.to_string());
                }
            }
            slot.rate = sample_rate;
        }
        slot.instance.as_ref().map(|instance| (instance.processor(), slot.info.format == Format::Clap))
    })
    .flatten()?;

    Some(Box::new(HostedInstrument {
        processor,
        clap,
        members: [None; 16],
        out_l: [0.0; PLUGIN_BLOCK],
        out_r: [0.0; PLUGIN_BLOCK],
        pos: PLUGIN_BLOCK,
        midi_queue: [prowave_plugin_host::MidiEvent::NoteOff {
            time: 0,
            channel: 0,
            note: 0,
            velocity: 0,
        }; 128],
        midi_count: 0,
    }))
}

/// Loads a plug-in in a process of its own, started from this program (`main` hands such a
/// start to the host first thing), so that a plug-in that crashes while playing takes its
/// process with it and not Dōri. Tests have no app program to start: they load in-process.
pub(crate) fn load(info: &PluginInfo, sample_rate: f32) -> Result<Instance, host::Error> {
    let rate = f64::from(sample_rate);
    #[cfg(not(test))]
    {
        let program = std::env::current_exe().map_err(|e| host::Error::Process(e.to_string()))?;
        host::load_sandboxed(info, rate, PLUGIN_BLOCK, &program)
    }
    #[cfg(test)]
    {
        host::load(info, rate, PLUGIN_BLOCK)
    }
}

/// How often a running plug-in's state is put aside, so that one that crashes can be loaded
/// again with nearly the settings it had.
const KEEP_STATE_EVERY: std::time::Duration = std::time::Duration::from_secs(5);
/// How often the missing plug-ins are looked for again (see [`retry_missing`]).
const RETRY_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// Whether `every` has passed since `last` last said yes; a yes starts the wait again.
fn due(last: &Mutex<Option<std::time::Instant>>, every: std::time::Duration) -> bool {
    last.lock().is_ok_and(|mut last| {
        let due = last.is_none_or(|at| at.elapsed() >= every);
        if due {
            *last = Some(std::time::Instant::now());
        }
        due
    })
}

/// Looks again at the plug-ins that were not installed: one that is installed now is loaded by
/// the engine at its next rebuild (see [`revision`]), with the state the project gave it.
pub fn retry_missing() {
    rack().retry();
}

/// Counts the slots that became loadable again. The engine compares it with the last value it
/// built its chains for, and rebuilds the strips that use hosted plug-ins when it changed.
pub fn revision() -> u64 {
    rack().revision
}

/// Whether plug-in `plugin` is in use but not installed here: the scan has finished, it is not
/// in the catalog nor at its file, and it could not be loaded. It keeps its slot and passes the
/// sound through.
pub fn missing(plugin: u32) -> bool {
    let rack = rack();
    (plugin as usize)
        .checked_sub(1)
        .and_then(|index| rack.slots.get(index))
        .is_some_and(|slot| rack.is_missing(slot))
}

/// The frame to ask for a new picture when the catalog changes during the scan. The app gives
/// it once at start.
pub fn set_repaint(ctx: &egui::Context) {
    rack().repaint = Some(ctx.clone());
}

/// Once a frame, on the UI thread: the main-thread work the loaded plug-ins asked for, and now
/// and then a copy of their state.
pub fn idle() {
    static LAST_KEPT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    static LAST_RETRY: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if due(&LAST_RETRY, RETRY_EVERY) {
        retry_missing();
    }
    let instances: Vec<(usize, Instance)> = rack()
        .slots
        .iter()
        .enumerate()
        .filter_map(|(i, slot)| Some((i, slot.instance.clone()?)))
        .collect();
    for (_, instance) in &instances {
        instance.idle();
    }
    if due(&LAST_KEPT, KEEP_STATE_EVERY) {
        // Asked without the rack's lock held: the answer comes from another process.
        for (index, instance) in instances {
            if let Some(state) = instance.save_state() {
                if let Some(slot) = rack().slots.get_mut(index) {
                    slot.saved = Some(state);
                }
            }
        }
    }
}

/// Whether plug-in `plugin`'s process ended on its own: it crashed while it was loaded.
pub fn crashed(plugin: u32) -> bool {
    with_slot(plugin, |slot| {
        slot.instance.as_ref().is_some_and(Instance::crashed)
    })
    .unwrap_or(false)
}

/// A new place in the rack for the plug-in of `plugin`, with the state last put aside for it:
/// the number to put in the `Insert` instead, which makes the engine load it afresh. This is
/// how a plug-in that crashed is started again.
pub fn again(plugin: u32) -> Option<u32> {
    let (info, saved) = with_slot(plugin, |slot| (slot.info.clone(), slot.saved.clone()))?;
    Some(add(&info, saved))
}

/// The number of parameters of plug-in `plugin` (none before it is loaded).
pub fn param_count(plugin: u32) -> usize {
    instance(plugin).map_or(0, |i| i.params().len())
}

/// The name of parameter `index` of plug-in `plugin` ("?" when there is none).
pub fn param_name(plugin: u32, index: usize) -> String {
    instance(plugin)
        .and_then(|i| i.params().get(index).map(|p| p.name.clone()))
        .unwrap_or_else(|| "?".to_string())
}

/// The position (0..=1) of parameter `index` of plug-in `plugin`.
pub fn param(plugin: u32, index: usize) -> f32 {
    instance(plugin).map_or(0.0, |i| i.param(index))
}

/// Moves parameter `index` of plug-in `plugin` to position `norm` (0..=1).
pub fn set_param(plugin: u32, index: usize, norm: f32) {
    if let Some(instance) = instance(plugin) {
        instance.set_param(index, norm);
    }
}

/// The plug-ins in use that are loaded, for the Plug-in Manager: name, format, delay in
/// samples.
pub fn loaded() -> Vec<(String, Format, usize)> {
    rack()
        .slots
        .iter()
        .filter_map(|slot| {
            let instance = slot.instance.as_ref()?;
            Some((
                slot.info.name.clone(),
                slot.info.format,
                PLUGIN_BLOCK + instance.latency_samples(),
            ))
        })
        .collect()
}

/// The installed plug-ins found so far, sorted by vendor and name.
pub fn catalog() -> Vec<PluginInfo> {
    rack().catalog.clone()
}

/// The installed instrument plug-ins found so far, excluding hidden ones.
pub fn catalog_instruments() -> Vec<PluginInfo> {
    let hidden = hidden_set().lock().unwrap_or_else(|e| e.into_inner());
    rack()
        .catalog
        .iter()
        .filter(|info| {
            info.is_instrument() && !hidden.contains(&plugin_key(info.format.name(), &info.name))
        })
        .cloned()
        .collect()
}

/// The installed audio effect plug-ins found so far, excluding hidden ones.
pub fn catalog_effects() -> Vec<PluginInfo> {
    let hidden = hidden_set().lock().unwrap_or_else(|e| e.into_inner());
    rack()
        .catalog
        .iter()
        .filter(|info| {
            !info.is_instrument() && !hidden.contains(&plugin_key(info.format.name(), &info.name))
        })
        .cloned()
        .collect()
}

/// Returns plug-in files that failed to scan in the child worker process.
pub fn failed_scans() -> Vec<FailedPlugin> {
    rack()
        .files
        .iter()
        .filter(|f| f.plugins.is_empty() && f.error.is_some())
        .map(|f| FailedPlugin {
            format: f.format,
            path: f.path.clone(),
            reason: f.error.clone().unwrap_or_default(),
        })
        .collect()
}

/// Clears failure records for failed plug-in files and triggers a rescan.
pub fn retry_failed() {
    {
        let mut rack = rack();
        if matches!(rack.scan, Scan::Running(..)) {
            return;
        }
        rack.files
            .retain(|f| !(f.plugins.is_empty() && f.error.is_some()));
        rack.scan = Scan::NotStarted;
    }
    #[cfg(not(test))]
    if let Some(file) = crate::plugins::quarantine_file() {
        let mut quarantine = crate::plugins::Quarantine::load(&file);
        for path in quarantine.blocked() {
            quarantine.release(&path);
        }
        let _ = quarantine.save(&file);
    }
    start_scan(false, false);
}

pub fn scan_status() -> Scan {
    rack().scan
}

/// The status of a plug-in: "Working", "Incompatible", or "Crashed".
pub fn status_for(info: &PluginInfo) -> &'static str {
    let rack = rack();
    for slot in &rack.slots {
        if slot.info.format == info.format && slot.info.id == info.id {
            if slot.instance.as_ref().is_some_and(Instance::crashed) {
                return "Crashed";
            }
            if let Some(err) = &slot.error {
                let err_lower = err.to_lowercase();
                if err_lower.contains("crash")
                    || err_lower.contains("killed")
                    || err_lower.contains("signal")
                {
                    return "Crashed";
                } else {
                    return "Incompatible";
                }
            }
        }
    }
    "Working"
}

/// The catalog entry of a plug-in a project file names: the same format and id, else the
/// same id under its true format (see [`find_in`]).
pub fn find(format: Format, id: &str) -> Option<PluginInfo> {
    let catalog = rack().catalog.clone();
    find_in(&catalog, format, id).cloned()
}

fn sort(catalog: &mut [PluginInfo]) {
    catalog.sort_by_cached_key(|info| {
        (
            info.vendor.to_lowercase(),
            info.name.to_lowercase(),
            info.format.name(),
        )
    });
}

/// One line of the scan's output and of the cache: tabs and line ends in a name become spaces.
fn field(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

fn plugin_line(info: &PluginInfo) -> String {
    format!(
        "plugin\t{}\t{}\t{}\t{}",
        field(&info.id),
        field(&info.name),
        field(&info.vendor),
        info.category.name(),
    )
}

fn parse_plugin_line(line: &str, format: Format, path: &Path) -> Option<PluginInfo> {
    let mut parts = line.split('\t');
    if parts.next() != Some("plugin") {
        return None;
    }
    let id = parts.next()?.to_string();
    let name = parts.next()?.to_string();
    let vendor = parts.next().unwrap_or_default().to_string();
    let category = parts
        .next()
        .and_then(PluginCategory::from_name)
        .unwrap_or(PluginCategory::Effect);
    Some(PluginInfo {
        format,
        id,
        name,
        vendor,
        path: path.to_path_buf(),
        category,
    })
}

/// The scanning child process: when the arguments are `--scan-plugin <format> <path>`, lists
/// that file's plug-ins on standard output and returns true (the caller then exits).
pub fn run_scan_if_requested(args: &[std::ffi::OsString]) -> bool {
    let Some(at) = args.iter().position(|a| a == SCAN_ARG) else {
        return false;
    };
    let format = args
        .get(at + 1)
        .and_then(|f| Format::from_name(&f.to_string_lossy()));
    if let (Some(format), Some(path)) = (format, args.get(at + 2)) {
        match host::scan_file(format, Path::new(path)) {
            Ok(found) => {
                for info in &found {
                    println!("{}", plugin_line(info));
                }
                println!("done");
            }
            Err(error) => eprintln!("{error}"),
        }
    }
    true
}

/// When `path` was last changed, in seconds (0 when unknown), to tell a new version of a
/// plug-in from the one in the cache. A bundle is a folder: its program is what changes.
fn stamp(path: &Path) -> u64 {
    let of = |p: &Path| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs())
    };
    let inner = path.join("Contents");
    of(path).max(if inner.is_dir() { of(&inner) } else { 0 })
}

fn scan_stamp(format: Format, path: &Path) -> u64 {
    if !matches!(format, Format::Lv2 | Format::Ladspa) {
        return stamp(path);
    }
    use std::hash::{DefaultHasher, Hash, Hasher};
    fn hash_bundle(path: &Path, depth: u8, hash: &mut DefaultHasher) {
        if let Ok(meta) = path.metadata() {
            path.hash(hash);
            meta.modified().ok().hash(hash);
            meta.len().hash(hash);
            if depth > 0 && meta.is_dir() {
                if let Ok(entries) = path.read_dir() {
                    let mut children: Vec<_> = entries.flatten().map(|e| e.path()).collect();
                    children.sort_unstable();
                    for child in children {
                        hash_bundle(&child, depth - 1, hash);
                    }
                }
            }
        }
    }
    let mut hash = DefaultHasher::new();
    hash_bundle(path, if format == Format::Lv2 { 4 } else { 0 }, &mut hash);
    hash.finish()
}

/// One scanned file as the cache keeps it.
#[derive(Clone, Debug, PartialEq)]
struct Scanned {
    format: Format,
    path: PathBuf,
    stamp: u64,
    plugins: Vec<PluginInfo>,
    error: Option<String>,
}

/// A plug-in file that failed to scan in the child worker process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedPlugin {
    pub format: Format,
    pub path: PathBuf,
    pub reason: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct JsonCache {
    version: u32,
    files: Vec<JsonCacheFile>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct JsonCacheFile {
    format: String,
    path: String,
    stamp: u64,
    #[serde(default)]
    error: Option<String>,
    plugins: Vec<JsonCachePlugin>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct JsonCachePlugin {
    id: String,
    name: String,
    vendor: String,
    category: String,
}

fn cache_to_json(files: &[Scanned]) -> String {
    let doc = JsonCache {
        version: 1,
        files: files
            .iter()
            .map(|f| JsonCacheFile {
                format: f.format.name().to_string(),
                path: f.path.to_string_lossy().into_owned(),
                stamp: f.stamp,
                error: f.error.clone(),
                plugins: f
                    .plugins
                    .iter()
                    .map(|p| JsonCachePlugin {
                        id: p.id.clone(),
                        name: p.name.clone(),
                        vendor: p.vendor.clone(),
                        category: p.category.name().to_string(),
                    })
                    .collect(),
            })
            .collect(),
    };
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

fn parse_json_cache(text: &str) -> Option<Vec<Scanned>> {
    let doc: JsonCache = serde_json::from_str(text).ok()?;
    let mut out = Vec::with_capacity(doc.files.len());
    for f in doc.files {
        let Some(format) = Format::from_name(&f.format) else {
            continue;
        };
        let path = PathBuf::from(&f.path);
        // A file with a plug-in whose id cannot belong to its format is damaged: a torn or
        // mislabelled write would keep mislabelling it forever, because an unchanged stamp is
        // never rescanned. Drop the file whole so the scan lists it afresh.
        if f.plugins.iter().any(|p| !id_belongs_to(format, &p.id)) {
            continue;
        }
        let plugins = f
            .plugins
            .into_iter()
            .map(|p| PluginInfo {
                format,
                id: p.id,
                name: p.name,
                vendor: p.vendor,
                path: path.clone(),
                category: PluginCategory::from_name(&p.category).unwrap_or(PluginCategory::Effect),
            })
            .collect();
        out.push(Scanned {
            format,
            path,
            stamp: f.stamp,
            plugins,
            error: f.error,
        });
    }
    Some(out)
}

/// A plug-in file on disk now, with the stamp that tells whether it changed.
#[derive(Clone, Debug, PartialEq)]
struct Found {
    format: Format,
    path: PathBuf,
    stamp: u64,
}

/// What a scan does with the cache and the files on disk: the files to list anew (the new ones,
/// and those whose stamp changed, or all of them for a rescan) and the cached files that are gone.
#[derive(Debug, Default, PartialEq)]
struct Plan {
    scan: Vec<Found>,
    forget: Vec<(Format, PathBuf)>,
}

fn plan(known: &[Scanned], on_disk: &[Found], rescan_all: bool) -> Plan {
    let scan = on_disk
        .iter()
        .filter(|f| {
            rescan_all
                || !known
                    .iter()
                    .any(|k| k.format == f.format && k.path == f.path && k.stamp == f.stamp)
        })
        .cloned()
        .collect();
    let forget = known
        .iter()
        .filter(|k| {
            !on_disk
                .iter()
                .any(|f| f.format == k.format && f.path == k.path)
        })
        .map(|k| (k.format, k.path.clone()))
        .collect();
    Plan { scan, forget }
}

fn cache_text(files: &[Scanned]) -> String {
    let mut out = String::new();
    for file in files {
        out.push_str(&format!(
            "file\t{}\t{}\t{}\n",
            file.format.name(),
            file.stamp,
            field(&file.path.to_string_lossy())
        ));
        for info in &file.plugins {
            out.push_str(&plugin_line(info));
            out.push('\n');
        }
    }
    out
}

fn parse_cache(text: &str) -> Vec<Scanned> {
    let mut files: Vec<Scanned> = Vec::new();
    // A file with a plug-in line that cannot belong to it (or that does not parse) is damaged:
    // a torn or interleaved write can file one format's plug-ins under another's header, and
    // trusting it would keep mislabelling them forever, because an unchanged stamp is never
    // rescanned. Such a file is dropped whole, so the scan lists it afresh.
    let mut damaged: Vec<bool> = Vec::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        if parts.next() == Some("file") {
            let format = parts.next().and_then(Format::from_name);
            let stamp = parts.next().and_then(|s| s.parse().ok());
            if let (Some(format), Some(stamp), Some(path)) = (format, stamp, parts.next()) {
                files.push(Scanned {
                    format,
                    path: PathBuf::from(path),
                    stamp,
                    plugins: Vec::new(),
                    error: None,
                });
                damaged.push(false);
            }
        } else if line.starts_with("plugin\t") {
            if let (Some(file), Some(bad)) = (files.last_mut(), damaged.last_mut()) {
                match parse_plugin_line(line, file.format, &file.path) {
                    Some(info) if id_belongs_to(file.format, &info.id) => file.plugins.push(info),
                    _ => *bad = true,
                }
            }
        }
    }
    files
        .into_iter()
        .zip(damaged)
        .filter(|(_, bad)| !bad)
        .map(|(file, _)| file)
        .collect()
}

/// Writes the cache so a reader (or a second Dōri that is scanning too) only ever sees the old
/// file or the new one whole: the text goes to a sibling temporary file, then is renamed over
/// `file`. Writing in place leaves a torn, interleaved cache behind when two instances write
/// at once — plug-ins filed under another file's header, which then load through the wrong
/// format's loader.
fn write_cache(file: &Path, text: &str) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = file.with_extension(format!("tmp-{}", std::process::id()));
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, file);
    }
}

#[cfg(not(test))]
fn cache_file() -> Option<PathBuf> {
    Some(crate::recent_files::config_dir()?.join("plugin-cache.json"))
}

#[cfg(not(test))]
fn legacy_cache_file() -> Option<PathBuf> {
    Some(crate::recent_files::config_dir()?.join("plugins.txt"))
}

/// The file remembering custom scan directories.
pub fn custom_paths_file() -> Option<PathBuf> {
    Some(crate::recent_files::config_dir()?.join("plugin-paths.txt"))
}

/// The custom scan directories configured by the user.
pub fn custom_paths() -> Vec<PathBuf> {
    custom_paths_file()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .map(|text| {
            text.lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Saves the list of custom scan directories.
pub fn save_custom_paths(paths: &[PathBuf]) {
    if let Some(file) = custom_paths_file() {
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let content = paths
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(file, content);
    }
}

/// Stable key for a plug-in entry in the Plug-in Manager (`Format:Name`).
fn plugin_key(format_name: &str, name: &str) -> String {
    format!("{format_name}:{name}")
}

/// The file remembering plug-ins hidden from the picker menus (adapted from
/// `bramble-apps/echoes-pro-studio`, `crates/lg-host/src/scan.rs`).
#[cfg(not(test))]
fn hidden_plugins_file() -> Option<PathBuf> {
    Some(crate::recent_files::config_dir()?.join("plugin-manager.txt"))
}

#[cfg(test)]
fn hidden_plugins_file() -> Option<PathBuf> {
    None
}

fn hidden_set() -> &'static Mutex<std::collections::HashSet<String>> {
    static HIDDEN: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    HIDDEN.get_or_init(|| {
        let set = hidden_plugins_file()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .map(|text| {
                text.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty() && !l.starts_with('#'))
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        Mutex::new(set)
    })
}

/// Whether `format_name` / `name` is currently hidden from the plug-in picker menus.
pub fn is_hidden(format_name: &str, name: &str) -> bool {
    hidden_set()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&plugin_key(format_name, name))
}

/// Hides or unhides a plug-in from the picker menus and persists the choice.
pub fn set_hidden(format_name: &str, name: &str, hide: bool) {
    let key = plugin_key(format_name, name);
    let mut guard = hidden_set().lock().unwrap_or_else(|e| e.into_inner());
    let changed = if hide {
        guard.insert(key)
    } else {
        guard.remove(&key)
    };
    if changed {
        if let Some(file) = hidden_plugins_file() {
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let mut lines: Vec<&str> = guard.iter().map(String::as_str).collect();
            lines.sort_unstable();
            let _ = std::fs::write(file, lines.join("\n"));
        }
    }
}

/// The cache of the last scan, as far as it reads. Tests never touch the configuration folder.
#[cfg(not(test))]
fn read_cache() -> Vec<Scanned> {
    if let Some(json) = cache_file()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| parse_json_cache(&text))
    {
        return json;
    }
    legacy_cache_file()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .map(|text| parse_cache(&text))
        .unwrap_or_default()
}

#[cfg(test)]
fn read_cache() -> Vec<Scanned> {
    Vec::new()
}

/// The plug-in files on disk now, with their stamps. Audio Units are not files.
#[cfg(not(test))]
fn on_disk_files() -> Vec<Found> {
    let mut files = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for format in Format::FILE_FORMATS {
        for path in host::installed(format) {
            if seen.insert((format, path.clone())) {
                files.push(Found {
                    format,
                    stamp: scan_stamp(format, &path),
                    path,
                });
            }
        }
    }

    for custom_dir in custom_paths() {
        for format in Format::FILE_FORMATS {
            for path in host::installed_in(&custom_dir, format) {
                if seen.insert((format, path.clone())) {
                    files.push(Found {
                        format,
                        stamp: scan_stamp(format, &path),
                        path,
                    });
                }
            }
        }
    }

    files
}

/// Lists one file's plug-ins in a child process. A crash, a refusal or a file that takes
/// longer than [`SCAN_TIMEOUT`] returns an error description.
#[cfg(not(test))]
fn scan_in_child(format: Format, path: &Path) -> Result<Vec<PluginInfo>, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let Ok(exe) = std::env::current_exe() else {
        return Err("Failed to locate scanner executable".to_string());
    };
    let child = Command::new(exe)
        .arg(SCAN_ARG)
        .arg(format.name())
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        return Err("Failed to spawn scanner worker".to_string());
    };
    // The output is read on its own thread so a chatty plug-in cannot fill the pipe and stall.
    let reader = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = out.read_to_string(&mut text);
            text
        })
    });
    let err_reader = child.stderr.take().map(|mut err| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = err.read_to_string(&mut text);
            text
        })
    });
    let started = std::time::Instant::now();
    let mut timed_out = false;
    let mut exit_status = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_status = Some(status);
                break;
            }
            Ok(None) if started.elapsed() < SCAN_TIMEOUT => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            _ => {
                tracing::warn!(file = %path.display(), "plug-in scan timed out");
                timed_out = true;
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let text = reader.and_then(|r| r.join().ok()).unwrap_or_default();
    let err_text = err_reader.and_then(|r| r.join().ok()).unwrap_or_default();
    if timed_out {
        return Err("Timed out while scanning".to_string());
    }
    // Without the last line the child did not finish: what it listed is not trusted.
    if !text.lines().any(|line| line == "done") {
        tracing::warn!(file = %path.display(), "plug-in scan failed");
        let trimmed = err_text.trim();
        let reason = if !trimmed.is_empty() {
            trimmed.lines().next().unwrap_or("Scan failed").to_string()
        } else if let Some(status) = exit_status.filter(|s| !s.success()) {
            format!("Worker exited with {status}")
        } else {
            "Worker crashed or failed to load".to_string()
        };
        return Err(reason);
    }
    Ok(text
        .lines()
        .filter_map(|line| parse_plugin_line(line, format, path))
        .filter(|info| id_belongs_to(format, &info.id))
        .collect())
}

/// Starts the scan of the installed plug-ins on a background thread, unless one runs or (without
/// `again`) one has finished. Without `again` the cache of the last run is read here first, so
/// the menus list its plug-ins at once. With `again`, every file is scanned anew (the Plug-in
/// Manager's Rescan), and the catalog stays as it is until each file is done.
pub fn scan(again: bool) {
    start_scan(again, !again);
}

fn start_scan(again: bool, read_disk_cache: bool) {
    {
        let mut rack = rack();
        match rack.scan {
            Scan::Running(..) => return,
            Scan::Done if !again => return,
            _ => rack.scan = Scan::Running(0, 0),
        }
    }
    if read_disk_cache {
        // The cache is small, so reading it here is quick. A file that is gone is left out now.
        let cached: Vec<Scanned> = read_cache()
            .into_iter()
            .filter(|f| f.format.available() && f.path.exists())
            .collect();
        let mut rack = rack();
        rack.files = cached;
        rack.rebuild();
    }
    // Tests have no app program to run as the scanning child; they see an empty catalog.
    #[cfg(test)]
    {
        rack().scan = Scan::Done;
    }
    #[cfg(not(test))]
    std::thread::spawn(move || run_scan(again));
}

/// The scan on its thread: the plug-in files on disk that are new or changed since the cache was
/// written are listed in child processes, and the catalog follows as each one is done. The
/// cache is written at the end, without the files that are gone.
#[cfg(not(test))]
fn run_scan(again: bool) {
    let found = on_disk_files();
    let known = rack().files.clone();
    let plan = plan(&known, &found, again);
    // Audio Units come from the system's own list: no plug-in code runs.
    let audio_units = host::scan_audio_units();
    {
        let mut rack = rack();
        rack.audio_units = audio_units;
        rack.files
            .retain(|f| !plan.forget.contains(&(f.format, f.path.clone())));
        rack.rebuild();
    }
    let total = plan.scan.len();
    let quarantine_file = crate::plugins::quarantine_file();
    let prior_quarantine = quarantine_file
        .as_deref()
        .map(crate::plugins::Quarantine::load)
        .unwrap_or_default();
    let mut quarantine = prior_quarantine.clone();
    for (done, file) in plan.scan.into_iter().enumerate() {
        // Listed outside the rack's lock: a child process can take a while.
        let ladspa = file.format == Format::Ladspa;
        let result = if ladspa && quarantine.is_blocked(&file.path) {
            Err("Quarantined after three failed scans".to_string())
        } else {
            let result = scan_in_child(file.format, &file.path);
            if ladspa {
                if result.is_ok() {
                    quarantine.record_success(&file.path);
                } else {
                    quarantine.record_failure(&file.path);
                }
            }
            result
        };
        let (plugins, error) = match result {
            Ok(list) => (list, None),
            Err(reason) => (Vec::new(), Some(reason)),
        };
        let entry = Scanned {
            format: file.format,
            path: file.path,
            stamp: file.stamp,
            plugins,
            error,
        };
        let mut rack = rack();
        match rack
            .files
            .iter()
            .position(|f| f.format == entry.format && f.path == entry.path)
        {
            Some(at) => rack.files[at] = entry,
            None => rack.files.push(entry),
        }
        rack.rebuild();
        rack.scan = Scan::Running(done + 1, total);
    }
    if let Some(path) = quarantine_file
        .as_deref()
        .filter(|_| quarantine != prior_quarantine)
    {
        if let Err(error) = quarantine.save(path) {
            tracing::warn!(path = %path.display(), %error, "cannot save plug-in quarantine");
        }
    }
    crate::plugins::invalidate_descriptions();
    let files = rack().files.clone();
    if let Some(file) = cache_file() {
        write_cache(&file, &cache_to_json(&files));
    }
    let mut rack = rack();
    rack.scan = Scan::Done;
    // A plug-in that was missing may be installed now, and the menus show the final list.
    rack.retry();
    rack.wake();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str) -> PluginInfo {
        PluginInfo {
            format: Format::Clap,
            id: format!("org.test.{name}"),
            name: name.to_string(),
            vendor: "Test\tVendor".to_string(),
            path: PathBuf::from("/plug-ins/test.clap"),
            category: PluginCategory::Effect,
        }
    }

    #[test]
    fn lv2_and_ladspa_share_the_persistent_scan_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("Test.lv2");
        std::fs::create_dir(&bundle).unwrap();
        let ttl = bundle.join("effect.ttl");
        let lib = tmp.path().join("ladspa.so");
        std::fs::write(&ttl, "old").unwrap();
        std::fs::write(&lib, "ladspa").unwrap();
        let cached: Vec<_> = [
            (Format::Lv2, bundle.clone(), "urn:fixture:effect"),
            (Format::Ladspa, lib, "1234567:gain"),
        ]
        .into_iter()
        .map(|(format, path, id)| Scanned {
            format,
            stamp: scan_stamp(format, &path),
            plugins: vec![PluginInfo {
                format,
                path: path.clone(),
                id: id.into(),
                ..info("Gain")
            }],
            path,
            error: None,
        })
        .collect();
        let read = parse_json_cache(&cache_to_json(&cached)).unwrap();
        assert_eq!(read, cached);
        std::fs::write(&ttl, "replacement metadata").unwrap();
        let on_disk: Vec<_> = read
            .iter()
            .map(|file| Found {
                format: file.format,
                path: file.path.clone(),
                stamp: scan_stamp(file.format, &file.path),
            })
            .collect();
        let changes = plan(&read, &on_disk, false);
        assert_eq!(changes.scan, vec![on_disk[0].clone()]);
        assert!(changes.forget.is_empty());
    }

    #[test]
    fn the_cache_reads_back_what_it_wrote() {
        let files = vec![
            Scanned {
                format: Format::Clap,
                path: PathBuf::from("/plug-ins/test.clap"),
                stamp: 42,
                plugins: vec![info("One"), info("Two")],
                error: None,
            },
            Scanned {
                format: Format::Vst3,
                path: PathBuf::from("/plug-ins/broken.vst3"),
                stamp: 7,
                plugins: Vec::new(),
                error: Some("Crashed during scan".to_string()),
            },
        ];
        let read = parse_cache(&cache_text(&files));
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].plugins.len(), 2);
        assert_eq!(read[0].plugins[1].name, "Two");
        assert_eq!(
            read[0].plugins[0].vendor, "Test Vendor",
            "a tab becomes a space"
        );
        assert_eq!(read[0].plugins[0].path, files[0].path);
        assert_eq!((read[1].format, read[1].stamp), (Format::Vst3, 7));
        assert!(read[1].plugins.is_empty(), "a file that failed stays known");

        let json_read = parse_json_cache(&cache_to_json(&files)).expect("json cache parses");
        assert_eq!(json_read.len(), 2);
        assert_eq!(json_read[0].plugins.len(), 2);
        assert_eq!(json_read[0].plugins[1].name, "Two");
        assert_eq!(json_read[1].error.as_deref(), Some("Crashed during scan"));
    }

    #[test]
    fn a_damaged_cache_is_read_as_far_as_it_makes_sense() {
        let read = parse_cache("plugin\tlost\tLost\n\nfile\tNo Format\t1\t/x\nfile\tCLAP\tx\t/y\n");
        assert!(read.is_empty());
    }

    #[test]
    fn a_plugin_that_is_not_installed_passes_the_sound_and_keeps_its_state() {
        let mut missing = info("Missing");
        missing.path = PathBuf::from("/nonexistent/missing.clap");
        let plugin = add(&missing, Some(vec![1, 2, 3]));
        assert_eq!(name(plugin), "Missing");
        let mut fx = fx(plugin, false, 48_000.0);
        // Without its plug-in the slot passes the sound, one block late like a loaded one.
        let last = (0..=PLUGIN_BLOCK).map(|_| fx.process(0.5, -0.5)).last();
        assert_eq!(last, Some((0.5, -0.5)));
        assert_eq!(fx.latency_samples(), PLUGIN_BLOCK);
        assert!(error(plugin).is_some());
        assert!(instance(plugin).is_none());
        assert_eq!(
            state(plugin),
            Some(vec![1, 2, 3]),
            "saving keeps what was loaded"
        );
        assert_eq!(latency_samples(plugin), PLUGIN_BLOCK);
    }

    #[test]
    fn an_unknown_number_is_a_plain_plug_in() {
        assert_eq!(name(0), "Plug-in");
        assert_eq!(name(u32::MAX), "Plug-in");
        assert!(info_of_none());
    }

    fn info_of_none() -> bool {
        super::info(u32::MAX).is_none() && state(0).is_none()
    }

    fn found(format: Format, path: &str, stamp: u64) -> Found {
        Found {
            format,
            path: PathBuf::from(path),
            stamp,
        }
    }

    fn cached(format: Format, path: &str, stamp: u64, plugins: Vec<PluginInfo>) -> Scanned {
        Scanned {
            format,
            path: PathBuf::from(path),
            stamp,
            plugins,
            error: None,
        }
    }

    /// A rack as the app has it after a scan: the given slots and the catalog they are built from.
    fn rack_with(slots: Vec<Slot>, catalog: Vec<PluginInfo>) -> Rack {
        Rack {
            slots,
            catalog,
            scan: Scan::Done,
            ..Rack::default()
        }
    }

    fn slot_for(info: PluginInfo, error: Option<&str>) -> Slot {
        Slot {
            info,
            name: "Test",
            instance: None,
            rate: 0.0,
            saved: Some(vec![9]),
            error: error.map(str::to_string),
            checked: None,
        }
    }

    #[test]
    fn a_launch_lists_new_and_changed_files_and_forgets_removed_ones() {
        let known = vec![
            cached(Format::Clap, "/plug-ins/same.clap", 1, vec![info("Same")]),
            cached(Format::Clap, "/plug-ins/changed.clap", 2, vec![info("Old")]),
            cached(Format::Vst3, "/plug-ins/gone.vst3", 3, vec![info("Gone")]),
        ];
        let on_disk = vec![
            found(Format::Clap, "/plug-ins/same.clap", 1),
            found(Format::Clap, "/plug-ins/changed.clap", 5),
            found(Format::Clap, "/plug-ins/new.clap", 4),
        ];
        let plan = plan(&known, &on_disk, false);
        assert_eq!(
            plan.scan,
            vec![
                found(Format::Clap, "/plug-ins/changed.clap", 5),
                found(Format::Clap, "/plug-ins/new.clap", 4),
            ],
            "the unchanged file is read from the cache"
        );
        assert_eq!(
            plan.forget,
            vec![(Format::Vst3, PathBuf::from("/plug-ins/gone.vst3"))]
        );
    }

    #[test]
    fn a_rescan_lists_every_file_again_and_still_forgets_removed_ones() {
        let known = vec![
            cached(Format::Clap, "/plug-ins/a.clap", 1, vec![info("A")]),
            cached(Format::Clap, "/plug-ins/b.clap", 2, vec![info("B")]),
        ];
        let on_disk = vec![found(Format::Clap, "/plug-ins/a.clap", 1)];
        let plan = plan(&known, &on_disk, true);
        assert_eq!(plan.scan, on_disk);
        assert_eq!(
            plan.forget,
            vec![(Format::Clap, PathBuf::from("/plug-ins/b.clap"))]
        );
    }

    #[test]
    fn an_empty_cache_and_an_empty_folder_plan_nothing() {
        assert_eq!(plan(&[], &[], false), Plan::default());
    }

    #[test]
    fn the_catalog_lists_the_cache_and_the_audio_units_and_counts_its_changes() {
        let mut rack = Rack {
            scan: Scan::Running(0, 2),
            ..Rack::default()
        };
        rack.files = vec![cached(
            Format::Clap,
            "/plug-ins/a.clap",
            1,
            vec![info("Zed")],
        )];
        rack.rebuild();
        assert_eq!(rack.catalog.len(), 1, "the cache is listed before any scan");
        let generation = rack.generation;
        rack.rebuild();
        assert_eq!(rack.generation, generation, "no change, no new generation");
        rack.audio_units = vec![info("Alpha")];
        rack.rebuild();
        assert_eq!(rack.generation, generation + 1);
        let names: Vec<&str> = rack.catalog.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "Zed"], "sorted by name within a vendor");
    }

    #[test]
    fn a_plug_in_is_missing_only_after_the_scan_and_when_it_is_not_installed() {
        let missing = info("Missing");
        let mut rack = rack_with(vec![slot_for(missing.clone(), Some("no file"))], Vec::new());
        assert!(rack.is_missing(&rack.slots[0]));
        rack.scan = Scan::Running(1, 3);
        assert!(
            !rack.is_missing(&rack.slots[0]),
            "not yet: the scan may still find it"
        );
        rack.scan = Scan::Done;
        rack.catalog = vec![missing.clone()];
        assert!(!rack.is_missing(&rack.slots[0]), "listed: installed");
        rack.catalog.clear();
        rack.slots[0].error = None;
        assert!(
            !rack.is_missing(&rack.slots[0]),
            "a plug-in that loads is not missing"
        );
    }

    #[test]
    fn a_plug_in_whose_file_is_still_there_is_not_missing() {
        // The crate's own manifest is a file that is certainly there.
        let mut here = info("Here");
        here.path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let rack = rack_with(vec![slot_for(here, Some("not listed"))], Vec::new());
        assert!(!rack.is_missing(&rack.slots[0]));
    }

    #[test]
    fn a_missing_plug_in_is_found_again_once_and_loaded_with_its_state() {
        let mut rack = rack_with(vec![slot_for(info("Back"), Some("no file"))], Vec::new());
        rack.retry();
        assert_eq!(rack.revision, 0, "still not installed: nothing to rebuild");
        assert!(rack.slots[0].error.is_some());

        // Reinstalled: the catalog lists it and the next look takes it over.
        let mut back = info("Back");
        back.path = PathBuf::from("/plug-ins/reinstalled.clap");
        rack.catalog = vec![back.clone()];
        rack.generation = 1;
        rack.retry();
        assert_eq!(rack.revision, 1, "the engine must rebuild its chains");
        assert!(rack.slots[0].error.is_none());
        assert_eq!(rack.slots[0].info, back, "the installed entry is used");
        assert_eq!(
            rack.slots[0].saved,
            Some(vec![9]),
            "the state from the project is kept for the load"
        );

        // Loading failed again (it is in the catalog but would not start): no retry at the same
        // catalog, so no rebuild loop.
        rack.slots[0].error = Some("would not start".into());
        rack.retry();
        assert_eq!(rack.revision, 1);
        // A new catalog gives it another try.
        rack.generation = 2;
        rack.retry();
        assert_eq!(rack.revision, 2);
    }

    #[test]
    fn a_plug_in_that_is_loaded_is_never_retried() {
        let mut rack = rack_with(vec![slot_for(info("Loaded"), None)], vec![info("Loaded")]);
        rack.retry();
        assert_eq!(rack.revision, 0);
    }

    #[test]
    fn a_cache_that_files_lv2_plug_ins_under_a_vst3_header_is_dropped_for_a_rescan() {
        let text = "file\tVST3\t7\t/plug-ins/host.vst3\n\
                    plugin\tabcdef019182faeb4c644e524e726570\tReal VST3\tVendor\n\
                    plugin\thttp://crusher.sourceforge.net/plugins/Crusher\tExample Crusher\tExample\n\
                    file\tLV2\t9\t/plug-ins/crusher.lv2\n\
                    plugin\thttp://crusher.sourceforge.net/plugins/Crusher\tExample Crusher\tExample\n\
                    file\tVST3\t3\t/plug-ins/empty.vst3\n";
        let read = parse_cache(text);
        let paths: Vec<&Path> = read.iter().map(|f| f.path.as_path()).collect();
        assert_eq!(
            paths,
            [
                Path::new("/plug-ins/crusher.lv2"),
                Path::new("/plug-ins/empty.vst3")
            ],
            "the mislabelled file is dropped whole; the sound LV2 file and an empty one stay"
        );
        assert_eq!(read[0].plugins[0].format, Format::Lv2);

        // The JSON cache gets the same treatment.
        let files = vec![
            Scanned {
                format: Format::Vst3,
                path: PathBuf::from("/plug-ins/host.vst3"),
                stamp: 7,
                plugins: vec![PluginInfo {
                    format: Format::Vst3,
                    id: "http://crusher.sourceforge.net/plugins/Crusher".to_string(),
                    name: "Example Crusher".to_string(),
                    vendor: "Example".to_string(),
                    path: PathBuf::from("/plug-ins/host.vst3"),
                    category: PluginCategory::Effect,
                }],
                error: None,
            },
            Scanned {
                format: Format::Lv2,
                path: PathBuf::from("/plug-ins/crusher.lv2"),
                stamp: 9,
                plugins: vec![PluginInfo {
                    format: Format::Lv2,
                    id: "http://crusher.sourceforge.net/plugins/Crusher".to_string(),
                    name: "Example Crusher".to_string(),
                    vendor: "Example".to_string(),
                    path: PathBuf::from("/plug-ins/crusher.lv2"),
                    category: PluginCategory::Effect,
                }],
                error: None,
            },
        ];
        let json = parse_json_cache(&cache_to_json(&files)).unwrap();
        assert_eq!(json.len(), 1);
        assert_eq!(json[0].format, Format::Lv2);
    }

    #[test]
    fn a_cache_write_replaces_the_old_file_wholly() {
        let dir = std::env::temp_dir().join(format!("douri-cache-write-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("plugins.json");
        write_cache(&file, "old longer contents");
        write_cache(&file, "new");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_id_finds_its_plug_in_under_its_true_format() {
        let mut lv2 = info("Crusher");
        lv2.format = Format::Lv2;
        lv2.id = "http://crusher.sourceforge.net/plugins/Crusher".to_string();
        lv2.path = PathBuf::from("/plug-ins/crusher.lv2");
        let catalog = vec![lv2.clone()];
        assert_eq!(find_in(&catalog, Format::Vst3, &lv2.id), Some(&lv2));
        let mut wrong = lv2.clone();
        wrong.format = Format::Vst3;
        wrong.path = PathBuf::from("/plug-ins/host.vst3");
        assert_eq!(installed_in(&catalog, &wrong), Some(lv2));
    }

    #[test]
    fn a_format_that_cannot_hold_an_id_is_repaired_from_its_shape() {
        let hex = "abcdef019182faeb4c644e524e726570";
        let uri = "http://crusher.sourceforge.net/plugins/Crusher";
        assert_eq!(format_for_id(Format::Vst3, hex), Format::Vst3);
        assert_eq!(format_for_id(Format::Lv2, uri), Format::Lv2);
        assert_eq!(format_for_id(Format::Vst3, uri), Format::Lv2);
        assert_eq!(format_for_id(Format::Lv2, hex), Format::Vst3);
        assert_eq!(format_for_id(Format::Clap, "org.test.Two"), Format::Clap);
    }
}
