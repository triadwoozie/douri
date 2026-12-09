//! LADSPA effects through `prowave-ladspa`'s native binding.

use crate::controls::Parameters;
use crate::{
    ladspa_id, Backend, Error, Format, ParamInfo, PluginCategory, PluginInfo, SongPosition,
};
use prowave_ladspa::{ControlInfo, Instance, Library, PortKind, MAX_AUDIO_PORTS};
use std::cell::UnsafeCell;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

fn audio_counts(info: &prowave_ladspa::PluginInfo) -> (usize, usize) {
    (
        info.ports
            .iter()
            .filter(|p| p.kind == PortKind::AudioInput)
            .count(),
        info.ports
            .iter()
            .filter(|p| p.kind == PortKind::AudioOutput)
            .count(),
    )
}

fn usable((ins, outs): (usize, usize)) -> bool {
    ins <= MAX_AUDIO_PORTS && (1..=MAX_AUDIO_PORTS).contains(&outs)
}

pub(crate) fn scan(path: &Path) -> Result<Vec<PluginInfo>, Error> {
    let library = Library::load(path).map_err(|e| Error::NotAPlugin(e.to_string()))?;
    Ok(library
        .plugins()
        .iter()
        .filter(|p| usable(audio_counts(p)))
        .map(|p| PluginInfo {
            format: Format::Ladspa,
            id: ladspa_id(p.unique_id, &p.label),
            name: p.name.clone(),
            vendor: p.maker.clone(),
            path: path.to_path_buf(),
            category: PluginCategory::Effect,
        })
        .collect())
}

pub(crate) fn load(path: &Path, id: &str, rate: f64, block: usize) -> Result<Ladspa, Error> {
    let (unique_id, label) = id
        .split_once(':')
        .and_then(|(n, label)| Some((n.parse::<u64>().ok()?, label)))
        .ok_or_else(|| Error::NotAPlugin("invalid LADSPA descriptor id".into()))?;
    let library = Library::load(path).map_err(|e| Error::NotAPlugin(e.to_string()))?;
    let (index, info) = library
        .plugins()
        .iter()
        .enumerate()
        .find(|(_, p)| (unique_id == 0 || unique_id == p.unique_id) && p.label == label)
        .ok_or_else(|| Error::NotAPlugin(format!("no LADSPA descriptor `{id}` in this library")))?;
    let (ins, outs) = audio_counts(info);
    if !usable((ins, outs)) {
        return Err(Error::NotAnEffect);
    }
    let rate = rate.round() as u32;
    let instantiate = || {
        library
            .instantiate(index, rate)
            .map_err(|e| Error::NotAPlugin(e.to_string()))
    };
    let first = instantiate()?;
    let second = if ins == 1 && outs == 1 {
        Some(instantiate()?)
    } else {
        None
    };
    let controls = library.control_inputs(index, rate);
    let params = Parameters::new(
        controls
            .iter()
            .map(|c| ParamInfo {
                name: c.name.clone(),
                default: c.to_norm(c.default),
            })
            .collect(),
    );
    let latency_port = info
        .ports
        .iter()
        .rfind(|p| {
            p.kind == PortKind::ControlOutput && p.name.to_ascii_lowercase().contains("latency")
        })
        .map(|p| p.index);
    let backend = Ladspa {
        audio: UnsafeCell::new(Audio {
            first,
            second,
            output: std::array::from_fn(|_| vec![0.0; block]),
            zero: vec![0.0; block],
            mono: vec![0.0; block],
            applied: vec![f32::NAN; controls.len()],
        }),
        controls,
        params,
        latency_port,
        latency: AtomicUsize::new(0),
        ins,
        outs,
        block,
    };
    // Some effects do not report their delay until they have processed a block.
    if latency_port.is_some() {
        backend.process(
            &mut vec![0.0; block],
            &mut vec![0.0; block],
            &[],
            &SongPosition::default(),
        );
        backend.reset();
    }
    Ok(backend)
}

