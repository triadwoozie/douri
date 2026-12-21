//! File > Bounce > Project or Section…, Export > Track as Audio File…, Bounce In Place (Regions in
//! Place…) and Bounce and Join: writes what the engine plays into a WAV file.
//!
//! By default a bounce is **offline**, like Logic's Offline bounce: a copy of the project is played
//! through an engine that has no sound card (`prowave_engine::Engine::offline`), as fast as the
//! processor allows, on a background thread. The project and its transport are not touched while
//! it runs, and the file is the same mix the real-time path writes. A four-minute song takes a few
//! seconds, not four minutes.
//!
//! `PROWAVE_BOUNCE_REALTIME=1` brings back the real-time bounce: the live engine plays the song at
//! playing speed and hands its finished master frames over (`Command::SetCapture`) to a collector
//! thread, which writes them. It is the only path that needs the sound card.
//!
//! A bounce of a track or a region is only worth placing if that track or region is still the one
//! that was bounced when it ends. The bounce keeps a copy of what it read, and checks it against
//! the project at the end: a region or track that was edited, moved, deleted or reordered meanwhile
//! is not replaced (or exported) with audio it does not match.

use prowave_engine::{
    write_flac, write_wav, write_wav_with_options, BitDepth, CaptureSink, Command, Engine,
    OfflineBounceResult,
};
use rtrb::{Consumer, RingBuffer};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::engine_sync::EngineSync;
use crate::i18n::tr;
use crate::model::{Control, Note, Project, Region, RegionParams, Track};

/// Whether a bounce renders faster than realtime (offline freewheeling) or in realtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BounceMode {
    #[default]
    Offline,
    Realtime,
}

/// User options for project or track bounce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BounceSettings {
    pub mode: BounceMode,
    pub bit_depth: BitDepth,
    pub dither: bool,
}

impl Default for BounceSettings {
    fn default() -> Self {
        Self {
            mode: BounceMode::Offline,
            bit_depth: BitDepth::Pcm24,
            dither: true,
        }
    }
}

/// The engine's ring holds about 1.4 s at 48 kHz. A collector thread empties it every couple
/// of milliseconds, so the ring only fills if that thread is starved for that long; if it
/// does, the engine counts the frames it lost and the bounce is refused.
const RING_FRAMES: usize = 65_536;

/// How long the collector sleeps when the ring is empty.
const COLLECT_EVERY: Duration = Duration::from_millis(2);

/// Frames an offline bounce renders per call to the engine.
const RENDER_BLOCK: usize = 512;
/// How long an offline bounce waits for the engine to take every change before it gives up.
const SETTLE_LIMIT: Duration = Duration::from_secs(120);
/// How long to wait between two checks while the engine takes its changes.
const SETTLE_STEP: Duration = Duration::from_millis(1);
/// The sample rate of an offline bounce when there is no audio device to take one from.
pub const OFFLINE_RATE: u32 = 48_000;

/// The parts of a region that a bounce of it depends on.
#[derive(Clone)]
pub struct RegionContent {
    name: String,
    start_bar: f32,
    len_bars: f32,
    notes: Vec<Note>,
    controls: Vec<Control>,
    params: RegionParams,
    /// The audio region's part of its file (start frame, length), if it is one.
    audio: Option<(u64, Option<u64>)>,
}

impl RegionContent {
    pub fn of(r: &Region) -> Self {
        Self {
            name: r.name.clone(),
            start_bar: r.start_bar,
            len_bars: r.len_bars,
            notes: r.notes.clone(),
            controls: r.controls.clone(),
            params: r.params,
            audio: r.audio.as_ref().map(|a| (a.start_frame, a.len_frames)),
        }
    }

    /// Whether `r` still has this content.
    pub fn matches(&self, r: &Region) -> bool {
        self.name == r.name
            && self.start_bar == r.start_bar
            && self.len_bars == r.len_bars
            && self.notes == r.notes
            && self.controls == r.controls
            && self.params == r.params
            && self.audio == r.audio.as_ref().map(|a| (a.start_frame, a.len_frames))
    }
}

/// What a bounce reads from the project, to check at its end.
#[derive(Clone)]
pub enum Target {
    /// The whole mix: whatever is heard while it runs is in the file.
    Project,
    /// One track: its name and every region on it.
    Track {
        index: usize,
        name: String,
        regions: Vec<RegionContent>,
    },
    /// Some regions of one track, each with its index and what it held.
    Regions {
        track: usize,
        track_name: String,
        regions: Vec<(usize, RegionContent)>,
    },
}

impl Target {
    fn track(project: &Project, index: usize) -> Result<Self, String> {
        let t = project.tracks.get(index).ok_or("no such track")?;
        Ok(Self::Track {
            index,
            name: t.name.clone(),
            regions: t.regions.iter().map(RegionContent::of).collect(),
        })
    }

    fn regions(project: &Project, track: usize, regions: &[usize]) -> Result<Self, String> {
        let t = project.tracks.get(track).ok_or("no such track")?;
        let held = regions
            .iter()
            .map(|&r| {
                t.regions
                    .get(r)
                    .map(|reg| (r, RegionContent::of(reg)))
                    .ok_or("no such region")
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self::Regions {
            track,
            track_name: t.name.clone(),
            regions: held,
        })
    }

    /// Whether the project still holds what this bounce was made from.
    pub fn still_there(&self, project: &Project) -> bool {
        match self {
            Self::Project => true,
            Self::Track {
                index,
                name,
                regions,
            } => project.tracks.get(*index).is_some_and(|t| {
                t.name == *name
                    && t.regions.len() == regions.len()
                    && t.regions.iter().zip(regions).all(|(r, c)| c.matches(r))
            }),
            Self::Regions {
                track,
                track_name,
                regions,
            } => project.tracks.get(*track).is_some_and(|t| {
                t.name == *track_name
                    && regions
                        .iter()
                        .all(|(i, content)| t.regions.get(*i).is_some_and(|r| content.matches(r)))
            }),
        }
    }
}

/// A finished bounce: the file, and whether its region can take its place (`placeable` is
/// false when the region changed during the bounce; the file is kept either way).
pub struct Finished {
    pub path: PathBuf,
    pub placeable: bool,
}

/// A bounce in progress: offline (the default) or real-time ().
pub enum Bounce {
    RealTime(RealTime),
    Offline(Offline),
}

/// Whether  asks for the real-time bounce.
fn realtime_requested() -> bool {
    std::env::var_os("PROWAVE_BOUNCE_REALTIME").is_some_and(|v| v == "1")
}

impl Bounce {
    /// Bounces `start_beat` to `end_beat` (the whole mix) into `path`.
    pub fn start(
        engine: Option<&mut Engine>,
        project: &mut Project,
        start_beat: f64,
        end_beat: f64,
        path: PathBuf,
    ) -> Result<Self, String> {
        Self::begin(
            engine,
            project,
            start_beat,
            end_beat,
            path,
            Target::Project,
            None,
        )
    }

