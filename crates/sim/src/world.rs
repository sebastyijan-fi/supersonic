//! The simulated world: artists, releases, devices and when each device is
//! online. Everything here is fixed by the scenario before the run starts
//! and does not depend on any protocol switch, so two runs that differ only
//! in a switch see the same artists, the same listeners and the same days.

use crate::config::Scenario;
use crate::rng::Rng;
use supersonic_core::extensions::Extensions;
use supersonic_core::identity::Genesis;
use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::{
    Artwork, Codec, Credit, Manifest, ReleaseKind, Rendition, SignedManifest, Track,
};
use supersonic_core::revocation::{Revocation, SignedRevocation};
use supersonic_core::types::{Blake3Hash, ReleaseId, ReleaseKey, Timestamp, TrackId};

/// Simulated time is milliseconds from the start of the run.
pub type Ms = u64;
/// One minute.
pub const MINUTE: Ms = 60_000;
/// One hour.
pub const HOUR: Ms = 60 * MINUTE;
/// One day.
pub const DAY: Ms = 24 * HOUR;
/// The wall-clock time at which the run starts, in seconds.
pub const START: u64 = 1_800_000_000;
/// Bitrate of the lower rendition of every track, in bits per second.
pub const LOW_BITRATE: u32 = 64_000;

/// The wall-clock time `ms` into the run.
pub fn timestamp(ms: Ms) -> Timestamp {
    Timestamp(START + ms / 1000)
}

/// What kind of device a listener uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A phone.
    Mobile,
    /// A laptop.
    Laptop,
    /// An always-on desktop supporter node.
    Supporter,
}

/// A stretch of time during which a node is online.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    /// Start.
    pub start: Ms,
    /// End (exclusive).
    pub end: Ms,
    /// Whether the device is on mobile data.
    pub cell: bool,
    /// The listener plays from `start` until here (`start`: not at all).
    pub listen_end: Ms,
}

/// One track of a release.
#[derive(Clone, Copy, Debug)]
pub struct TrackInfo {
    /// Playing time.
    pub duration_ms: u64,
    /// Size of each rendition, in bytes: the lower one first.
    pub size: [u64; 2],
}

/// One release.
#[derive(Clone, Debug)]
pub struct Release {
    /// Index of the artist.
    pub artist: usize,
    /// When it comes out, in run time (0 for the starting catalogue).
    pub released_ms: Ms,
    /// The real signed manifest, as bytes on the wire.
    pub manifest_bytes: Vec<u8>,
    /// Its release key.
    pub key: ReleaseKey,
    /// Its tracks.
    pub tracks: Vec<TrackInfo>,
    /// When the artist revokes it, if ever, and the real signed revocation.
    pub revoked: Option<(Ms, SignedRevocation)>,
}

/// One artist.
#[derive(Clone, Debug)]
pub struct Artist {
    /// Popularity weight. Artists are in order of popularity: index 0 is
    /// the most popular.
    pub weight: u64,
    /// Genre.
    pub genre: usize,
    /// Indices of the artist's releases, oldest first.
    pub releases: Vec<usize>,
}

/// One listener device.
#[derive(Clone, Debug)]
pub struct Device {
    /// Kind of device.
    pub class: Class,
    /// Whether it sometimes serves corrupt data.
    pub faulty: bool,
    /// Whether it is behind a NAT that defeats hole punching.
    pub hard_nat: bool,
    /// What it is worth as a holder: `-ln(1 - uptime)` over the whole
    /// run, in 1/1024. A phone online 15% of the time weighs 0.16, a
    /// desktop online 90% of the time 2.3.
    pub weight: u32,
    /// Artists the listener follows: their new releases are played first.
    pub follows: Vec<usize>,
    /// Running totals of how much the listener likes each artist.
    pub artist_cumulative: Vec<u64>,
}

