//! The player against ffmpeg: what it decodes from an Ogg Opus file is
//! what ffmpeg decodes from it, sample for sample in count and within
//! rounding in value, whether the file is all here, arrives in pieces,
//! or is entered in the middle. And two tracks join without a gap.
//!
//! Needs `ffmpeg` (as the ingest tests do). No sound device is used.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use supersonic_player::track::{Step, Track};
use supersonic_player::{Bytes, Item, Player, Source, State, RATE};

fn ffmpeg(args: &[&str]) {
    let done = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .status()
        .expect("ffmpeg is installed");
    assert!(done.success(), "ffmpeg {args:?}");
}

/// An Ogg Opus file of a tone that changes all the time, so that a
/// place in it is told from any other, and what ffmpeg decodes from it.
fn encode(
    dir: &Path,
    name: &str,
    seconds: &str,
    channels: &str,
    pitch: u32,
) -> (Vec<u8>, Vec<f32>) {
    let opus = dir.join(format!("{name}.opus"));
    let pcm = dir.join(format!("{name}.f32"));
    let tone = format!(
        "aevalsrc=0.4*sin(2*PI*({pitch}+40*t)*t)|0.3*sin(2*PI*({pitch}*1.5+25*t)*t):s=44100:d={seconds}"
    );
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        &tone,
        "-ac",
        channels,
        "-c:a",
        "libopus",
        "-b:a",
        "96k",
        opus.to_str().unwrap(),
    ]);
    ffmpeg(&[
        "-c:a",
        "libopus",
        "-i",
        opus.to_str().unwrap(),
        "-f",
        "f32le",
        "-ar",
        "48000",
        pcm.to_str().unwrap(),
    ]);
    let samples = std::fs::read(pcm).unwrap();
    let samples = samples
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes));
    // The player gives stereo: a mono file is heard on both sides.
    let reference = if channels == "1" {
        samples.flat_map(|sample| [sample, sample]).collect()
    } else {
        samples.collect()
    };
    (std::fs::read(opus).unwrap(), reference)
}

/// A file of which only the first `here` bytes have arrived.
#[derive(Clone)]
struct Arriving {
    bytes: Arc<Vec<u8>>,
    here: Arc<AtomicU64>,
}

impl Arriving {
    fn new(bytes: Vec<u8>, here: u64) -> Self {
        Self {
            bytes: Arc::new(bytes),
            here: Arc::new(AtomicU64::new(here)),
        }
    }

    fn all(bytes: Vec<u8>) -> Self {
        let size = bytes.len() as u64;
        Self::new(bytes, size)
    }
}

impl Source for Arriving {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read(&mut self, offset: u64, most: usize) -> Bytes {
        let here = self.here.load(Ordering::SeqCst).min(self.size());
        if offset >= here {
            return Bytes::NotYet;
        }
        let end = here.min(offset + most as u64);
        Bytes::Some(self.bytes[offset as usize..end as usize].to_vec())
    }

    /// As a seek table would have it, but deliberately not at a page:
    /// a player must cope.
    fn start_of(&self, at_ms: u64) -> u64 {
        let seconds = self.bytes.len() as u64 * 8 / 96_000;
        if seconds == 0 || at_ms < 500 {
            return 0;
        }
        (self.size() * (at_ms - 400) / (seconds * 1000)).min(self.size())
    }
}

/// Decodes a track to its end. Returns the samples and where the first
/// of them belongs.
fn decode(track: &mut Track<Arriving>) -> (Vec<f32>, u64) {
    let mut out = Vec::new();
    let mut first = None;
    let mut expected = None;
    loop {
        let before = out.len();
        match track.step(&mut out) {
            Step::Samples { at } => {
                first.get_or_insert(at);
                // Every run follows the one before.
                if let Some(expected) = expected {
                    assert_eq!(at, expected);
                }
                expected = Some(at + ((out.len() - before) / 2) as u64);
            }
            Step::Again => {}
            Step::End => return (out, first.unwrap_or(0)),
            other => panic!("{other:?}"),
        }
    }
}