    /// Bounces one track: the other tracks are soloed off for the bounce, so only this track —
    /// with its effects, sends and their returns — reaches the master.
    pub fn start_track(
        engine: Option<&mut Engine>,
        project: &mut Project,
        track: usize,
        start_beat: f64,
        end_beat: f64,
        path: PathBuf,
    ) -> Result<Self, String> {
        let target = Target::track(project, track)?;
        Self::begin(
            engine,
            project,
            start_beat,
            end_beat,
            path,
            target,
            Some(track),
        )
    }

    /// Bounces `regions` of `track` over their span, soloing the track. The regions are only
    /// replaced when they are still the ones bounced (see [`Finished::placeable`]).
    pub fn start_regions(
        engine: Option<&mut Engine>,
        project: &mut Project,
        track: usize,
        regions: &[usize],
        start_beat: f64,
        end_beat: f64,
        path: PathBuf,
    ) -> Result<Self, String> {
        let target = Target::regions(project, track, regions)?;
        Self::begin(
            engine,
            project,
            start_beat,
            end_beat,
            path,
            target,
            Some(track),
        )
    }

    /// The offline bounce needs no device: `engine` only gives its sample rate when there is one.
    /// The real-time bounce needs the engine.
    fn begin(
        engine: Option<&mut Engine>,
        project: &mut Project,
        start_beat: f64,
        end_beat: f64,
        path: PathBuf,
        target: Target,
        solo: Option<usize>,
    ) -> Result<Self, String> {
        if realtime_requested() {
            let engine =
                engine.ok_or_else(|| tr("cannot bounce: there is no audio output").to_string())?;
            return RealTime::begin(engine, project, start_beat, end_beat, path, target, solo)
                .map(Self::RealTime);
        }
        let sample_rate = engine.map_or(OFFLINE_RATE, |e| e.sample_rate());
        Offline::begin(
            sample_rate,
            project,
            start_beat,
            end_beat,
            path,
            target,
            solo,
        )
        .map(Self::Offline)
    }

    /// Whether this is the real-time bounce (the song plays through the sound card).
    pub fn is_realtime(&self) -> bool {
        matches!(self, Self::RealTime(_))
    }

    /// Works the bounce on, once a frame. Returns whether it still runs.
    pub fn advance(&mut self, project: &Project) -> bool {
        match self {
            Self::RealTime(running) => running.poll(project),
            Self::Offline(running) => running.advance(project),
        }
    }

    /// The share of the bounce done, 0 to 1.
    pub fn progress(&self, project: &Project) -> f32 {
        match self {
            Self::RealTime(running) => running.progress(project),
            Self::Offline(running) => running.progress(),
        }
    }

    /// The beat the bounce ends at.
    pub fn end_beat(&self) -> f64 {
        match self {
            Self::RealTime(running) => running.end_beat,
            Self::Offline(running) => running.end_beat,
        }
    }

    /// Stops the bounce early. A real-time bounce stops the transport; an offline one stops
    /// rendering at its next block. Either way [`Bounce::finish`] reports it cancelled.
    pub fn cancel(&mut self, project: &mut Project) {
        match self {
            Self::RealTime(_) => project.playing = false,
            Self::Offline(running) => running.cancel.store(true, Ordering::Release),
        }
    }

    /// Ends a bounce that [`Bounce::advance`] reported finished. `Ok(None)`: it was cancelled.
    /// `reached_end` is for the real-time bounce (the transport got to the end beat).
    pub fn finish(
        self,
        engine: Option<&mut Engine>,
        project: &mut Project,
        reached_end: bool,
    ) -> Result<Option<Finished>, String> {
        match self {
            Self::RealTime(running) => {
                let engine = engine
                    .ok_or_else(|| tr("cannot bounce: there is no audio output").to_string())?;
                running.finish(engine, project, reached_end)
            }
            Self::Offline(running) => running.finish(),
        }
    }
}

/// An offline bounce. The project is copied when the bounce starts; a thread plays the copy through
/// an engine with no sound card and returns its frames, then a second thread writes them to `path`.
/// The project's own transport and solos are never touched.
pub struct Offline {
    cancel: Arc<AtomicBool>,
    /// Frames rendered so far, for the progress; the bounce is `total` frames long.
    rendered: Arc<AtomicU64>,
    total: u64,
    target: Target,
    pub end_beat: f64,
    path: PathBuf,
    sample_rate: u32,
    placeable: bool,
    stage: Stage,
}

/// Where an offline bounce is: rendering its frames, writing them, or done.
enum Stage {
    Rendering(JoinHandle<Result<Option<Vec<f32>>, String>>),
    Writing(JoinHandle<std::io::Result<()>>),
    Done(Result<Option<Finished>, String>),
}

impl Offline {
    fn begin(
        sample_rate: u32,
        project: &Project,
        start_beat: f64,
        end_beat: f64,
        path: PathBuf,
        target: Target,
        solo: Option<usize>,
    ) -> Result<Self, String> {
        let mut copy = project.clone();
        // The copy plays once through from the start: no cycle, no metronome, no count-in.
        copy.cycle = false;
        copy.metronome = false;
        copy.recording = false;
        copy.counting_in = false;
        copy.playing = false;
        copy.position_beats = start_beat;
        if let Some(track) = solo {
            solo_only(&mut copy.tracks, track);
        }
        let total = frames_between(&copy, start_beat, end_beat, sample_rate);
        let cancel = Arc::new(AtomicBool::new(false));
        let rendered = Arc::new(AtomicU64::new(0));
        let thread = {
            let cancel = Arc::clone(&cancel);
            let rendered = Arc::clone(&rendered);
            thread::Builder::new()
                .name("prowave-offline-bounce".into())
                .spawn(move || render(copy, sample_rate, total, &rendered, &cancel))
                .map_err(|e| format!("cannot start the bounce: {e}"))?
        };
        Ok(Self {
            cancel,
            rendered,
            total,
            target,
            end_beat,
            path,
            sample_rate,
            placeable: false,
            stage: Stage::Rendering(thread),
        })
    }

