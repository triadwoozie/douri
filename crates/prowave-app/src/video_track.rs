//! Floating Video Track timing, SMPTE sync formatting, and audio-to-movie mux command helpers.

use std::path::Path;
use std::process::Command;

/// Supported SMPTE frame rates for video track sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SmpteRate {
    Fps24,
    Fps25,
    #[default]
    Fps2997Drop,
    Fps30,
}

impl SmpteRate {
    pub const fn nominal_fps(self) -> u32 {
        match self {
            Self::Fps24 => 24,
            Self::Fps25 => 25,
            Self::Fps2997Drop | Self::Fps30 => 30,
        }
    }

    pub const fn exact_fps(self) -> f64 {
        match self {
            Self::Fps24 => 24.0,
            Self::Fps25 => 25.0,
            Self::Fps2997Drop => 30_000.0 / 1001.0,
            Self::Fps30 => 30.0,
        }
    }
}

/// Formats `seconds` as SMPTE timecode (`HH:MM:SS:FF`, or `HH:MM:SS;FF` for drop-frame 29.97).
pub fn format_smpte(seconds: f64, rate: SmpteRate) -> String {
    let s = seconds.max(0.0);
    let total_frames = (s * rate.exact_fps()).floor() as u64;
    let fps = u64::from(rate.nominal_fps());
    let frames = total_frames % fps;
    let total_secs = total_frames / fps;
    let secs = total_secs % 60;
    let total_mins = total_secs / 60;
    let mins = total_mins % 60;
    let hours = total_mins / 60;
    let sep = if rate == SmpteRate::Fps2997Drop { ';' } else { ':' };
    format!("{hours:02}:{mins:02}:{secs:02}{sep}{frames:02}")
}

/// Converts a musical beat position into wall-clock seconds relative to a video offset.
pub fn beat_to_video_seconds(beat: f64, bpm: f64, movie_start_sec: f64) -> f64 {
    let bpm = bpm.max(1.0);
    (movie_start_sec + beat * (60.0 / bpm)).max(0.0)
}

/// Builds an `ffmpeg` command to mux a bounced audio file into a movie container without re-encoding video.
pub fn build_audio_to_movie_cmd(video_in: &Path, audio_in: &Path, video_out: &Path) -> Command {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-i"])
        .arg(video_in)
        .arg("-i")
        .arg(audio_in)
        .args([
            "-c:v",
            "copy",
            "-c:a",
            "aac",
            "-b:a",
            "256k",
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-shortest",
        ])
        .arg(video_out);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_smpte_correctly() {
        assert_eq!(format_smpte(0.0, SmpteRate::Fps24), "00:00:00:00");
        assert_eq!(format_smpte(65.5, SmpteRate::Fps30), "00:01:05:15");
        assert_eq!(format_smpte(1.0, SmpteRate::Fps2997Drop), "00:00:00;29");
    }

    #[test]
    fn mux_command_copies_video_stream() {
        let cmd = build_audio_to_movie_cmd(
            Path::new("in.mp4"),
            Path::new("mix.wav"),
            Path::new("out.mp4"),
        );
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(cmd.get_program().to_string_lossy(), "ffmpeg");
        assert!(args.windows(2).any(|w| w == ["-c:v", "copy"]));
    }
}
