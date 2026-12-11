//! Local stem separation, drum kit extraction, and zero-crossing micro-fades.
//!
//! These operations run off the audio thread. The built-in separator uses STFT, HPSS,
//! and mid/side Wiener masking. The optional Rust ONNX backend accepts compatible
//! local waveform models: `[1, 2, N]` to `[1, 4, 2, N]`.

use crate::spectral::Fft;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};

/// Discovered local `.onnx` stem separation model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalStemModel {
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
}

/// Returns the local models directory (`%LOCALAPPDATA%/douri/models` or `~/.local/share/douri/models`).
pub fn stems_model_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("douri").join("models");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("douri").join("models");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("douri")
            .join("models");
    }
    std::env::temp_dir().join("douri_models")
}

/// Discovers `.onnx` stem separation models in `stems_model_dir()` and `<exe_dir>/models/`.
pub fn discover_local_onnx_models() -> Vec<LocalStemModel> {
    let mut dirs = vec![stems_model_dir()];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.join("models"));
        }
    }
    let mut found = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("onnx"))
            {
                let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("model")
                    .to_string();
                if !found.iter().any(|m: &LocalStemModel| m.path == path) {
                    found.push(LocalStemModel {
                        name,
                        path,
                        size_bytes,
                    });
                }
            }
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// The four canonical stems.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StemKind {
    Vocals = 0,
    Drums = 1,
    Bass = 2,
    Other = 3,
}

impl StemKind {
    pub const ALL: [Self; 4] = [Self::Vocals, Self::Drums, Self::Bass, Self::Other];

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Vocals => "V",
            Self::Drums => "D",
            Self::Bass => "B",
            Self::Other => "O",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Vocals => "Vocals",
            Self::Drums => "Drums",
            Self::Bass => "Bass",
            Self::Other => "Other",
        }
    }
}

/// Deterministic recipe for Git-tracked stem separation.
/// Instead of committing large `.wav` stems, projects store this recipe and regenerate
/// stems locally in `~/.cache/douri/stems/` (or `%LOCALAPPDATA%/douri/cache/stems/`).
#[derive(Clone, Debug, PartialEq)]
pub struct StemRecipe {
    pub source_hash: String,
    pub start_frame: u64,
    pub len_frames: Option<u64>,
    pub model_id: String,
    pub debleed_pct: f32,
}

impl StemRecipe {
    pub fn cache_key(&self) -> String {
        let len_str = self
            .len_frames
            .map(|l| l.to_string())
            .unwrap_or_else(|| "full".to_string());
        format!(
            "{}_{}_{}_{}_db{:.0}",
            self.source_hash, self.start_frame, len_str, self.model_id, self.debleed_pct
        )
    }
}

/// Returns the local stem cache directory (`~/.cache/douri/stems` or `%LOCALAPPDATA%/douri/cache/stems`).
pub fn stem_cache_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local)
                .join("douri")
                .join("cache")
                .join("stems");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".cache")
            .join("douri")
            .join("stems");
    }
    std::env::temp_dir().join("douri_stems_cache")
}

/// 4 separated stereo stems.
#[derive(Clone, Debug)]
pub struct StemSet {
    pub sample_rate: u32,
    pub frames: usize,
    /// `[Vocals, Drums, Bass, Other]` each `(left, right)`.
    pub stems: [(Vec<f32>, Vec<f32>); 4],
}

fn median_of(buf: &mut [f32]) -> f32 {
    if buf.is_empty() {
        return 0.0;
    }
    let mid = buf.len() / 2;
    *buf.select_nth_unstable_by(mid, f32::total_cmp).1
}

/// Separates stereo audio into 4 stems `[Vocals, Drums, Bass, Other]`.
/// `debleed_pct` (0.0..=100.0) sharpens stem separation masks to suppress cross-stem bleed
/// while preserving phase coherence and partition-of-unity reconstruction.
pub fn separate_stems(left: &[f32], right: &[f32], sample_rate: u32, debleed_pct: f32) -> StemSet {
    separate_stems_with_progress(left, right, sample_rate, debleed_pct, None)
}

