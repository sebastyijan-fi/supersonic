//! The release state machine, and what one party knows about one release.
//!
//! ```text
//! draft -> scheduled -> published -> superseded
//!              \            \            \
//!               +------------+------------+--> revoked
//! ```
//!
//! A [`ReleaseRecord`] holds the facts a peer (or the index) has verified
//! about one release: the winning signed manifest and, if any, the
//! revocation. States are never stored; they are derived from those facts
//! and a `now` supplied by the caller. Because versions only go up and a
//! revocation is permanent, a state can only move forward along the edges
//! above, provided the caller's `now` does not go backwards.

use crate::manifest::SignedManifest;
use crate::revocation::SignedRevocation;
use crate::types::{ReleaseKey, Timestamp};

/// The lifecycle state of one version of a release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReleaseState {
    /// Not yet signed. Exists only on the artist's side, as an unsigned
    /// [`Manifest`](crate::manifest::Manifest).
    Draft,
    /// Signed, release date in the future. May be held, must not be played.
    Scheduled,
    /// Signed, current, and the release date has passed.
    Published,
    /// Replaced by a newer manifest of the same release.
    Superseded,
    /// The artist revoked the release.
    Revoked,
}

impl ReleaseState {
    /// Whether the state machine allows moving from `self` to `next`.
    /// Staying in the same state is always allowed.
    pub fn can_become(self, next: ReleaseState) -> bool {
        use ReleaseState::*;
        self == next
            || matches!(
                (self, next),
                // A draft signed after its release date is published at once.
                (Draft, Scheduled | Published)
                    | (Scheduled, Published | Superseded | Revoked)
                    | (Published, Superseded | Revoked)
                    | (Superseded, Revoked)
            )
    }
}

/// What happened to a manifest offered to a [`ReleaseRecord`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManifestOutcome {
    /// It is now the current manifest of the release.
    Accepted,
    /// It is the manifest already held.
    Duplicate,
    /// It ranks below the manifest already held and was ignored.
    Stale,
}

/// Why a message was not applied to a [`ReleaseRecord`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReleaseError {
    /// The message is about a different release.
    #[error("message is for a different release")]
    WrongRelease,
    /// The release has been revoked; no further manifests are accepted.
    #[error("release is revoked")]
    Revoked,
}

/// Whether manifest `a` replaces manifest `b` of the same release.
///
/// A higher version always wins. Two different manifests with the same
/// version can only come from the artist signing twice; the one with the
/// smaller hash wins, so every peer converges on the same manifest no matter
/// the order in which it hears of them.
fn outranks(a: &SignedManifest, b: &SignedManifest) -> bool {
    a.version() > b.version() || (a.version() == b.version() && a.hash() < b.hash())
}

/// The verified facts one party holds about one release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseRecord {
    key: ReleaseKey,
    current: Option<SignedManifest>,
    revocation: Option<SignedRevocation>,
}

impl ReleaseRecord {
    /// An empty record for the release named `key`.
    pub fn new(key: ReleaseKey) -> Self {
        Self {
            key,
            current: None,
            revocation: None,
        }
    }

    /// The release this record is about.
    pub fn key(&self) -> ReleaseKey {
        self.key
    }

    /// The current manifest: the highest-ranking one seen so far.
    pub fn current(&self) -> Option<&SignedManifest> {
        self.current.as_ref()
    }

    /// The revocation, if the release has been revoked.
    pub fn revocation(&self) -> Option<&SignedRevocation> {
        self.revocation.as_ref()
    }

    /// Whether the release has been revoked.
    pub fn is_revoked(&self) -> bool {
        self.revocation.is_some()
    }

    /// Offers a verified manifest. It becomes current only if it outranks
    /// the one held: an older version never replaces a newer one.
    pub fn apply_manifest(
        &mut self,
        manifest: SignedManifest,
    ) -> Result<ManifestOutcome, ReleaseError> {
        if manifest.key() != self.key {
            return Err(ReleaseError::WrongRelease);
        }
        if self.is_revoked() {
            return Err(ReleaseError::Revoked);
        }
        match &self.current {
            Some(current) if *current == manifest => Ok(ManifestOutcome::Duplicate),
            Some(current) if !outranks(&manifest, current) => Ok(ManifestOutcome::Stale),
            _ => {
                self.current = Some(manifest);
                Ok(ManifestOutcome::Accepted)
            }
        }
    }

    /// Applies a verified revocation. Returns whether it was news. The first
    /// revocation seen is kept; revocation cannot be undone.
    pub fn apply_revocation(&mut self, revocation: SignedRevocation) -> Result<bool, ReleaseError> {
        if revocation.key() != self.key {
            return Err(ReleaseError::WrongRelease);
        }
        if self.is_revoked() {
            return Ok(false);
        }
        self.revocation = Some(revocation);
        Ok(true)
    }

