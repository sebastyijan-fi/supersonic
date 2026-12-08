//! Release night: a crowd of fans starts the same new track at once.
//!
//! This is a separate, much coarser model than the main simulator: one
//! track, one origin, time in steps of 200 ms, and data treated as a
//! fluid. It answers one question: how much of a release-night crowd can
//! feed itself, and does that depend on fans serving the part of the
//! track they already hold while they are still fetching the rest?
//!
//! Every fan fetches the track in order, as fast as it can. A fan that
//! uploads can serve any fan that is behind it (or, if incomplete copies
//! are not served, only once it holds the whole track). What the fans
//! cannot give each other comes from the origin, which shares its uplink
//! equally among those still asking.

use crate::rng::mix;

/// One release night.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crowd {
    /// Seed of the arrival times.
    pub seed: u64,
    /// Fans who start the track.
    pub fans: u64,
    /// They arrive within this many seconds of the release time.
    pub arrive_within_secs: u64,
    /// Percent of fans whose devices upload.
    pub uploader_percent: u64,
    /// Upload of such a device, kbit/s.
    pub upload_kbit: u64,
    /// Download of every fan, kbit/s.
    pub download_kbit: u64,
    /// Upload of the origin, kbit/s.
    pub origin_kbit: u64,
    /// Bitrate of the audio, kbit/s.
    pub bitrate_kbit: u64,
    /// Length of the track, seconds.
    pub track_secs: u64,
    /// Whether a device serves the verified part of a track it has not
    /// finished fetching.
    pub serve_incomplete: bool,
}

impl Default for Crowd {
    fn default() -> Self {
        Crowd {
            seed: 1,
            fans: 1000,
            arrive_within_secs: 30,
            uploader_percent: 10,
            upload_kbit: 4000,
            download_kbit: 20_000,
            origin_kbit: 100_000,
            bitrate_kbit: 160,
            track_secs: 240,
            serve_incomplete: true,
        }
    }
}

/// What happened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Bytes the origin sent.
    pub origin_bytes: u64,
    /// Bytes fans sent each other.
    pub peer_bytes: u64,
    /// Time from a fan's arrival to its first 32 KiB, ms: the median,
    /// the 95th and the 99th percentile.
    pub first_audio_ms: [u64; 3],
    /// Fans whose playback ran out of data at least once.
    pub fans_that_stalled: u64,
    /// Seconds until every fan held the whole track.
    pub finished_after_secs: u64,
}

const STEP_MS: u64 = 200;
const HEAD: u64 = 32 * 1024;
/// Time to find a source and open a stream, before any data.
const SETUP_MS: u64 = 200;

/// Runs one release night.
pub fn run(crowd: &Crowd) -> Outcome {
    let n = crowd.fans as usize;
    let size = crowd.track_secs * crowd.bitrate_kbit * 1000 / 8;
    let per_step = |kbit: u64| kbit * STEP_MS / 8;
    let arrival: Vec<u64> = (0..crowd.fans)
        .map(|fan| SETUP_MS + mix(crowd.seed, &[20, fan]) % (crowd.arrive_within_secs * 1000 + 1))
        .collect();
    let uploads: Vec<bool> = (0..crowd.fans)
        .map(|fan| mix(crowd.seed, &[21, fan]) % 100 < crowd.uploader_percent)
        .collect();
    let mut have = vec![0u64; n];
    let mut first: Vec<Option<u64>> = vec![None; n];
    let mut stalled = vec![false; n];
    let mut out = Outcome::default();
    let mut order: Vec<usize> = (0..n).collect();
    let mut now = 0;
    // An hour is far more than any of this needs.
    while now < 3_600_000 && have.iter().any(|&bytes| bytes < size) {
        now += STEP_MS;
        // Furthest ahead first: a fan can only be served by those ahead.
        order.sort_by_key(|&fan| (std::cmp::Reverse(have[fan]), fan));
        let mut pool = 0u64;
        let mut wanting: Vec<(u64, usize)> = Vec::new();
        let mut gained = vec![0u64; n];
        for &fan in &order {
            if arrival[fan] < now && have[fan] < size {
                let need = (size - have[fan]).min(per_step(crowd.download_kbit));
                let from_peers = need.min(pool);
                pool -= from_peers;
                out.peer_bytes += from_peers;
                gained[fan] = from_peers;
                if need > from_peers {
                    wanting.push((need - from_peers, fan));
                }
            }
            // Its own upload is there for those behind it.
            let serves = uploads[fan]
                && arrival[fan] < now
                && if crowd.serve_incomplete {
                    have[fan] > 0
                } else {
                    have[fan] == size
                };
            if serves {
                pool += per_step(crowd.upload_kbit);
            }
        }
        // The origin's uplink, shared equally among those still asking:
        // smallest needs first, each getting at most an equal share of
        // what is left.
        wanting.sort_unstable();
        let mut budget = per_step(crowd.origin_kbit);
        let count = wanting.len() as u64;
        for (position, &(need, fan)) in wanting.iter().enumerate() {
            let share = need.min(budget / (count - position as u64));
            budget -= share;
            out.origin_bytes += share;
            gained[fan] += share;
        }
        for fan in 0..n {
            have[fan] += gained[fan];
            if first[fan].is_none() && have[fan] >= HEAD.min(size) {
                first[fan] = Some(now - (arrival[fan] - SETUP_MS));
            }
            // Playing since the first audio: has the playhead caught up
            // with what is there?
            if let Some(waited) = first[fan] {
                let playing_for = now.saturating_sub(arrival[fan] - SETUP_MS + waited);
                let played = (playing_for * crowd.bitrate_kbit / 8).min(size);
                if played > have[fan] {
                    stalled[fan] = true;
                }
            }
        }
    }
    let mut waits: Vec<u64> = first.iter().map(|wait| wait.unwrap_or(3_600_000)).collect();
    waits.sort_unstable();
    let at = |percent: usize| waits[((n * percent).div_ceil(100)).clamp(1, n) - 1];
    if n > 0 {
        out.first_audio_ms = [at(50), at(95), at(99)];
    }
    out.fans_that_stalled = stalled.iter().filter(|&&s| s).count() as u64;
    out.finished_after_secs = now / 1000;
    out
}

