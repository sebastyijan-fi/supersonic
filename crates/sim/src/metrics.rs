//! What a run measures, and the arithmetic on it.

use crate::world::Ms;
use std::collections::BTreeMap;

/// Where bytes came from: an ordinary peer, the artist's origin, or the
/// fallback origin. Indexes the `[u64; 3]` arrays below.
pub const PEER: usize = 0;
/// See [`PEER`].
pub const ORIGIN: usize = 1;
/// See [`PEER`].
pub const FALLBACK: usize = 2;

/// One day of a run.
#[derive(Clone, Debug, Default)]
pub struct Day {
    /// Plays started.
    pub plays: u64,
    /// Plays of a track already on the device.
    pub local: u64,
    /// Plays for which no source could be found.
    pub failed: u64,
    /// Audio bytes fetched, by source.
    pub bytes: [u64; 3],
    /// Time to first audio of each play that needed the network, ms.
    pub ttfa: Vec<u32>,
}

/// What is recorded about one takedown.
#[derive(Clone, Debug, Default)]
pub struct Takedown {
    /// When the artist revoked.
    pub at: Ms,
    /// Listener devices holding a copy at that moment, and whether each
    /// was online.
    pub holders: Vec<(usize, bool)>,
    /// When each listener device learned of it.
    pub learned: BTreeMap<usize, Ms>,
}