pub fn separate_stems_with_progress(
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
    debleed_pct: f32,
    progress: StemProgress<'_>,
) -> StemSet {
    let n_frames = left.len().min(right.len());
    if n_frames == 0 {
        return StemSet {
            sample_rate,
            frames: 0,
            stems: [
                (Vec::new(), Vec::new()),
                (Vec::new(), Vec::new()),
                (Vec::new(), Vec::new()),
                (Vec::new(), Vec::new()),
            ],
        };
    }

    const FFT_N: usize = 2048;
    const HOP: usize = 512;
    const PAD: usize = HOP * 3;
    const HPSS_HALF: usize = 8; // 17-frame / 17-bin median window
    let bins = FFT_N / 2 + 1;
    let fft = Fft::new(FFT_N);
    let padded_len = n_frames + PAD * 2;

    let hann: Vec<f32> = (0..FFT_N)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / FFT_N as f32).cos()))
        .collect();

    let num_stft_frames = padded_len.saturating_sub(FFT_N).div_ceil(HOP) + 1;
    let mut mag_mid = vec![0.0f32; num_stft_frames * bins];
    let mut mag_side = vec![0.0f32; num_stft_frames * bins];
    let mut mag_total = vec![0.0f32; num_stft_frames * bins];

    let mut spec_l_re = vec![0.0f32; num_stft_frames * FFT_N];
    let mut spec_l_im = vec![0.0f32; num_stft_frames * FFT_N];
    let mut spec_r_re = vec![0.0f32; num_stft_frames * FFT_N];
    let mut spec_r_im = vec![0.0f32; num_stft_frames * FFT_N];

    let mut re = vec![0.0f32; FFT_N];
    let mut im = vec![0.0f32; FFT_N];

    let padded_sample = |src: &[f32], idx: usize| -> f32 {
        if idx >= PAD && idx - PAD < n_frames {
            src[idx - PAD]
        } else {
            0.0
        }
    };

    // Forward STFT over center-padded signal
    let report_step = (num_stft_frames / 32).max(1);
    for t in 0..num_stft_frames {
        if t % report_step == 0 {
            if let Some(p) = progress {
                let frac = t as f32 / num_stft_frames.max(1) as f32;
                p(0.10 + frac * 0.30, "Separating stems…");
            }
        }
        let start = t * HOP;

        for i in 0..FFT_N {
            re[i] = padded_sample(left, start + i) * hann[i];
            im[i] = 0.0;
        }
        fft.process(&mut re, &mut im, false);
        spec_l_re[t * FFT_N..(t + 1) * FFT_N].copy_from_slice(&re);
        spec_l_im[t * FFT_N..(t + 1) * FFT_N].copy_from_slice(&im);

        for i in 0..FFT_N {
            re[i] = padded_sample(right, start + i) * hann[i];
            im[i] = 0.0;
        }
        fft.process(&mut re, &mut im, false);
        spec_r_re[t * FFT_N..(t + 1) * FFT_N].copy_from_slice(&re);
        spec_r_im[t * FFT_N..(t + 1) * FFT_N].copy_from_slice(&im);

        let base = t * FFT_N;
        let m_base = t * bins;
        for k in 0..bins {
            let lr = spec_l_re[base + k];
            let li = spec_l_im[base + k];
            let rr = spec_r_re[base + k];
            let ri = spec_r_im[base + k];

            let mr = 0.5 * (lr + rr);
            let mi = 0.5 * (li + ri);
            let sr = 0.5 * (lr - rr);
            let si = 0.5 * (li - ri);

            let mm = (mr * mr + mi * mi).sqrt();
            let ms = (sr * sr + si * si).sqrt();
            mag_mid[m_base + k] = mm;
            mag_side[m_base + k] = ms;
            mag_total[m_base + k] = mm + ms;
        }
    }

    // Median-filter Harmonic-Percussive Source Separation (HPSS)
    let mut harm = vec![0.0f32; num_stft_frames * bins];
    let mut perc = vec![0.0f32; num_stft_frames * bins];
    let mut win_buf = [0.0f32; HPSS_HALF * 2 + 1];

    for t in 0..num_stft_frames {
        let t0 = t.saturating_sub(HPSS_HALF);
        let t1 = (t + HPSS_HALF).min(num_stft_frames - 1);
        for k in 0..bins {
            let mut nt = 0usize;
            for tt in t0..=t1 {
                win_buf[nt] = mag_total[tt * bins + k];
                nt += 1;
            }
            harm[t * bins + k] = median_of(&mut win_buf[..nt]);

            let k0 = k.saturating_sub(HPSS_HALF);
            let k1 = (k + HPSS_HALF).min(bins - 1);
            let mut nk = 0usize;
            for kk in k0..=k1 {
                win_buf[nk] = mag_total[t * bins + kk];
                nk += 1;
            }
            perc[t * bins + k] = median_of(&mut win_buf[..nk]);
        }
    }

    let bin_hz = sample_rate.max(8000) as f32 / FFT_N as f32;
    let debleed = (debleed_pct.clamp(0.0, 100.0)) / 100.0;
    let gamma = 1.0 + debleed * 1.5;

    // Raw soft masks before 2D smoothing
    let total_tf = num_stft_frames * bins;
    let mut raw_masks = [
        vec![0.0f32; total_tf],
        vec![0.0f32; total_tf],
        vec![0.0f32; total_tf],
        vec![0.0f32; total_tf],
    ];
    for t in 0..num_stft_frames {
        let m_base = t * bins;
        for k in 0..bins {
            let freq = k as f32 * bin_hz;
            let h = harm[m_base + k];
            let p = perc[m_base + k];
            let mid = mag_mid[m_base + k];
            let side = mag_side[m_base + k];
            let eps = 1e-8;

            let w_perc = (p * p) / (p * p + h * h + eps);
            let w_harm = 1.0 - w_perc;

            // Smooth 4th-order Linkwitz-Riley-like bass crossover around 210 Hz
            let bass_lp = 1.0 / (1.0 + (freq / 210.0).powi(4));
            let w_bass = w_harm * bass_lp + w_perc * bass_lp * 0.25;
            let w_drums = w_perc * (1.0 - bass_lp * 0.25);

            let center_ratio = (mid * mid) / (mid * mid + 2.0 * side * side + eps);
            let vocal_band = if (200.0..=6000.0).contains(&freq) {
                1.0
            } else if freq < 200.0 {
                let u = ((freq - 80.0) / 120.0).clamp(0.0, 1.0);
                0.5 * (1.0 - (PI * u).cos())
            } else {
                let u = (1.0 - (freq - 6000.0) / 4000.0).clamp(0.0, 1.0);
                0.5 * (1.0 - (PI * u).cos())
            };

            let w_vocals = w_harm * (1.0 - bass_lp) * center_ratio * vocal_band;
            let w_other = (1.0 - w_drums - w_bass - w_vocals).max(0.0);

            let idx = m_base + k;
            raw_masks[0][idx] = w_vocals;
            raw_masks[1][idx] = w_drums;
            raw_masks[2][idx] = w_bass;
            raw_masks[3][idx] = w_other;
        }
    }

    // 2D (3x3) mask smoothing eliminates bin-to-bin musical noise
    let mut smooth_masks = [
        vec![0.0f32; total_tf],
        vec![0.0f32; total_tf],
        vec![0.0f32; total_tf],
        vec![0.0f32; total_tf],
    ];
    for t in 0..num_stft_frames {
        let t0 = t.saturating_sub(1);
        let t1 = (t + 1).min(num_stft_frames - 1);
        for k in 0..bins {
            let k0 = k.saturating_sub(1);
            let k1 = (k + 1).min(bins - 1);
            let mut acc = [0.0f32; 4];
            let mut cnt = 0.0f32;
            for tt in t0..=t1 {
                for kk in k0..=k1 {
                    let idx = tt * bins + kk;
                    for s in 0..4 {
                        acc[s] += raw_masks[s][idx];
                    }
                    cnt += 1.0;
                }
            }
            let out_idx = t * bins + k;
            let mut sum_s = 0.0f32;
            for s in 0..4 {
                let v = (acc[s] / cnt).powf(gamma);
                smooth_masks[s][out_idx] = v;
                sum_s += v;
            }
            let inv = 1.0 / sum_s.max(1e-8);
            for mask in &mut smooth_masks {
                mask[out_idx] *= inv;
            }
        }
    }

    let mut out_stems: [(Vec<f32>, Vec<f32>); 4] = [
        (vec![0.0; n_frames], vec![0.0; n_frames]),
        (vec![0.0; n_frames], vec![0.0; n_frames]),
        (vec![0.0; n_frames], vec![0.0; n_frames]),
        (vec![0.0; n_frames], vec![0.0; n_frames]),
    ];
    let mut win_norm = vec![0.0f32; padded_len];
    for t in 0..num_stft_frames {
        let start = t * HOP;
        for i in 0..FFT_N {
            if start + i < padded_len {
                win_norm[start + i] += hann[i] * hann[i];
            }
        }
    }

    let inv_n = 1.0 / FFT_N as f32;
    let mut re_l = vec![0.0f32; FFT_N];
    let mut im_l = vec![0.0f32; FFT_N];
    let mut re_r = vec![0.0f32; FFT_N];
    let mut im_r = vec![0.0f32; FFT_N];

    #[allow(clippy::needless_range_loop)]
    for stem_idx in 0..4 {
        let mut padded_l = vec![0.0f32; padded_len];
        let mut padded_r = vec![0.0f32; padded_len];
        for t in 0..num_stft_frames {
            let base = t * FFT_N;
            let m_base = t * bins;

            for k in 0..bins {
                let mask = smooth_masks[stem_idx][m_base + k];
                re_l[k] = spec_l_re[base + k] * mask;
                im_l[k] = spec_l_im[base + k] * mask;
                re_r[k] = spec_r_re[base + k] * mask;
                im_r[k] = spec_r_im[base + k] * mask;

                if k > 0 && k < FFT_N / 2 {
                    re_l[FFT_N - k] = re_l[k];
                    im_l[FFT_N - k] = -im_l[k];
                    re_r[FFT_N - k] = re_r[k];
                    im_r[FFT_N - k] = -im_r[k];
                }
            }

            fft.process(&mut re_l, &mut im_l, true);
            fft.process(&mut re_r, &mut im_r, true);

            let start = t * HOP;
            for i in 0..FFT_N {
                if start + i < padded_len {
                    padded_l[start + i] += re_l[i] * inv_n * hann[i];
                    padded_r[start + i] += re_r[i] * inv_n * hann[i];
                }
            }
        }

        for i in 0..n_frames {
            let norm = win_norm[PAD + i].max(1e-6);
            out_stems[stem_idx].0[i] = padded_l[PAD + i] / norm;
            out_stems[stem_idx].1[i] = padded_r[PAD + i] / norm;
        }
        if let Some(p) = progress {
            p(
                0.55 + ((stem_idx + 1) as f32 / 4.0) * 0.38,
                "Separating stems…",
            );
        }
    }

    StemSet {
        sample_rate,
        frames: n_frames,
        stems: out_stems,
    }
}