    /// Moves the bounce on: starts the file write when the frames are ready, and checks the
    /// target at that moment. Returns whether it still runs.
    fn advance(&mut self, project: &Project) -> bool {
        let stage = std::mem::replace(&mut self.stage, Stage::Done(Ok(None)));
        self.stage = match stage {
            Stage::Rendering(thread) if !thread.is_finished() => Stage::Rendering(thread),
            Stage::Rendering(thread) => match thread.join() {
                Ok(Ok(Some(samples))) => {
                    self.placeable = self.target.still_there(project);
                    if matches!(self.target, Target::Track { .. }) && !self.placeable {
                        Stage::Done(Err(
                            "the track changed during the bounce, so no file was written; bounce again"
                                .to_string(),
                        ))
                    } else {
                        let path = self.path.clone();
                        let rate = self.sample_rate;
                        match thread::Builder::new()
                            .name("prowave-bounce-write".into())
                            .spawn(move || write_wav(&path, &samples, rate))
                        {
                            Ok(writer) => Stage::Writing(writer),
                            Err(e) => Stage::Done(Err(format!("cannot write the bounce: {e}"))),
                        }
                    }
                }
                Ok(Ok(None)) => Stage::Done(Ok(None)),
                Ok(Err(e)) => Stage::Done(Err(e)),
                Err(_) => Stage::Done(Err("the bounce stopped unexpectedly".to_string())),
            },
            Stage::Writing(thread) if !thread.is_finished() => Stage::Writing(thread),
            Stage::Writing(thread) => Stage::Done(match thread.join() {
                Ok(Ok(())) => Ok(Some(Finished {
                    path: self.path.clone(),
                    placeable: self.placeable,
                })),
                Ok(Err(e)) => Err(format!("{}: {e}", self.path.display())),
                Err(_) => Err("the bounce stopped unexpectedly".to_string()),
            }),
            done @ Stage::Done(_) => done,
        };
        matches!(self.stage, Stage::Rendering(_) | Stage::Writing(_))
    }

    fn progress(&self) -> f32 {
        match &self.stage {
            Stage::Rendering(_) if self.total > 0 => (self.rendered.load(Ordering::Relaxed) as f64
                / self.total as f64)
                .clamp(0.0, 1.0) as f32,
            Stage::Rendering(_) => 0.0,
            Stage::Writing(_) | Stage::Done(_) => 1.0,
        }
    }

