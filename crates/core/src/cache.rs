//! What to evict when a peer's storage is full.
//!
//! Pure policy: the caller describes what it holds and how much room it
//! needs, and gets back what to drop. Nothing here knows about files.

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
    /// The user saved it. Evicted only when nothing unsaved is left.
    pub pinned: bool,
}

/// Chooses entries to evict so that at least `need` bytes are freed, in
/// eviction order. Unpinned entries always go before pinned ones. Ties are
/// broken by age and then by `id`, so the result does not depend on the
/// order of `entries`. If everything together is smaller than `need`,
/// everything is returned.
pub fn victims<Id: Copy + Ord>(policy: Eviction, entries: &[Entry<Id>], need: u64) -> Vec<Id> {
    let mut order: Vec<&Entry<Id>> = entries.iter().collect();
    order.sort_by_key(|entry| {
        let rarity = match policy {
            Eviction::Lru => (0, 0),
            Eviction::RarityLocal => (0, entry.local_replicas),
            Eviction::RarityHint => (entry.hinted_replicas.unwrap_or(0), entry.local_replicas),
        };
        // Most replicated first, then oldest first.
        (
            entry.pinned,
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
            pinned: false,
        }
    }

    #[test]
    fn lru_evicts_oldest_first_and_only_as_much_as_needed() {
        let entries = [
            entry(1, 30, 9, None),
            entry(2, 10, 0, None),
            entry(3, 20, 5, None),
        ];
        assert_eq!(victims(Eviction::Lru, &entries, 0), Vec::<u32>::new());
        assert_eq!(victims(Eviction::Lru, &entries, 1), [2]);
        assert_eq!(victims(Eviction::Lru, &entries, 11), [2, 3]);
        assert_eq!(victims(Eviction::Lru, &entries, 1000), [2, 3, 1]);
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
        assert_eq!(victims(Eviction::RarityLocal, &entries, 1000), [2, 4, 3, 1]);
        // Server hint: 1 is everywhere. An entry without a hint is kept.
        assert_eq!(victims(Eviction::RarityHint, &entries, 1000), [1, 2, 4, 3]);
    }

    #[test]
    fn saved_entries_go_last_whatever_the_policy() {
        let mut entries = [entry(1, 1, 99, Some(99)), entry(2, 50, 0, Some(0))];
        entries[0].pinned = true;
        for policy in [Eviction::Lru, Eviction::RarityLocal, Eviction::RarityHint] {
            assert_eq!(victims(policy, &entries, 15), [2, 1]);
        }
    }

    #[test]
    fn the_result_does_not_depend_on_input_order() {
        let mut entries = vec![
            entry(3, 7, 1, Some(4)),
            entry(1, 7, 1, Some(4)),
            entry(2, 7, 1, Some(4)),
        ];
        let forward = victims(Eviction::RarityHint, &entries, 1000);
        entries.reverse();
        assert_eq!(victims(Eviction::RarityHint, &entries, 1000), forward);
        assert_eq!(forward, [1, 2, 3]);
    }
}