/// Extracted drum hit for `.sfz` kit generation.
#[derive(Clone, Debug)]
pub struct DrumHit {
    pub name: String,
    pub midi_note: u8,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

/// Extracted MIDI note from a drum stem.
#[derive(Clone, Debug)]
pub struct DrumMidiEvent {
    pub beat: f32,
    pub midi_note: u8,
    pub velocity: u8,
    pub dur_beats: f32,
}

/// Result of one-click "Extract Kit & Groove".
#[derive(Clone, Debug)]
pub struct ExtractedDrumKit {
    pub hits: Vec<DrumHit>,
    pub events: Vec<DrumMidiEvent>,
    pub sfz_content: String,
}

/// Slices a drum stem by frequency band (`<150 Hz` = Kick, `150Hz-2kHz` = Snare, `>5kHz` = Hats)
/// into individual hits, generates an `.sfz` instrument definition, and extracts the MIDI pattern.
pub fn extract_drum_kit_and_groove(
    drums_l: &[f32],
    drums_r: &[f32],
    sample_rate: u32,
    bpm: f32,
) -> ExtractedDrumKit {
    let n = drums_l.len().min(drums_r.len());
    let sr = sample_rate.max(8000) as f32;
    let hop = (sr * 0.010) as usize;
    let min_gap = (sr * 0.070) as usize;
    let max_hit_len = (sr * 0.350) as usize;

    let mut onsets = Vec::new();
    let mut prev_e = 0.0f32;
    let mut last_onset = 0usize;

    let mut pos = 0usize;
    while pos + hop < n {
        let mut e = 0.0f32;
        for i in pos..pos + hop {
            let m = 0.5 * (drums_l[i] + drums_r[i]);
            e += m * m;
        }
        e = (e / hop as f32).sqrt();

        if e > 0.04 && e > prev_e * 1.8 && (onsets.is_empty() || pos >= last_onset + min_gap) {
            onsets.push((pos, e));
            last_onset = pos;
        }
        prev_e = prev_e * 0.6 + e * 0.4;
        pos += hop;
    }

    let mut hits = Vec::new();
    let mut events = Vec::new();

    for (idx, &(onset, peak)) in onsets.iter().enumerate() {
        let next_onset = onsets.get(idx + 1).map(|o| o.0).unwrap_or(n);
        let end = (onset + max_hit_len).min(next_onset).min(n);
        if end <= onset + 64 {
            continue;
        }

        let mut slice_l = drums_l[onset..end].to_vec();
        let mut slice_r = drums_r[onset..end].to_vec();
        apply_micro_fade_5ms(&mut slice_l, sample_rate);
        apply_micro_fade_5ms(&mut slice_r, sample_rate);

        let mut zcr = 0usize;
        let mut lp = 0.0f32;
        let mut low_e = 0.0f32;
        let mut total_e = 0.0f32;
        let alpha = (2.0 * PI * 150.0 / sr).clamp(0.001, 0.5);

        for i in 1..slice_l.len().min(2048) {
            let m = 0.5 * (slice_l[i] + slice_r[i]);
            let prev_m = 0.5 * (slice_l[i - 1] + slice_r[i - 1]);
            if (m >= 0.0) != (prev_m >= 0.0) {
                zcr += 1;
            }
            lp += alpha * (m - lp);
            low_e += lp * lp;
            total_e += m * m;
        }

        let est_hz = (zcr as f32 * sr) / (2.0 * slice_l.len().min(2048) as f32);
        let low_ratio = low_e / total_e.max(1e-9);

        let (midi_note, base_name) = if low_ratio > 0.45 || est_hz < 180.0 {
            (36u8, "kick")
        } else if est_hz > 3500.0 {
            (42u8, "hat")
        } else {
            (38u8, "snare")
        };

        let beat = (onset as f32 / sr) * (bpm / 60.0);
        let vel = ((peak * 240.0).clamp(28.0, 127.0)) as u8;
        events.push(DrumMidiEvent {
            beat,
            midi_note,
            velocity: vel,
            dur_beats: 0.25,
        });

        if !hits.iter().any(|h: &DrumHit| h.midi_note == midi_note) {
            hits.push(DrumHit {
                name: format!("{base_name}_{idx}.wav"),
                midi_note,
                left: slice_l,
                right: slice_r,
            });
        }
    }

    let mut sfz = String::from(
        "// Auto-generated by Dōri Extract Kit & Groove\n<control>\ndefault_path=\n\n",
    );
    for hit in &hits {
        sfz.push_str(&format!(
            "<region> sample={} key={} lovel=0 hivel=127 amp_veltrack=100\n",
            hit.name, hit.midi_note
        ));
    }

    ExtractedDrumKit {
        hits,
        events,
        sfz_content: sfz,
    }
}

/// Applies a 5ms raised-cosine micro-fade-in and micro-fade-out to prevent clicks at cut points.
pub fn apply_micro_fade_5ms(buf: &mut [f32], sample_rate: u32) {
    let fade_samples = ((sample_rate as f32 * 0.005) as usize)
        .max(1)
        .min(buf.len() / 2);
    for i in 0..fade_samples {
        let t = i as f32 / fade_samples as f32;
        let g = 0.5 * (1.0 - (PI * t).cos());
        buf[i] *= g;
        let end_idx = buf.len() - 1 - i;
        buf[end_idx] *= g;
    }
}

/// Writes a 32-bit float stereo WAV file to disk.
pub fn write_wav_stereo(
    path: &Path,
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let frames = left.len().min(right.len());
    let data_bytes = (frames * 2 * 4) as u32;
    let riff_size = 36 + data_bytes;

    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 8).to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    for i in 0..frames {
        out.extend_from_slice(&left[i].to_le_bytes());
        out.extend_from_slice(&right[i].to_le_bytes());
    }

