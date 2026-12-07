//! Supersonic ingest: turns a lossless master into the Opus renditions a
//! release manifest describes.
//!
//! For each input file this crate measures loudness (EBU R128), encodes
//! Ogg Opus at 64 kbps and 128 kbps, and reports duration, size and BLAKE3
//! root. The audio is never re-mastered: loudness is only measured and
//! stored as a gain value for players to apply.
//!
//! # External dependency: ffmpeg
//!
//! Decoding, measuring and encoding are done by the `ffmpeg` and `ffprobe`
//! command-line tools, which must be on `PATH`, and ffmpeg must be built
//! with `libopus`. [`check_tools`] verifies this up front and explains how
//! to fix it. See ADR 0011.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use supersonic_core::manifest::{Rendition, MAX_ABS_GAIN_CENTI_DB};
use supersonic_core::types::Blake3Hash;

/// The renditions every track gets, in bits per second, ascending.
pub const BITRATES: [u32; 2] = [64_000, 128_000];

/// The loudness the stored gain brings a track to, in LUFS: the EBU R128
/// target level, which is also the reference of Opus `R128_TRACK_GAIN`.
pub const REFERENCE_LUFS: f64 = -23.0;

const INSTALL_HINT: &str = "Supersonic ingest needs the ffmpeg and ffprobe command-line tools, \
with ffmpeg built with libopus.\n  Debian/Ubuntu: sudo apt install ffmpeg\n  macOS:         \
brew install ffmpeg\n  Windows:       winget install Gyan.FFmpeg\nThen check with: ffmpeg \
-hide_banner -encoders | grep libopus";

/// Why ingest failed.
#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    /// ffmpeg or ffprobe is not installed or not on `PATH`.
    #[error("`{tool}` was not found on PATH.\n{INSTALL_HINT}")]
    ToolMissing {
        /// The missing program.
        tool: &'static str,
    },
    /// ffmpeg is installed but cannot encode Opus.
    #[error("the installed ffmpeg has no libopus encoder.\n{INSTALL_HINT}")]
    NoOpusEncoder,
    /// The input file does not exist or cannot be read.
    #[error("cannot read input file {0}")]
    InputUnreadable(PathBuf),
    /// ffmpeg or ffprobe ran but failed.
    #[error("{tool} failed on {input}:\n{stderr}")]
    ToolFailed {
        /// The program that failed.
        tool: &'static str,
        /// The file it was working on.
        input: PathBuf,
        /// The end of its error output.
        stderr: String,
    },
    /// The tool's output could not be understood.
    #[error("could not read {what} from {tool} output")]
    Unparsable {
        /// The program whose output was unexpected.
        tool: &'static str,
        /// What was being looked for.
        what: &'static str,
    },
    /// The input has no measurable audio (silence or zero length).
    #[error("{0} has no measurable audio (silent or empty)")]
    NoAudio(PathBuf),
    /// A filesystem error.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// One encoded rendition on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedRendition {
    /// The Ogg Opus file.
    pub path: PathBuf,
    /// Its description for the manifest.
    pub rendition: Rendition,
}

/// The result of ingesting one track.
#[derive(Clone, Debug, PartialEq)]
pub struct IngestedTrack {
    /// Duration in milliseconds.
    pub duration_ms: u64,
    /// Measured integrated loudness of the master, in LUFS.
    pub loudness_lufs: f64,
    /// Gain that brings the track to [`REFERENCE_LUFS`], in hundredths of a
    /// dB, clamped to what a manifest allows.
    pub gain_centi_db: i32,
    /// The renditions, in ascending bitrate order.
    pub renditions: Vec<EncodedRendition>,
}

fn run(tool: &'static str, command: &mut Command) -> Result<std::process::Output, IngestError> {
    command
        .stdin(Stdio::null())
        .output()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => IngestError::ToolMissing { tool },
            _ => IngestError::Io(error),
        })
}

/// Checks that ffmpeg and ffprobe are installed and that ffmpeg can encode
/// Opus. Call this before starting work, so a missing tool is reported once
/// and clearly.
pub fn check_tools() -> Result<(), IngestError> {
    run("ffprobe", Command::new("ffprobe").arg("-version"))?;
    let encoders = run(
        "ffmpeg",
        Command::new("ffmpeg").args(["-hide_banner", "-encoders"]),
    )?;
    if !String::from_utf8_lossy(&encoders.stdout).contains("libopus") {
        return Err(IngestError::NoOpusEncoder);
    }
    Ok(())
}

fn tail(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(8)..].join("\n")
}

fn checked(
    tool: &'static str,
    input: &Path,
    command: &mut Command,
) -> Result<std::process::Output, IngestError> {
    let output = run(tool, command)?;
    if !output.status.success() {
        return Err(IngestError::ToolFailed {
            tool,
            input: input.to_owned(),
            stderr: tail(&output.stderr),
        });
    }
    Ok(output)
}

