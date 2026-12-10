//! Controller ports stay separate from instrument input and engine MIDI output.
use super::{Config, Status};
use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutputConnection};
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(crate) struct Event {
    pub bytes: [u8; 3],
    pub at: Instant,
}

pub(super) struct Update {
    pub epoch: u64,
    pub bytes: [u8; 3],
}

pub(super) enum Report {
    Input(Option<Consumer<Event>>),
    Output(u64),
    Status(Status),
}

pub(super) struct Connection {
    pub reports: Consumer<Report>,
    pub echo: Consumer<Event>,
    pub feedback: Producer<Update>,
    stopped: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl Connection {
    pub fn start(ctx: &egui::Context, config: Config) -> io::Result<Self> {
        let (report, reports) = RingBuffer::new(32);
        let (sent, echo) = RingBuffer::new(2048);
        let (feedback, updates) = RingBuffer::new(1024);
        let stopped = Arc::new(AtomicBool::new(false));
        let mut worker = Worker {
            stopped: stopped.clone(),
            report,
            sent,
            updates,
            ctx: ctx.clone(),
            config,
            input: None,
            output: None,
            epoch: 0,
            status: Status::Connecting,
        };
        let thread = thread::Builder::new()
            .name("douri-midi-controller".into())
            .spawn(move || worker.run())?;
        Ok(Self {
            reports,
            echo,
            feedback,
            stopped,
            thread,
        })
    }

    pub fn wake(&self) {
        self.thread.thread().unpark();
    }

    pub fn stop(&self) -> bool {
        self.stopped.store(true, Ordering::Relaxed);
        self.wake();
        self.thread.is_finished()
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Worker {
    stopped: Arc<AtomicBool>,
    report: Producer<Report>,
    sent: Producer<Event>,
    updates: Consumer<Update>,
    ctx: egui::Context,
    config: Config,
    input: Option<MidiInputConnection<()>>,
    output: Option<MidiOutputConnection>,
    epoch: u64,
    status: Status,
}

impl Worker {
    fn notify(&mut self, mut report: Report) {
        while !self.stopped.load(Ordering::Relaxed) {
            match self.report.push(report) {
                Ok(()) => {
                    self.ctx.request_repaint();
                    break;
                }
                Err(PushError::Full(value)) => {
                    report = value;
                    thread::park_timeout(Duration::from_millis(4));
                }
            }
        }
    }

    fn set_status(&mut self, status: Status) {
        if self.status != status {
            if let Status::Unavailable(port) = &status {
                tracing::warn!(%port, "MIDI controller port is not available");
            }
            self.status = status.clone();
            self.notify(Report::Status(status));
        }
    }

    fn scan(&mut self) {
        let mut missing = None;
        if let Some(name) = self.config.input.clone() {
            if self.input.is_some() && !crate::mtc_in::ports().contains(&name) {
                self.input = None;
                self.notify(Report::Input(None));
            }
            if self.input.is_none() {
                if let Some((link, events)) = open_input(&name, &self.ctx) {
                    self.input = Some(link);
                    self.notify(Report::Input(Some(events)));
                } else {
                    missing = Some(name);
                }
            }
        }
        if let Some(name) = self.config.output.clone() {
            if self.output.is_some() && !crate::midi_out::ports().contains(&name) {
                self.output = None;
                self.notify(Report::Output(0));
            }
            if self.output.is_none() {
                self.output = crate::midi_out::open_port(&name);
                if self.output.is_some() {
                    self.epoch = self.epoch.wrapping_add(1).max(1);
                    self.notify(Report::Output(self.epoch));
                } else {
                    missing = Some(name);
                }
            }
        }
        self.set_status(missing.map_or(Status::Connected, Status::Unavailable));
    }

    fn run(&mut self) {
        let mut scan = Instant::now();
        while !self.stopped.load(Ordering::Relaxed) {
            if Instant::now() >= scan {
                self.scan();
                scan = Instant::now() + Duration::from_secs(2);
            }
            for _ in 0..256 {
                let Ok(update) = self.updates.pop() else {
                    break;
                };
                if let Some(link) = self.output.as_mut().filter(|_| update.epoch == self.epoch) {
                    let _ = self.sent.push(Event {
                        bytes: update.bytes,
                        at: Instant::now(),
                    });
                    if let Err(err) = link.send(&update.bytes) {
                        tracing::warn!(%err, "MIDI controller feedback failed");
                        self.output = None;
                        self.notify(Report::Output(0));
                        self.set_status(Status::Unavailable(
                            self.config.output.clone().unwrap_or_default(),
                        ));
                        break;
                    }
                }
            }
            thread::park_timeout(Duration::from_millis(4));
        }
    }
}

fn open_input(
    name: &str,
    ctx: &egui::Context,
) -> Option<(MidiInputConnection<()>, Consumer<Event>)> {
    let mut input = MidiInput::new("Douri Controller").ok()?;
    input.ignore(Ignore::All);
    let chosen = input
        .ports()
        .into_iter()
        .find(|p| input.port_name(p).is_ok_and(|n| n == name))?;
    let (mut into_ui, from_device) = RingBuffer::new(1024);
    let ctx = ctx.clone();
    let conn = input
        .connect(
            &chosen,
            "douri-controller",
            move |_, data, _| {
                if let [status, number, value] = *data {
                    if into_ui
                        .push(Event {
                            bytes: [status, number, value],
                            at: Instant::now(),
                        })
                        .is_ok()
                    {
                        ctx.request_repaint();
                    }
                }
            },
            (),
        )
        .ok()?;
    Some((conn, from_device))
}