/// Everything measured in a run.
#[derive(Clone, Debug, Default)]
pub struct Metrics {
    /// Plays started.
    pub plays: u64,
    /// Plays that count for payment (not skipped).
    pub paid_plays: u64,
    /// Plays of a track already on the device.
    pub local_plays: u64,
    /// Plays that needed the network and got audio.
    pub network_plays: u64,
    /// Of those, plays whose start had been fetched ahead.
    pub prefetched_plays: u64,
    /// Plays for which no source could be found.
    pub failed_plays: u64,
    /// Network plays whose first audio came from each kind of source
    /// (prefetched plays are not counted here).
    pub first_from: [u64; 3],
    /// Audio bytes fetched and kept, by source.
    pub bytes: [u64; 3],
    /// The same, split by rendition: 64 kbit/s first, then 128 kbit/s.
    pub bytes_by_rendition: [[u64; 3]; 2],
    /// Bytes fetched from peers through a relay.
    pub relayed_bytes: u64,
    /// Bytes fetched and thrown away: the losing side of a hedge, and
    /// corrupt data.
    pub wasted_bytes: u64,
    /// Per day.
    pub days: Vec<Day>,
    /// Plays per artist.
    pub artist_plays: Vec<u64>,
    /// Bytes fetched of each artist's audio, by source.
    pub artist_bytes: Vec<[u64; 3]>,
    /// Bytes each artist's origin sent in each hour of the run.
    pub origin_hours: Vec<Vec<u64>>,
    /// Plays that failed, per artist.
    pub artist_failed: Vec<u64>,
    /// Bytes each listener device uploaded (wasted ones included).
    pub uploaded: Vec<u64>,
    /// Bytes uploaded by phones, laptops and supporters.
    pub uploaded_by_class: [u64; 3],
    /// How many phones, laptops and supporters there are.
    pub devices_by_class: [u64; 3],
    /// Chunks that failed verification.
    pub hash_failures: u64,
    /// Copies evicted from full caches.
    pub evictions: u64,
    /// Revocation status questions answered by artist origins and by the
    /// fallback origin.
    pub status_requests: [u64; 2],
    /// Requests a source refused: it did not hold the track after all, its
    /// revocation check was stale, or it was busy.
    pub refusals: u64,
    /// Attempts on a source that had gone.
    pub dead_attempts: u64,
    /// Transfers cut short because the source went offline.
    pub source_losses: u64,
    /// Times a peer was told which track another peer wanted.
    pub ask_disclosures: u64,
    /// Times a peer asked its neighbours who has a track.
    pub asks: u64,
    /// Pairs of peers of which one has seen the other's whole library.
    pub sketch_disclosures: u64,
    /// Takedowns.
    pub takedowns: Vec<Takedown>,
    /// Cents each artist earned when each listener's subscription is split
    /// among the artists that listener played.
    pub earned_user_centric: Vec<u64>,
    /// Cents each artist would earn if all subscriptions were pooled and
    /// split by total plays.
    pub earned_pro_rata: Vec<u64>,
    /// Cents from listeners who played nothing in a period.
    pub unallocated_cents: u64,
    /// Listener devices in each cohort at the end (cohort overlay only),
    /// the general cohort last.
    pub cohort_sizes: Vec<u64>,
    /// Events processed, over the whole run.
    pub events: u64,
    /// Per artist: plays for which a listener waited on the network, and
    /// those of them for which some other listener's device that was
    /// online held the whole track at the bitrate wanted.
    pub artist_requests: Vec<[u64; 2]>,
    /// Plays per release.
    pub release_plays: Vec<u32>,
    /// Listener devices holding each release at the higher bitrate when
    /// the run ended.
    pub release_replicas: Vec<u32>,
    /// Hourly samples at which each release was listed.
    pub listed_hours: Vec<u32>,
    /// Of those, samples at which some online listener device held it,
    /// per rendition.
    pub available_hours: Vec<[u32; 2]>,
    /// The sum over those samples of the chance, in millionths, that some
    /// holder is online if holders came and went independently.
    pub predicted_ppm: Vec<[u64; 2]>,
    /// For each hour of the day: samples taken, the upload capacity of
    /// the listener devices online and not on mobile data (kbit/s,
    /// summed over samples), and bytes fetched by source.
    pub hour_samples: [u64; 24],
    /// Upload capacity online at each hour of the day: see `hour_samples`.
    pub hour_capacity_kbit: [u64; 24],
    /// Bytes fetched at each hour of the day, by source.
    pub hour_bytes: [[u64; 3]; 24],
    /// Noisy sketches: pairs compared, the sum of squared errors of the
    /// overlap estimate (in thousandths, squared) and the sum of the true
    /// overlaps (thousandths).
    pub sketch_pairs: u64,
    /// See `sketch_pairs`.
    pub sketch_error_squares: u64,
    /// See `sketch_pairs`.
    pub sketch_true_sum: u64,
    /// On mobile data: plays that needed the network, times the radio
    /// woke for them, and bytes fetched.
    pub cell_network_plays: u64,
    /// See `cell_network_plays`.
    pub cell_wakeups: u64,
    /// See `cell_network_plays`.
    pub cell_bytes: u64,
    /// Times a lookup for holders of a track was made.
    pub lookups: u64,
    /// Lookups that a mirror answered because the origin did not.
    pub mirror_lookups: u64,
    /// Times nobody answered a lookup and the device fell back on holders
    /// it remembered.
    pub remembered_lookups: u64,
    /// Times nobody answered a lookup and the device had nothing to fall
    /// back on but the origin itself.
    pub unanswered_lookups: u64,
    /// Bytes of track starts fetched from origins while a lookup ran.
    pub hybrid_head_bytes: u64,
    /// Second requests sent because the first had not delivered in time.
    pub hedges_fired: u64,
}

impl Metrics {
    /// Forgets what was counted during the warm-up. Earnings, takedowns,
    /// the per-day figures and the event count are kept.
    pub fn forget_warmup(&mut self, hours: usize) {
        let keep = std::mem::take(self);
        *self = Metrics {
            days: keep.days,
            artist_plays: vec![0; keep.artist_plays.len()],
            artist_bytes: vec![[0; 3]; keep.artist_bytes.len()],
            artist_failed: vec![0; keep.artist_failed.len()],
            origin_hours: keep
                .origin_hours
                .into_iter()
                .map(|mut artist| {
                    artist[..hours].fill(0);
                    artist
                })
                .collect(),
            uploaded: vec![0; keep.uploaded.len()],
            takedowns: keep.takedowns,
            earned_user_centric: keep.earned_user_centric,
            earned_pro_rata: keep.earned_pro_rata,
            unallocated_cents: keep.unallocated_cents,
            events: keep.events,
            artist_requests: vec![[0; 2]; keep.artist_requests.len()],
            release_plays: vec![0; keep.release_plays.len()],
            listed_hours: keep.listed_hours,
            available_hours: keep.available_hours,
            predicted_ppm: keep.predicted_ppm,
            hour_samples: keep.hour_samples,
            hour_capacity_kbit: keep.hour_capacity_kbit,
            ..Metrics::default()
        };
    }
}