    std::fs::write(path, out).map_err(|e| e.to_string())
}

/// Linearly resamples a mono slice from `src_rate` to `dst_rate`.
#[allow(dead_code)]
#[cfg(all(not(target_arch = "wasm32"), feature = "onnx-stems"))]
fn resample_linear(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if input.is_empty() || src_rate == dst_rate || src_rate == 0 || dst_rate == 0 {
        return input.to_vec();
    }
    let out_len = ((input.len() as u64 * dst_rate as u64) / src_rate as u64).max(1) as usize;
    let ratio = src_rate as f64 / dst_rate as f64;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = (pos as usize).min(input.len() - 1);
        let frac = (pos - idx as f64) as f32;
        let a = input[idx];
        let b = input[(idx + 1).min(input.len() - 1)];
        out.push(a + (b - a) * frac);
    }
    out
}

pub type StemProgress<'a> = Option<&'a dyn Fn(f32, &str)>;

/// Separates stereo audio using either a local `.onnx` AI model (when `model_path` is `Some`)
/// or the built-in 100% offline Local AI Hybrid engine (when `model_path` is `None`).
pub fn separate_stems_with_model(
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
    debleed_pct: f32,
    model_path: Option<&Path>,
    progress: StemProgress<'_>,
) -> Result<StemSet, String> {
    if let Some(p) = progress {
        p(0.05, "Preparing stereo audio...");
    }
    match model_path {
        Some(path) => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                separate_stems_onnx(left, right, sample_rate, debleed_pct, path, progress)
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = (debleed_pct, path);
                Err("ONNX file models are not supported in WASM builds".to_string())
            }
        }
        None => {
            if let Some(p) = progress {
                p(0.08, "Separating stems…");
            }
            let set = separate_stems_with_progress(left, right, sample_rate, debleed_pct, progress);
            if let Some(p) = progress {
                p(0.95, "Stem separation complete");
            }
            Ok(set)
        }
    }
}

