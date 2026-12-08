//! Choosing which peers to keep close.
//!
//! Pure policy. Randomness is an input: where a random choice is needed,
//! the caller supplies candidates already in random order.

/// How similar two libraries are: the Jaccard index of two sets of release
/// numbers, in thousandths (0 = nothing in common, 1000 = identical). Both
/// slices must be sorted ascending without duplicates. Two empty libraries
/// have nothing in common.
pub fn jaccard_permille<T: Ord>(a: &[T], b: &[T]) -> u32 {
    let (mut i, mut j, mut both) = (0, 0, 0u64);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                both += 1;
                i += 1;
                j += 1;
            }
        }
    }
    let either = a.len() as u64 + b.len() as u64 - both;
    // At most 1000, so the conversion cannot fail.
    (both * 1000)
        .checked_div(either)
        .map_or(0, |permille| u32::try_from(permille).unwrap_or(1000))
}

/// Picks up to `k` neighbours from `candidates`, which the caller supplies
/// **in random order** with a similarity score each (for example
/// [`jaccard_permille`]).
///
/// `taste_percent` of the `k` places go to the most similar candidates;
/// the rest go to the first remaining candidates in the order given, which
/// makes them random. The random share keeps the overlay connected and
/// lets a peer find things outside its own taste. With `taste_percent` 0
/// the choice is purely random. Candidates must be distinct.
pub fn select_neighbours<P: Copy + Ord>(
    k: usize,
    taste_percent: u32,
    candidates: &[(P, u32)],
) -> Vec<P> {
    let k = k.min(candidates.len());
    let by_taste = (k * taste_percent.min(100) as usize).div_ceil(100).min(k);
    let mut ranked: Vec<(usize, &(P, u32))> = candidates.iter().enumerate().collect();
    // Most similar first; equal scores keep the caller's (random) order.
    ranked.sort_by_key(|(position, (_, score))| (std::cmp::Reverse(*score), *position));
    let mut chosen: Vec<P> = ranked[..by_taste]
        .iter()
        .map(|(_, (peer, _))| *peer)
        .collect();
    for (peer, _) in candidates {
        if chosen.len() == k {
            break;
        }
        if !chosen.contains(peer) {
            chosen.push(*peer);
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jaccard() {
        assert_eq!(jaccard_permille::<u32>(&[], &[]), 0);
        assert_eq!(jaccard_permille(&[1, 2, 3], &[1, 2, 3]), 1000);
        assert_eq!(jaccard_permille(&[1, 2, 3], &[4, 5]), 0);
        assert_eq!(jaccard_permille(&[1, 2, 3, 4], &[3, 4, 5, 6]), 333);
        assert_eq!(jaccard_permille(&[1], &[]), 0);
    }

    #[test]
    fn most_places_go_to_taste_and_the_rest_are_random() {
        let candidates = [(10, 5), (11, 900), (12, 0), (13, 700), (14, 800), (15, 1)];
        // 80% of 5 is 4 by taste: 11, 14, 13, 10. One random: the first in
        // the given order not already chosen.
        assert_eq!(select_neighbours(5, 80, &candidates), [11, 14, 13, 10, 12]);
        // Purely random: the given order.
        assert_eq!(select_neighbours(3, 0, &candidates), [10, 11, 12]);
        // Purely by taste.
        assert_eq!(select_neighbours(2, 100, &candidates), [11, 14]);
        // Fewer candidates than places.
        assert_eq!(select_neighbours(9, 80, &candidates[..2]), [11, 10]);
        assert_eq!(select_neighbours(4, 80, &[] as &[(u32, u32)]), []);
    }

    #[test]
    fn equal_scores_keep_the_random_order() {
        let candidates = [(3, 0), (1, 0), (2, 0)];
        assert_eq!(select_neighbours(2, 100, &candidates), [3, 1]);
    }
}
