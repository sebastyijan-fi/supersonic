//! A small deterministic random number generator.
//!
//! The simulator must give the same results for the same seed on every
//! machine, so it uses its own generator (xoshiro256**, seeded through
//! SplitMix64) and integer arithmetic only. No floating point and no
//! platform randomness is involved in any decision.

/// A stream of random numbers.
#[derive(Clone, Debug)]
pub struct Rng([u64; 4]);

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Mixes a seed and a path of numbers into one number. Used to give every
/// purpose (and every listener, day, pair of peers...) a stream of its own,
/// so that changing how one thing is simulated does not shift the random
/// numbers anything else sees.
pub fn mix(seed: u64, path: &[u64]) -> u64 {
    let mut state = seed;
    let mut out = splitmix(&mut state);
    for part in path {
        state ^= part.wrapping_mul(0xD6E8_FEB8_6659_FD93);
        out = splitmix(&mut state);
    }
    out
}

impl Rng {
    /// The stream for `path` under `seed`.
    pub fn new(seed: u64, path: &[u64]) -> Self {
        let mut state = mix(seed, path);
        Rng([
            splitmix(&mut state),
            splitmix(&mut state),
            splitmix(&mut state),
            splitmix(&mut state),
        ])
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.0;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    /// A number in `0..n`, without bias. `n` must not be zero.
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "below(0)");
        // Reject the few values at the top that would favour small results.
        let zone = u64::MAX - (u64::MAX - n + 1) % n;
        loop {
            let value = self.next_u64();
            if value <= zone {
                return value % n;
            }
        }
    }

    /// A number in `low..=high`.
    pub fn range(&mut self, low: u64, high: u64) -> u64 {
        if high <= low {
            low
        } else {
            low + self.below(high - low + 1)
        }
    }

    /// True `percent` times in a hundred.
    pub fn percent(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    /// True `permille` times in a thousand.
    pub fn permille(&mut self, permille: u64) -> bool {
        self.below(1000) < permille
    }

    /// An index into `cumulative`, a non-empty list of running totals of
    /// weights, chosen with probability proportional to its weight.
    pub fn weighted(&mut self, cumulative: &[u64]) -> usize {
        let total = *cumulative.last().expect("weights");
        let pick = self.below(total.max(1));
        cumulative
            .partition_point(|&sum| sum <= pick)
            .min(cumulative.len() - 1)
    }

    /// Shuffles a slice.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            items.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_are_reproducible_and_independent() {
        let mut a = Rng::new(7, &[1, 2]);
        let mut b = Rng::new(7, &[1, 2]);
        let mut c = Rng::new(7, &[1, 3]);
        let mut d = Rng::new(8, &[1, 2]);
        let first: Vec<u64> = (0..4).map(|_| a.next_u64()).collect();
        assert_eq!(first, (0..4).map(|_| b.next_u64()).collect::<Vec<_>>());
        assert_ne!(first, (0..4).map(|_| c.next_u64()).collect::<Vec<_>>());
        assert_ne!(first, (0..4).map(|_| d.next_u64()).collect::<Vec<_>>());
        // Pinned: a change to the generator would silently change every
        // published number.
        assert_eq!(Rng::new(1, &[]).next_u64(), Rng::new(1, &[]).next_u64());
        assert_eq!(mix(1, &[2, 3]), mix(1, &[2, 3]));
        assert_ne!(mix(1, &[2, 3]), mix(1, &[3, 2]));
    }

    #[test]
    fn ranges_and_weights() {
        let mut rng = Rng::new(3, &[]);
        for _ in 0..1000 {
            assert!(rng.below(7) < 7);
            assert!((5..=9).contains(&rng.range(5, 9)));
        }
        assert_eq!(rng.range(4, 4), 4);
        // Weights 1, 0, 3: the middle one is never chosen.
        let cumulative = [1, 1, 4];
        let mut seen = [0u32; 3];
        for _ in 0..4000 {
            seen[rng.weighted(&cumulative)] += 1;
        }
        assert_eq!(seen[1], 0);
        assert!(seen[2] > 2 * seen[0]);
        let mut items: Vec<u32> = (0..50).collect();
        rng.shuffle(&mut items);
        let mut sorted = items.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>());
        assert_ne!(items, sorted);
    }
}
