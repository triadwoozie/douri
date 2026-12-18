// SPDX-License-Identifier: GPL-3.0-or-later
//! Preparation and parameter handoff for bramble-apps/echoes-pro-studio instruments (GPL-3.0).

use prowave_engine::studio_instrument::{Kind, Player};
use prowave_engine::{Command, SfPlayer};
use prowave_project::StudioInstrumentDoc;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

#[derive(Clone)]
struct WavetableRef {
    id: u64,
    doc: Arc<prowave_project::WavetableDoc>,
}

impl PartialEq for WavetableRef {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

#[derive(Clone, PartialEq)]
struct Build {
    owner: u64,
    kind: Kind,
    params: BTreeMap<u32, f32>,
    source: Option<Source>,
    wavetable: Option<WavetableRef>,
}

#[derive(Clone, PartialEq)]
enum Source {
    User(PathBuf),
    Factory(PathBuf),
}

impl Build {
    fn player(&self, rate: u32, params: &BTreeMap<u32, f32>) -> Player {
        let wt = self
            .wavetable
            .as_ref()
            .map(|w| (w.doc.frames.as_slice(), w.doc.selected_frame, w.doc.source));
        Player::modeled_with_wavetable(self.kind, rate, params, wt)
    }

    fn prepare(&self, rate: u32, params: &BTreeMap<u32, f32>) -> (Box<SfPlayer>, Option<String>) {
        if self.kind == Kind::PhysicalPiano {
            let piano = prowave_engine::physical_piano::PhysicalPiano::build(rate, params);
            return (Box::new(SfPlayer::physical(piano, rate)), None);
        }
        let sampled = match &self.source {
            Some(Source::User(path)) => Some((|| {
                let base = path.parent().ok_or("the sample map has no parent folder")?;
                const MAP_BYTES: u64 = 8 * 1024 * 1024;
                let mut text = String::new();
                std::fs::File::open(path)
                    .and_then(|file| file.take(MAP_BYTES + 1).read_to_string(&mut text))
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                if text.len() as u64 > MAP_BYTES {
                    return Err(format!("{}: sample map is too large", path.display()));
                }
                Player::sampled(self.kind, rate, &text, base, 32)
                    .map_err(|e| format!("{}: {e}", path.display()))
            })()),
            Some(Source::Factory(base)) => self.kind.factory_map().map(|(text, voices)| {
                Player::sampled(self.kind, rate, text, base, voices).map_err(|e| e.to_string())
            }),
            None => None,
        };
        let (player, warning) = match sampled {
            Some(Ok(mut player)) => {
                player.load_sample_controls(params);
                (player, None)
            }
            Some(Err(e)) => (self.player(rate, params), Some(e)),
            None => (self.player(rate, params), None),
        };
        (Box::new(SfPlayer::studio(player, rate)), warning)
    }
}

type Prepared = (Box<SfPlayer>, Option<String>, BTreeMap<u32, f32>);

#[derive(Default)]
pub struct Playback {
    sent: Option<Build>,
    live: BTreeMap<u32, f32>,
    pending: Option<(Build, Receiver<Prepared>)>,
    failed: Option<Build>,
    wavetable_id: u64,
    wavetable_sig: Option<(u64, usize, u32)>,
    wavetable_doc: Option<Arc<prowave_project::WavetableDoc>>,
}

pub enum Progress {
    Ready,
    Loading,
    QueueFull,
}

impl Playback {
    pub fn installed(&self) -> bool {
        self.sent.is_some()
    }

