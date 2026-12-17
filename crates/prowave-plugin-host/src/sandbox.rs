//! A plug-in in a process of its own (Logic does this for Audio Units on Apple silicon): if the
//! plug-in crashes or hangs, the process dies or falls behind, and Pro Wave goes on with the
//! sound passing through the slot.
//!
//! Two halves, both here. [`Remote`] is the side inside Pro Wave. [`serve`] is the plug-in's
//! process: it loads the plug-in the ordinary way ([`crate::load`]) and answers.
//!
//! **Sound** crosses in shared memory. LV2 and LADSPA submit a block and read its answer one
//! block later, without waiting in real time. Other formats preserve the same-block exchange,
//! spinning at most [`WAIT`] for an answer. A slow plug-in passes dry and is not given a new
//! block until it catches up. The real-time path does not allocate or take a lock.
//!
//! **Everything else** (parameters, state, the window) is lines of text on the process's pipes:
//! a request gets one answer (`r` lines), and the process reports what changes on its own (`e`
//! lines: a parameter its window moved, its latency, its window closing). The process ends when
//! its input closes, so it never outlives Pro Wave.
use crate::{
    push_gesture, Error, ParamGesture, ParamInfo, PluginCategory, PluginInfo, GESTURE_CAPACITY,
    MAX_CHANGES, MAX_MIDI_EVENTS,
};
use std::cell::UnsafeCell;
use std::collections::{HashMap, VecDeque};
use std::ffi::{CString, OsString};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The largest block that crosses in one exchange.
pub(crate) const MAX_BLOCK: usize = 1024;
/// How long the audio thread waits for a block before it passes dry.
const WAIT: Duration = Duration::from_millis(40);
/// How long an offline render waits for one block. Offline nothing is real time, so the wait
/// is as long as the plug-in needs; this cap only stops a plug-in that has hung (without dying)
/// from holding the render forever. A plug-in that died is given up at once.
const OFFLINE_WAIT: Duration = Duration::from_secs(30);
/// How long a plug-in may take to load in its process.
const START: Duration = Duration::from_secs(30);
/// How long a request on the pipes may take.
const ANSWER: Duration = Duration::from_secs(3);
/// How often the plug-in's process looks for parameters that moved, and runs its idle work.
const TICK: Duration = Duration::from_millis(33);

/// What both processes map. Only atomics and plain numbers: either side may stop at any point.
#[repr(C)]
struct Shared {
    /// The number of the block the audio thread asked for, and of the last one done.
    asked: AtomicU32,
    done: AtomicU32,
    frames: AtomicU32,
    reset: AtomicU32,
    quit: AtomicU32,
    change_count: AtomicU32,
    /// Parameter index, position as `f32` bits.
    changes: [[AtomicU32; 2]; MAX_CHANGES],
    midi_count: AtomicU32,
    midi_events: [[AtomicU32; 2]; MAX_MIDI_EVENTS],
    /// The block: sound in, the plug-in's sound out, as `f32` bits.
    audio: [[AtomicU32; MAX_BLOCK]; 2],
    /// Where the song is at the block's first frame ([`crate::SongPosition::to_words`]).
    position: [AtomicU64; crate::song_position::WORDS],
}

fn pack_midi(ev: &crate::MidiEvent) -> [u32; 2] {
    match *ev {
        crate::MidiEvent::NoteOn {
            time,
            channel,
            note,
            velocity,
        } => [
            ((channel as u32 & 0xFF) << 16) | (time & 0xFFFF),
            (note as u32) | ((velocity as u32) << 8),
        ],
        crate::MidiEvent::NoteOff {
            time,
            channel,
            note,
            velocity,
        } => [
            (1u32 << 24) | ((channel as u32 & 0xFF) << 16) | (time & 0xFFFF),
            (note as u32) | ((velocity as u32) << 8),
        ],
        crate::MidiEvent::PitchBend {
            time,
            channel,
            value,
        } => [
            (2u32 << 24) | ((channel as u32 & 0xFF) << 16) | (time & 0xFFFF),
            value as u32,
        ],
        crate::MidiEvent::ControlChange {
            time,
            channel,
            controller,
            value,
        } => [
            (3u32 << 24) | ((channel as u32 & 0xFF) << 16) | (time & 0xFFFF),
            (controller as u32) | ((value as u32) << 8),
        ],
        crate::MidiEvent::Aftertouch {
            time,
            channel,
            pressure,
        } => [
            (4u32 << 24) | ((channel as u32 & 0xFF) << 16) | (time & 0xFFFF),
            pressure as u32,
        ],
        crate::MidiEvent::NoteExpression {
            time,
            channel,
            note,
            kind,
            value,
        } => {
            use crate::NoteExpressionKind::*;
            let kind = match kind {
                Tuning => 5,
                Brightness => 6,
                Pressure => 7,
            };
            [
                (kind << 24) | (u32::from(channel) << 16) | (time & 0xFFFF),
                u32::from(note) | (u32::from(value as u16) << 8),
            ]
        }
    }
}

fn unpack_midi(packed: [u32; 2]) -> Option<crate::MidiEvent> {
    let kind = (packed[0] >> 24) as u8;
    let channel = ((packed[0] >> 16) & 0xFF) as u8;
    let time = packed[0] & 0xFFFF;
    match kind {
        0 => Some(crate::MidiEvent::NoteOn {
            time,
            channel,
            note: (packed[1] & 0xFF) as u8,
            velocity: ((packed[1] >> 8) & 0xFF) as u8,
        }),
        1 => Some(crate::MidiEvent::NoteOff {
            time,
            channel,
            note: (packed[1] & 0xFF) as u8,
            velocity: ((packed[1] >> 8) & 0xFF) as u8,
        }),
        2 => Some(crate::MidiEvent::PitchBend {
            time,
            channel,
            value: (packed[1] & 0x3FFF) as u16,
        }),
        3 => Some(crate::MidiEvent::ControlChange {
            time,
            channel,
            controller: (packed[1] & 0xFF) as u8,
            value: ((packed[1] >> 8) & 0xFF) as u8,
        }),
        4 => Some(crate::MidiEvent::Aftertouch {
            time,
            channel,
            pressure: (packed[1] & 0xFF) as u8,
        }),
        5..=7 => Some(crate::MidiEvent::NoteExpression {
            time,
            channel,
            note: (packed[1] & 0xFF) as u8,
            kind: match kind {
                5 => crate::NoteExpressionKind::Tuning,
                6 => crate::NoteExpressionKind::Brightness,
                _ => crate::NoteExpressionKind::Pressure,
            },
            value: (packed[1] >> 8) as i16,
        }),
        _ => None,
    }
}

