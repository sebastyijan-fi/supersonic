//! What to evict when a peer's storage is full.
//!
//! Pure policy: the caller describes what it holds and how much room it
//! needs, and gets back what to drop. Nothing here knows about files.
//! Scores are computed in integers ([`crate::fixed`]), so every device
//! ranks the same way.

use crate::fixed::{self, ONE};

/// How a peer chooses what to evict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eviction {
    /// Least recently used first.
    Lru,
    /// Most replicated first, by this peer's own count of how many of its
    /// neighbours hold the same thing. What few others hold is kept.
    RarityLocal,
    /// Most replicated first, by a replica count hinted by the server. An
    /// entry with no hint is treated as rare and kept. Falls back to the
    /// local count, then to age, on ties.
    RarityHint,
    /// Lowest keep-score first: see [`keep_score`].
    KeepScore {
        /// Time after which an unused entry counts half as much, in the
        /// unit of `last_used`.
        half_life: u64,
    },
    /// Lowest marginal value first: see [`marginal_value`]. What the mesh
    /// would lose if this copy went, plus what its owner would.
    Marginal {
        /// As for [`Eviction::KeepScore`].
        half_life: u64,
    },
}

/// One unit of holder weight: weights are in 1/1024.
pub const WEIGHT_ONE: u32 = 1024;

/// `2^-(age / half_life)` in Q32.32.
fn decay(age: u64, half_life: u64) -> u64 {
    let half_lives = (u128::from(age) << 32) / u128::from(half_life.max(1));
    fixed::exp2_neg(u64::try_from(half_lives).unwrap_or(u64::MAX))
}

/// How much an entry is worth keeping under [`Eviction::KeepScore`]:
/// higher is kept longer.
///
/// `recency x (1 + 7 / sqrt(max(1, r))) + [starts only]`, where recency
/// halves every `half_life` and `r` is the number of other replicas (the
/// server's hint if there is one, else the local count). Something nobody
/// else holds is worth 8 times something everybody holds, which is three
/// half-lives. An entry that holds only the start of its tracks gets a
/// bonus of 1: it is small, and a start on the device is what lets a play
/// begin at once.
pub fn keep_score<Id>(entry: &Entry<Id>, now: u64, half_life: u64) -> u64 {
    let replicas = u64::from(entry.hinted_replicas.unwrap_or(entry.local_replicas)).max(1);
    // sqrt(r) with 16 fractional bits.
    let root = fixed::isqrt(replicas << 32);
    let rarity = ONE + 7 * (ONE << 16) / root;
    let recency = decay(now.saturating_sub(entry.last_used), half_life);
    ((u128::from(recency) * u128::from(rarity)) >> 32) as u64
        + if entry.head_only { ONE } else { 0 }
}

/// How much an entry is worth keeping under [`Eviction::Marginal`].
///
/// `recency + demand x e^-W + [starts only]`. `W` is the weight of the
/// other holders: the sum over them of `-ln(1 - uptime)`, so that `e^-W`
/// is the chance that none of them is online, if they came and went
/// independently. `demand` is how much the release is asked for, from 0
/// to 1. Dropping what is well available elsewhere costs the mesh almost
/// nothing; dropping the only copy of something in demand costs a lot.
pub fn marginal_value<Id>(entry: &Entry<Id>, now: u64, half_life: u64) -> u64 {
    let weight = entry.hinted_weight.unwrap_or(entry.local_weight);
    // Weights are in 1/1024: 22 more bits make Q32.32.
    let nobody_else = fixed::exp_neg(u64::from(weight) << 22);
    let mesh = nobody_else / 1000 * u64::from(entry.demand_permille.min(1000));
    decay(now.saturating_sub(entry.last_used), half_life)
        + mesh
        + if entry.head_only { ONE } else { 0 }
}

/// One evictable thing a peer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<Id> {
    /// The caller's name for it.
    pub id: Id,
    /// Bytes it occupies.
    pub bytes: u64,
    /// When it was last played or served, in any monotonic unit.
    pub last_used: u64,
    /// How many of this peer's neighbours hold it too.
    pub local_replicas: u32,
    /// The server's estimate of how many peers hold it, if known.
    pub hinted_replicas: Option<u32>,
    /// The weight of the neighbours that hold it too, in 1/1024: see
    /// [`marginal_value`].
    pub local_weight: u32,
    /// The server's estimate of the weight of all other holders.
    pub hinted_weight: Option<u32>,
    /// How much it is asked for, in thousandths of "a lot"; 1000 if
    /// unknown.
    pub demand_permille: u32,
    /// The user saved it. Evicted only when nothing unsaved is left.
    pub pinned: bool,
    /// It holds only the first chunks of its tracks.
    pub head_only: bool,
}

