//! Supersonic ingest: turns a lossless master into the Opus renditions a
//! release manifest describes.
//!
//! For each input file this crate measures loudness and true peak (EBU
//! R128), encodes Ogg Opus at 64 kbps and 128 kbps, and reports duration,
//! size, BLAKE3 root and a seek table. For a release it measures the
//! loudness of all tracks as one programme, for the album gain. The audio is never re-mastered: loudness is only measured and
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

use supersonic_core::manifest::{Codec, Rendition, MAX_ABS_GAIN_CENTI_DB, SEEK_INTERVAL_MS};
use supersonic_core::types::Blake3Hash;

pub mod folder;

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
    /// True peak in hundredths of a dBTP, clamped to what a manifest
    /// allows. Measured on the highest rendition as it decodes, not on the
    /// master: lossy encoding moves the peak, and what is played is the
    /// rendition. The lower rendition differs by a few tenths of a dB,
    /// which the player's 1 dB of headroom absorbs (ADR 0018).
    pub true_peak_centi_db: i32,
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

/// A true peak in dBTP as hundredths of a dB, clamped to what a manifest
/// allows.
pub fn centi_db_for(true_peak_dbtp: f64) -> i32 {
    let limit = f64::from(MAX_ABS_GAIN_CENTI_DB);
    (true_peak_dbtp * 100.0).round().clamp(-limit, limit) as i32
}

/// What was measured of some audio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    /// Integrated loudness (EBU R128), in LUFS.
    pub integrated_lufs: f64,
    /// True peak, in dBTP.
    pub true_peak_dbtp: f64,
}

fn parse_loudness(input: &Path, stderr: &[u8]) -> Result<Loudness, IngestError> {
    let text = String::from_utf8_lossy(stderr);
    let number = |key, what| {
        json_number(&text, key).ok_or(IngestError::Unparsable {
            tool: "ffmpeg",
            what,
        })
    };
    let integrated_lufs = number("input_i", "the integrated loudness")?;
    let true_peak_dbtp = number("input_tp", "the true peak")?;
    if !integrated_lufs.is_finite() || !true_peak_dbtp.is_finite() {
        // ffmpeg reports "-inf" for silence.
        return Err(IngestError::NoAudio(input.to_owned()));
    }
    Ok(Loudness {
        integrated_lufs,
        true_peak_dbtp,
    })
}

/// Measures the integrated loudness (EBU R128) and the true peak of the
/// first audio stream.
pub fn measure_loudness(input: &Path) -> Result<Loudness, IngestError> {
    let output = checked(
        "ffmpeg",
        input,
        Command::new("ffmpeg")
            .args(["-hide_banner", "-nostats", "-i"])
            .arg(input)
            .args(["-map", "0:a:0", "-af", "loudnorm=print_format=json"])
            .args(["-f", "null", "-"]),
    )?;
    parse_loudness(input, &output.stderr)
}

/// Measures the integrated loudness of several files played one after the
/// other, as one programme: what the album gain of a release is computed
/// from (ADR 0018). It is one gated measurement over all of the audio, not
/// an average of the tracks' own figures. For one file it is that file's
/// loudness.
pub fn measure_album_loudness(inputs: &[&Path]) -> Result<f64, IngestError> {
    let Some(first) = inputs.first() else {
        return Err(IngestError::NoAudio(PathBuf::new()));
    };
    let mut command = Command::new("ffmpeg");
    command.args(["-hide_banner", "-nostats"]);
    let mut graph = String::new();
    for (index, input) in inputs.iter().enumerate() {
        command.arg("-i").arg(input);
        // One format for all, so that they can be joined.
        graph.push_str(&format!(
            "[{index}:a:0]aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[a{index}];"
        ));
    }
    for index in 0..inputs.len() {
        graph.push_str(&format!("[a{index}]"));
    }
    graph.push_str(&format!(
        "concat=n={}:v=0:a=1,loudnorm=print_format=json[out]",
        inputs.len()
    ));
    command
        .args(["-filter_complex", &graph, "-map", "[out]"])
        .args(["-f", "null", "-"]);
    let output = checked("ffmpeg", first, &mut command)?;
    Ok(parse_loudness(first, &output.stderr)?.integrated_lufs)
}

