//! Stages portable waveforms and native sampler maps before a bundle's arrangement is replaced.

use super::{ensure_dir, exists_regular, native, Path, PathBuf, Result, Sha256};
use crate::sampler_load::{build_zones, SamplerSource};
use prowave_engine::{sample_file::SampleData, sampler::LoopMode, stems::write_wav_stereo};
use prowave_exs::{ByteOrder, Instrument, LoopDirection, Sample, Zone};
use sha2::Digest;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    sync::Arc,
};

pub(super) struct Pending {
    dir: PathBuf,
    staging: PathBuf,
    files: BTreeSet<String>,
}

impl Pending {
    pub(super) fn new(root: &Path, staging: &Path) -> Self {
        Self {
            dir: root.join("Sampler Instruments"),
            staging: staging.join("samplers"),
            files: BTreeSet::new(),
        }
    }

    pub(super) fn stage(
        &mut self,
        source: &SamplerSource,
        track: &mut native::Track,
    ) -> Result<bool> {
        let waves = build_zones(source)?;
        let mut instrument = Instrument {
            name: "Douri Sampler".to_owned(),
            byte_order: ByteOrder::Little,
            zones: Vec::with_capacity(waves.len()),
            groups: Vec::new(),
            samples: Vec::new(),
        };
        let mut keys = HashMap::new();
        for wave in waves {
            let ptr = Arc::as_ptr(&wave.sample);
            let sample = if let Some(&index) = keys.get(&ptr) {
                index
            } else {
                let index = instrument.samples.len();
                instrument.samples.push(self.waveform(&wave.sample)?);
                keys.insert(ptr, index);
                index
            };
            let tune = wave.tune_cents.round().clamp(-12_800.0, 12_799.0) as i32;
            let loop_enabled = matches!(wave.loop_mode, LoopMode::Continuous | LoopMode::Sustain);
            instrument.zones.push(Zone {
                key_low: wave.key_low,
                key_high: wave.key_high,
                vel_low: wave.vel_low,
                vel_high: wave.vel_high,
                root_key: wave.root_key,
                fine_tuning: (tune % 100) as i8,
                coarse_tuning: (tune / 100) as i8,
                pan: (wave.pan * 64.0).round().clamp(-64.0, 63.0) as i8,
                volume_adjust: wave.volume_db.round().clamp(-128.0, 127.0) as i8,
                one_shot: wave.loop_mode == LoopMode::OneShot,
                pitch_tracking: wave.pitch_track,
                reverse: false,
                sample_start: wave.start as u32,
                sample_end: wave.end as u32,
                loop_start: wave.loop_start as u32,
                loop_end: wave.loop_end.saturating_sub(1) as u32,
                loop_enabled,
                loop_equal_power: false,
                loop_play_to_end_on_release: wave.loop_mode == LoopMode::Sustain,
                loop_direction: LoopDirection::Forward,
                group: None,
                sample: Some(sample),
            });
        }
        let bytes = prowave_exs::encode(&instrument)?;
        let name = content_name(&Sha256::digest(&bytes), "exs");
        fs::write(self.staging.join(&name), bytes).map_err(|e| e.to_string())?;
        self.files.insert(name);
        let Some(unit) = track
            .plugins
            .iter_mut()
            .find(|unit| unit.slot == 2 && unit.name == "Sampler")
        else {
            return Ok(false);
        };
        let Some(state) = &unit.state else {
            return Ok(false);
        };
        if let Some(state) = prowave_exs::replace_embedded_mapping(state, &instrument)? {
            unit.state = Some(Arc::new(state));
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn waveform(&mut self, data: &SampleData) -> Result<Sample> {
        let mut key = Sha256::new();
        key.update(data.sample_rate.to_le_bytes());
        for [l, r] in &data.frames {
            key.update(l.to_le_bytes());
            key.update(r.to_le_bytes());
        }
        let name = content_name(&key.finalize(), "wav");
        if self.files.insert(name.clone()) {
            let (l, r): (Vec<_>, Vec<_>) = data.frames.iter().map(|&[l, r]| (l, r)).unzip();
            write_wav_stereo(&self.staging.join(&name), &l, &r, data.sample_rate)?;
        }
        Ok(Sample {
            name: name.clone(),
            file_name: name,
            file_path: self
                .dir
                .to_str()
                .filter(|dir| dir.len() < 256)
                .unwrap_or("Sampler Instruments")
                .to_owned(),
            length: u32::try_from(data.frames.len()).map_err(|_| "sampler waveform is too long")?,
            sample_rate: data.sample_rate,
            bit_depth: 32,
            channels: 2,
            file_type: "WAVE".to_owned(),
        })
    }

    pub(super) fn install(&self) -> Result<()> {
        if self.files.is_empty() {
            return Ok(());
        }
        ensure_dir(&self.dir)?;
        for name in &self.files {
            let src = self.staging.join(name);
            let dst = self.dir.join(name);
            if exists_regular(&dst)? {
                if !same_file(&src, &dst)? {
                    return Err(format!(
                        "{}: existing bundle sampler asset differs",
                        dst.display()
                    ));
                }
            } else {
                fs::hard_link(&src, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
            }
        }
        Ok(())
    }
}

fn same_file(a: &Path, b: &Path) -> Result<bool> {
    use std::io::{BufRead, BufReader};
    let (mut a, mut b) = (
        BufReader::new(fs::File::open(a).map_err(|e| e.to_string())?),
        BufReader::new(fs::File::open(b).map_err(|e| e.to_string())?),
    );
    loop {
        let (x, y) = (
            a.fill_buf().map_err(|e| e.to_string())?,
            b.fill_buf().map_err(|e| e.to_string())?,
        );
        let n = x.len().min(y.len());
        if n == 0 {
            return Ok(x.len() == y.len());
        }
        if x[..n] != y[..n] {
            return Ok(false);
        }
        a.consume(n);
        b.consume(n);
    }
}

fn content_name(digest: &[u8], extension: &str) -> String {
    let id: String = digest
        .iter()
        .take(24)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("Douri-{id}.{extension}")
}