/// The largest difference between two runs of samples.
fn worst(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_whole_file_decodes_to_what_ffmpeg_decodes() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, channels) in [("stereo", "2"), ("mono", "1")] {
        let (file, reference) = encode(tmp.path(), name, "3.21", channels, 300);
        let mut track = Track::new(Arriving::all(file), 1.0);
        let (samples, first) = decode(&mut track);
        assert_eq!(first, 0);
        // The same number of samples: the padding at both ends is cut
        // exactly, which is what lets tracks join.
        assert_eq!(samples.len(), reference.len(), "{name}");
        assert!(worst(&samples, &reference) < 1e-4, "{name}");
        // And nothing more comes.
        assert_eq!(track.step(&mut Vec::new()), Step::End);
    }
}

#[test]
fn a_file_that_arrives_in_pieces_decodes_the_same_and_waits_in_between() {
    let tmp = tempfile::tempdir().unwrap();
    let (file, reference) = encode(tmp.path(), "pieces", "2.5", "2", 500);
    let size = file.len() as u64;
    let source = Arriving::new(file, 0);
    let here = source.here.clone();
    let mut track = Track::new(source, 1.0);
    let mut out = Vec::new();
    let mut waits = 0;
    loop {
        match track.step(&mut out) {
            Step::NotYet => {
                waits += 1;
                assert!(here.load(Ordering::SeqCst) < size, "waiting for nothing");
                here.fetch_add(977, Ordering::SeqCst);
            }
            Step::End => break,
            Step::Samples { .. } | Step::Again => {}
            other => panic!("{other:?}"),
        }
    }
    assert!(waits > 10);
    assert_eq!(out.len(), reference.len());
    assert!(worst(&out, &reference) < 1e-4);
}

#[test]
fn a_seek_lands_on_the_sample_asked_for() {
    let tmp = tempfile::tempdir().unwrap();
    let (file, reference) = encode(tmp.path(), "seek", "12", "2", 220);
    for at_ms in [0u64, 37, 1_000, 5_555, 11_900] {
        // Before anything was read, and after playing from the top.
        for played_first in [false, true] {
            let mut track = Track::new(Arriving::all(file.clone()), 1.0);
            if played_first {
                let mut out = Vec::new();
                while out.len() < 2 * 48_000 {
                    track.step(&mut out);
                }
            }
            track.seek(at_ms);
            let (samples, first) = decode(&mut track);
            let asked = at_ms * u64::from(RATE) / 1000;
            assert_eq!(first, asked, "{at_ms} ms");
            let from = asked as usize * 2;
            assert_eq!(samples.len(), reference.len() - from, "{at_ms} ms");
            // The decoder starts in the middle of the stream, so the
            // first moments are close and then exact.
            assert!(worst(&samples, &reference[from..]) < 2e-2, "{at_ms} ms");
            let settled = (samples.len() / 2).min(9_600);
            assert!(
                worst(&samples[settled..], &reference[from + settled..]) < 1e-4,
                "{at_ms} ms"
            );
        }
    }
    // Past the end: nothing, and no failure.
    let mut track = Track::new(Arriving::all(file), 1.0);
    track.seek(60_000);
    assert!(decode(&mut track).0.is_empty());
}

#[test]
fn what_is_not_ogg_opus_fails_and_says_so() {
    for bytes in [vec![7u8; 300_000], b"OggS".to_vec(), Vec::new()] {
        let mut track = Track::new(Arriving::all(bytes), 1.0);
        let mut out = Vec::new();
        let end = loop {
            match track.step(&mut out) {
                Step::Again => {}
                other => break other,
            }
        };
        assert!(out.is_empty());
        assert!(matches!(end, Step::Failed(_)), "{end:?}");
    }
}