/// The sweep, as a Markdown table.
pub fn sweep(seed: u64) -> String {
    let mut out = String::from(
        "| Fans | Uploading % | Incomplete copies served | Origin GB | Origin share % | \
         First audio p50 / p95 / p99 ms | Fans that stalled % | All done after s |\n\
         |---:|---:|---|---:|---:|---:|---:|---:|\n",
    );
    for fans in [1_000, 10_000] {
        for uploader_percent in [0, 2, 4, 10, 30] {
            for serve_incomplete in [true, false] {
                let crowd = Crowd {
                    seed,
                    fans,
                    uploader_percent,
                    serve_incomplete,
                    ..Crowd::default()
                };
                let result = run(&crowd);
                let total = (result.origin_bytes + result.peer_bytes).max(1);
                let tenths = |part: u64, whole: u64| {
                    let tenths = part * 1000 / whole.max(1);
                    format!("{}.{}", tenths / 10, tenths % 10)
                };
                out.push_str(&format!(
                    "| {fans} | {uploader_percent} | {} | {} | {} | {} / {} / {} | {} | {} |\n",
                    if serve_incomplete { "yes" } else { "no" },
                    {
                        let tenths = result.origin_bytes / 100_000_000;
                        format!("{}.{}", tenths / 10, tenths % 10)
                    },
                    tenths(result.origin_bytes, total),
                    result.first_audio_ms[0],
                    result.first_audio_ms[1],
                    result.first_audio_ms[2],
                    tenths(result.fans_that_stalled, fans),
                    if result.finished_after_secs >= 3600 {
                        "not within the hour".to_string()
                    } else {
                        result.finished_after_secs.to_string()
                    },
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(crowd: &Crowd) -> u64 {
        crowd.track_secs * crowd.bitrate_kbit * 1000 / 8
    }

    #[test]
    fn every_fan_gets_the_whole_track_exactly_once() {
        for (uploader_percent, serve_incomplete) in [(0, true), (10, true), (10, false)] {
            let crowd = Crowd {
                fans: 300,
                uploader_percent,
                serve_incomplete,
                ..Crowd::default()
            };
            let result = run(&crowd);
            assert_eq!(result.origin_bytes + result.peer_bytes, 300 * size(&crowd));
            assert_eq!(result, run(&crowd));
            if uploader_percent == 0 {
                assert_eq!(result.peer_bytes, 0);
            } else {
                assert!(result.peer_bytes > 0);
            }
        }
    }

    #[test]
    fn serving_incomplete_copies_is_what_lets_a_crowd_feed_itself() {
        let base = Crowd {
            fans: 3000,
            uploader_percent: 30,
            ..Crowd::default()
        };
        let with = run(&base);
        let without = run(&Crowd {
            serve_incomplete: false,
            ..base.clone()
        });
        assert!(with.origin_bytes * 2 < without.origin_bytes);
        // An origin on its own cannot keep 3,000 fans playing: 100 Mbit/s
        // is 625 streams.
        let alone = run(&Crowd {
            uploader_percent: 0,
            ..base
        });
        assert!(alone.fans_that_stalled > 1000);
        assert!(with.fans_that_stalled < alone.fans_that_stalled);
    }
}