/// The whole world.
#[derive(Clone, Debug)]
pub struct World {
    /// The two renditions of every track, in bits per second.
    pub bitrates: [u32; 2],
    /// Artists, most popular first.
    pub artists: Vec<Artist>,
    /// Releases.
    pub releases: Vec<Release>,
    /// Listener devices.
    pub devices: Vec<Device>,
    /// When each node is online: listeners first, then one origin per
    /// artist. Sorted, not overlapping.
    pub online: Vec<Vec<Interval>>,
}

/// The natural logarithm of a whole number, using only additions,
/// multiplications and divisions, which give the same result on every
/// machine (a library `ln` need not).
pub(crate) fn ln(n: u64) -> f64 {
    // n = m * 2^e with m in [1, 2); ln n = ln m + e ln 2, and
    // ln m = 2 atanh((m - 1) / (m + 1)).
    fn atanh2(y: f64) -> f64 {
        let (mut term, mut sum) = (y, 0.0);
        for k in 0..40 {
            sum += term / f64::from(2 * k + 1);
            term *= y * y;
        }
        2.0 * sum
    }
    let e = 63 - n.max(1).leading_zeros();
    let m = n.max(1) as f64 / (1u64 << e) as f64;
    atanh2((m - 1.0) / (m + 1.0)) + f64::from(e) * atanh2(1.0 / 3.0)
}

/// `e^-x` for `x >= 0`, with the same care.
fn exp_neg(x: f64) -> f64 {
    // e^-x = (e^(-x / 1024))^1024: a short series, then ten squarings.
    let small = -x / 1024.0;
    let (mut term, mut sum) = (1.0, 1.0);
    for k in 1..20 {
        term *= small / f64::from(k);
        sum += term;
    }
    for _ in 0..10 {
        sum *= sum;
    }
    sum
}

/// Popularity weight of the artist ranked `rank` (from 1): proportional to
/// `rank^-(percent / 100)`. The top artist has weight 10^12.
fn popularity(rank: u64, exponent_percent: u64) -> u64 {
    let weight = 1e12 * exp_neg(exponent_percent as f64 / 100.0 * ln(rank));
    (weight as u64).max(1)
}

fn label_hash(parts: &[u64]) -> Blake3Hash {
    let bytes: Vec<u8> = parts.iter().flat_map(|part| part.to_be_bytes()).collect();
    Blake3Hash::of(&bytes)
}

fn push_interval(list: &mut Vec<Interval>, mut interval: Interval, horizon: Ms) {
    interval.end = interval.end.min(horizon);
    if interval.start >= interval.end {
        return;
    }
    interval.listen_end = interval.listen_end.clamp(interval.start, interval.end);
    if let Some(last) = list.last().copied() {
        if interval.start <= last.end {
            // Back to back (a supporter across midnight). Listening is
            // counted from the start of an interval only, so the later one
            // stays separate if it has a listening part and the earlier
            // had none; otherwise the two become one.
            if last.listen_end == last.start && interval.listen_end > interval.start {
                interval.start = last.end;
                if interval.start >= interval.end {
                    return;
                }
                interval.listen_end = interval.listen_end.clamp(interval.start, interval.end);
            } else {
                let end = last.end.max(interval.end);
                if let Some(last) = list.last_mut() {
                    last.end = end;
                }
                return;
            }
        }
    }
    list.push(interval);
}