/// Extracts the number from a line such as `"input_i" : "-14.20",` in the
/// JSON block that ffmpeg's loudnorm filter prints.
fn json_number(text: &str, key: &str) -> Option<f64> {
    let after = &text[text.rfind(&format!("\"{key}\""))?..];
    let value = after.split(':').nth(1)?.split('"').nth(1)?;
    value.trim().parse().ok()
}

/// The gain, in hundredths of a dB, that brings audio measured at
/// `loudness_lufs` to [`REFERENCE_LUFS`].
pub fn gain_for(loudness_lufs: f64) -> i32 {
    let centi_db = ((REFERENCE_LUFS - loudness_lufs) * 100.0).round();
    let limit = f64::from(MAX_ABS_GAIN_CENTI_DB);
    centi_db.clamp(-limit, limit) as i32
}

/// Measures the integrated loudness (EBU R128) of the first audio stream.
pub fn measure_loudness(input: &Path) -> Result<f64, IngestError> {
    let output = checked(
        "ffmpeg",
        input,
        Command::new("ffmpeg")
            .args(["-hide_banner", "-nostats", "-i"])
            .arg(input)
            .args(["-map", "0:a:0", "-af", "loudnorm=print_format=json"])
            .args(["-f", "null", "-"]),
    )?;
    let loudness = json_number(&String::from_utf8_lossy(&output.stderr), "input_i").ok_or(
        IngestError::Unparsable {
            tool: "ffmpeg",
            what: "the integrated loudness",
        },
    )?;
    if !loudness.is_finite() {
        // ffmpeg reports "-inf" for silence.
        return Err(IngestError::NoAudio(input.to_owned()));
    }
    Ok(loudness)
}

fn duration_ms(file: &Path) -> Result<u64, IngestError> {
    let output = checked(
        "ffprobe",
        file,
        Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "format=duration"])
            .args(["-of", "default=noprint_wrappers=1:nokey=1"])
            .arg(file),
    )?;
    let seconds: f64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .map_err(|_| IngestError::Unparsable {
            tool: "ffprobe",
            what: "the duration",
        })?;
    Ok((seconds * 1000.0).round() as u64)
}

fn encode(input: &Path, bitrate: u32, output: &Path) -> Result<(), IngestError> {
    checked(
        "ffmpeg",
        input,
        Command::new("ffmpeg")
            .args(["-hide_banner", "-nostats", "-loglevel", "error", "-y", "-i"])
            .arg(input)
            // First audio stream only; no cover art, no tags from the master.
            .args(["-map", "0:a:0", "-vn", "-map_metadata", "-1"])
            // Opus always runs at 48 kHz.
            .args(["-ar", "48000", "-c:a", "libopus", "-application", "audio"])
            .args(["-vbr", "on", "-b:a", &bitrate.to_string()])
            // No encoder version strings or random stream serials.
            .args(["-fflags", "+bitexact", "-flags:a", "+bitexact"])
            .args(["-f", "ogg"])
            .arg(output),
    )?;
    Ok(())
}

