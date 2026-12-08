//! In what order to ask for a blob.
//!
//! Pure policy: no I/O. The caller says who might have the blob; this says
//! whom to ask first, whom to ask at the same time, and who is asked last.

/// What kind of source a candidate is. The order of the variants is the
/// order they are tried in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceClass {
    /// A neighbour of this peer.
    Neighbour,
    /// Any other peer known to hold the blob.
    KnownHolder,
    /// The artist's own origin: the source of last resort among the
    /// artist's own machines.
    Origin,
    /// A fallback origin that only stores blobs for the artist. Tried when
    /// everything else has failed.
    Fallback,
}

impl SourceClass {
    /// Whether this is an ordinary peer rather than an origin of either
    /// kind.
    pub fn is_peer(self) -> bool {
        matches!(self, SourceClass::Neighbour | SourceClass::KnownHolder)
    }
}

/// The order to try `candidates` in: by class, and within a class in the
/// order given (the caller puts the ones it prefers first, or shuffles).
pub fn plan<P: Copy>(candidates: &[(P, SourceClass)]) -> Vec<(P, SourceClass)> {
    let mut order = candidates.to_vec();
    // Stable: equal classes keep the caller's order.
    order.sort_by_key(|(_, class)| *class);
    order
}

/// How many sources to ask for the start of a track at the same time.
///
/// Asking two at once and playing whichever answers first hides one slow or
/// dead source at the price of fetching the first chunks twice. Only peers
/// are hedged against each other: an origin is never asked just in case,
/// because sparing origins is the point of the mesh. With one peer or none,
/// nothing is hedged.
pub fn hedge_width<P>(plan: &[(P, SourceClass)], hedge: usize) -> usize {
    let peers = plan.iter().take_while(|(_, class)| class.is_peer()).count();
    hedge.min(peers).max(1).min(plan.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use SourceClass::*;

    #[test]
    fn origins_come_last_and_the_given_order_is_kept_within_a_class() {
        let order = plan(&[
            (1, Fallback),
            (2, Origin),
            (3, Neighbour),
            (4, KnownHolder),
            (5, Neighbour),
        ]);
        assert_eq!(
            order,
            [
                (3, Neighbour),
                (5, Neighbour),
                (4, KnownHolder),
                (2, Origin),
                (1, Fallback)
            ]
        );
    }

    #[test]
    fn only_peers_are_hedged() {
        let two_peers = plan(&[(1, Neighbour), (2, KnownHolder), (3, Origin)]);
        assert_eq!(hedge_width(&two_peers, 2), 2);
        assert_eq!(hedge_width(&two_peers, 1), 1);
        assert_eq!(hedge_width(&two_peers, 0), 1);
        assert_eq!(hedge_width(&two_peers, 5), 2);
        let one_peer = plan(&[(1, Neighbour), (3, Origin), (4, Fallback)]);
        assert_eq!(hedge_width(&one_peer, 2), 1);
        let none = plan(&[(3, Origin)]);
        assert_eq!(hedge_width(&none, 2), 1);
        assert_eq!(hedge_width::<u32>(&[], 2), 0);
    }
}