/// Chooses entries to evict so that at least `need` bytes are freed, in
/// eviction order. Unpinned entries always go before pinned ones. Ties are
/// broken by age and then by `id`, so the result does not depend on the
/// order of `entries`. If everything together is smaller than `need`,
/// everything is returned.
///
/// `now` is the present in the unit of `last_used`; only the scored
/// policies use it.
pub fn victims<Id: Copy + Ord>(
    policy: Eviction,
    entries: &[Entry<Id>],
    need: u64,
    now: u64,
) -> Vec<Id> {
    let mut order: Vec<&Entry<Id>> = entries.iter().collect();
    order.sort_by_key(|entry| {
        let (score, rarity) = match policy {
            Eviction::Lru => (0, (0, 0)),
            Eviction::RarityLocal => (0, (0, entry.local_replicas)),
            Eviction::RarityHint => (
                0,
                (entry.hinted_replicas.unwrap_or(0), entry.local_replicas),
            ),
            Eviction::KeepScore { half_life } => (keep_score(entry, now, half_life), (0, 0)),
            Eviction::Marginal { half_life } => (marginal_value(entry, now, half_life), (0, 0)),
        };
        let scored = matches!(
            policy,
            Eviction::KeepScore { .. } | Eviction::Marginal { .. }
        );
        // Lowest score first, then most replicated, then oldest. Entries
        // holding only track starts go after whole ones (a score already
        // accounts for them).
        (
            entry.pinned,
            entry.head_only && !scored,
            score,
            std::cmp::Reverse(rarity),
            entry.last_used,
            entry.id,
        )
    });
    let mut freed = 0u64;
    let mut out = Vec::new();
    for entry in order {
        if freed >= need {
            break;
        }
        freed = freed.saturating_add(entry.bytes);
        out.push(entry.id);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u32, last_used: u64, local: u32, hint: Option<u32>) -> Entry<u32> {
        Entry {
            id,
            bytes: 10,
            last_used,
            local_replicas: local,
            hinted_replicas: hint,
            local_weight: 0,
            hinted_weight: None,
            demand_permille: 1000,
            pinned: false,
            head_only: false,
        }
    }

    #[test]
    fn lru_evicts_oldest_first_and_only_as_much_as_needed() {
        let entries = [
            entry(1, 30, 9, None),
            entry(2, 10, 0, None),
            entry(3, 20, 5, None),
        ];
        assert_eq!(victims(Eviction::Lru, &entries, 0, 100), Vec::<u32>::new());
        assert_eq!(victims(Eviction::Lru, &entries, 1, 100), [2]);
        assert_eq!(victims(Eviction::Lru, &entries, 11, 100), [2, 3]);
        assert_eq!(victims(Eviction::Lru, &entries, 1000, 100), [2, 3, 1]);
    }

    #[test]
    fn rarity_keeps_what_few_others_hold() {
        let entries = [
            entry(1, 10, 0, Some(900)),
            entry(2, 20, 7, Some(2)),
            entry(3, 30, 3, None),
            entry(4, 5, 3, Some(2)),
        ];
        // Local count: 2 is the most replicated nearby; 3 and 4 tie and the
        // older goes first; 1 is held by no neighbour and goes last.
        assert_eq!(
            victims(Eviction::RarityLocal, &entries, 1000, 100),
            [2, 4, 3, 1]
        );
        // Server hint: 1 is everywhere. An entry without a hint is kept.
        assert_eq!(
            victims(Eviction::RarityHint, &entries, 1000, 100),
            [1, 2, 4, 3]
        );
    }

    #[test]
    fn saved_entries_go_last_whatever_the_policy() {
        let mut entries = [entry(1, 1, 99, Some(99)), entry(2, 50, 0, Some(0))];
        entries[0].pinned = true;
        let policies = [
            Eviction::Lru,
            Eviction::RarityLocal,
            Eviction::RarityHint,
            Eviction::KeepScore { half_life: 10 },
            Eviction::Marginal { half_life: 10 },
        ];
        for policy in policies {
            assert_eq!(victims(policy, &entries, 15, 100), [2, 1]);
        }
        // Track starts go after whole copies, and before saved ones.
        let mut entries = [
            entry(1, 1, 0, None),
            entry(2, 50, 0, None),
            entry(3, 0, 0, None),
        ];
        entries[0].head_only = true;
        entries[2].pinned = true;
        for policy in policies {
            assert_eq!(victims(policy, &entries, 1000, 100), [2, 1, 3]);
        }
    }

    #[test]
    fn the_result_does_not_depend_on_input_order() {
        let mut entries = vec![
            entry(3, 7, 1, Some(4)),
            entry(1, 7, 1, Some(4)),
            entry(2, 7, 1, Some(4)),
        ];
        let forward = victims(Eviction::RarityHint, &entries, 1000, 100);
        entries.reverse();
        assert_eq!(victims(Eviction::RarityHint, &entries, 1000, 100), forward);
        assert_eq!(forward, [1, 2, 3]);
    }

    #[test]
    fn keep_score_weighs_recency_against_rarity() {
        let policy = Eviction::KeepScore { half_life: 10 };
        assert_eq!(decay(0, 10), ONE);
        assert_eq!(decay(10, 10), ONE / 2);
        assert_eq!(decay(20, 10), ONE / 4);
        assert_eq!(decay(10_000, 10), 0);
        // A half-life of zero counts as one.
        assert_eq!(decay(7, 0), decay(7, 1));
        // Same rarity: the older goes first.
        let entries = [entry(1, 90, 0, Some(3)), entry(2, 60, 0, Some(3))];
        assert_eq!(victims(policy, &entries, 1, 100), [2]);
        // Rarity is worth up to 8x, that is three half-lives. Something
        // nobody else holds, two and a half half-lives old, outlasts
        // something just used that everybody holds; at four and a half
        // half-lives it no longer does.
        let entries = [entry(1, 100, 0, Some(1000)), entry(2, 75, 0, Some(0))];
        assert_eq!(victims(policy, &entries, 1, 100), [1]);
        let entries = [entry(1, 100, 0, Some(1000)), entry(2, 55, 0, Some(0))];
        assert_eq!(victims(policy, &entries, 1, 100), [2]);
        // Without a hint the local count is used.
        let entries = [entry(1, 100, 9, None), entry(2, 100, 0, None)];
        assert_eq!(victims(policy, &entries, 1, 100), [1]);
        // The boost is 1 + 7 / sqrt(r).
        assert_eq!(keep_score(&entry(1, 100, 0, Some(0)), 100, 10), 8 * ONE);
        assert_eq!(keep_score(&entry(1, 100, 0, Some(1)), 100, 10), 8 * ONE);
        assert_eq!(keep_score(&entry(1, 100, 0, Some(49)), 100, 10), 2 * ONE);
        // Holding only track starts is worth a bonus of 1: more than a
        // whole copy three half-lives old that everybody has, less than a
        // fresh one.
        let mut entries = [entry(1, 0, 0, Some(49)), entry(2, 70, 0, Some(49))];
        entries[0].head_only = true;
        assert_eq!(victims(policy, &entries, 1, 100), [2]);
        entries[1].last_used = 100;
        assert_eq!(victims(policy, &entries, 1, 100), [1]);
    }

    #[test]
    fn marginal_value_keeps_what_the_mesh_would_miss() {
        let policy = Eviction::Marginal { half_life: 10 };
        let with = |id, last_used, weight: u32, demand| Entry {
            hinted_weight: Some(weight),
            demand_permille: demand,
            ..entry(id, last_used, 0, None)
        };
        // Equally old and in demand: the one with two always-on holders
        // elsewhere (weight 4.6) goes before the one a single phone holds.
        let entries = [with(1, 50, 4710, 1000), with(2, 50, 166, 1000)];
        assert_eq!(victims(policy, &entries, 1, 100), [1]);
        // Nobody asks for it: its rarity counts for nothing, and age
        // decides.
        let entries = [with(1, 60, 4710, 1000), with(2, 50, 0, 0)];
        assert_eq!(victims(policy, &entries, 1, 100), [2]);
        // Recently played here outweighs moderately rare.
        let entries = [with(1, 100, 4710, 1000), with(2, 0, 1024, 1000)];
        assert_eq!(victims(policy, &entries, 1, 100), [2]);
        // Without a hint the neighbours' weight is used.
        let mut entries = [entry(1, 50, 0, None), entry(2, 50, 0, None)];
        entries[0].local_weight = 3000;
        assert_eq!(victims(policy, &entries, 1, 100), [1]);
    }
}