/// Ingests one lossless file (WAV, FLAC or anything ffmpeg decodes): measures
/// loudness and writes one Ogg Opus file per entry of [`BITRATES`] into
/// `out_dir`, named `<stem>.<kbps>k.ogg`.
pub fn ingest_track(
    input: &Path,
    out_dir: &Path,
    stem: &str,
) -> Result<IngestedTrack, IngestError> {
    if !input.is_file() {
        return Err(IngestError::InputUnreadable(input.to_owned()));
    }
    std::fs::create_dir_all(out_dir)?;
    let loudness_lufs = measure_loudness(input)?;

    let mut renditions = Vec::new();
    let mut duration = 0;
    for bitrate in BITRATES {
        let path = out_dir.join(format!("{stem}.{}k.ogg", bitrate / 1000));
        encode(input, bitrate, &path)?;
        let data = std::fs::read(&path)?;
        duration = duration_ms(&path)?;
        renditions.push(EncodedRendition {
            path,
            rendition: Rendition {
                bitrate,
                blake3_root: Blake3Hash::of(&data),
                size: data.len() as u64,
            },
        });
    }
    if duration == 0 {
        return Err(IngestError::NoAudio(input.to_owned()));
    }
    Ok(IngestedTrack {
        duration_ms: duration,
        loudness_lufs,
        gain_centi_db: gain_for(loudness_lufs),
        renditions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_is_relative_to_the_reference_and_clamped() {
        assert_eq!(gain_for(-23.0), 0);
        assert_eq!(gain_for(-14.0), -900);
        assert_eq!(gain_for(-30.55), 755);
        assert_eq!(gain_for(-200.0), MAX_ABS_GAIN_CENTI_DB);
        assert_eq!(gain_for(80.0), -MAX_ABS_GAIN_CENTI_DB);
    }

    #[test]
    fn parses_loudnorm_json() {
        let stderr =
            "[Parsed_loudnorm_0 @ 0x55]\n{\n\t\"input_i\" : \"-14.21\",\n\t\"input_tp\" : \
                      \"-0.30\",\n\t\"output_i\" : \"-24.0\"\n}\n";
        assert_eq!(json_number(stderr, "input_i"), Some(-14.21));
        assert_eq!(json_number(stderr, "input_tp"), Some(-0.30));
        assert_eq!(json_number(stderr, "missing"), None);
        assert_eq!(
            json_number("\"input_i\" : \"-inf\"", "input_i"),
            Some(f64::NEG_INFINITY)
        );
    }

    #[test]
    fn missing_tool_error_says_how_to_fix_it() {
        let message = IngestError::ToolMissing { tool: "ffmpeg" }.to_string();
        assert!(message.contains("`ffmpeg` was not found on PATH"));
        assert!(message.contains("apt install ffmpeg"));
        assert!(IngestError::NoOpusEncoder.to_string().contains("libopus"));

        // A program that certainly does not exist maps to ToolMissing.
        let error = run("ffmpeg", &mut Command::new("supersonic-no-such-tool")).unwrap_err();
        assert!(matches!(error, IngestError::ToolMissing { tool: "ffmpeg" }));
    }

    /// Writes a mono 16-bit WAV with a sine tone.
    fn write_wav(path: &Path, seconds: f64, amplitude: f64) {
        let rate = 44_100u32;
        let samples = (seconds * f64::from(rate)) as u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples * 2).to_le_bytes());
        for n in 0..samples {
            let t = f64::from(n) / f64::from(rate);
            let value = (t * 440.0 * std::f64::consts::TAU).sin() * amplitude;
            wav.extend_from_slice(&((value * f64::from(i16::MAX)) as i16).to_le_bytes());
        }
        std::fs::write(path, wav).unwrap();
    }

    /// End to end through the real ffmpeg. Skipped, loudly, where ffmpeg
    /// with libopus is not installed (CI installs it).
    #[test]
    fn ingests_a_wav_into_two_opus_renditions() {
        if let Err(error) = check_tools() {
            eprintln!("SKIPPED: {error}");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("tone.wav");
        write_wav(&input, 4.0, 0.5);

        let track = ingest_track(&input, &dir.path().join("out"), "01-tone").unwrap();
        assert!((3_900..=4_200).contains(&track.duration_ms), "{track:?}");
        // A half-scale sine is around -9 LUFS: louder than the reference.
        assert!((-13.0..=-6.0).contains(&track.loudness_lufs), "{track:?}");
        assert_eq!(track.gain_centi_db, gain_for(track.loudness_lufs));
        assert!(track.gain_centi_db < 0);

        assert_eq!(track.renditions.len(), 2);
        let bitrates: Vec<u32> = track
            .renditions
            .iter()
            .map(|r| r.rendition.bitrate)
            .collect();
        assert_eq!(bitrates, BITRATES);
        for encoded in &track.renditions {
            let data = std::fs::read(&encoded.path).unwrap();
            assert_eq!(&data[..4], b"OggS");
            assert!(data.windows(8).any(|w| w == b"OpusHead"));
            assert_eq!(encoded.rendition.size, data.len() as u64);
            assert_eq!(encoded.rendition.blake3_root, Blake3Hash::of(&data));
        }
        assert!(track.renditions[0].rendition.size < track.renditions[1].rendition.size);

        // The audio is not re-mastered: a quieter master stays quieter.
        let quiet = dir.path().join("quiet.wav");
        write_wav(&quiet, 4.0, 0.05);
        let quiet_track = ingest_track(&quiet, &dir.path().join("out"), "02-quiet").unwrap();
        assert!(quiet_track.loudness_lufs < track.loudness_lufs - 15.0);
        assert!(quiet_track.gain_centi_db > track.gain_centi_db + 1500);
    }

    #[test]
    fn bad_inputs_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("nope.wav");
        assert!(matches!(
            ingest_track(&missing, dir.path(), "x"),
            Err(IngestError::InputUnreadable(_))
        ));
        if check_tools().is_err() {
            eprintln!("SKIPPED the rest: ffmpeg not available");
            return;
        }
        let garbage = dir.path().join("garbage.wav");
        std::fs::write(&garbage, b"this is not audio").unwrap();
        assert!(matches!(
            ingest_track(&garbage, dir.path(), "x"),
            Err(IngestError::ToolFailed { tool: "ffmpeg", .. })
        ));
        let silence = dir.path().join("silence.wav");
        write_wav(&silence, 2.0, 0.0);
        assert!(matches!(
            ingest_track(&silence, dir.path(), "x"),
            Err(IngestError::NoAudio(_))
        ));
    }
}