/// The shared memory, mapped. `owner` made it and takes its name away at the end.
struct Map {
    shared: *mut Shared,
    name: CString,
    owner: bool,
}

// SAFETY: `shared` points to a mapping that lives as long as `Map`, and `Shared` is all atomics.
unsafe impl Send for Map {}
// SAFETY: as above.
unsafe impl Sync for Map {}

impl Map {
    fn open(name: &str, create: bool) -> Option<Map> {
        let name = CString::new(name).ok()?;
        let size = std::mem::size_of::<Shared>();
        let flags = if create {
            libc::O_CREAT | libc::O_EXCL | libc::O_RDWR
        } else {
            libc::O_RDWR
        };
        // SAFETY: `name` is NUL-terminated; the mode is the variadic argument `shm_open` reads
        // when it creates. A new object is zero-filled by `ftruncate`, and all-zero is a valid
        // `Shared`.
        unsafe {
            let fd = libc::shm_open(name.as_ptr(), flags, 0o600 as libc::c_uint);
            if fd < 0 {
                return None;
            }
            if create && libc::ftruncate(fd, size as libc::off_t) != 0 {
                libc::close(fd);
                libc::shm_unlink(name.as_ptr());
                return None;
            }
            let at = libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            );
            libc::close(fd);
            if at == libc::MAP_FAILED {
                if create {
                    libc::shm_unlink(name.as_ptr());
                }
                return None;
            }
            Some(Map {
                shared: at.cast(),
                name,
                owner: create,
            })
        }
    }

    fn get(&self) -> &Shared {
        // SAFETY: the mapping lives as long as `self` and is at least one `Shared` long.
        unsafe { &*self.shared }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        // SAFETY: the mapping was made by `open` with this size; the name is ours to remove.
        unsafe {
            libc::munmap(self.shared.cast(), std::mem::size_of::<Shared>());
            if self.owner {
                libc::shm_unlink(self.name.as_ptr());
            }
        }
    }
}

/// The named semaphore that wakes the plug-in's audio thread.
struct Wake {
    sem: *mut libc::sem_t,
    name: CString,
    owner: bool,
}

// SAFETY: a POSIX semaphore may be posted and waited on from any thread.
unsafe impl Send for Wake {}
// SAFETY: as above.
unsafe impl Sync for Wake {}

impl Wake {
    fn open(name: &str, create: bool) -> Option<Wake> {
        let name = CString::new(name).ok()?;
        // SAFETY: `name` is NUL-terminated; the mode and first value are the variadic arguments
        // `sem_open` reads when it creates.
        let sem = unsafe {
            if create {
                libc::sem_open(
                    name.as_ptr(),
                    libc::O_CREAT | libc::O_EXCL,
                    0o600 as libc::c_uint,
                    0 as libc::c_uint,
                )
            } else {
                libc::sem_open(name.as_ptr(), 0)
            }
        };
        (sem != libc::SEM_FAILED).then_some(Wake {
            sem,
            name,
            owner: create,
        })
    }

    fn post(&self) {
        // SAFETY: `sem` is open until `drop`.
        unsafe { libc::sem_post(self.sem) };
    }

    /// Consumes one post without waiting; true if there was one.
    fn try_wait(&self) -> bool {
        // SAFETY: `sem` is open until `drop`.
        unsafe { libc::sem_trywait(self.sem) == 0 }
    }

    /// Waits up to `dur` for a post; true if one arrived.
    fn wait_timeout(&self, dur: Duration) -> bool {
        let deadline = Instant::now() + dur;
        loop {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let until = std::time::SystemTime::now() + (deadline - now);
            let since = match until.duration_since(std::time::UNIX_EPOCH) {
                Ok(since) => since,
                Err(_) => return false,
            };
            let ts = libc::timespec {
                tv_sec: since.as_secs() as libc::time_t,
                tv_nsec: since.subsec_nanos() as libc::c_long,
            };
            // `sem_timedwait` measures its absolute deadline on `CLOCK_REALTIME`, so a
            // backward jump of the wall clock while this call waits can extend that
            // single wait until the clock catches up again. The callers re-check
            // their own `Instant` deadline after every slice and only wait a few
            // milliseconds at a time. `sem_clockwait(..., CLOCK_MONOTONIC, ...)`
            // would avoid the caveat, but the pinned libc binding does not expose it
            // for Linux yet.
            // SAFETY: `sem` is open until `drop`; `ts` is a valid absolute deadline.
            let result = unsafe { libc::sem_timedwait(self.sem, &ts) };
            if result == 0 {
                return true;
            }
            match std::io::Error::last_os_error().raw_os_error() {
                Some(code) if code == libc::EINTR => continue,
                _ => return false,
            }
        }
    }

    /// Waits until the other side posts (an interrupted wait starts again).
    fn wait(&self) {
        // SAFETY: `sem` is open until `drop`.
        while unsafe { libc::sem_wait(self.sem) } != 0 {
            if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                break;
            }
        }
    }
}