#[cfg(all(not(target_arch = "wasm32"), feature = "onnx-stems"))]
#[path = "stems_onnx.rs"]
mod onnx;
#[cfg(all(not(target_arch = "wasm32"), feature = "onnx-stems"))]
pub use onnx::separate as separate_stems_onnx;

#[cfg(all(not(target_arch = "wasm32"), not(feature = "onnx-stems")))]
pub fn separate_stems_onnx(
    _left: &[f32],
    _right: &[f32],
    _sample_rate: u32,
    _debleed_pct: f32,
    _model_path: &Path,
    _progress: StemProgress<'_>,
) -> Result<StemSet, String> {
    Err("ONNX stem separation is not enabled in this build".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_stems_produces_four_finite_stems() {
        let sr = 44_100u32;
        let n = 44_100usize;
        let mut left = vec![0.0f32; n];
        let mut right = vec![0.0f32; n];
        for i in 0..n {
            let t = i as f32 / sr as f32;
            let vocal = 0.4 * (2.0 * PI * 600.0 * t).sin();
            let bass = 0.3 * (2.0 * PI * 80.0 * t).sin();
            let side = 0.2 * (2.0 * PI * 3000.0 * t).sin();
            left[i] = vocal + bass + side;
            right[i] = vocal + bass - side;
        }

        let set = separate_stems(&left, &right, sr, 25.0);
        assert_eq!(set.frames, n);
        assert_eq!(set.sample_rate, sr);
        for (l, r) in &set.stems {
            assert_eq!(l.len(), n);
            assert_eq!(r.len(), n);
            assert!(l.iter().all(|v| v.is_finite()));
            assert!(r.iter().all(|v| v.is_finite()));
        }
        // Summing all 4 stems must reconstruct the original signal cleanly (partition of unity).
        for i in 0..n {
            let sum_l: f32 = set.stems.iter().map(|s| s.0[i]).sum();
            let sum_r: f32 = set.stems.iter().map(|s| s.1[i]).sum();
            assert!(
                (sum_l - left[i]).abs() < 1e-3 && (sum_r - right[i]).abs() < 1e-3,
                "reconstruction mismatch at {i}: ({sum_l}, {sum_r}) vs ({}, {})",
                left[i],
                right[i]
            );
        }
    }

    #[test]
    fn separate_stems_with_missing_onnx_returns_err() {
        let res = separate_stems_with_model(
            &[0.0; 1024],
            &[0.0; 1024],
            44_100,
            0.0,
            Some(Path::new("nonexistent_model.onnx")),
            None,
        );
        assert!(res.is_err());
    }

    #[test]
    fn wav_roundtrip_and_drum_kit_extraction() {
        let sr = 44_100u32;
        let n = 44_100usize;
        let mut drums_l = vec![0.0f32; n];
        let mut drums_r = vec![0.0f32; n];
        // Synthesize 2 kick-like transients at 0.1s and 0.6s.
        for &onset in &[4410usize, 26460usize] {
            for k in 0..1500 {
                let env = (-(k as f32) / 350.0).exp();
                let s = 0.8 * env * (2.0 * PI * 75.0 * (k as f32 / sr as f32)).sin();
                drums_l[onset + k] += s;
                drums_r[onset + k] += s;
            }
        }
        let kit = extract_drum_kit_and_groove(&drums_l, &drums_r, sr, 120.0);
        assert!(!kit.hits.is_empty());
        assert!(!kit.events.is_empty());
        assert!(kit.sfz_content.contains("<region>"));
    }
}