    pub fn owner(&self) -> Option<u64> {
        self.sent
            .as_ref()
            .or_else(|| self.pending.as_ref().map(|(build, _)| build))
            .or(self.failed.as_ref())
            .map(|build| build.owner)
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        track: u16,
        owner: u64,
        kind: Kind,
        want: &StudioInstrumentDoc,
        rate: u32,
        start: bool,
        mut send: impl FnMut(Command) -> bool,
    ) -> (Progress, Option<String>) {
        let source = if kind.accepts_sample_map() {
            want.sample_map.clone().map(Source::User).or_else(|| {
                (!want.model_only && kind.factory_sample().is_some())
                    .then(crate::sound_packs::studio_samples_root)
                    .flatten()
                    .map(Source::Factory)
            })
        } else {
            None
        };
        let wavetable = match &want.wavetable {
            Some(doc) => {
                let sig = (doc.fingerprint, doc.selected_frame, doc.source);
                if self.wavetable_sig != Some(sig) {
                    self.wavetable_id += 1;
                    self.wavetable_sig = Some(sig);
                    self.wavetable_doc = Some(Arc::new(doc.clone()));
                }
                self.wavetable_doc.clone().map(|doc| WavetableRef {
                    id: self.wavetable_id,
                    doc,
                })
            }
            None => {
                self.wavetable_sig = None;
                self.wavetable_doc = None;
                None
            }
        };
        let build = Build {
            owner,
            kind,
            params: want
                .params
                .iter()
                .filter_map(|(&id, &value)| {
                    (value.is_finite() && !kind.live_parameter(id)).then_some((id, value))
                })
                .collect(),
            source,
            wavetable,
        };
        let mut warning = None;
        if self.sent.as_ref() != Some(&build) {
            if let Some((job, rx)) = self.pending.take() {
                match rx.try_recv() {
                    Ok((player, problem, params)) if job == build => {
                        let command = if kind == Kind::PhysicalPiano {
                            Command::SwapPhysicalPiano { track, player }
                        } else {
                            Command::SetTrackSoundFont {
                                track,
                                player: Some(player),
                            }
                        };
                        if !send(command) {
                            return (Progress::QueueFull, None);
                        }
                        self.sent = Some(job);
                        self.failed = None;
                        self.live = params;
                        warning = problem;
                    }
                    Ok(_) => (),
                    Err(TryRecvError::Empty) => {
                        self.pending = Some((job, rx));
                        return (Progress::Loading, None);
                    }
                    Err(TryRecvError::Disconnected) if job == build => {
                        self.failed = Some(job);
                        return (
                            Progress::Ready,
                            Some("instrument loader disconnected".into()),
                        );
                    }
                    Err(TryRecvError::Disconnected) => (),
                }
            }
            if self.sent.as_ref() != Some(&build) {
                if self.failed.as_ref() == Some(&build) {
                    return (Progress::Ready, None);
                }
                if !start {
                    return (Progress::Loading, None);
                }
                let (tx, rx) = mpsc::sync_channel(1);
                let job = build.clone();
                let params = want.params.clone();
                return match std::thread::Builder::new()
                    .name("studio-instrument".into())
                    .spawn(move || {
                        let (player, warning) = job.prepare(rate, &params);
                        let _ = tx.send((player, warning, params));
                    }) {
                    Ok(_) => {
                        self.pending = Some((build, rx));
                        (Progress::Loading, None)
                    }
                    Err(e) => {
                        self.failed = Some(build);
                        (Progress::Ready, Some(e.to_string()))
                    }
                };
            }
        } else {
            self.pending = None;
        }

        if want.params == self.live {
            return (Progress::Ready, warning);
        }
        let ids: BTreeSet<_> = want
            .params
            .keys()
            .chain(self.live.keys())
            .copied()
            .collect();
        for id in ids {
            if !kind.live_parameter(id) {
                continue;
            }
            let before = self.live.get(&id);
            let after = want.params.get(&id).filter(|v| v.is_finite());
            if before == after {
                continue;
            }
            if let Some(param) = kind.parameter(id) {
                let value = after
                    .copied()
                    .unwrap_or(param.default)
                    .clamp(param.min, param.max);
                if !send(Command::SetStudioParameter { track, id, value }) {
                    return (Progress::QueueFull, warning);
                }
                if let Some(&value) = after {
                    self.live.insert(id, value);
                } else {
                    self.live.remove(&id);
                }
            }
        }
        (Progress::Ready, warning)
    }
}