/// The Gini coefficient of some amounts, in thousandths: 0 when everyone
/// has the same, towards 1000 when one has everything.
pub fn gini_permille(values: &[u64]) -> u64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let total: u128 = sorted.iter().map(|&v| u128::from(v)).sum();
    let n = sorted.len() as u128;
    if total == 0 || n == 0 {
        return 0;
    }
    // G = (2 * sum(i * x_i) - (n + 1) * total) / (n * total), i from 1.
    let weighted: u128 = sorted
        .iter()
        .enumerate()
        .map(|(i, &v)| (i as u128 + 1) * u128::from(v))
        .sum();
    ((2 * weighted - (n + 1) * total) * 1000 / (n * total)) as u64
}

/// The value at `percent` of a sorted list (nearest rank). 0 if empty.
pub fn percentile(sorted: &[u32], percent: u64) -> u32 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (sorted.len() as u64 * percent).div_ceil(100).max(1) as usize;
    sorted[rank.min(sorted.len()) - 1]
}

/// `part` as a percentage of `whole` with one decimal, as text.
pub fn share(part: u64, whole: u64) -> String {
    if whole == 0 {
        return "n/a".into();
    }
    let tenths = (u128::from(part) * 1000 + u128::from(whole) / 2) / u128::from(whole);
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Splits `amount` among `weights` in proportion, exactly: the parts add up
/// to `amount`. What is left after rounding down goes to the largest
/// weights, one unit each. All zero weights: nothing is paid out.
pub fn split(amount: u64, weights: &[u64]) -> Vec<u64> {
    let total: u128 = weights.iter().map(|&w| u128::from(w)).sum();
    if total == 0 {
        return vec![0; weights.len()];
    }
    let mut parts: Vec<u64> = weights
        .iter()
        .map(|&w| (u128::from(amount) * u128::from(w) / total) as u64)
        .collect();
    let mut left = amount - parts.iter().sum::<u64>();
    let mut order: Vec<usize> = (0..weights.len()).filter(|&i| weights[i] > 0).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(weights[i]), i));
    for &i in order.iter().cycle().take(left as usize) {
        parts[i] += 1;
        left -= 1;
    }
    debug_assert_eq!(left, 0);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gini() {
        assert_eq!(gini_permille(&[]), 0);
        assert_eq!(gini_permille(&[0, 0]), 0);
        assert_eq!(gini_permille(&[5, 5, 5, 5]), 0);
        // One of four has everything: (n - 1) / n.
        assert_eq!(gini_permille(&[0, 0, 0, 8]), 750);
        assert_eq!(gini_permille(&[1, 2, 3, 4]), 250);
        assert_eq!(gini_permille(&[4, 3, 2, 1]), 250);
    }

    #[test]
    fn percentiles() {
        let values: Vec<u32> = (1..=100).collect();
        assert_eq!(percentile(&values, 50), 50);
        assert_eq!(percentile(&values, 95), 95);
        assert_eq!(percentile(&values, 99), 99);
        assert_eq!(percentile(&values, 100), 100);
        assert_eq!(percentile(&[7], 50), 7);
        assert_eq!(percentile(&[], 50), 0);
        assert_eq!(percentile(&[1, 2, 3], 50), 2);
    }

    #[test]
    fn a_split_adds_up_exactly() {
        assert_eq!(split(1000, &[1, 1, 1]), [334, 333, 333]);
        assert_eq!(split(1000, &[0, 3, 1]), [0, 750, 250]);
        assert_eq!(split(10, &[0, 0]), [0, 0]);
        assert_eq!(split(1, &[5, 9, 9]), [0, 1, 0]);
        for amount in [0, 1, 999, 1000] {
            let parts = split(amount, &[7, 0, 13, 1, 1]);
            assert_eq!(parts.iter().sum::<u64>(), amount);
            assert_eq!(parts[1], 0);
        }
        assert_eq!(share(1, 3), "33.3");
        assert_eq!(share(2, 3), "66.7");
        assert_eq!(share(0, 0), "n/a");
    }
}