struct Audio {
    first: Instance,
    second: Option<Instance>,
    output: [Vec<f32>; MAX_AUDIO_PORTS],
    zero: Vec<f32>,
    mono: Vec<f32>,
    applied: Vec<f32>,
}

pub(crate) struct Ladspa {
    audio: UnsafeCell<Audio>,
    controls: Vec<ControlInfo>,
    params: Parameters,
    latency_port: Option<usize>,
    latency: AtomicUsize,
    ins: usize,
    outs: usize,
    block: usize,
}

impl Backend for Ladspa {
    fn params(&self) -> Vec<ParamInfo> {
        self.params.info()
    }

    fn main_param(&self, index: usize) -> f32 {
        self.params.get(index)
    }

    fn main_set_param(&self, index: usize, norm: f32) {
        self.params.set(index, norm);
    }

    fn main_text(&self, index: usize, norm: f32) -> String {
        self.controls
            .get(index)
            .map_or_else(String::new, |c| c.text(c.at_norm(norm)))
    }

    fn main_latency(&self) -> usize {
        self.latency.load(Ordering::Relaxed)
    }

    fn main_save(&self) -> Option<Vec<u8>> {
        Some(self.params.save())
    }

    fn main_load(&self, state: &[u8]) -> bool {
        self.params.restore(state)
    }

    fn process(
        &self,
        left: &mut [f32],
        right: &mut [f32],
        changes: &[(u32, f32)],
        _: &SongPosition,
    ) {
        let frames = left.len().min(right.len()).min(self.block);
        if frames == 0 {
            return;
        }
        let (left, right) = (&mut left[..frames], &mut right[..frames]);
        // SAFETY: `Backend` calls `process` and `reset` exclusively on the audio thread.
        let audio = unsafe { &mut *self.audio.get() };
        for &(index, norm) in changes {
            self.params.set(index as usize, norm);
        }
        for (index, (control, applied)) in self.controls.iter().zip(&mut audio.applied).enumerate()
        {
            let norm = self.params.get(index);
            if *applied != norm {
                let value = control.at_norm(norm);
                let _ = audio.first.set_control(control.port, value);
                if let Some(second) = &mut audio.second {
                    let _ = second.set_control(control.port, value);
                }
                *applied = norm;
            }
        }
        let [a, b, c, d] = &mut audio.output;
        if let Some(second) = &mut audio.second {
            // Two independent processors keep a mono effect from collapsing stereo.
            let _ = audio.first.process(&[left], &mut [&mut a[..frames]]);
            let _ = second.process(&[right], &mut [&mut b[..frames]]);
        } else {
            let zero = &audio.zero[..frames];
            let mut inputs = [&left[..], &right[..], zero, zero];
            if self.ins == 1 {
                for ((l, r), mono) in left.iter().zip(right.iter()).zip(&mut audio.mono) {
                    *mono = 0.5 * (l + r);
                }
                inputs[0] = &audio.mono[..frames];
            }
            let mut outputs = [
                &mut a[..frames],
                &mut b[..frames],
                &mut c[..frames],
                &mut d[..frames],
            ];
            let _ = audio
                .first
                .process(&inputs[..self.ins], &mut outputs[..self.outs]);
        }
        left.copy_from_slice(&a[..frames]);
        right.copy_from_slice(if self.outs > 1 || audio.second.is_some() {
            &b[..frames]
        } else {
            &a[..frames]
        });
        if let Some(value) = self.latency_port.and_then(|port| audio.first.control(port)) {
            self.latency.store(
                if (0.0..1.0e6).contains(&value) {
                    value as usize
                } else {
                    0
                },
                Ordering::Relaxed,
            );
        }
    }

    fn reset(&self) {
        // SAFETY: see `process`; `reset` has the same exclusive audio-thread contract.
        let audio = unsafe { &mut *self.audio.get() };
        audio.first.reset();
        if let Some(second) = &mut audio.second {
            second.reset();
        }
    }
}