impl Drop for Wake {
    fn drop(&mut self) {
        // SAFETY: `sem` came from `sem_open`; the name is ours to remove.
        unsafe {
            libc::sem_close(self.sem);
            if self.owner {
                libc::sem_unlink(self.name.as_ptr());
            }
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok())
        .collect()
}

/// A text for one field of a line: tabs and line ends become spaces.
fn field(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

// ---- Inside Pro Wave ------------------------------------------------------------------------

/// What the thread that reads the process's output shares with [`Remote`].
struct Mirror {
    values: Mutex<Vec<f32>>,
    gestures: Mutex<VecDeque<ParamGesture>>,
    latency: AtomicUsize,
    dead: AtomicBool,
    editor_open: AtomicBool,
    power_clicks: AtomicU32,
}

struct Pipes {
    child: Child,
    input: ChildStdin,
    answers: Receiver<String>,
}

/// What the audio thread keeps for the plug-in.
struct AudioSide {
    /// A block was not answered in time; none is sent until the plug-in has caught up.
    behind: bool,
    pending: usize,
    changes: [(u32, f32); MAX_CHANGES],
    pending_midi: usize,
    midi_events: [crate::MidiEvent; MAX_MIDI_EVENTS],
    /// Offline rendering: wait for every answer (see [`OFFLINE_WAIT`]) instead of passing late
    /// blocks dry.
    offline: bool,
    /// Where the song is at the next block's first frame.
    position: crate::SongPosition,
    pipeline: Option<Box<Pipeline>>,
}

/// One block of storage swaps from delayed dry output to incoming audio as it is consumed.
/// This preserves a fixed delay even when the caller splits a block across several calls.
struct Pipeline {
    dry: [Vec<f32>; 2],
    frames: usize,
    queued: bool,
    wet: bool,
}

impl Pipeline {
    fn new(block: usize) -> Box<Self> {
        Box::new(Self {
            dry: [vec![0.0; block], vec![0.0; block]],
            frames: 0,
            queued: false,
            wet: false,
        })
    }

    fn reset(&mut self) {
        self.dry[0].fill(0.0);
        self.dry[1].fill(0.0);
        self.frames = 0;
        self.queued = false;
        self.wet = false;
    }
}

/// A plug-in running in its own process, seen from Pro Wave.
pub(crate) struct Remote {
    info: PluginInfo,
    params: Vec<ParamInfo>,
    has_editor: bool,
    mirror: Arc<Mirror>,
    /// The plug-in's wording of each parameter, for the position it was asked at.
    texts: Mutex<HashMap<usize, (u32, String)>>,
    pipes: Mutex<Pipes>,
    map: Map,
    wake: Wake,
    /// The semaphore the plug-in posts when a block is done (the host sleeps on it
    /// instead of spinning while the other core computes).
    done_wake: Wake,
    pipeline_block: usize,
    audio: UnsafeCell<AudioSide>,
}

// SAFETY: `audio` is used only by the one `RemoteProcessor` being played (the engine plays one
// handle at a time, and its methods take `&mut self`); everything else is a `Mutex`, an atomic
// or immutable.
unsafe impl Send for Remote {}
// SAFETY: as above.
unsafe impl Sync for Remote {}

/// A number for this process's next plug-in, for the names of what it shares.
fn next_number() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Remote {
    pub(crate) fn start(
        info: &PluginInfo,
        rate: f64,
        block: usize,
        program: &Path,
    ) -> Result<Arc<Remote>, Error> {
        let fail = |why: &str| Error::Process(why.to_string());
        // macOS allows 31 characters in these names.
        let tag = format!("{}-{}", std::process::id(), next_number());
        let (map_name, wake_name, done_name) = (
            format!("/pwm-{tag}"),
            format!("/pws-{tag}"),
            format!("/pwd-{tag}"),
        );
        let map = Map::open(&map_name, true).ok_or_else(|| fail("no shared memory"))?;
        let wake = Wake::open(&wake_name, true).ok_or_else(|| fail("no semaphore"))?;
        let done_wake = Wake::open(&done_name, true).ok_or_else(|| fail("no semaphore"))?;
        let mut child = Command::new(program)
            .arg(crate::HOST_ARG)
            .arg(info.format.name())
            .arg(&info.id)
            .arg(rate.to_string())
            .arg(block.to_string())
            .arg(&map_name)
            .arg(&wake_name)
            .arg(&done_name)
            .arg(&info.name)
            .arg(&info.path)
            .arg(info.category.name())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Silent by default; PROWAVE_PLUGIN_STDERR=1 lets a plug-in process explain a crash.
            .stderr(if std::env::var_os("PROWAVE_PLUGIN_STDERR").is_some() {
                Stdio::inherit()
            } else {
                Stdio::null()
            })
            .spawn()
            .map_err(|e| fail(&e.to_string()))?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(fail("no pipes"));
        };
        let mirror = Arc::new(Mirror {
            values: Mutex::new(Vec::new()),
            gestures: Mutex::new(VecDeque::with_capacity(GESTURE_CAPACITY)),
            latency: AtomicUsize::new(0),
            dead: AtomicBool::new(false),
            editor_open: AtomicBool::new(false),
            power_clicks: AtomicU32::new(0),
        });
        let (tx, answers) = std::sync::mpsc::channel();
        let for_reader = Arc::clone(&mirror);
        std::thread::spawn(move || read_output(output, &for_reader, &tx));

        // The process says what it loaded: `ready`, its parameters, `end`; or `fail`.
        let mut pipes = Pipes {
            child,
            input,
            answers,
        };
        let deadline = Instant::now() + START;
        let next = || {
            let left = deadline.saturating_duration_since(Instant::now());
            pipes.answers.recv_timeout(left).ok()
        };
        let stop = |pipes: &mut Pipes, error: Error| {
            let _ = pipes.child.kill();
            let _ = pipes.child.wait();
            error
        };
        let Some(first) = next() else {
            return Err(stop(&mut pipes, fail("the plug-in did not load in time")));
        };
        let mut parts = first.split('\t');
        match parts.next() {
            Some("ready") => {}
            Some("fail") => {
                let why = parts.next().unwrap_or("it did not say why").to_string();
                return Err(stop(&mut pipes, Error::Process(why)));
            }
            _ => return Err(stop(&mut pipes, fail("an answer that makes no sense"))),
        }
        let latency = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let has_editor = parts.next() == Some("1");
        let mut params = Vec::new();
        let mut values = Vec::new();
        loop {
            let Some(line) = next() else {
                return Err(stop(&mut pipes, fail("the parameters did not come")));
            };
            let mut parts = line.split('\t');
            match parts.next() {
                Some("end") => break,
                Some("param") if params.len() < crate::MAX_PARAMS => {
                    let mut number = || parts.next().and_then(|n| n.parse::<f32>().ok());
                    let (default, value) = (number().unwrap_or(0.0), number().unwrap_or(0.0));
                    params.push(ParamInfo {
                        name: parts.next().unwrap_or_default().to_string(),
                        default,
                    });
                    values.push(value);
                }
                _ => {}
            }
        }
        if let Ok(mut known) = mirror.values.lock() {
            *known = values;
        }
        mirror.latency.store(latency, Ordering::Relaxed);
        let pipelined = matches!(info.format, crate::Format::Lv2 | crate::Format::Ladspa);
        Ok(Arc::new(Remote {
            info: info.clone(),
            params,
            has_editor,
            mirror,
            texts: Mutex::default(),
            pipes: Mutex::new(pipes),
            map,
            wake,
            done_wake,
            pipeline_block: if pipelined { block } else { 0 },
            audio: UnsafeCell::new(AudioSide {
                behind: false,
                pending: 0,
                changes: [(0, 0.0); MAX_CHANGES],
                pending_midi: 0,
                midi_events: [crate::MidiEvent::NoteOff {
                    time: 0,
                    channel: 0,
                    note: 0,
                    velocity: 0,
                }; MAX_MIDI_EVENTS],
                offline: false,
                position: crate::SongPosition::default(),
                pipeline: pipelined.then(|| Pipeline::new(block)),
            }),
        }))
    }

    /// Sends one line; with `answer`, waits for the process's answer to it.
    fn send(&self, line: &str, answer: bool) -> Option<String> {
        if self.crashed() {
            return None;
        }
        let mut pipes = self.pipes.lock().ok()?;
        // An answer that came too late for its request is not this one's.
        while pipes.answers.try_recv().is_ok() {}
        writeln!(pipes.input, "{line}").ok()?;
        pipes.input.flush().ok()?;
        if answer {
            pipes.answers.recv_timeout(ANSWER).ok()
        } else {
            None
        }
    }

    pub(crate) fn info(&self) -> &PluginInfo {
        &self.info
    }

    pub(crate) fn params(&self) -> &[ParamInfo] {
        &self.params
    }

    pub(crate) fn param(&self, index: usize) -> f32 {
        self.mirror
            .values
            .lock()
            .ok()
            .and_then(|v| v.get(index).copied())
            .unwrap_or(0.0)
    }

    pub(crate) fn set_param(&self, index: usize, norm: f32) {
        if index >= self.params.len() || !norm.is_finite() {
            return;
        }
        let norm = norm.clamp(0.0, 1.0);
        if let Ok(mut values) = self.mirror.values.lock() {
            values[index] = norm;
        }
        self.send(&format!("set\t{index}\t{norm}"), false);
    }

    pub(crate) fn param_text(&self, index: usize) -> String {
        if index >= self.params.len() {
            return String::new();
        }
        let value = self.param(index);
        if let Ok(texts) = self.texts.lock() {
            if let Some((at, text)) = texts.get(&index) {
                if *at == value.to_bits() {
                    return text.clone();
                }
            }
        }
        let text = self
            .send(&format!("text\t{index}\t{value}"), true)
            .and_then(|answer| answer.strip_prefix("ok\t").map(str::to_string))
            .unwrap_or_default();
        if let Ok(mut texts) = self.texts.lock() {
            texts.insert(index, (value.to_bits(), text.clone()));
        }
        text
    }

    pub(crate) fn latency_samples(&self) -> usize {
        self.pipeline_block + self.mirror.latency.load(Ordering::Relaxed)
    }

    pub(crate) fn save_state(&self) -> Option<Vec<u8>> {
        let answer = self.send("save", true)?;
        unhex(answer.strip_prefix("ok\t")?)
    }

    pub(crate) fn load_state(&self, state: &[u8]) -> bool {
        // The process reports the parameters the state moved, as it does any other move.
        self.send(&format!("load\t{}", hex(state)), true).as_deref() == Some("ok")
    }

    /// Nothing to do here: the plug-in's main-thread work runs in its process.
    pub(crate) fn idle(&self) {}

    pub(crate) fn crashed(&self) -> bool {
        self.mirror.dead.load(Ordering::Relaxed)
    }

    pub(crate) fn has_editor(&self) -> bool {
        self.has_editor && !self.crashed()
    }

    pub(crate) fn open_editor(&self, title: &str, bypassed: bool) {
        let power = u8::from(!bypassed);
        self.send(&format!("editor\topen\t{power}\t{}", field(title)), false);
    }

    pub(crate) fn close_editor(&self) {
        self.send("editor\tclose", false);
    }

    pub(crate) fn editor_open(&self) -> bool {
        !self.crashed() && self.mirror.editor_open.load(Ordering::Relaxed)
    }

    pub(crate) fn take_power_click(&self) -> bool {
        self.mirror.power_clicks.swap(0, Ordering::Relaxed) % 2 == 1
    }

    pub(crate) fn take_gestures(&self) -> Vec<ParamGesture> {
        self.mirror
            .gestures
            .lock()
            .map_or_else(|_| Vec::new(), |mut events| events.drain(..).collect())
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.map.get().quit.store(1, Ordering::Release);
        self.wake.post();
        if let Ok(pipes) = self.pipes.get_mut() {
            let _ = writeln!(pipes.input, "quit");
            let _ = pipes.input.flush();
            // A plug-in may take its time to close, or never do: it gets a moment, not more.
            let until = Instant::now() + Duration::from_millis(500);
            while Instant::now() < until && matches!(pipes.child.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = pipes.child.kill();
            let _ = pipes.child.wait();
        }
    }
}

/// Reads what the process writes until it ends: answers go to the request waiting for one,
/// the rest is kept in `mirror`.
fn read_output(output: std::process::ChildStdout, mirror: &Mirror, answers: &Sender<String>) {
    for line in BufReader::new(output).lines() {
        let Ok(line) = line else {
            break;
        };
        if let Some(answer) = line.strip_prefix("r\t") {
            let _ = answers.send(answer.to_string());
            continue;
        }
        let Some(event) = line.strip_prefix("e\t") else {
            continue;
        };
        let mut parts = event.split('\t');
        let kind = parts.next();
        let mut number = || parts.next().and_then(|n| n.parse::<f32>().ok());
        match kind {
            Some("begin" | "move" | "end") => {
                let Some(index) = number()
                    .filter(|i| *i >= 0.0 && *i < crate::MAX_PARAMS as f32)
                    .map(|i| i as usize)
                else {
                    continue;
                };
                let event = match kind {
                    Some("begin") => ParamGesture::Begin(index),
                    Some("end") => ParamGesture::End(index),
                    _ => {
                        let Some(value) = number().filter(|v| v.is_finite()) else {
                            continue;
                        };
                        let value = value.clamp(0.0, 1.0);
                        if let Ok(mut values) = mirror.values.lock() {
                            if let Some(known) = values.get_mut(index) {
                                *known = value;
                            }
                        }
                        ParamGesture::Move(index, value)
                    }
                };
                if let Ok(mut events) = mirror.gestures.lock() {
                    push_gesture(&mut events, event);
                }
            }
            Some("param") => {
                if let (Some(index), Some(value), Ok(mut values)) =
                    (number(), number(), mirror.values.lock())
                {
                    if let Some(slot) = values.get_mut(index as usize) {
                        *slot = value.clamp(0.0, 1.0);
                    }
                }
            }
            Some("latency") => {
                if let Some(samples) = number() {
                    mirror.latency.store(samples as usize, Ordering::Relaxed);
                }
            }
            Some("editor") => {
                let open = number() == Some(1.0);
                mirror.editor_open.store(open, Ordering::Relaxed);
            }
            Some("power") => {
                mirror.power_clicks.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }
    mirror.editor_open.store(false, Ordering::Relaxed);
    mirror.dead.store(true, Ordering::Release);
}

/// The audio thread's handle on a plug-in in its own process.
#[derive(Clone)]
pub(crate) struct RemoteProcessor(Arc<Remote>);

impl RemoteProcessor {
    pub(crate) fn new(remote: &Arc<Remote>) -> Self {
        Self(Arc::clone(remote))
    }

    fn audio(&mut self) -> &mut AudioSide {
        // SAFETY: only the audio thread reaches `audio`, through the one handle being played
        // (see `Remote`), and `&mut self` keeps this handle to one caller.
        unsafe { &mut *self.0.audio.get() }
    }

    pub(crate) fn push_midi(&mut self, event: crate::MidiEvent) {
        let audio = self.audio();
        if audio.pending_midi < MAX_MIDI_EVENTS {
            audio.midi_events[audio.pending_midi] = event;
            audio.pending_midi += 1;
        }
    }

    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.process_events(left, right, &[]);
    }

    pub(crate) fn process_events(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        events: &[crate::MidiEvent],
    ) {
        let remote = Arc::as_ptr(&self.0);
        let audio = self.audio();
        // SAFETY: `remote` points into the `Arc` this handle holds.
        let remote = unsafe { &*remote };
        if let Some(mut pipeline) = audio.pipeline.take() {
            Self::process_pipeline(remote, audio, &mut pipeline, left, right);
            audio.pipeline = Some(pipeline);
            return;
        }
        let shared = remote.map.get();
        let frames = left.len().min(right.len()).min(MAX_BLOCK);
        if frames == 0 || remote.crashed() {
            return;
        }
        let asked = shared.asked.load(Ordering::Relaxed);
        if audio.behind {
            if shared.done.load(Ordering::Acquire) != asked {
                return;
            }
            audio.behind = false;
        }
        let asked = Self::submit(remote, audio, &left[..frames], &right[..frames], events);
        if !Self::answer_ready(remote, asked, audio.offline) {
            audio.behind = true;
            return;
        }
        for (i, (l, r)) in left
            .iter_mut()
            .zip(right.iter_mut())
            .enumerate()
            .take(frames)
        {
            *l = Self::sample(shared, 0, i);
            *r = Self::sample(shared, 1, i);
        }
    }

    fn process_pipeline(
        remote: &Remote,
        audio: &mut AudioSide,
        pipeline: &mut Pipeline,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let shared = remote.map.get();
        for (left, right) in left.iter_mut().zip(right) {
            let frame = pipeline.frames;
            if frame == 0 {
                let asked = shared.asked.load(Ordering::Relaxed);
                pipeline.wet = pipeline.queued
                    && (if audio.offline {
                        Self::answer_ready(remote, asked, true)
                    } else {
                        shared.done.load(Ordering::Acquire) == asked
                    });
            }
            let dry_l = std::mem::replace(&mut pipeline.dry[0][frame], *left);
            let dry_r = std::mem::replace(&mut pipeline.dry[1][frame], *right);
            *left = if pipeline.wet {
                Self::sample(shared, 0, frame)
            } else {
                dry_l
            };
            *right = if pipeline.wet {
                Self::sample(shared, 1, frame)
            } else {
                dry_r
            };
            pipeline.frames += 1;
            if pipeline.frames == remote.pipeline_block {
                pipeline.queued = !remote.crashed()
                    && shared.done.load(Ordering::Acquire) == shared.asked.load(Ordering::Relaxed);
                if pipeline.queued {
                    let [left, right] = &pipeline.dry;
                    Self::submit(remote, audio, left, right, &[]);
                }
                pipeline.frames = 0;
            }
        }
    }

    fn submit(
        remote: &Remote,
        audio: &mut AudioSide,
        left: &[f32],
        right: &[f32],
        events: &[crate::MidiEvent],
    ) -> u32 {
        let shared = remote.map.get();
        for (slot, (index, norm)) in shared.changes.iter().zip(&audio.changes[..audio.pending]) {
            slot[0].store(*index, Ordering::Relaxed);
            slot[1].store(norm.to_bits(), Ordering::Relaxed);
        }
        shared
            .change_count
            .store(audio.pending as u32, Ordering::Relaxed);
        audio.pending = 0;
        let mut m = audio.pending_midi;
        for &ev in events {
            if m < MAX_MIDI_EVENTS {
                audio.midi_events[m] = ev;
                m += 1;
            }
        }
        audio.pending_midi = 0;
        for (slot, ev) in shared.midi_events.iter().zip(&audio.midi_events[..m]) {
            let packed = pack_midi(ev);
            slot[0].store(packed[0], Ordering::Relaxed);
            slot[1].store(packed[1], Ordering::Relaxed);
        }
        shared.midi_count.store(m as u32, Ordering::Relaxed);
        for (i, (l, r)) in left.iter().zip(right.iter()).enumerate() {
            shared.audio[0][i].store(l.to_bits(), Ordering::Relaxed);
            shared.audio[1][i].store(r.to_bits(), Ordering::Relaxed);
        }
        for (slot, word) in shared.position.iter().zip(audio.position.to_words()) {
            slot.store(word, Ordering::Relaxed);
        }
        shared.frames.store(left.len() as u32, Ordering::Relaxed);
        let asked = shared.asked.load(Ordering::Relaxed).wrapping_add(1);
        shared.asked.store(asked, Ordering::Release);
        remote.wake.post();
        asked
    }

    fn answer_ready(remote: &Remote, asked: u32, offline: bool) -> bool {
        let shared = remote.map.get();
        let limit = if offline { OFFLINE_WAIT } else { WAIT };
        let started = Instant::now();
        let mut spins = 0u32;
        // The answer takes about a thread switch for a fast plug-in: spin briefly
        // for it, then sleep on the done semaphore instead of burning this core
        // while the other process computes. Offline rendering waits the same way
        // (its limit is just much longer); a plug-in that died or hung for the
        // limit is given up and the block passes dry.
        while shared.done.load(Ordering::Acquire) != asked {
            if spins < 4096 {
                std::hint::spin_loop();
                spins = spins.wrapping_add(1);
                continue;
            }
            let elapsed = started.elapsed();
            if elapsed >= limit || remote.crashed() {
                return false;
            }
            let slice = (limit - elapsed).min(Duration::from_millis(2));
            let _ = remote.done_wake.wait_timeout(slice);
        }
        if spins < 4096 {
            // Answered during the spin: consume this block's post if it already
            // landed, so the semaphore count cannot drift upward block by block.
            let _ = remote.done_wake.try_wait();
        }
        true
    }

    fn sample(shared: &Shared, channel: usize, index: usize) -> f32 {
        let sample = f32::from_bits(shared.audio[channel][index].load(Ordering::Relaxed));
        if sample.is_finite() {
            sample
        } else {
            0.0
        }
    }

    /// Offline rendering on or off: see [`AudioSide::offline`].
    pub(crate) fn set_offline(&mut self, offline: bool) {
        self.audio().offline = offline;
    }

    pub(crate) fn set_position(&mut self, pos: &crate::SongPosition) {
        self.audio().position = pos.sanitized();
    }

    pub(crate) fn set_param_norm(&mut self, index: usize, norm: f32) {
        if index >= self.0.params.len() || !norm.is_finite() {
            return;
        }
        let audio = self.audio();
        if audio.pipeline.is_some() {
            if let Some((_, value)) = audio.changes[..audio.pending]
                .iter_mut()
                .find(|(known, _)| *known == index as u32)
            {
                *value = norm.clamp(0.0, 1.0);
                return;
            }
        }
        if audio.pending < MAX_CHANGES {
            audio.changes[audio.pending] = (index as u32, norm.clamp(0.0, 1.0));
            audio.pending += 1;
        }
    }

    pub(crate) fn latency_samples(&self) -> usize {
        self.0.latency_samples()
    }

    pub(crate) fn reset(&mut self) {
        self.0.map.get().reset.store(1, Ordering::Release);
        if let Some(pipeline) = &mut self.audio().pipeline {
            pipeline.reset();
        }
    }
}

// ---- The plug-in's process ------------------------------------------------------------------

/// What the process writes to Pro Wave: its real output, kept apart from anything a plug-in
/// prints.
struct Out(Mutex<std::fs::File>);

impl Out {
    /// Takes the process's standard output for the protocol and points the plug-in's prints at
    /// standard error instead.
    fn take() -> Out {
        use std::os::fd::FromRawFd;
        // SAFETY: descriptors 1 and 2 are open in a process started with pipes; the copy of 1
        // is owned by the `File` made from it.
        let file = unsafe {
            let copy = libc::dup(1);
            libc::dup2(2, 1);
            std::fs::File::from_raw_fd(if copy < 0 { 1 } else { copy })
        };
        Out(Mutex::new(file))
    }

    fn line(&self, text: &str) {
        if let Ok(mut file) = self.0.lock() {
            let _ = writeln!(file, "{text}");
            let _ = file.flush();
        }
    }
}

/// The plug-in's audio thread: a block each time Pro Wave raises the semaphore.
fn serve_audio(
    map: &Map,
    wake: &Wake,
    done_wake: &Wake,
    mut processor: crate::LocalProcessor,
    block: usize,
) {
    // SAFETY: a plain request to the scheduler about the calling thread.
    #[cfg(target_os = "macos")]
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
    let shared = map.get();
    let mut left = vec![0.0f32; block];
    let mut right = vec![0.0f32; block];
    loop {
        wake.wait();
        if shared.quit.load(Ordering::Acquire) != 0 {
            return;
        }
        let asked = shared.asked.load(Ordering::Acquire);
        if asked == shared.done.load(Ordering::Relaxed) {
            continue;
        }
        if shared.reset.swap(0, Ordering::AcqRel) != 0 {
            processor.reset();
        }
        let changes = (shared.change_count.load(Ordering::Relaxed) as usize).min(MAX_CHANGES);
        for slot in &shared.changes[..changes] {
            processor.set_param_norm(
                slot[0].load(Ordering::Relaxed) as usize,
                f32::from_bits(slot[1].load(Ordering::Relaxed)),
            );
        }
        let mut words = [0u64; crate::song_position::WORDS];
        for (word, slot) in words.iter_mut().zip(&shared.position) {
            *word = slot.load(Ordering::Relaxed);
        }
        processor.set_position(&crate::SongPosition::from_words(words));
        let frames = (shared.frames.load(Ordering::Relaxed) as usize).min(block);
        for i in 0..frames {
            left[i] = f32::from_bits(shared.audio[0][i].load(Ordering::Relaxed));
            right[i] = f32::from_bits(shared.audio[1][i].load(Ordering::Relaxed));
        }
        let midi_n = (shared.midi_count.load(Ordering::Relaxed) as usize).min(MAX_MIDI_EVENTS);
        let mut midi_buf = [crate::MidiEvent::NoteOff {
            time: 0,
            channel: 0,
            note: 0,
            velocity: 0,
        }; MAX_MIDI_EVENTS];
        let mut midi_len = 0;
        for slot in &shared.midi_events[..midi_n] {
            if let Some(ev) = unpack_midi([
                slot[0].load(Ordering::Relaxed),
                slot[1].load(Ordering::Relaxed),
            ]) {
                midi_buf[midi_len] = ev;
                midi_len += 1;
            }
        }
        processor.process_events(
            &mut left[..frames],
            &mut right[..frames],
            &midi_buf[..midi_len],
        );
        for i in 0..frames {
            shared.audio[0][i].store(left[i].to_bits(), Ordering::Relaxed);
            shared.audio[1][i].store(right[i].to_bits(), Ordering::Relaxed);
        }
        shared.done.store(asked, Ordering::Release);
        done_wake.post();
    }
}

/// The plug-in's main thread, called again and again: Pro Wave's requests, then what changed.
struct Server {
    instance: crate::Instance,
    out: Arc<Out>,
    requests: Receiver<String>,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    name: String,
    latency: usize,
    /// Parameters Pro Wave just set: the plug-in may still report the old position for a
    /// moment, which must not travel back as a move.
    quiet: HashMap<usize, Instant>,
    last_tick: Instant,
    /// When the plug-in's parameters were last reported back to Pro Wave.
    last_refresh: Instant,
    #[cfg(target_os = "macos")]
    window: Option<crate::mac::Window>,
    #[cfg(target_os = "linux")]
    window: Option<crate::linux::Window>,
    /// A GtkUI editor (LV2) made its own window instead of the host's: the backend owns it.
    #[cfg(target_os = "linux")]
    gtk_open: bool,
    #[cfg(target_os = "windows")]
    window: Option<crate::windows::Window>,
}

impl Server {
    fn local(&self) -> Option<&crate::LocalInstance> {
        self.instance.local()
    }

    fn answer(&self, text: &str) {
        self.out.line(&format!("r\t{text}"));
    }

    fn request(&mut self, line: &str) {
        let mut parts = line.splitn(4, '\t');
        let (verb, a, b, c) = (parts.next(), parts.next(), parts.next(), parts.next());
        match verb {
            Some("set") => {
                let index = a.and_then(|n| n.parse::<usize>().ok());
                let norm = b.and_then(|n| n.parse::<f32>().ok());
                if let (Some(index), Some(norm)) = (index, norm) {
                    self.instance.set_param(index, norm);
                    self.quiet
                        .insert(index, Instant::now() + Duration::from_millis(250));
                }
            }
            Some("text") => {
                let index = a.and_then(|n| n.parse::<usize>().ok());
                let norm = b.and_then(|n| n.parse::<f32>().ok());
                let text = match (index, norm, self.local()) {
                    (Some(index), Some(norm), Some(local)) => {
                        field(&local.backend().main_text(index, norm))
                    }
                    _ => String::new(),
                };
                self.answer(&format!("ok\t{text}"));
            }
            Some("save") => match self.instance.save_state() {
                Some(state) => self.answer(&format!("ok\t{}", hex(&state))),
                None => self.answer("no"),
            },
            Some("load") => {
                let ok = a
                    .and_then(unhex)
                    .is_some_and(|state| self.instance.load_state(&state));
                // The state's positions are news to Pro Wave: forget what it was told.
                self.report_all();
                self.answer(if ok { "ok" } else { "no" });
            }
            Some("editor") => self.editor(a == Some("open"), b == Some("1"), c.unwrap_or("")),
            Some("quit") => std::process::exit(0),
            _ => {}
        }
    }

    fn report_all(&self) {
        for i in 0..self.instance.params().len() {
            self.out
                .line(&format!("e\tparam\t{i}\t{}", self.instance.param(i)));
        }
    }

    #[cfg(target_os = "macos")]
    fn editor(&mut self, open: bool, power: bool, title: &str) {
        let Some(local) = self.instance.local().cloned() else {
            return;
        };
        if open {
            if self.window.is_none() {
                let window = crate::mac::Window::new(&self.name);
                match local.backend().main_editor_open(window.parent()) {
                    Some((width, height)) => {
                        window.set_plugin_size(width, height);
                        self.window = Some(window);
                    }
                    None => return,
                }
            }
            if let Some(window) = &self.window {
                window.set_title(title);
                window.set_power(power);
                window.show();
                self.out.line("e\teditor\t1");
            }
        } else if let Some(window) = &self.window {
            window.hide();
            self.out.line("e\teditor\t0");
        }
    }

    #[cfg(target_os = "linux")]
    fn editor(&mut self, open: bool, power: bool, title: &str) {
        let Some(local) = self.instance.local().cloned() else {
            return;
        };
        // A GtkUI (LV2) makes its own top-level window: no host X11 window.
        if !open && self.gtk_open {
            local.backend().main_editor_close();
            self.gtk_open = false;
            self.out.line("e\teditor\t0");
            return;
        }
        if open {
            if local.backend().main_editor_is_gtk() {
                if !self.gtk_open {
                    if local.backend().main_editor_open_gtk(title).is_none() {
                        return;
                    }
                    self.gtk_open = true;
                }
                self.out.line("e\teditor\t1");
                return;
            }
            if self.window.is_none() {
                let Some(mut window) = crate::linux::Window::new(&self.name) else {
                    return;
                };
                match local.backend().main_editor_open(window.parent()) {
                    Some((width, height)) => {
                        window.set_plugin_size(width, height);
                        self.window = Some(window);
                    }
                    None => return,
                }
            }
            if let Some(window) = &mut self.window {
                window.set_title(title);
                window.set_power(power);
                window.show();
                self.out.line("e\teditor\t1");
            }
        } else if let Some(window) = &mut self.window {
            window.hide();
            self.out.line("e\teditor\t0");
        }
    }

    #[cfg(target_os = "windows")]
    fn editor(&mut self, _open: bool, _power: bool, _title: &str) {}

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    fn editor(&mut self, _open: bool, _power: bool, _title: &str) {}

    fn tick(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(window) = &mut self.window {
            let mut closed = false;
            window.tick(|| {
                closed = true;
            });
            if closed {
                window.hide();
                self.out.line("e\teditor\t0");
            }
        }
        // A GtkUI window closes itself in its own process: forward that (and a resize
        // the UI asked for) here, where the window's lifetime is decided.
        #[cfg(target_os = "linux")]
        if self.gtk_open {
            if let Some(local) = self.instance.local() {
                if local.backend().main_editor_gtk_closed() {
                    self.editor(false, false, "");
                } else if let Some(size) = local.backend().main_editor_resized() {
                    local.backend().main_editor_gtk_resize(size);
                }
            }
        }
        loop {
            match self.requests.try_recv() {
                Ok(line) => self.request(&line),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                // Pro Wave closed the pipe: it is gone, and so is this process.
                Err(std::sync::mpsc::TryRecvError::Disconnected) => std::process::exit(0),
            }
        }
        self.instance.idle();
        if self.last_tick.elapsed() < TICK {
            return;
        }
        self.last_tick = Instant::now();
        let now = Instant::now();
        self.quiet.retain(|_, until| *until > now);
        let mut refreshed = false;
        if let Some(local) = self.local() {
            for edit in local.take_gestures() {
                let event = match edit {
                    ParamGesture::Begin(index) => format!("e\tbegin\t{index}"),
                    ParamGesture::Move(index, value) => format!("e\tmove\t{index}\t{value}"),
                    ParamGesture::End(index) => format!("e\tend\t{index}"),
                };
                self.out.line(&event);
            }
            // Reading every parameter back (a plug-in may have thousands) every tick is
            // only useful while its own window is open to move them; with it closed a
            // once-a-second catch-up for automation moves is enough.
            #[cfg(target_os = "linux")]
            let editor_open = self.window.is_some() || self.gtk_open;
            #[cfg(target_os = "macos")]
            let editor_open = self.window.is_some();
            #[cfg(target_os = "windows")]
            let editor_open = self.window.is_some();
            #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
            let editor_open = false;
            if editor_open || self.last_refresh.elapsed() >= Duration::from_secs(1) {
                for (index, value) in local.refresh(|index| self.quiet.contains_key(&index)) {
                    self.out.line(&format!("e\tparam\t{index}\t{value}"));
                }
                refreshed = true;
            }
        }
        if refreshed {
            self.last_refresh = Instant::now();
        }
        let latency = self.instance.latency_samples();
        if latency != self.latency {
            self.latency = latency;
            self.out.line(&format!("e\tlatency\t{latency}"));
        }
        #[cfg(target_os = "macos")]
        if let (Some(window), Some(local)) = (&self.window, self.instance.local()) {
            if let Some((width, height)) = local.backend().main_editor_resized() {
                window.set_plugin_size(width, height);
            }
            if window.take_closed() {
                self.out.line("e\teditor\t0");
            }
            if window.take_power_click() {
                self.out.line("e\tpower");
            }
        }
        #[cfg(target_os = "linux")]
        if let (Some(window), Some(local)) = (&mut self.window, self.instance.local()) {
            if let Some((width, height)) = local.backend().main_editor_resized() {
                window.set_plugin_size(width, height);
            }
        }
    }
}

/// The plug-in's process: loads the plug-in named by `args` (what [`Remote::start`] passes) and
/// serves it until Pro Wave closes the pipe. Never returns.
pub(crate) fn serve(args: &[OsString]) -> ! {
    let out = Arc::new(Out::take());
    let text = |i: usize| {
        args.get(i)
            .map(|a| a.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let fail = |why: &str| -> ! {
        out.line(&format!("r\tfail\t{}", field(why)));
        std::process::exit(1)
    };
    let Some(format) = crate::Format::from_name(&text(0)) else {
        fail("an unknown plug-in format")
    };
    let rate = text(2).parse::<f64>().unwrap_or(48_000.0);
    let block = text(3).parse::<usize>().unwrap_or(64).clamp(1, MAX_BLOCK);
    let category = args
        .get(9)
        .and_then(|c| PluginCategory::from_name(&c.to_string_lossy()))
        .unwrap_or(PluginCategory::Effect);
    let info = PluginInfo {
        format,
        id: text(1),
        name: text(7),
        vendor: String::new(),
        path: args
            .get(8)
            .map(std::path::PathBuf::from)
            .unwrap_or_default(),
        category,
    };
    let (Some(map), Some(wake), Some(done_wake)) = (
        Map::open(&text(4), false),
        Wake::open(&text(5), false),
        Wake::open(&text(6), false),
    ) else {
        fail("the shared memory is not there")
    };
    let instance = match crate::load(&info, rate, block) {
        Ok(instance) => instance,
        Err(error) => fail(&error.to_string()),
    };
    let Some(local) = instance.local().cloned() else {
        fail("the plug-in is not in this process")
    };
    let has_display =
        !cfg!(target_os = "linux") || std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty());
    let has_editor = (cfg!(target_os = "macos")
        || (cfg!(target_os = "linux") && has_display)
        || cfg!(target_os = "windows"))
        && local.backend().main_has_editor();
    let latency = instance.latency_samples();
    out.line(&format!("r\tready\t{latency}\t{}", u8::from(has_editor)));
    for (i, param) in instance.params().iter().enumerate() {
        out.line(&format!(
            "r\tparam\t{}\t{}\t{}",
            param.default,
            instance.param(i),
            field(&param.name)
        ));
    }
    out.line("r\tend");

    let processor = local.processor();
    std::thread::spawn(move || serve_audio(&map, &wake, &done_wake, processor, block));
    let (tx, requests) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else {
                break;
            };
            if tx.send(line).is_err() {
                break;
            }
        }
        // Dropping `tx` tells the main thread the pipe closed.
    });
    let mut server = Server {
        instance,
        out,
        requests,
        name: info.name.clone(),
        latency,
        quiet: HashMap::new(),
        last_tick: Instant::now(),
        last_refresh: Instant::now(),
        #[cfg(target_os = "macos")]
        window: None,
        #[cfg(target_os = "linux")]
        window: None,
        #[cfg(target_os = "linux")]
        gtk_open: false,
        #[cfg(target_os = "windows")]
        window: None,
    };
    #[cfg(target_os = "macos")]
    crate::mac::run(Box::new(move || server.tick()));
    #[cfg(not(target_os = "macos"))]
    loop {
        server.tick();
        // Sleep until the next request (handled at once) or the tick interval,
        // whichever comes first: an idle plug-in process wakes ~30x a second for
        // housekeeping instead of polling at 250x.
        match server.requests.recv_timeout(TICK) {
            Ok(line) => server.request(&line),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => std::process::exit(0),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}