impl World {
    /// Builds the world a scenario describes.
    pub fn generate(scenario: &Scenario) -> World {
        let seed = scenario.seed;
        let horizon = scenario.days * DAY;
        let artist_count = scenario.artists as usize;
        let bitrates = [LOW_BITRATE, scenario.high_bitrate_kbit as u32 * 1000];

        // ---- artists and releases ----
        let mut artists = Vec::with_capacity(artist_count);
        let mut releases: Vec<Release> = Vec::new();
        for index in 0..artist_count {
            let mut rng = Rng::new(seed, &[1, index as u64]);
            // TEST-ONLY keys: derived from the scenario seed, used for
            // nothing but signing simulated releases, never stored.
            let mut key_seed = [0u8; 32];
            for chunk in key_seed.chunks_mut(8) {
                chunk.copy_from_slice(&rng.next_u64().to_be_bytes());
            }
            let key = SecretKey::from_seed(key_seed);
            // The simulation is about fetching and storing, not about
            // identity: every artist has a genesis document, so that ids
            // are what they are on a real network, and never rotates.
            let recovery = SecretKey::from_seed(key_seed.map(|byte| !byte));
            let mut nonce = [0u8; 16];
            nonce.copy_from_slice(&key_seed[..16]);
            let artist_id = Genesis {
                signing_key: key.public(),
                recovery_key: recovery.public(),
                created_at: Timestamp(START),
                nonce,
            }
            .sign(&key, &recovery)
            .expect("a generated genesis document is valid")
            .artist_id();
            let mut times: Vec<Ms> = (0..rng.range(scenario.catalogue_min, scenario.catalogue_max))
                .map(|_| 0)
                .collect();
            // New releases: one about every `new_release_every_days`.
            let every = scenario.new_release_every_days * DAY;
            let mut at = rng.below(every);
            while at < horizon {
                times.push(at.max(1));
                at += every / 2 + rng.below(every);
            }
            let mut own = Vec::new();
            for (number, released_ms) in times.into_iter().enumerate() {
                let track_count = match rng.below(10) {
                    0..=4 => 1,
                    5..=7 => rng.range(4, 6),
                    _ => rng.range(8, 12),
                };
                let kind = match track_count {
                    1 => ReleaseKind::Single,
                    2..=6 => ReleaseKind::Ep,
                    _ => ReleaseKind::Album,
                };
                let release_index = releases.len();
                let mut tracks = Vec::new();
                let mut manifest_tracks = Vec::new();
                for track in 0..track_count {
                    let duration_ms = rng.range(150, 300) * 1000;
                    let size = bitrates.map(|bitrate| duration_ms * u64::from(bitrate) / 8000);
                    tracks.push(TrackInfo { duration_ms, size });
                    let mut track_id = [0u8; 16];
                    track_id[..8].copy_from_slice(&track.to_be_bytes());
                    manifest_tracks.push(Track {
                        track_id: TrackId::from_bytes(track_id),
                        title: format!("Track {}", track + 1),
                        duration_ms,
                        gain_centi_db: -700,
                        true_peak_centi_db: -100,
                        unknown_renditions: Vec::new(),
                        extensions: Extensions::new(),
                        renditions: (0..2)
                            .map(|rendition| Rendition {
                                codec: Codec::OggOpus,
                                seek: Vec::new(),
                                bitrate: bitrates[rendition],
                                blake3_root: label_hash(&[
                                    seed,
                                    release_index as u64,
                                    track,
                                    rendition as u64,
                                ]),
                                size: size[rendition],
                            })
                            .collect(),
                    });
                }
                let mut release_id = [0u8; 16];
                release_id[..8].copy_from_slice(&(number as u64).to_be_bytes());
                // The starting catalogue came out some time in the three
                // years before the run.
                let release_at = if released_ms == 0 {
                    Timestamp(START - rng.range(1, 1000) * 86_400)
                } else {
                    timestamp(released_ms)
                };
                let manifest = Manifest {
                    artist_id,
                    release_id: ReleaseId::from_bytes(release_id),
                    version: 1,
                    kind,
                    title: format!("Release {}", number + 1),
                    release_at,
                    artwork: Artwork {
                        blake3_root: label_hash(&[seed, release_index as u64, u64::MAX]),
                        size: 200_000,
                    },
                    credits: vec![Credit {
                        name: format!("Artist {}", index + 1),
                        role: "artist".into(),
                    }],
                    tracks: manifest_tracks,
                    supersedes: None,
                    album_gain_centi_db: -700,
                    album_true_peak_centi_db: -100,
                    note: String::new(),
                    extensions: Extensions::new(),
                };
                let signed: SignedManifest =
                    manifest.sign(&key).expect("a generated manifest is valid");
                own.push(release_index);
                releases.push(Release {
                    artist: index,
                    released_ms,
                    manifest_bytes: signed.as_bytes().to_vec(),
                    key: signed.key(),
                    tracks,
                    revoked: None,
                });
            }
            // Takedowns: among the starting catalogue of the more popular
            // artists, so that there are copies out there to take down.
            let popular = index < artist_count.div_ceil(5);
            artists.push((
                Artist {
                    weight: popularity(index as u64 + 1, scenario.popularity_exponent_percent),
                    genre: rng.below(scenario.genres) as usize,
                    releases: own,
                },
                key,
                popular,
            ));
        }
        let mut rng = Rng::new(seed, &[6]);
        let mut candidates: Vec<usize> = (0..releases.len())
            .filter(|&index| releases[index].released_ms == 0 && artists[releases[index].artist].2)
            .collect();
        rng.shuffle(&mut candidates);
        for &index in candidates.iter().take(scenario.revocations as usize) {
            let at = horizon / 10 + rng.below((horizon * 7 / 10).max(1));
            let release = &mut releases[index];
            let revocation = Revocation {
                artist_id: release.key.artist_id,
                release_id: release.key.release_id,
                revoked_at: timestamp(at),
            }
            .sign(&artists[release.artist].1);
            release.revoked = Some((at, revocation));
        }
        let artists: Vec<Artist> = artists.into_iter().map(|(artist, _, _)| artist).collect();

        // ---- listener devices and when they are online ----
        let mut devices = Vec::new();
        let mut online = Vec::new();
        let listeners = scenario.listeners;
        let supporters = listeners * scenario.supporter_percent / 100;
        let laptops = listeners * scenario.laptop_percent / 100;
        for index in 0..listeners {
            let mut rng = Rng::new(seed, &[3, index]);
            // Classes are dealt out by index; which listener gets which
            // taste is random, so the order means nothing.
            let class = if index < supporters {
                Class::Supporter
            } else if index < supporters + laptops {
                Class::Laptop
            } else {
                Class::Mobile
            };
            let genres = [
                rng.below(scenario.genres) as usize,
                rng.below(scenario.genres) as usize,
            ];
            let mut total = 0u64;
            let artist_cumulative: Vec<u64> = artists
                .iter()
                .map(|artist| {
                    let liking = if artist.genre == genres[0] {
                        6
                    } else if artist.genre == genres[1] {
                        3
                    } else {
                        1
                    };
                    total += artist.weight * liking;
                    total
                })
                .collect();
            let mut follows = Vec::new();
            let wanted = rng.range(scenario.follows_min, scenario.follows_max) as usize;
            for _ in 0..wanted * 4 {
                let artist = rng.weighted(&artist_cumulative);
                if follows.len() < wanted.min(artist_count) && !follows.contains(&artist) {
                    follows.push(artist);
                }
            }
            let faulty = rng.permille(scenario.faulty_permille);
            let hard_nat = rng.percent(if class == Class::Mobile {
                scenario.hard_nat_percent_mobile
            } else {
                scenario.hard_nat_percent_other
            });
            let charging = rng.percent(scenario.mobile_charging_percent);
            let shift = rng.below(2 * scenario.timezone_spread_minutes + 1) * MINUTE;

            let mut intervals = Vec::new();
            for day in 0..scenario.days {
                let mut rng = Rng::new(seed, &[4, index, day]);
                let base = day * DAY + shift;
                match class {
                    Class::Mobile => {
                        if charging && scenario.mobile_charging_hours > 0 {
                            let start = base + 30 * MINUTE + rng.below(30 * MINUTE);
                            push_interval(
                                &mut intervals,
                                Interval {
                                    start,
                                    end: start + scenario.mobile_charging_hours * HOUR,
                                    cell: false,
                                    listen_end: start,
                                },
                                horizon,
                            );
                        }
                        let minutes =
                            rng.range(scenario.mobile_minutes_min, scenario.mobile_minutes_max);
                        let sessions = rng.range(1, 3);
                        let slot = 16 * HOUR / sessions;
                        let length = (minutes * MINUTE / sessions).min(slot);
                        for session in 0..sessions {
                            let start =
                                base + 7 * HOUR + session * slot + rng.below(slot - length + 1);
                            push_interval(
                                &mut intervals,
                                Interval {
                                    start,
                                    end: start + length,
                                    cell: !rng.percent(scenario.mobile_wifi_percent),
                                    listen_end: start + length,
                                },
                                horizon,
                            );
                        }
                    }
                    Class::Laptop => {
                        let hours = rng.range(scenario.laptop_hours_min, scenario.laptop_hours_max);
                        let blocks = rng.range(1, 2);
                        let slot = 16 * HOUR / blocks;
                        let length = (hours * HOUR / blocks).min(slot);
                        for block in 0..blocks {
                            let start =
                                base + 8 * HOUR + block * slot + rng.below(slot - length + 1);
                            push_interval(
                                &mut intervals,
                                Interval {
                                    start,
                                    end: start + length,
                                    cell: false,
                                    listen_end: start
                                        + length * scenario.laptop_listen_percent / 100,
                                },
                                horizon,
                            );
                        }
                    }
                    Class::Supporter => {
                        // Offline once a day for a while (a restart, an
                        // update, a power cut), then back and playing.
                        let gap = (rng.below(scenario.supporter_offline_hours_max * 60 + 1)).max(1)
                            * MINUTE;
                        let gap_start = base + rng.below(DAY - gap);
                        push_interval(
                            &mut intervals,
                            Interval {
                                start: base,
                                end: gap_start,
                                cell: false,
                                listen_end: base,
                            },
                            horizon,
                        );
                        push_interval(
                            &mut intervals,
                            Interval {
                                start: gap_start + gap,
                                end: base + DAY,
                                cell: false,
                                listen_end: gap_start
                                    + gap
                                    + scenario.supporter_listen_minutes * MINUTE,
                            },
                            horizon,
                        );
                    }
                }
            }
            let up: u64 = intervals.iter().map(|i: &Interval| i.end - i.start).sum();
            // Never quite always on: the weight must stay finite.
            let down_ppm = 1_000_000 - (up * 1_000_000 / horizon).min(999_000);
            let down = ((u128::from(down_ppm) << 64) / 1_000_000) as u64;
            let weight = (supersonic_core::fixed::neg_ln(down) >> 22) as u32;
            devices.push(Device {
                class,
                faulty,
                hard_nat,
                weight,
                follows,
                artist_cumulative,
            });
            online.push(intervals);
        }

        // ---- origins: up except during outages ----
        for index in 0..artist_count {
            let mut rng = Rng::new(seed, &[5, index as u64]);
            let count = (scenario.origin_outages_per_30_days * scenario.days).div_ceil(30);
            let mut outages: Vec<(Ms, Ms)> = (0..count)
                .map(|_| {
                    let start = rng.below(horizon);
                    let length = rng.range(
                        scenario.origin_outage_minutes_min,
                        scenario.origin_outage_minutes_max,
                    ) * MINUTE;
                    (start, start + length)
                })
                .filter(|(start, end)| end > start)
                .collect();
            outages.sort_unstable();
            let mut intervals = Vec::new();
            let mut up_from = 0;
            for (start, end) in outages {
                if start > up_from {
                    intervals.push(Interval {
                        start: up_from,
                        end: start,
                        cell: false,
                        listen_end: up_from,
                    });
                }
                up_from = up_from.max(end);
            }
            if up_from < horizon {
                intervals.push(Interval {
                    start: up_from,
                    end: horizon,
                    cell: false,
                    listen_end: up_from,
                });
            }
            online.push(intervals);
        }

        World {
            bitrates,
            artists,
            releases,
            devices,
            online,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Scenario {
        Scenario {
            listeners: 200,
            artists: 10,
            days: 6,
            catalogue_min: 2,
            catalogue_max: 8,
            new_release_every_days: 45,
            ..Scenario::default()
        }
    }

    #[test]
    fn popularity_follows_the_exponent() {
        let close = |got: u64, want: f64| {
            // The weight is cut to a whole number.
            assert!(
                (got as f64 - want).abs() <= want * 1e-9 + 1.0,
                "{got} vs {want}"
            );
        };
        close(popularity(1, 100), 1e12);
        close(popularity(4, 100), 2.5e11);
        close(popularity(5000, 100), 2e8);
        close(popularity(4, 50), 5e11);
        close(popularity(4, 200), 6.25e10);
        close(popularity(4, 0), 1e12);
        close(popularity(1024, 80), 1e12 / 256.0);
        close(popularity(32, 120), 1e12 / 64.0);
        assert!((ln(1) - 0.0).abs() < 1e-15);
        assert!((ln(5000) - 8.517_193_191_416_238).abs() < 1e-12);
        assert!((exp_neg(1.0) - 0.367_879_441_171_442_33).abs() < 1e-12);
        assert!((exp_neg(0.0) - 1.0).abs() < 1e-15);
    }

    #[test]
    fn the_world_is_the_same_for_the_same_seed_and_real() {
        let scenario = small();
        let world = World::generate(&scenario);
        let again = World::generate(&scenario);
        assert_eq!(world.online, again.online);
        assert_eq!(
            world
                .releases
                .iter()
                .map(|r| &r.manifest_bytes)
                .collect::<Vec<_>>(),
            again
                .releases
                .iter()
                .map(|r| &r.manifest_bytes)
                .collect::<Vec<_>>()
        );
        let other = World::generate(&Scenario {
            seed: 2,
            ..scenario.clone()
        });
        assert_ne!(world.online, other.online);
        // Every manifest is a real one that core accepts, and every
        // revocation verifies against its release.
        for release in &world.releases {
            let manifest = SignedManifest::decode(&release.manifest_bytes).unwrap();
            assert_eq!(manifest.key(), release.key);
            assert_eq!(manifest.manifest().tracks.len(), release.tracks.len());
            if let Some((_, revocation)) = &release.revoked {
                assert_eq!(revocation.key(), release.key);
                SignedRevocation::decode(revocation.as_bytes()).unwrap();
            }
        }
        assert_eq!(
            world
                .releases
                .iter()
                .filter(|r| r.revoked.is_some())
                .count(),
            6
        );
        assert!(world.releases.iter().any(|r| r.released_ms > 0));
    }

    #[test]
    fn devices_are_online_as_the_scenario_says() {
        let scenario = small();
        let world = World::generate(&scenario);
        let horizon = scenario.days * DAY;
        let mut minutes = [0u64; 3];
        let mut count = [0u64; 3];
        for (device, intervals) in world.devices.iter().zip(&world.online) {
            let mut last_end = 0;
            for interval in intervals {
                assert!(interval.start >= last_end && interval.start < interval.end);
                assert!(interval.end <= horizon);
                assert!((interval.start..=interval.end).contains(&interval.listen_end));
                last_end = interval.end;
            }
            let class = device.class as usize;
            count[class] += 1;
            minutes[class] += intervals
                .iter()
                .filter(|interval| {
                    interval.listen_end > interval.start || device.class != Class::Mobile
                })
                .map(|interval| (interval.end - interval.start) / MINUTE)
                .sum::<u64>();
        }
        assert_eq!(count, [144, 40, 16]);
        let per_day = |class: usize| minutes[class] / count[class] / scenario.days;
        // Phones: 45 to 90 minutes of sessions a day (the nightly charging
        // window is not counted here). Laptops 4 to 6 hours. Supporters
        // 20 hours or more.
        assert!((45..=90).contains(&per_day(0)), "{}", per_day(0));
        assert!((240..=360).contains(&per_day(1)), "{}", per_day(1));
        assert!(per_day(2) >= 20 * 60, "{}", per_day(2));
        // Origins are up nearly always, and not always.
        let origin = &world.online[200];
        assert!(!origin.is_empty());
        assert_eq!(world.online.len(), 210);
    }
}