/// Stands in for the sound device: takes what the player has, in the
/// small pieces a device asks for, until `enough` says stop.
fn listen(player: &Player, mut enough: impl FnMut(&Player, &[f32]) -> bool) -> Vec<f32> {
    let renderer = player.renderer();
    let mut heard = Vec::new();
    let mut block = [0.0f32; 2 * 441];
    let deadline = Instant::now() + Duration::from_secs(20);
    while !enough(player, &heard) {
        assert!(Instant::now() < deadline, "the player never got there");
        let before = player.status();
        renderer.render(&mut block, 2);
        let after = player.status();
        // Silence that was not music is not kept: the count of what was
        // played says how much of the block was.
        if before.state == State::Playing || after.state != before.state {
            heard.extend_from_slice(&block);
        }
        if after.state != State::Playing {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    heard
}

/// Without the silence a device is given while the player waits.
fn music(heard: &[f32]) -> Vec<f32> {
    heard
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|pair| pair[0] != 0.0 || pair[1] != 0.0)
        .flatten()
        .copied()
        .collect()
}

#[test]
fn two_tracks_join_without_a_gap_and_the_place_is_known_throughout() {
    let tmp = tempfile::tempdir().unwrap();
    let (first, first_reference) = encode(tmp.path(), "one", "1.7", "2", 330);
    let (second, second_reference) = encode(tmp.path(), "two", "1.3", "2", 660);
    let player = Player::new();
    assert_eq!(player.status().state, State::Stopped);
    player.play(
        vec![
            Item {
                token: 11,
                source: Box::new(Arriving::all(first)),
                gain: 1.0,
            },
            Item {
                token: 22,
                source: Box::new(Arriving::all(second)),
                gain: 0.5,
            },
        ],
        0,
    );
    let mut tokens = Vec::new();
    let mut last = (0, 0);
    let heard = listen(&player, |player, _| {
        let status = player.status();
        if let Some(token) = status.token {
            if tokens.last() != Some(&token) {
                tokens.push(token);
                last = (token, 0);
            }
            // Within a track the place only moves forward.
            assert!(status.position_ms >= last.1, "{status:?} after {last:?}");
            last = (token, status.position_ms);
        }
        status.state == State::Stopped && !tokens.is_empty()
    });
    assert_eq!(tokens, vec![11, 22]);
    // The place at the end was near the end of the second track.
    assert!(last.1 >= 1_200, "{last:?}");
    // What was heard is the first track and then the second at half
    // the level, with not one sample between or missing.
    let mut expected = first_reference.clone();
    expected.extend(second_reference.iter().map(|sample| sample * 0.5));
    let heard = music(&heard);
    let expected = music(&expected);
    assert_eq!(heard.len(), expected.len());
    assert!(worst(&heard, &expected) < 1e-4);
    assert_eq!(player.status().token, None);
}

#[test]
fn pause_volume_seek_and_running_dry() {
    let tmp = tempfile::tempdir().unwrap();
    let (file, reference) = encode(tmp.path(), "long", "8", "2", 250);
    let size = file.len() as u64;
    // A third of the file is here.
    let source = Arriving::new(file, size / 3);
    let here = source.here.clone();
    let player = Player::new();
    let item = |source: &Arriving| Item {
        token: 5,
        source: Box::new(source.clone()),
        gain: 1.0,
    };
    player.play(vec![item(&source)], 0);

    // It plays what is here, then says it is loading, and the place
    // stands still: silence is not counted as music.
    // (Loading for a moment is also what a slow decoder gives, so wait
    // for a place that stays.)
    let mut stood = (u64::MAX, Instant::now());
    let heard = listen(&player, |player, _| {
        let status = player.status();
        if status.state != State::Loading || status.position_ms != stood.0 {
            stood = (status.position_ms, Instant::now());
        }
        status.position_ms > 1_000 && stood.1.elapsed() > Duration::from_millis(400)
    });
    let stalled = player.status();
    assert_eq!(stalled.token, Some(5));
    let heard = music(&heard);
    assert!(heard.len() > 2 * 48_000 && heard.len() < reference.len() * 2 / 3);
    assert!(worst(&heard, &reference[..heard.len()]) < 1e-4);
    let renderer = player.renderer();
    let mut block = [1.0f32; 2 * 4800];
    renderer.render(&mut block, 2);
    assert!(block.iter().all(|sample| *sample == 0.0));
    assert_eq!(player.status().position_ms, stalled.position_ms);

    // The rest arrives: it goes on by itself, from where it stopped.
    here.store(size, Ordering::SeqCst);
    let more = listen(&player, |_, heard| music(heard).len() > 48_000);
    let more = music(&more);
    let from = heard.len();
    assert!(worst(&more, &reference[from..from + more.len()]) < 1e-4);

    // Paused: silence, and the place does not move. Resumed: the next
    // sample is the one that was due.
    player.set_paused(true);
    assert_eq!(player.status().state, State::Paused);
    let at = player.status().position_ms;
    renderer.render(&mut block, 2);
    assert!(block.iter().all(|sample| *sample == 0.0));
    assert_eq!(player.status().position_ms, at);
    player.set_paused(false);
    let resumed = listen(&player, |_, heard| heard.len() >= 2 * 4410);
    let from = from + more.len();
    assert!(worst(&resumed, &reference[from..from + resumed.len()]) < 1e-4);

    // Volume is the listener's: a factor on what is heard.
    player.set_volume(0.25);
    let quiet = listen(&player, |_, heard| heard.len() >= 2 * 4410);
    let from = from + resumed.len();
    let expected: Vec<f32> = reference[from..from + quiet.len()]
        .iter()
        .map(|sample| sample * 0.25)
        .collect();
    assert!(worst(&quiet, &expected) < 1e-4);
    player.set_volume(1.0);

    // A seek backwards: the place is the one asked for at once, and
    // what is heard next is from there.
    player.seek(1_500);
    // (What was already on its way to the device is still heard for a
    // moment; it is not what is checked here.)
    listen(&player, |player, _| player.status().position_ms < 2_500);
    let heard = listen(&player, |player, heard| {
        music(heard).len() > 9_600 && player.status().state == State::Playing
    });
    let heard = music(&heard);
    let from = 1_500 * 48 * 2;
    assert!(worst(&heard, &reference[from..from + heard.len()]) < 2e-2);
    let status = player.status();
    assert!((1_500..3_000).contains(&status.position_ms), "{status:?}");

    // Stopped: nothing, and nothing is named.
    player.stop();
    listen(&player, |player, _| player.status().state == State::Stopped);
    assert_eq!(player.status().token, None);
}

/// A real track, if one is named: `SUPERSONIC_SAMPLE_OPUS=<file>`
/// compares the player with ffmpeg on it, from the start and after a
/// seek. For checking against music from the real ingest.
#[test]
#[ignore = "needs SUPERSONIC_SAMPLE_OPUS"]
fn a_real_track_decodes_to_what_ffmpeg_decodes() {
    let path = std::env::var("SUPERSONIC_SAMPLE_OPUS").expect("SUPERSONIC_SAMPLE_OPUS");
    let tmp = tempfile::tempdir().unwrap();
    let pcm = tmp.path().join("reference.f32");
    ffmpeg(&[
        "-c:a",
        "libopus",
        "-i",
        &path,
        "-f",
        "f32le",
        "-ar",
        "48000",
        "-ac",
        "2",
        pcm.to_str().unwrap(),
    ]);
    let reference = std::fs::read(pcm).unwrap();
    let reference: Vec<f32> = reference
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    let file = std::fs::read(&path).unwrap();
    let mut track = Track::new(Arriving::all(file.clone()), 1.0);
    let (samples, _) = decode(&mut track);
    println!(
        "{} samples ({} s), reference {}",
        samples.len() / 2,
        samples.len() / 2 / 48_000,
        reference.len() / 2
    );
    assert_eq!(samples.len(), reference.len());
    println!("largest difference: {}", worst(&samples, &reference));
    assert!(worst(&samples, &reference) < 1e-4);
    // And from two thirds in.
    let at_ms = (samples.len() as u64 / 2 / 48) * 2 / 3;
    let mut track = Track::new(Arriving::all(file), 1.0);
    track.seek(at_ms);
    let (after, first) = decode(&mut track);
    assert_eq!(first, at_ms * 48);
    assert_eq!(after.len(), reference.len() - first as usize * 2);
    let settled = 9_600;
    assert!(
        worst(
            &after[settled..],
            &reference[first as usize * 2 + settled..]
        ) < 1e-4
    );
}