    fn finish(mut self) -> Result<Option<Finished>, String> {
        match std::mem::replace(&mut self.stage, Stage::Done(Ok(None))) {
            Stage::Done(result) => result,
            _ => Err(tr("the bounce has not finished").to_string()),
        }
    }
}

impl Drop for Offline {
    /// A bounce dropped while it renders stops at its next block; its thread is not waited for.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

/// How many frames the bounce from `start_beat` to `end_beat` is at `sample_rate`, by the tempo map
/// of `project`.
pub(crate) fn frames_between(
    project: &Project,
    start_beat: f64,
    end_beat: f64,
    sample_rate: u32,
) -> u64 {
    let tempo = project.tempo_map();
    let seconds = tempo.seconds_at(end_beat) - tempo.seconds_at(start_beat);
    (seconds * f64::from(sample_rate)).round().max(0.0) as u64
}

pub(crate) fn isolated_track(
    project: &Project,
    index: usize,
    regions: Vec<Region>,
    start: f64,
) -> Project {
    let mut work = project.clone();
    let mut track = project.tracks[index].clone();
    track.regions = regions;
    track.mute = false;
    track.solo = false;
    track.monitor = false;
    track.rec = false;
    track.volume_db = 0.0;
    track.pan = 0.0;
    track.auto.volume.clear();
    track.auto.pan.clear();
    track.sends.clear();
    track.output = 0;
    track.vca = None;
    track.group = None;
    work.tracks = vec![track];
    work.selected_track = 0;
    work.cycle = false;
    work.metronome = false;
    work.playing = false;
    work.recording = false;
    work.varispeed = false;
    work.position_beats = start;
    work.is_playhead_dragging = false;
    work.region_solo = None;
    work.master_vol = 1.0;
    work.master_inserts.clear();
    work.master_auto = Default::default();
    work
}

/// Renders `project` (a bounce's copy, its transport at the start) for `total` frames and returns
/// the interleaved stereo frames, or `None` when `cancel` was set. Runs on the bounce's own thread.
pub(crate) fn render(
    mut project: Project,
    sample_rate: u32,
    total: u64,
    rendered: &AtomicU64,
    cancel: &AtomicBool,
) -> Result<Option<Vec<f32>>, String> {
    let engine = Engine::offline(sample_rate).map_err(|e| e.to_string())?;
    let mut sync = EngineSync::new(engine, &project);
    let mut block = vec![0f32; RENDER_BLOCK * 2];
    // Everything the engine needs is applied while the transport stands still.
    if !settle(&mut sync, &mut project, &mut block, cancel)? {
        return Ok(None);
    }
    project.playing = true;
    if !settle(&mut sync, &mut project, &mut block, cancel)? {
        return Ok(None);
    }
    // Grown as the frames come: reserving the whole bounce up front would cost a long song
    // its full size before the first frame.
    let mut samples = Vec::new();
    let mut done = 0u64;
    while done < total {
        if cancel.load(Ordering::Acquire) {
            return Ok(None);
        }
        let frames = RENDER_BLOCK.min((total - done) as usize);
        let out = &mut block[..frames * 2];
        sync.engine.render_offline(out).map_err(|e| e.to_string())?;
        samples.extend_from_slice(out);
        done += frames as u64;
        rendered.store(done, Ordering::Relaxed);
    }
    Ok(Some(samples))
}

/// Sends every change of `project` the engine has not taken yet. The engine takes its queue only
/// while it renders, so the blocks made meanwhile are thrown away (the transport is stopped, so no
/// time passes in them). `Ok(false)`: cancelled.
pub(crate) fn settle(
    sync: &mut EngineSync,
    project: &mut Project,
    block: &mut [f32],
    cancel: &AtomicBool,
) -> Result<bool, String> {
    let limit = Instant::now() + SETTLE_LIMIT;
    while !sync.settle(project) {
        if cancel.load(Ordering::Acquire) {
            return Ok(false);
        }
        if Instant::now() >= limit {
            return Err(
                tr("the engine did not take the project in time; no file was written").to_string(),
            );
        }
        sync.engine
            .render_offline(block)
            .map_err(|e| e.to_string())?;
        thread::sleep(SETTLE_STEP);
    }
    Ok(true)
}

/// The real-time bounce: the song plays through the sound card, and the engine hands over what
/// is heard (`Command::SetCapture`).
pub struct RealTime {
    /// Gathers the engine's frames; returns them when stopped.
    collector: Option<JoinHandle<Vec<f32>>>,
    stop: Arc<AtomicBool>,
    /// Frames the engine's ring had no room for, shared with the engine.
    dropped: Arc<AtomicU64>,
    target: Target,
    pub start_beat: f64,
    pub end_beat: f64,
    /// The playhead's place, the cycle, the metronome and the solos before the bounce, put
    /// back when it ends.
    was_at: f64,
    was_cycle: bool,
    was_metronome: bool,
    /// Each track's name and solo state before a track bounce (empty for a project bounce).
    was_solos: Vec<(String, bool)>,
    path: PathBuf,
    sample_rate: u32,
    pub bit_depth: BitDepth,
    pub dither: bool,
}

impl RealTime {
    fn begin(
        engine: &mut Engine,
        project: &mut Project,
        start_beat: f64,
        end_beat: f64,
        path: PathBuf,
        target: Target,
        solo: Option<usize>,
    ) -> Result<Self, String> {
        let (frames, received) = RingBuffer::<[f32; 2]>::new(RING_FRAMES);
        let stop = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicU64::new(0));
        let collector = {
            let stop = stop.clone();
            thread::Builder::new()
                .name("prowave-bounce".into())
                .spawn(move || collect(received, &stop))
                .map_err(|e| format!("cannot start the bounce: {e}"))?
        };
        let sink = CaptureSink {
            frames,
            dropped: dropped.clone(),
        };
        if !engine.send(Command::SetCapture(Some(sink))) {
            stop.store(true, Ordering::Release);
            let _ = collector.join();
            return Err("the engine is busy; try the bounce again".to_string());
        }
        let was_solos = match solo {
            Some(track) => solo_only(&mut project.tracks, track),
            None => Vec::new(),
        };
        let bounce = Self {
            collector: Some(collector),
            stop,
            dropped,
            target,
            start_beat,
            end_beat,
            was_at: project.position_beats,
            was_cycle: project.cycle,
            was_metronome: project.metronome,
            was_solos,
            path,
            sample_rate: engine.sample_rate(),
            bit_depth: BitDepth::Pcm24,
            dither: true,
        };
        // A bounce plays once through, from its start, without the metronome's clicks (they
        // are mixed before the master fader, so they would be in the file).
        bounce.take_transport(project);
        Ok(bounce)
    }

    /// Takes the transport for the bounce: no cycle, no metronome, playing from the start.
    fn take_transport(&self, project: &mut Project) {
        project.cycle = false;
        project.metronome = false;
        project.position_beats = self.start_beat;
        project.playing = true;
    }

    /// Puts the transport back the way it was before the bounce.
    fn restore_transport(&self, project: &mut Project) {
        project.playing = false;
        project.cycle = self.was_cycle;
        project.metronome = self.was_metronome;
        project.position_beats = self.was_at;
        restore_solos(&mut project.tracks, &self.was_solos);
    }

    /// Whether the bounce is still running: the transport plays and has not reached the end.
    pub fn poll(&self, project: &Project) -> bool {
        project.playing && project.position_beats < self.end_beat
    }

    /// The share of the section that has been played, 0 to 1.
    pub fn progress(&self, project: &Project) -> f32 {
        let span = self.end_beat - self.start_beat;
        if span <= 0.0 {
            return 1.0;
        }
        (((project.position_beats - self.start_beat) / span) as f32).clamp(0.0, 1.0)
    }

