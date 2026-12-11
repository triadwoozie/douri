use crate::i18n::{tr, trf};
use crate::piano_roll::Audition;
use prowave_engine::{AudioError, AudioFile, AuditionPlayer, AuditionProgress};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{mpsc, Arc};
use std::time::Duration;

const MAX_SECONDS: f64 = 30.0;
const BINS: usize = 192;

struct Audio {
    player: AuditionPlayer,
    peaks: [(f32, f32); BINS],
}

enum DecodeError {
    File(AudioError),
    Empty,
}

#[cfg(test)]
#[test]
fn matroska_audio_and_video_containers_preview_the_audio_track() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../prowave-engine/tests/fixtures");
    for file in ["tone.mka", "video-with-audio.mkv"] {
        assert!(
            Audio::decode(&fixtures.join(file), || false).is_ok_and(|result| {
                result.is_some_and(|audio| audio.peaks.iter().any(|&(lo, hi)| hi - lo > 0.18))
            }),
            "{file}"
        );
    }
}

impl Audio {
    fn decode(path: &Path, cancelled: impl Fn() -> bool) -> Result<Option<Box<Self>>, DecodeError> {
        let file = AudioFile::open(path).map_err(DecodeError::File)?;
        let Some(samples) = file
            .read_stereo_up_to(MAX_SECONDS, |_, _| !cancelled())
            .map_err(DecodeError::File)?
        else {
            return Ok(None);
        };
        if cancelled() {
            return Ok(None);
        }
        let frames = samples.as_chunks::<2>().0;
        if frames.is_empty() {
            return Err(DecodeError::Empty);
        }
        let mut peaks = [(0.0_f32, 0.0_f32); BINS];
        for (i, &[left, right]) in frames.iter().enumerate() {
            let p = &mut peaks[i * BINS / frames.len()];
            *p = (p.0.min(left.min(right)), p.1.max(left.max(right)));
        }
        let mut player = AuditionPlayer::new(samples, file.sample_rate as f32);
        player.gain = 0.65;
        Ok(Some(Box::new(Self { player, peaks })))
    }
}

type Decoded = (u64, Result<Option<Box<Audio>>, DecodeError>);

struct Loader {
    generation: Arc<AtomicU64>,
    tx: mpsc::Sender<(u64, PathBuf)>,
    rx: mpsc::Receiver<Decoded>,
}