/// The seek table of an Ogg Opus file (ADR 0018): entry `n` is the byte
/// offset of the page in which the audio at `n` times ten seconds falls.
///
/// The file is read as its pages say, from the first: a page's granule
/// position is the number of 48 kHz samples that end in it, counted from
/// before the pre-skip that the identification header states. Empty if
/// the bytes are not a run of Ogg pages starting with an Opus header, or
/// if the table would not be strictly ascending (pages longer than ten
/// seconds): a table is a hint, and no table is always correct.
pub fn seek_table(data: &[u8], duration_ms: u64) -> Vec<u64> {
    let mut table = Vec::new();
    let mut offset = 0usize;
    let mut pre_skip: Option<u64> = None;
    // Where the page run that the next finished packet started in begins.
    let mut run_start: Option<usize> = None;
    let mut wanted_ms = 0u64;
    while wanted_ms < duration_ms && data.len() - offset >= 27 {
        let page = &data[offset..];
        if &page[..4] != b"OggS" || page[4] != 0 {
            return Vec::new();
        }
        let segments = usize::from(page[26]);
        let Some(lacing) = page.get(27..27 + segments) else {
            return Vec::new();
        };
        let body: usize = lacing.iter().map(|&length| usize::from(length)).sum();
        let size = 27 + segments + body;
        if page.len() < size {
            return Vec::new();
        }
        let payload = &page[27 + segments..size];
        let granule = u64::from_le_bytes(page[6..14].try_into().expect("eight bytes"));
        match pre_skip {
            None => {
                // The first page holds the identification header alone.
                if payload.len() < 19 || &payload[..8] != b"OpusHead" {
                    return Vec::new();
                }
                pre_skip = Some(u64::from(u16::from_le_bytes([payload[10], payload[11]])));
            }
            // Header pages (the comment header) end no audio.
            Some(_) if granule == 0 => {}
            Some(pre_skip) => {
                let start = *run_start.get_or_insert(offset);
                // No packet ends in a page with this granule position.
                if granule != u64::MAX {
                    let ends_ms = granule.saturating_sub(pre_skip) / 48;
                    while wanted_ms < duration_ms && wanted_ms < ends_ms {
                        table.push(start as u64);
                        wanted_ms += SEEK_INTERVAL_MS;
                    }
                    run_start = None;
                }
            }
        }
        offset += size;
    }
    if table.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Vec::new();
    }
    table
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
    let loudness = measure_loudness(input)?;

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
                codec: Codec::OggOpus,
                seek: seek_table(&data, duration),
                bitrate,
                blake3_root: Blake3Hash::of(&data),
                size: data.len() as u64,
            },
        });
    }
    if duration == 0 {
        return Err(IngestError::NoAudio(input.to_owned()));
    }
    let highest = &renditions.last().expect("there are bitrates").path;
    let true_peak_dbtp = measure_loudness(highest)?.true_peak_dbtp;
    Ok(IngestedTrack {
        duration_ms: duration,
        loudness_lufs: loudness.integrated_lufs,
        gain_centi_db: gain_for(loudness.integrated_lufs),
        true_peak_centi_db: centi_db_for(true_peak_dbtp),
        renditions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use supersonic_core::manifest::max_seek_entries;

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

    /// One Ogg page with the given granule position and payload size.
    fn page(granule: u64, payload: &[u8]) -> Vec<u8> {
        let mut page = b"OggS\0\0".to_vec();
        page.extend_from_slice(&granule.to_le_bytes());
        page.extend_from_slice(&[0; 12]); // serial, sequence, checksum
        let mut lacing = vec![255u8; payload.len() / 255];
        lacing.push((payload.len() % 255) as u8);
        page.push(lacing.len() as u8);
        page.extend_from_slice(&lacing);
        page.extend_from_slice(payload);
        page
    }

    /// An Opus stream of `pages` audio pages of `page_ms` each.
    fn ogg(pre_skip: u16, pages: u64, page_ms: u64) -> (Vec<u8>, Vec<u64>) {
        let mut head = b"OpusHead\x01\x02".to_vec();
        head.extend_from_slice(&pre_skip.to_le_bytes());
        head.extend_from_slice(&[0; 7]);
        let mut data = page(0, &head);
        data.extend(page(0, b"OpusTags and so on"));
        let mut offsets = Vec::new();
        for n in 1..=pages {
            offsets.push(data.len() as u64);
            let granule = u64::from(pre_skip) + n * page_ms * 48;
            data.extend(page(granule, &vec![7; 300 + n as usize]));
        }
        (data, offsets)
    }

    #[test]
    fn the_seek_table_names_the_page_each_ten_seconds_fall_in() {
        // One-second pages, 35 seconds: the audio at 0, 10, 20 and 30 s is
        // in pages 0, 10, 20 and 30.
        let (data, offsets) = ogg(312, 35, 1000);
        assert_eq!(
            seek_table(&data, 35_000),
            [offsets[0], offsets[10], offsets[20], offsets[30]]
        );
        // The pre-skip is not audio: the tenth page ends at ten seconds
        // exactly, so the audio at ten seconds is in the one after it.
        assert_eq!(seek_table(&data, 10_001).len(), 2);
        assert_eq!(seek_table(&data, 10_000), [offsets[0]]);
        assert_eq!(seek_table(&data, 0), Vec::<u64>::new());
        // Never more entries than core allows for the duration.
        for duration in [1, 9_999, 10_000, 34_999, 35_000] {
            let table = seek_table(&data, duration);
            assert!(table.len() as u64 <= max_seek_entries(duration));
        }
        // Pages of four seconds: 0 s in page 0, 10 s in page 2 (8..12 s).
        let (data, offsets) = ogg(0, 6, 4000);
        assert_eq!(
            seek_table(&data, 24_000),
            [offsets[0], offsets[2], offsets[5]]
        );
        // A page in which no packet ends belongs to the run that the next
        // one finishes.
        let (mut data, _) = ogg(0, 0, 1000);
        let first = data.len() as u64;
        data.extend(page(u64::MAX, &[1; 500]));
        data.extend(page(8_000 * 48, &[1; 500]));
        let second = data.len() as u64;
        data.extend(page(20_000 * 48, &[1; 500]));
        assert_eq!(seek_table(&data, 20_000), [first, second]);
    }

    #[test]
    fn no_seek_table_rather_than_a_wrong_one() {
        let (data, _) = ogg(312, 35, 1000);
        // Not Ogg, not Opus, cut short, a later stream version.
        assert!(seek_table(b"RIFF....WAVE", 35_000).is_empty());
        assert!(seek_table(&[], 35_000).is_empty());
        let mut vorbis = data.clone();
        vorbis[28..36].copy_from_slice(b"\x01vorbis\0");
        assert!(seek_table(&vorbis, 35_000).is_empty());
        let mut versioned = data.clone();
        versioned[4] = 1;
        assert!(seek_table(&versioned, 35_000).is_empty());
        let mut broken = data.clone();
        broken[5000] ^= 0xff;
        let table = seek_table(&broken, 35_000);
        assert!(table.is_empty() || table.windows(2).all(|pair| pair[0] < pair[1]));
        // Truncated anywhere: never a panic, never out of order.
        for len in (0..data.len()).step_by(97) {
            let table = seek_table(&data[..len], 35_000);
            assert!(table.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(table.iter().all(|offset| *offset < len as u64));
        }
        // Pages longer than ten seconds would repeat an offset.
        let (long, _) = ogg(0, 3, 25_000);
        assert!(seek_table(&long, 75_000).is_empty());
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
        // A half-scale sine peaks at about -6 dBTP.
        assert!(
            (-650..=-550).contains(&track.true_peak_centi_db),
            "{track:?}"
        );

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
        // Four seconds: one seek entry, the first audio page, after the
        // two header pages.
        for encoded in &track.renditions {
            let data = std::fs::read(&encoded.path).unwrap();
            let [first] = encoded.rendition.seek[..] else {
                panic!("{:?}", encoded.rendition.seek)
            };
            assert!(first > 0 && first < 2_000, "{first}");
            assert_eq!(&data[first as usize..first as usize + 4], b"OggS");
        }

        // The audio is not re-mastered: a quieter master stays quieter.
        let quiet = dir.path().join("quiet.wav");
        write_wav(&quiet, 4.0, 0.05);
        let quiet_track = ingest_track(&quiet, &dir.path().join("out"), "02-quiet").unwrap();
        assert!(quiet_track.loudness_lufs < track.loudness_lufs - 15.0);
        assert!(quiet_track.gain_centi_db > track.gain_centi_db + 1500);
        assert!(quiet_track.true_peak_centi_db < track.true_peak_centi_db - 1500);

        // The album figure is one measurement over all of it: of one file
        // it is that file's loudness, and of a loud and a quiet file it is
        // near the loud one (the quiet one falls under the gate), not the
        // mean of the two.
        let alone = measure_album_loudness(&[&input]).unwrap();
        assert!((alone - track.loudness_lufs).abs() < 0.2, "{alone}");
        let both = measure_album_loudness(&[&input, &quiet]).unwrap();
        assert!(both < alone + 0.2, "{both}");
        assert!(both > alone - 4.0, "{both}");
        assert!(matches!(
            measure_album_loudness(&[]),
            Err(IngestError::NoAudio(_))
        ));
    }

    /// A track long enough for a real seek table, through the real ffmpeg.
    #[test]
    fn a_real_encode_gets_a_seek_table_that_points_at_pages() {
        if let Err(error) = check_tools() {
            eprintln!("SKIPPED: {error}");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("long.wav");
        write_wav(&input, 47.0, 0.3);
        let track = ingest_track(&input, &dir.path().join("out"), "long").unwrap();
        for encoded in &track.renditions {
            let data = std::fs::read(&encoded.path).unwrap();
            let seek = &encoded.rendition.seek;
            assert_eq!(seek.len(), 5, "{seek:?}");
            assert!(seek.len() as u64 <= max_seek_entries(track.duration_ms));
            assert!(seek.windows(2).all(|pair| pair[0] < pair[1]));
            for offset in seek {
                assert_eq!(&data[*offset as usize..*offset as usize + 4], b"OggS");
            }
            // Roughly evenly spaced: ten seconds of audio each.
            let step = encoded.rendition.size / 47 * 10;
            for pair in seek.windows(2) {
                let gap = pair[1] - pair[0];
                assert!(gap > step / 2 && gap < step * 2, "{seek:?}");
            }
        }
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