    /// Stops the bounce and puts the transport back. With `reached_end`, the frames gathered
    /// are written to the file; without it (the user stopped) nothing is written.
    ///
    /// Errors (no file is written): the engine did not take the stop command, the capture ring
    /// lost frames, or the track being bounced changed while it ran.
    fn finish(
        mut self,
        engine: &mut Engine,
        project: &mut Project,
        reached_end: bool,
    ) -> Result<Option<Finished>, String> {
        let stopped = engine.send(Command::SetCapture(None));
        self.restore_transport(project);
        self.stop.store(true, Ordering::Release);
        let samples = match self.collector.take().map(JoinHandle::join) {
            Some(Ok(samples)) => samples,
            Some(Err(_)) => return Err("the bounce stopped unexpectedly".to_string()),
            None => Vec::new(),
        };
        if !reached_end {
            return Ok(None);
        }
        if !stopped {
            return Err("the engine did not stop the bounce; no file was written".to_string());
        }
        let lost = self.dropped.load(Ordering::Relaxed);
        if lost > 0 {
            return Err(format!(
                "the bounce lost {lost} frames while the app was busy, so no file was written; bounce again"
            ));
        }
        let placeable = self.target.still_there(project);
        if matches!(self.target, Target::Track { .. }) && !placeable {
            return Err(
                "the track changed during the bounce, so no file was written; bounce again"
                    .to_string(),
            );
        }
        let written = if is_flac(&self.path) {
            write_flac(&self.path, &samples, self.sample_rate).map(|_| OfflineBounceResult {
                frames: samples.len() / 2,
                peak_db: 0.0,
                lufs_integrated: 0.0,
                true_peak_db: 0.0,
            })
        } else {
            write_wav_with_options(
                &self.path,
                &samples,
                self.sample_rate,
                self.bit_depth,
                self.dither,
            )
        };
        written.map_err(|e| format!("{}: {e}", self.path.display()))?;
        Ok(Some(Finished {
            path: self.path.clone(),
            placeable,
        }))
    }
}

/// Renders an offline freewheeling mixdown from `start_beat` to `end_beat` into `path`.
///
/// Runs significantly faster than realtime on a headless engine instance, collecting master
/// output audio, measuring True Peak and EBU R128 integrated loudness, and writing to WAV
/// (16-bit PCM, 24-bit PCM, or 32-bit Float) with optional TPDF dithering.
fn prepare_track_only_bounce(project: &mut Project, track: usize) {
    solo_only(&mut project.tracks, track);
    let vca = project.tracks.get(track).and_then(|track| track.vca);
    if let Some(track) = project.tracks.get_mut(track) {
        track.mute = false;
    }
    if let Some(vca) = vca.and_then(|index| project.tracks.get_mut(index)) {
        vca.mute = false;
    }
}

pub fn run_offline_bounce(
    _engine: Option<&Engine>,
    project: &Project,
    start_beat: f64,
    end_beat: f64,
    path: &Path,
    solo_track: Option<usize>,
    bit_depth: BitDepth,
    dither: bool,
    sample_rate: u32,
) -> Result<OfflineBounceResult, String> {
    let mut copy = project.clone();
    copy.cycle = false;
    copy.metronome = false;
    copy.recording = false;
    copy.counting_in = false;
    copy.playing = false;
    copy.position_beats = start_beat;
    if let Some(track) = solo_track {
        prepare_track_only_bounce(&mut copy, track);
    }

    let total = frames_between(&copy, start_beat, end_beat, sample_rate);
    let cancel = AtomicBool::new(false);
    let rendered = AtomicU64::new(0);
    let samples = render(copy, sample_rate, total, &rendered, &cancel)?
        .ok_or_else(|| "the offline bounce was cancelled".to_string())?;
    let total_frames = total as usize;

    // 8. Write file with bit depth and dither
    if is_flac(path) {
        write_flac(path, &samples, sample_rate).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(OfflineBounceResult {
            frames: total_frames,
            peak_db: 0.0,
            lufs_integrated: 0.0,
            true_peak_db: 0.0,
        })
    } else {
        write_wav_with_options(path, &samples, sample_rate, bit_depth, dither)
            .map_err(|e| format!("{}: {e}", path.display()))
    }
}

impl Drop for RealTime {
    /// A bounce that is dropped without `finish` still stops its collector thread.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.collector.take() {
            let _ = handle.join();
        }
    }
}

/// Gathers the frames the engine writes until `stop` is set (every frame written before the
/// stop is read: the stop flag is read before each drain).
fn collect(mut received: Consumer<[f32; 2]>, stop: &AtomicBool) -> Vec<f32> {
    let mut samples = Vec::new();
    loop {
        let stopping = stop.load(Ordering::Acquire);
        while let Ok(frame) = received.pop() {
            samples.push(frame[0]);
            samples.push(frame[1]);
        }
        if stopping {
            return samples;
        }
        thread::sleep(COLLECT_EVERY);
    }
}

/// Solos `track` and mutes the solo of every other track. Returns each track's name and solo
/// state before, for [`restore_solos`].
pub fn solo_only(tracks: &mut [Track], track: usize) -> Vec<(String, bool)> {
    let before = tracks.iter().map(|t| (t.name.clone(), t.solo)).collect();
    for (i, t) in tracks.iter_mut().enumerate() {
        t.solo = i == track;
    }
    before
}

/// Puts back the solo states from [`solo_only`]. Each saved state goes to the track at the
/// same position if it still has the same name, otherwise to the first track with that name;
/// a track that was deleted meanwhile is skipped.
pub fn restore_solos(tracks: &mut [Track], saved: &[(String, bool)]) {
    for (position, (name, solo)) in saved.iter().enumerate() {
        let by_position = tracks.get(position).filter(|t| t.name == *name).is_some();
        let index = if by_position {
            Some(position)
        } else {
            tracks.iter().position(|t| t.name == *name)
        };
        if let Some(t) = index.and_then(|i| tracks.get_mut(i)) {
            t.solo = *solo;
        }
    }
}

/// Whether a bounce to `path` is a FLAC file (by its extension); anything else is a WAV file.
pub fn is_flac(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("flac"))
}