    /// The state of the current manifest at `now`, or `None` if nothing is
    /// known about the release yet.
    pub fn state(&self, now: Timestamp) -> Option<ReleaseState> {
        if self.is_revoked() {
            return Some(ReleaseState::Revoked);
        }
        self.current.as_ref().map(|current| {
            if now < current.manifest().release_at {
                ReleaseState::Scheduled
            } else {
                ReleaseState::Published
            }
        })
    }

    /// The state at `now` of a particular signed manifest of this release.
    pub fn state_of(
        &self,
        manifest: &SignedManifest,
        now: Timestamp,
    ) -> Result<ReleaseState, ReleaseError> {
        if manifest.key() != self.key {
            return Err(ReleaseError::WrongRelease);
        }
        if self.is_revoked() {
            return Ok(ReleaseState::Revoked);
        }
        let superseded = self
            .current
            .as_ref()
            .is_some_and(|current| outranks(current, manifest));
        Ok(if superseded {
            ReleaseState::Superseded
        } else if now < manifest.manifest().release_at {
            ReleaseState::Scheduled
        } else {
            ReleaseState::Published
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::SecretKey;
    use crate::revocation::Revocation;
    use crate::testutil::{sample_manifest, secret, SAMPLE_RELEASE_AT};
    use crate::types::ReleaseId;
    use proptest::prelude::*;

    fn signed(key: &SecretKey, version: u64) -> SignedManifest {
        sample_manifest(key, version).sign(key).unwrap()
    }

    fn revocation(key: &SecretKey) -> SignedRevocation {
        Revocation {
            artist_pubkey: key.public(),
            release_id: sample_manifest(key, 1).release_id,
            revoked_at: Timestamp(0),
        }
        .sign(key)
        .unwrap()
    }

    const BEFORE: Timestamp = Timestamp(SAMPLE_RELEASE_AT.0 - 1);
    const AFTER: Timestamp = SAMPLE_RELEASE_AT;

    #[test]
    fn lifecycle() {
        let key = secret(1);
        let v1 = signed(&key, 1);
        let v2 = signed(&key, 2);
        let mut record = ReleaseRecord::new(v1.key());
        assert_eq!(record.state(AFTER), None);

        assert_eq!(
            record.apply_manifest(v1.clone()),
            Ok(ManifestOutcome::Accepted)
        );
        assert_eq!(record.state(BEFORE), Some(ReleaseState::Scheduled));
        // Published exactly at release_at, not a second before.
        assert_eq!(record.state(AFTER), Some(ReleaseState::Published));

        assert_eq!(
            record.apply_manifest(v2.clone()),
            Ok(ManifestOutcome::Accepted)
        );
        assert_eq!(record.state_of(&v1, AFTER), Ok(ReleaseState::Superseded));
        assert_eq!(record.state_of(&v2, AFTER), Ok(ReleaseState::Published));

        assert_eq!(record.apply_revocation(revocation(&key)), Ok(true));
        assert_eq!(record.apply_revocation(revocation(&key)), Ok(false));
        assert_eq!(record.state(AFTER), Some(ReleaseState::Revoked));
        assert_eq!(record.state_of(&v1, AFTER), Ok(ReleaseState::Revoked));
        assert_eq!(record.state_of(&v2, BEFORE), Ok(ReleaseState::Revoked));
        assert_eq!(
            record.apply_manifest(signed(&key, 3)),
            Err(ReleaseError::Revoked)
        );
    }

    #[test]
    fn older_version_never_replaces_newer() {
        let key = secret(1);
        let v1 = signed(&key, 1);
        let v3 = signed(&key, 3);
        let mut record = ReleaseRecord::new(v1.key());
        record.apply_manifest(v3.clone()).unwrap();

        assert_eq!(
            record.apply_manifest(v1.clone()),
            Ok(ManifestOutcome::Stale)
        );
        assert_eq!(
            record.apply_manifest(signed(&key, 2)),
            Ok(ManifestOutcome::Stale)
        );
        assert_eq!(
            record.apply_manifest(v3.clone()),
            Ok(ManifestOutcome::Duplicate)
        );
        assert_eq!(record.current(), Some(&v3));
        assert_eq!(record.state_of(&v1, AFTER), Ok(ReleaseState::Superseded));
    }

    #[test]
    fn same_version_conflict_converges() {
        let key = secret(1);
        let a = signed(&key, 1);
        let mut other = sample_manifest(&key, 1);
        other.title = "Different".into();
        let b = other.sign(&key).unwrap();
        let (winner, loser) = if a.hash() < b.hash() { (a, b) } else { (b, a) };

        let mut first = ReleaseRecord::new(winner.key());
        first.apply_manifest(winner.clone()).unwrap();
        assert_eq!(
            first.apply_manifest(loser.clone()),
            Ok(ManifestOutcome::Stale)
        );

        let mut second = ReleaseRecord::new(winner.key());
        second.apply_manifest(loser.clone()).unwrap();
        assert_eq!(
            second.apply_manifest(winner.clone()),
            Ok(ManifestOutcome::Accepted)
        );

        assert_eq!(first, second);
        assert_eq!(first.state_of(&loser, AFTER), Ok(ReleaseState::Superseded));
    }

    #[test]
    fn messages_for_other_releases_are_refused() {
        let key = secret(1);
        let v1 = signed(&key, 1);

        // Same release id, different artist.
        let other_artist = secret(2);
        let mut record = ReleaseRecord::new(v1.key());
        assert_eq!(
            record.apply_manifest(signed(&other_artist, 9)),
            Err(ReleaseError::WrongRelease)
        );
        assert_eq!(
            record.apply_revocation(revocation(&other_artist)),
            Err(ReleaseError::WrongRelease)
        );

        // Same artist, different release id.
        let mut other_release = sample_manifest(&key, 9);
        other_release.release_id = ReleaseId::from_bytes([1; 16]);
        let other_release = other_release.sign(&key).unwrap();
        assert_eq!(
            record.apply_manifest(other_release.clone()),
            Err(ReleaseError::WrongRelease)
        );
        assert_eq!(
            record.state_of(&other_release, AFTER),
            Err(ReleaseError::WrongRelease)
        );
        assert_eq!(record.current(), None);
        assert!(!record.is_revoked());
    }

    #[test]
    fn revocation_can_arrive_before_any_manifest() {
        let key = secret(1);
        let v1 = signed(&key, 1);
        let mut record = ReleaseRecord::new(v1.key());
        assert_eq!(record.apply_revocation(revocation(&key)), Ok(true));
        assert_eq!(record.state(BEFORE), Some(ReleaseState::Revoked));
        assert_eq!(record.apply_manifest(v1), Err(ReleaseError::Revoked));
    }

    #[test]
    fn transition_table() {
        use ReleaseState::*;
        let all = [Draft, Scheduled, Published, Superseded, Revoked];
        let allowed = [
            (Draft, Scheduled),
            (Draft, Published),
            (Scheduled, Published),
            (Scheduled, Superseded),
            (Scheduled, Revoked),
            (Published, Superseded),
            (Published, Revoked),
            (Superseded, Revoked),
        ];
        for from in all {
            for to in all {
                assert_eq!(
                    from.can_become(to),
                    from == to || allowed.contains(&(from, to)),
                    "{from:?} -> {to:?}"
                );
            }
        }
    }

    #[derive(Clone, Debug)]
    enum Event {
        Manifest(usize),
        Revoke,
        Advance(u64),
    }

    proptest! {
        /// Whatever order messages arrive in, each version's state only ever
        /// moves along the allowed edges, and the current version never
        /// decreases.
        #[test]
        fn states_only_move_forward(
            events in proptest::collection::vec(
                prop_oneof![
                    4 => (0usize..4).prop_map(Event::Manifest),
                    1 => Just(Event::Revoke),
                    4 => (0u64..3).prop_map(Event::Advance),
                ],
                0..24,
            )
        ) {
            let key = secret(1);
            let versions: Vec<SignedManifest> = (1..=4).map(|v| signed(&key, v)).collect();
            let mut record = ReleaseRecord::new(versions[0].key());
            let mut now = Timestamp(SAMPLE_RELEASE_AT.0 - 2);
            let mut states: Vec<ReleaseState> = versions
                .iter()
                .map(|v| record.state_of(v, now).unwrap())
                .collect();
            let mut highest = 0;

            for event in events {
                match event {
                    Event::Manifest(i) => { let _ = record.apply_manifest(versions[i].clone()); }
                    Event::Revoke => { record.apply_revocation(revocation(&key)).unwrap(); }
                    Event::Advance(seconds) => now = Timestamp(now.0 + seconds),
                }
                for (version, previous) in versions.iter().zip(states.iter_mut()) {
                    let next = record.state_of(version, now).unwrap();
                    prop_assert!(previous.can_become(next), "{:?} -> {:?}", previous, next);
                    *previous = next;
                }
                let current = record.current().map_or(0, SignedManifest::version);
                prop_assert!(current >= highest);
                highest = current;
            }
        }
    }
}