impl Loader {
    fn new(ctx: &egui::Context) -> io::Result<Self> {
        let generation = Arc::new(AtomicU64::new(0));
        let latest = Arc::clone(&generation);
        let (tx, requests) = mpsc::channel::<(u64, PathBuf)>();
        let (done, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("file-preview-decode".into())
            .spawn(move || {
                while let Ok((id, path)) = requests.recv() {
                    let cancelled = || latest.load(Relaxed) != id;
                    if cancelled() {
                        continue;
                    }
                    let result = Audio::decode(&path, cancelled);
                    if !cancelled() {
                        if done.send((id, result)).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                }
            })?;
        Ok(Self { generation, tx, rx })
    }

    fn cancel(&self) {
        self.generation.fetch_add(1, Relaxed);
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[derive(Default)]
pub(super) struct Preview {
    pub auto: bool,
    pub loading: bool,
    loader: Option<Loader>,
    path: Option<PathBuf>,
    audio: Option<Box<Audio>>,
    position: f32,
    play_when_ready: bool,
    progress: Option<AuditionProgress>,
}

impl Preview {
    pub(super) fn load_for_capture(&mut self, path: &Path) -> Result<(), String> {
        self.audio = Audio::decode(path, || false).map_err(|err| match err {
            DecodeError::File(e) => e.to_string(),
            DecodeError::Empty => "loop preview contains no audio".into(),
        })?;
        self.path = Some(path.to_owned());
        Ok(())
    }

    pub fn select(
        &mut self,
        path: Option<&Path>,
        ctx: &egui::Context,
        events: &mut Vec<Audition>,
        audio_available: bool,
    ) -> Option<String> {
        if self.path.as_deref() == path {
            return None;
        }
        self.clear(events);
        let Some(path) = path else {
            return None;
        };
        self.path = Some(path.to_owned());
        self.play_when_ready = self.auto && audio_available;
        self.load(path, ctx)
            .err()
            .map(|e| trf("Cannot preview {}: {}", &[&path.display(), &e]))
    }

    fn load(&mut self, path: &Path, ctx: &egui::Context) -> io::Result<()> {
        if self.loader.is_none() {
            self.loader = Some(Loader::new(ctx)?);
        }
        if let Some(loader) = &self.loader {
            let id = loader.generation.fetch_add(1, Relaxed) + 1;
            loader
                .tx
                .send((id, path.to_owned()))
                .map_err(io::Error::other)?;
            self.loading = true;
        }
        Ok(())
    }

    pub fn update(&mut self, ctx: &egui::Context, events: &mut Vec<Audition>) -> Option<String> {
        if let Some(loader) = &self.loader {
            let id = loader.generation.load(Relaxed);
            for (_, result) in loader
                .rx
                .try_iter()
                .filter(|(generation, _)| *generation == id)
            {
                self.loading = false;
                match result {
                    Ok(audio) => self.audio = audio,
                    Err(error) => {
                        self.play_when_ready = false;
                        let error = match error {
                            DecodeError::File(error) => error.to_string(),
                            DecodeError::Empty => tr("The file contains no audio").to_owned(),
                        };
                        let name = self
                            .path
                            .as_deref()
                            .map_or_else(String::new, |p| p.display().to_string());
                        return Some(trf("Cannot preview {}: {}", &[&name, &error]));
                    }
                }
            }
        }
        if self.play_when_ready && self.audio.is_some() {
            self.play_when_ready = false;
            self.play(events);
        }
        if self
            .progress
            .as_ref()
            .is_some_and(|p| p.position().is_none())
        {
            self.progress = None;
            self.position = 0.0;
        }
        if self.playing() {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        None
    }

    pub fn playing(&self) -> bool {
        self.progress.is_some() || self.loading && self.play_when_ready
    }

    pub fn selected(&self) -> bool {
        self.path.is_some()
    }

    pub fn toggle(&mut self, events: &mut Vec<Audition>, ctx: &egui::Context) -> Option<String> {
        if self.playing() {
            self.stop(events);
        } else if self.loading {
            self.play_when_ready = true;
        } else if self.audio.is_some() {
            self.play(events);
        } else if let Some(path) = self.path.clone() {
            self.play_when_ready = true;
            return self
                .load(&path, ctx)
                .err()
                .map(|e| trf("Cannot preview {}: {}", &[&path.display(), &e]));
        }
        None
    }

    fn play(&mut self, events: &mut Vec<Audition>) {
        if let Some(audio) = &self.audio {
            let progress = AuditionProgress::default();
            let mut player = audio.player.clone().with_progress(progress.clone());
            player.seek(self.position.min(0.999));
            self.progress = Some(progress);
            events.push(Audition::StartFilePreview(Box::new(player)));
        }
    }

    pub fn stop(&mut self, events: &mut Vec<Audition>) {
        self.play_when_ready = false;
        if self.progress.take().is_some() {
            self.position = 0.0;
            events.push(Audition::StopFilePreview);
        }
    }

    pub fn clear(&mut self, events: &mut Vec<Audition>) {
        self.stop(events);
        if let Some(loader) = &self.loader {
            loader.cancel();
        }
        self.path = None;
        self.audio = None;
        self.position = 0.0;
        self.loading = false;
    }

    pub fn position(&self) -> f32 {
        self.progress
            .as_ref()
            .and_then(AuditionProgress::position)
            .unwrap_or(self.position)
    }

    pub fn seek(&mut self, position: f32, events: &mut Vec<Audition>) {
        self.position = position.clamp(0.0, 0.999);
        if self.progress.is_some() {
            if let Some(Audition::SeekFilePreview(last)) = events.last_mut() {
                *last = self.position;
            } else {
                events.push(Audition::SeekFilePreview(self.position));
            }
        }
    }

    pub fn peaks(&self) -> Option<&[(f32, f32)]> {
        self.audio.as_ref().map(|a| a.peaks.as_slice())
    }
}