/// `dir/stem.wav`, or `dir/stem 2.wav`, `stem 3.wav`… whichever is free. A bounce never
/// overwrites a file an earlier bounce wrote, because undo can still point at it.
pub fn free_path(dir: &Path, stem: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.wav"));
    if !first.exists() {
        return first;
    }
    let mut n = 2u32;
    loop {
        let path = dir.join(format!("{stem} {n}.wav"));
        if !path.exists() {
            return path;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrackKind;

    /// A bounce with no engine behind it: its state maths is what the tests check.
    fn bounced(start_beat: f64, end_beat: f64) -> RealTime {
        RealTime {
            collector: None,
            stop: Arc::new(AtomicBool::new(false)),
            dropped: Arc::new(AtomicU64::new(0)),
            target: Target::Project,
            start_beat,
            end_beat,
            was_at: 0.0,
            was_cycle: false,
            was_metronome: false,
            was_solos: Vec::new(),
            path: PathBuf::from("bounce.wav"),
            sample_rate: 48_000,
            bit_depth: BitDepth::Pcm24,
            dither: true,
        }
    }

    fn region(name: &str, start_bar: f32, notes: Vec<Note>) -> Region {
        Region {
            name: name.into(),
            start_bar,
            len_bars: 2.0,
            notes,
            controls: Vec::new(),
            folder: None,
            audio: None,
            missing: None,
            params: RegionParams::default(),
            generated: None,
            aria: None,
        }
    }

    fn note(pitch: u8) -> Note {
        Note {
            start: 0.0,
            len: 1.0,
            pitch,
            vel: 100,
            mute: false,
            lyric: crate::lyrics::Lyric::default(),
            phoneme: crate::lyrics::Lyric::NONE,
            aria_id: None,
            expression: Default::default(),
        }
    }

    /// A project with one instrument track holding `regions`.
    fn project_with(regions: Vec<Region>) -> Project {
        let mut p = Project::empty();
        p.tracks.clear();
        p.add_track(TrackKind::Instrument);
        p.tracks[0].regions = regions;
        p
    }

    #[test]
    fn a_bounce_runs_from_its_start_to_its_end_beat() {
        let running = bounced(4.0, 12.0);
        let mut project = Project::empty();
        project.playing = true;
        project.position_beats = 4.0;
        assert!(running.poll(&project), "just started");
        assert_eq!(running.progress(&project), 0.0);
        project.position_beats = 8.0;
        assert!(running.poll(&project));
        assert!((running.progress(&project) - 0.5).abs() < 1e-6);
        project.position_beats = 12.0;
        assert!(!running.poll(&project), "the end beat ends it");
        assert_eq!(running.progress(&project), 1.0);
    }

    #[test]
    fn stopping_the_transport_ends_a_bounce() {
        let running = bounced(0.0, 16.0);
        let mut project = Project::empty();
        project.position_beats = 3.0;
        project.playing = false;
        assert!(!running.poll(&project));
        assert!((running.progress(&project) - 3.0 / 16.0).abs() < 1e-6);
    }

    #[test]
    fn a_bounce_silences_the_metronome_and_gives_the_transport_back() {
        let mut running = bounced(4.0, 12.0);
        running.was_at = 30.0;
        running.was_cycle = true;
        running.was_metronome = true;
        let mut project = Project::empty();
        project.cycle = true;
        project.metronome = true;
        running.take_transport(&mut project);
        assert!(!project.cycle && !project.metronome, "the clicks stay out");
        assert!(project.playing);
        assert_eq!(project.position_beats, 4.0);
        running.restore_transport(&mut project);
        assert!(project.cycle && project.metronome);
        assert!(!project.playing);
        assert_eq!(project.position_beats, 30.0);
    }

    #[test]
    fn solo_only_solos_one_track_and_restore_gives_the_solos_back() {
        let mut project = Project::empty();
        project.tracks.clear();
        project.add_track(TrackKind::Instrument);
        project.add_track(TrackKind::Instrument);
        project.tracks[0].solo = false;
        project.tracks[1].solo = true;
        let saved = solo_only(&mut project.tracks, 0);
        assert!(project.tracks[0].solo && !project.tracks[1].solo);
        restore_solos(&mut project.tracks, &saved);
        assert!(!project.tracks[0].solo && project.tracks[1].solo);
    }

    #[test]
    fn restored_solos_follow_a_track_that_moved() {
        let mut project = Project::empty();
        project.tracks.clear();
        project.add_track(TrackKind::Instrument);
        project.add_track(TrackKind::Instrument);
        let names: Vec<String> = project.tracks.iter().map(|t| t.name.clone()).collect();
        project.tracks[1].solo = true;
        let saved = solo_only(&mut project.tracks, 0);
        // The second track is moved to the front while the bounce runs.
        project.tracks.swap(0, 1);
        restore_solos(&mut project.tracks, &saved);
        let solo_name = project
            .tracks
            .iter()
            .find(|t| t.solo)
            .map(|t| t.name.clone());
        assert_eq!(
            solo_name,
            Some(names[1].clone()),
            "the solo stays with its track"
        );
        assert_eq!(project.tracks.iter().filter(|t| t.solo).count(), 1);
    }

    #[test]
    fn a_region_that_was_not_changed_is_still_there() {
        let project = project_with(vec![region("Lead", 1.0, vec![note(60)])]);
        let target = Target::regions(&project, 0, &[0]).unwrap();
        assert!(target.still_there(&project));
    }

    #[test]
    fn a_region_moved_deleted_or_edited_is_not_still_there() {
        let mut project = project_with(vec![
            region("Lead", 1.0, vec![note(60)]),
            region("Bass", 3.0, vec![note(36)]),
        ]);
        let target = Target::regions(&project, 0, &[0]).unwrap();

        // An edited note.
        project.tracks[0].regions[0].notes[0].pitch = 61;
        assert!(!target.still_there(&project), "the notes changed");
        project.tracks[0].regions[0].notes[0].pitch = 60;
        assert!(target.still_there(&project), "changed back, same again");

        // A moved region.
        project.tracks[0].regions[0].start_bar = 2.0;
        assert!(!target.still_there(&project), "moved");
        project.tracks[0].regions[0].start_bar = 1.0;

        // The region at that index is another one (the first was deleted).
        project.tracks[0].regions.remove(0);
        assert!(
            !target.still_there(&project),
            "another region now sits there"
        );
    }

    #[test]
    fn a_track_renamed_or_reordered_is_not_still_there() {
        let mut project = project_with(vec![region("Lead", 1.0, vec![note(60)])]);
        project.add_track(TrackKind::Instrument);
        let target = Target::regions(&project, 0, &[0]).unwrap();
        project.tracks.swap(0, 1);
        assert!(!target.still_there(&project), "the track moved");
        project.tracks.swap(0, 1);
        project.tracks[0].name = "Renamed".into();
        assert!(!target.still_there(&project), "the track was renamed");
    }

    #[test]
    fn a_track_target_notices_a_region_added_or_removed() {
        let mut project = project_with(vec![region("Lead", 1.0, vec![note(60)])]);
        let target = Target::track(&project, 0).unwrap();
        assert!(target.still_there(&project));
        project.tracks[0]
            .regions
            .push(region("Extra", 5.0, vec![note(62)]));
        assert!(!target.still_there(&project));
    }

    #[test]
    fn a_track_target_that_no_longer_exists_is_not_still_there() {
        let mut project = project_with(vec![region("Lead", 1.0, vec![note(60)])]);
        let target = Target::track(&project, 0).unwrap();
        project.tracks.clear();
        assert!(!target.still_there(&project));
    }

    #[test]
    fn only_a_flac_extension_makes_a_flac_bounce() {
        assert!(is_flac(Path::new("mix.flac")));
        assert!(is_flac(Path::new("/a/b/MIX.FLAC")));
        assert!(!is_flac(Path::new("mix.wav")));
        assert!(!is_flac(Path::new("flac")));
        assert!(!is_flac(Path::new("mix.flac.wav")));
    }

    #[test]
    fn free_path_never_returns_an_existing_file() {
        let dir = std::env::temp_dir().join(format!("prowave-free-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = free_path(&dir, "Lead 1.000");
        assert_eq!(first, dir.join("Lead 1.000.wav"));
        std::fs::write(&first, b"x").unwrap();
        let second = free_path(&dir, "Lead 1.000");
        assert_eq!(second, dir.join("Lead 1.000 2.wav"));
        std::fs::write(&second, b"x").unwrap();
        assert_eq!(free_path(&dir, "Lead 1.000"), dir.join("Lead 1.000 3.wav"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_collector_keeps_every_frame_written_while_it_runs() {
        let (mut frames, received) = RingBuffer::<[f32; 2]>::new(64);
        let stop = Arc::new(AtomicBool::new(false));
        let collector = {
            let stop = stop.clone();
            thread::spawn(move || collect(received, &stop))
        };
        // Far more frames than the ring holds, so the collector must keep emptying it.
        for i in 0..20_000 {
            let frame = [i as f32, -(i as f32)];
            while frames.push(frame).is_err() {
                thread::yield_now();
            }
        }
        stop.store(true, Ordering::Release);
        let samples = collector.join().unwrap();
        assert_eq!(samples.len(), 20_000 * 2);
        assert_eq!(samples[2 * 19_999], 19_999.0);
        assert_eq!(samples[2 * 19_999 + 1], -19_999.0);
    }

    /// Renders `p` from beat 0 to `end_beat` offline, as a bounce does, and returns its frames.
    fn render_of(p: &Project, end_beat: f64) -> Vec<f32> {
        let total = frames_between(p, 0.0, end_beat, OFFLINE_RATE);
        let copy = p.clone();
        let cancel = AtomicBool::new(false);
        let rendered = AtomicU64::new(0);
        render(copy, OFFLINE_RATE, total, &rendered, &cancel)
            .expect("the render works")
            .expect("it was not cancelled")
    }

    /// A project with one region of an A4 note at its start.
    fn one_note_project() -> Project {
        project_with(vec![region("Lead", 1.0, vec![note(69)])])
    }

    #[test]
    fn track_only_bounce_overrides_track_and_vca_mutes_without_changing_project() {
        let mut muted_track = one_note_project();
        muted_track.tracks[0].mute = true;
        let mut track_bounce = muted_track.clone();
        prepare_track_only_bounce(&mut track_bounce, 0);
        assert!(!track_bounce.track_mix_of(0).1);
        assert!(render_of(&track_bounce, 4.0)
            .iter()
            .any(|sample| sample.abs() > 1e-8));
        assert!(muted_track.tracks[0].mute);

        let mut muted_vca = one_note_project();
        let vca = muted_vca.add_track(crate::model::TrackKind::Vca);
        assert!(muted_vca.assign_vca(0, Some(vca)));
        muted_vca.tracks[vca].mute = true;
        let mut vca_bounce = muted_vca.clone();
        prepare_track_only_bounce(&mut vca_bounce, 0);
        assert!(!vca_bounce.track_mix_of(0).1);
        assert!(render_of(&vca_bounce, 4.0)
            .iter()
            .any(|sample| sample.abs() > 1e-8));
        assert!(muted_vca.track_mix_of(0).1);
    }

    #[test]
    fn two_bars_at_the_default_tempo_are_four_seconds_of_frames() {
        let p = one_note_project();
        assert_eq!(
            frames_between(&p, 0.0, 8.0, 48_000),
            192_000,
            "8 beats at 120 BPM"
        );
        assert_eq!(frames_between(&p, 4.0, 4.0, 48_000), 0, "an empty span");
    }

    #[test]
    fn an_offline_render_plays_the_notes_and_repeats_bit_for_bit() {
        let p = one_note_project();
        let a = render_of(&p, 2.0);
        let b = render_of(&p, 2.0);
        assert_eq!(
            a.len(),
            frames_between(&p, 0.0, 2.0, OFFLINE_RATE) as usize * 2
        );
        assert!(a.iter().any(|s| s.abs() > 1e-3), "the note is heard");
        assert!(
            a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()),
            "two offline renders are identical"
        );
    }

    #[test]
    fn studio_instrument_bounce_renders_the_patch_and_honors_bypass() {
        let mut p = one_note_project();
        let track = &mut p.tracks[0];
        use prowave_engine::studio_instrument::Kind;
        crate::studio_ui::select(track, Kind::RetroPoly);
        let analog = render_of(&p, 1.0);
        p.tracks[0]
            .studio_inst
            .as_mut()
            .unwrap()
            .params
            .insert(19, 3.0);
        let fm = render_of(&p, 1.0);
        assert!(analog.iter().any(|s| s.abs() > 1e-3));
        assert!(fm.iter().any(|s| s.abs() > 1e-3));
        assert_ne!(analog, fm);
        p.tracks[0].instrument_bypass = true;
        assert!(render_of(&p, 1.0).iter().all(|s| s.abs() < 1e-8));
    }

    #[test]
    fn an_offline_bounce_renders_reversed_looped_audio() {
        use std::sync::{Arc, OnceLock};

        let dir = tempfile::tempdir().expect("a temporary audio folder");
        let wav = dir.path().join("source.wav");
        let source: Vec<f32> = (0..OFFLINE_RATE)
            .map(|i| ((i % 997) as f32 / 997.0 - 0.5) * 0.8)
            .collect();
        prowave_engine::stems::write_wav_stereo(&wav, &source, &source, OFFLINE_RATE)
            .expect("write the source audio");
        let file = prowave_engine::AudioFile::open(&wav).expect("open the source audio");
        let mut track = Track::new("Audio", TrackKind::Audio);
        let mut clip = region("Audio", 1.0, Vec::new());
        clip.len_bars = 0.5;
        clip.audio = Some(crate::model::AudioRegion::whole(
            file,
            Arc::new(OnceLock::new()),
        ));
        clip.params.reverse = true;
        clip.params.loop_beats = 4.0;
        track.regions.push(clip);
        let mut project = Project::empty();
        project.tracks.clear();
        project.tracks.push(track);

        let samples = render_of(&project, 8.0);
        let rate = OFFLINE_RATE as usize;
        let segment = |start: usize| &samples[start * 2..(start + rate / 4) * 2];
        let first = segment(rate / 4);
        assert!(first.iter().any(|sample| sample.abs() > 0.01));
        assert_eq!(first, segment(rate + rate / 4), "first loop repeat");
        assert_eq!(first, segment(2 * rate + rate / 4), "second loop repeat");
        assert!(
            segment(3 * rate + rate / 4)
                .iter()
                .all(|sample| sample.abs() < 1e-6),
            "audio stops after the loop end"
        );
    }

    #[test]
    fn a_cancelled_offline_render_gives_no_frames() {
        let p = one_note_project();
        let total = frames_between(&p, 0.0, 2.0, OFFLINE_RATE);
        let cancel = AtomicBool::new(true);
        let rendered = AtomicU64::new(0);
        let out = render(p.clone(), OFFLINE_RATE, total, &rendered, &cancel);
        assert!(matches!(out, Ok(None)), "cancelled before any frame");
        assert_eq!(rendered.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn an_offline_bounce_writes_its_span_and_leaves_the_project_alone() {
        let mut p = one_note_project();
        p.position_beats = 0.5;
        p.cycle = true;
        p.metronome = true;
        let before = (p.playing, p.position_beats, p.cycle, p.metronome);
        let dir =
            std::env::temp_dir().join(format!("prowave-offline-bounce-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder for the test");
        let path = dir.join("bounce.wav");

        let mut running = Bounce::start(None, &mut p, 0.0, 2.0, path.clone()).expect("it starts");
        assert!(!running.is_realtime(), "offline by default");
        assert_eq!(
            (p.playing, p.position_beats, p.cycle, p.metronome),
            before,
            "the transport is not touched"
        );
        let mut polls = 0u32;
        while running.advance(&p) {
            polls += 1;
            assert!(polls < 10_000, "the bounce ends");
            std::thread::sleep(Duration::from_millis(2));
        }
        let done = running
            .finish(None, &mut p, true)
            .expect("it finishes")
            .expect("it was not cancelled");
        assert_eq!(done.path, path);
        assert!(done.placeable, "the whole project is what was bounced");
        let frames = frames_between(&p, 0.0, 2.0, OFFLINE_RATE);
        let len = std::fs::metadata(&path).expect("the file exists").len();
        assert_eq!(
            len,
            44 + frames * 8,
            "a 32-bit float stereo WAV of the span"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_offline_track_bounce_solos_nothing_in_the_project() {
        let mut p = one_note_project();
        p.add_track(TrackKind::Instrument);
        p.tracks[1].solo = true;
        let dir = std::env::temp_dir().join(format!("prowave-offline-solo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder for the test");
        let running =
            Bounce::start_track(None, &mut p, 0, 0.0, 2.0, dir.join("solo.wav")).expect("starts");
        let solos: Vec<bool> = p.tracks.iter().map(|t| t.solo).collect();
        assert_eq!(solos, [false, true], "the track is soloed only in the copy");
        drop(running);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// How much faster than real time an offline bounce of the demo song renders. Run with
    /// `cargo test --release -p prowave-app offline_speed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn offline_speed() {
        let p = Project::demo();
        let end = p
            .tracks
            .iter()
            .flat_map(|t| t.regions.iter())
            .map(|r| p.region_end_beats(r))
            .fold(0.0, f64::max);
        let secs = p.tempo_map().seconds_at(end);
        let started = Instant::now();
        let frames = render_of(&p, end);
        let took = started.elapsed().as_secs_f64();
        println!(
            "offline: {secs:.1} s of song in {took:.2} s = {:.1}x real time ({} frames)",
            secs / took,
            frames.len() / 2
        );
    }
    #[test]
    fn an_offline_bounce_is_silent_after_a_trimmed_audio_region_ends() {
        use std::sync::{Arc, OnceLock};

        let dir = tempfile::tempdir().expect("a temporary audio folder");
        let wav = dir.path().join("long.wav");
        let rate = OFFLINE_RATE as usize;
        let source: Vec<f32> = (0..rate * 3)
            .map(|i| ((i % 997) as f32 / 997.0 - 0.5) * 0.8)
            .collect();
        prowave_engine::stems::write_wav_stereo(&wav, &source, &source, OFFLINE_RATE)
            .expect("write the source audio");
        let file = prowave_engine::AudioFile::open(&wav).expect("open the source audio");
        let mut track = Track::new("Audio", TrackKind::Audio);
        let mut clip = region("Audio", 1.0, Vec::new());
        clip.len_bars = 0.5;
        clip.audio = Some(crate::model::AudioRegion::whole(
            file,
            Arc::new(OnceLock::new()),
        ));
        track.regions.push(clip);
        let mut project = Project::empty();
        project.tracks.clear();
        project.tracks.push(track);

        let samples = render_of(&project, 8.0);
        assert!(
            samples[..rate * 2].iter().any(|s| s.abs() > 0.01),
            "the trimmed region plays inside its bounds"
        );
        assert!(
            samples[rate * 2..].iter().all(|&s| s == 0.0),
            "the bounce must be silent after the region's visual end"
        );
    }
}
