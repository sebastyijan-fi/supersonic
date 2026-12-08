//! The release state machine, and what one party knows about one release.
//!
//! ```text
//! draft -> scheduled -> published -> superseded
//!              \            \            \
//!               +------------+------------+--> revoked
//! ```
//!
//! A [`ReleaseRecord`] holds the facts a peer (or the index) has verified
//! about one release: its signed manifests and, if any, the revocation.
//! States are never stored; they are derived from those facts and a `now`
//! supplied by the caller.
//!
//! The one rule that decides everything: **the live manifest at `now` is the
//! highest-ranking known manifest whose release date has passed.** A newer
//! version with a future release date therefore does not take the release
//! off air; the version on air stays until the newer one's date arrives.
//! Because the rule depends only on the set of manifests known, peers agree
//! regardless of the order in which they heard of them.

use std::cmp::Reverse;

use crate::identity::{ArtistRecord, Standing};
use crate::manifest::SignedManifest;
use crate::revocation::SignedRevocation;
use crate::types::{ArtistId, Blake3Hash, ReleaseKey, Timestamp};

/// The lifecycle state of one version of a release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReleaseState {
    /// Not yet signed. Exists only on the artist's side, as an unsigned
    /// [`Manifest`](crate::manifest::Manifest).
    Draft,
    /// Signed, release date in the future. May be held, must not be played.
    Scheduled,
    /// Signed, on air: its release date has passed and no higher-ranking
    /// manifest has taken over.
    Published,
    /// Replaced by a higher-ranking manifest whose release date has passed.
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

/// The position of a manifest in the replacement order of its release.
///
/// A higher version always ranks higher. Two different manifests with the
/// same version can only come from the artist signing twice; the one with
/// the smaller hash ranks higher, so every peer orders them the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank(u64, Reverse<Blake3Hash>);

impl Rank {
    /// The rank of the manifest with this version and hash.
    pub fn new(version: u64, manifest_hash: Blake3Hash) -> Self {
        Rank(version, Reverse(manifest_hash))
    }

    /// The rank of `manifest`.
    pub fn of(manifest: &SignedManifest) -> Self {
        Rank::new(manifest.version(), manifest.hash())
    }
}

/// Whether `a` makes `b` irrelevant for good: it ranks higher and goes on
/// air no later, so there is no moment at which `b` would be the live one.
fn dominates(a: &SignedManifest, b: &SignedManifest) -> bool {
    Rank::of(a) > Rank::of(b) && a.release_at() <= b.release_at()
}

/// What happened to a manifest offered to a [`ReleaseRecord`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManifestOutcome {
    /// It was added to the record.
    Accepted,
    /// The record already holds it.
    Duplicate,
    /// A higher-ranking manifest with the same or an earlier release date is
    /// already held, so this one can never be live. Ignored.
    Stale,
}

/// Something that honest artists and peers never cause, worth reporting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anomaly {
    /// Two different valid manifests carry the same version: the artist key
    /// signed twice. The tie is broken by hash, but the event is suspicious
    /// (a tooling bug or a compromised key).
    ConflictingVersion {
        /// The version signed twice.
        version: u64,
        /// The manifest already held.
        held: Blake3Hash,
        /// The manifest just offered.
        offered: Blake3Hash,
    },
    /// Releases of two different artists name the same audio
    /// (the same BLAKE3 root as a rendition). Nothing in the protocol
    /// forbids it, and nothing is refused because of it, but it is the
    /// clearest sign of a stolen upload. A single [`ReleaseRecord`] cannot
    /// see this; whoever holds several records detects it and reports it.
    DuplicateAudio {
        /// The audio blob both name.
        blake3_root: Blake3Hash,
        /// The two artists, in the order their releases became known.
        artists: [ArtistId; 2],
    },
}

/// The result of offering a manifest to a [`ReleaseRecord`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    /// What was done with the manifest.
    pub outcome: ManifestOutcome,
    /// An anomaly noticed while applying it, to be reported by the caller.
    pub anomaly: Option<Anomaly>,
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

/// What [`ReleaseRecord::recheck`] took out of a record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rechecked {
    /// Manifests whose signature no longer counts for the artist.
    pub removed: Vec<Blake3Hash>,
    /// The revocation, if its signature no longer counts: the release is
    /// not revoked any more.
    pub lifted: Option<SignedRevocation>,
}

impl Rechecked {
    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.lifted.is_none()
    }
}

/// The verified facts one party holds about one release.
///
/// "Verified" covers what a manifest or revocation proves by itself. That
/// its signer may sign for the artist is checked by the caller, against
/// the artist's profile, before offering it; and again with
/// [`ReleaseRecord::recheck`] whenever the profile held changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseRecord {
    key: ReleaseKey,
    /// Every manifest that is or may yet become live, highest rank first.
    /// No manifest in the list dominates another, so release dates strictly
    /// decrease along with rank: usually one entry, two while a new version
    /// is scheduled.
    manifests: Vec<SignedManifest>,
    revocation: Option<SignedRevocation>,
}

impl ReleaseRecord {
    /// An empty record for the release named `key`.
    pub fn new(key: ReleaseKey) -> Self {
        Self {
            key,
            manifests: Vec::new(),
            revocation: None,
        }
    }

    /// The release this record is about.
    pub fn key(&self) -> ReleaseKey {
        self.key
    }

    /// The manifests held, highest rank first.
    pub fn manifests(&self) -> &[SignedManifest] {
        &self.manifests
    }

    /// The highest-ranking manifest held, whether or not it is on air yet.
    pub fn latest(&self) -> Option<&SignedManifest> {
        self.manifests.first()
    }

    /// The manifest on air at `now`: the highest-ranking one whose release
    /// date has passed. `None` if there is none or the release is revoked.
    pub fn live(&self, now: Timestamp) -> Option<&SignedManifest> {
        if self.is_revoked() {
            return None;
        }
        self.manifests.iter().find(|m| m.release_at() <= now)
    }

    /// Whether the record holds the manifest with this hash.
    pub fn holds(&self, manifest_hash: &Blake3Hash) -> bool {
        self.manifests.iter().any(|m| m.hash() == *manifest_hash)
    }

    /// Whether a manifest of the given rank has been replaced at `now`: a
    /// higher-ranking manifest is known and its release date has passed.
    pub fn is_superseded(&self, rank: Rank, now: Timestamp) -> bool {
        self.manifests
            .iter()
            .any(|m| Rank::of(m) > rank && m.release_at() <= now)
    }

    /// The revocation, if the release has been revoked.
    pub fn revocation(&self) -> Option<&SignedRevocation> {
        self.revocation.as_ref()
    }

    /// Whether the release has been revoked.
    pub fn is_revoked(&self) -> bool {
        self.revocation.is_some()
    }

    /// Offers a verified manifest.
    ///
    /// An older version never displaces a newer one: a manifest is ignored
    /// if a higher-ranking one that goes on air no later is already held,
    /// and a lower-ranking manifest is only ever live while every
    /// higher-ranking one is still scheduled.
    pub fn apply_manifest(&mut self, manifest: SignedManifest) -> Result<Applied, ReleaseError> {
        if manifest.key() != self.key {
            return Err(ReleaseError::WrongRelease);
        }
        if self.is_revoked() {
            return Err(ReleaseError::Revoked);
        }
        if self.holds(&manifest.hash()) {
            return Ok(Applied {
                outcome: ManifestOutcome::Duplicate,
                anomaly: None,
            });
        }
        let anomaly = self
            .manifests
            .iter()
            .find(|held| held.version() == manifest.version())
            .map(|held| Anomaly::ConflictingVersion {
                version: manifest.version(),
                held: held.hash(),
                offered: manifest.hash(),
            });
        let outcome = if self.manifests.iter().any(|held| dominates(held, &manifest)) {
            ManifestOutcome::Stale
        } else {
            self.manifests.retain(|held| !dominates(&manifest, held));
            self.manifests.push(manifest);
            self.manifests
                .sort_unstable_by_key(|m| Reverse(Rank::of(m)));
            ManifestOutcome::Accepted
        };
        Ok(Applied { outcome, anomaly })
    }

    /// Applies a verified revocation. Returns whether it was news. The first
    /// revocation seen is kept. A revocation is not undone by anything that
    /// happens to the release; see [`ReleaseRecord::recheck`] for the one
    /// way it stops counting.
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

    /// Brings the record in line with the artist's profile as now held
    /// (ADR 0017): takes out every manifest, and the revocation, whose
    /// signature no longer counts for the artist. What only the missing
    /// endorsement list can settle stays, to be rechecked when the list
    /// has arrived; until then the caller treats it as not valid.
    ///
    /// A revocation that is taken out was signed by a key the artist has
    /// since declared compromised, and is not endorsed: a thief's
    /// revocation. The release is then not revoked.
    pub fn recheck(&mut self, artist: &ArtistRecord, now: Timestamp) -> Rechecked {
        let mut rechecked = Rechecked::default();
        self.manifests.retain(|manifest| {
            let keep = artist.manifest_standing(manifest, now) != Standing::NotAuthorized;
            if !keep {
                rechecked.removed.push(manifest.hash());
            }
            keep
        });
        if self
            .revocation
            .as_ref()
            .is_some_and(|r| artist.revocation_standing(r) == Standing::NotAuthorized)
        {
            rechecked.lifted = self.revocation.take();
        }
        rechecked
    }

    /// Forgets manifests that rank below the one live at `now`. They are
    /// superseded for good (as long as `now` never goes backwards), so this
    /// only frees memory; it changes no state.
    pub fn prune(&mut self, now: Timestamp) {
        if let Some(live) = self.manifests.iter().position(|m| m.release_at() <= now) {
            self.manifests.truncate(live + 1);
        }
    }

    /// The state of the release as a whole at `now`: `Published` if some
    /// manifest is on air, `Scheduled` if manifests are known but none is on
    /// air yet, `None` if nothing is known.
    pub fn state(&self, now: Timestamp) -> Option<ReleaseState> {
        if self.is_revoked() {
            Some(ReleaseState::Revoked)
        } else if self.live(now).is_some() {
            Some(ReleaseState::Published)
        } else if self.manifests.is_empty() {
            None
        } else {
            Some(ReleaseState::Scheduled)
        }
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
        Ok(if self.is_revoked() {
            ReleaseState::Revoked
        } else if self.is_superseded(Rank::of(manifest), now) {
            ReleaseState::Superseded
        } else if now < manifest.release_at() {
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
    use crate::testutil::{artist_of, sample_manifest, secret, signed_sample, SAMPLE_RELEASE_AT};
    use crate::types::ReleaseId;
    use proptest::prelude::*;

    const T: u64 = SAMPLE_RELEASE_AT.0;

    fn signed(key: &SecretKey, version: u64) -> SignedManifest {
        signed_sample(key, version, SAMPLE_RELEASE_AT)
    }

    fn revocation(key: &SecretKey) -> SignedRevocation {
        Revocation {
            artist_id: artist_of(key),
            release_id: sample_manifest(key, 1).release_id,
            revoked_at: Timestamp(0),
        }
        .sign(key)
    }

    fn accepted() -> Result<Applied, ReleaseError> {
        Ok(Applied {
            outcome: ManifestOutcome::Accepted,
            anomaly: None,
        })
    }

    fn outcome(result: Result<Applied, ReleaseError>) -> ManifestOutcome {
        result.unwrap().outcome
    }

    const BEFORE: Timestamp = Timestamp(T - 1);
    const AFTER: Timestamp = SAMPLE_RELEASE_AT;

    #[test]
    fn lifecycle() {
        let key = secret(1);
        let v1 = signed(&key, 1);
        let v2 = signed(&key, 2);
        let mut record = ReleaseRecord::new(v1.key());
        assert_eq!(record.state(AFTER), None);

        assert_eq!(record.apply_manifest(v1.clone()), accepted());
        assert_eq!(record.state(BEFORE), Some(ReleaseState::Scheduled));
        assert_eq!(record.live(BEFORE), None);
        // Published exactly at release_at, not a second before.
        assert_eq!(record.state(AFTER), Some(ReleaseState::Published));
        assert_eq!(record.live(AFTER), Some(&v1));

        assert_eq!(record.apply_manifest(v2.clone()), accepted());
        assert_eq!(record.state_of(&v1, AFTER), Ok(ReleaseState::Superseded));
        assert_eq!(record.state_of(&v2, AFTER), Ok(ReleaseState::Published));
        assert_eq!(record.live(AFTER), Some(&v2));
        // v2 goes on air no later than v1, so v1 is gone for good.
        assert_eq!(record.manifests(), std::slice::from_ref(&v2));

        assert_eq!(record.apply_revocation(revocation(&key)), Ok(true));
        assert_eq!(record.apply_revocation(revocation(&key)), Ok(false));
        assert_eq!(record.state(AFTER), Some(ReleaseState::Revoked));
        assert_eq!(record.live(AFTER), None);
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
            outcome(record.apply_manifest(v1.clone())),
            ManifestOutcome::Stale
        );
        assert_eq!(
            outcome(record.apply_manifest(signed(&key, 2))),
            ManifestOutcome::Stale
        );
        assert_eq!(
            outcome(record.apply_manifest(v3.clone())),
            ManifestOutcome::Duplicate
        );
        assert_eq!(record.manifests(), std::slice::from_ref(&v3));
        assert_eq!(record.live(AFTER), Some(&v3));
        assert_eq!(record.state_of(&v1, AFTER), Ok(ReleaseState::Superseded));

        // Even an older version dated earlier than the newer one cannot be
        // live once the newer one is on air.
        let early_v2 = signed_sample(&key, 2, Timestamp(T - 100));
        assert_eq!(
            outcome(record.apply_manifest(early_v2.clone())),
            ManifestOutcome::Accepted
        );
        assert_eq!(record.live(AFTER), Some(&v3));
        assert_eq!(
            record.state_of(&early_v2, AFTER),
            Ok(ReleaseState::Superseded)
        );
        // It is live only in the window before the newer one's date.
        assert_eq!(record.live(BEFORE), Some(&early_v2));
    }

    #[test]
    fn scheduled_new_version_does_not_take_the_release_off_air() {
        let key = secret(1);
        let v1 = signed_sample(&key, 1, Timestamp(T));
        let v2 = signed_sample(&key, 2, Timestamp(T + 100));
        let mut record = ReleaseRecord::new(v1.key());
        record.apply_manifest(v1.clone()).unwrap();
        assert_eq!(record.apply_manifest(v2.clone()), accepted());

        // Until v2's date, v1 stays on air and v2 is merely scheduled.
        for now in [Timestamp(T), Timestamp(T + 99)] {
            assert_eq!(record.live(now), Some(&v1));
            assert_eq!(record.state(now), Some(ReleaseState::Published));
            assert_eq!(record.state_of(&v1, now), Ok(ReleaseState::Published));
            assert_eq!(record.state_of(&v2, now), Ok(ReleaseState::Scheduled));
        }
        assert_eq!(record.latest(), Some(&v2));

        // At v2's date it takes over.
        let now = Timestamp(T + 100);
        assert_eq!(record.live(now), Some(&v2));
        assert_eq!(record.state_of(&v1, now), Ok(ReleaseState::Superseded));
        assert_eq!(record.state_of(&v2, now), Ok(ReleaseState::Published));

        // Pruning before the takeover keeps both; after it, only v2.
        record.prune(Timestamp(T + 99));
        assert_eq!(record.manifests().len(), 2);
        record.prune(now);
        assert_eq!(record.manifests(), std::slice::from_ref(&v2));
    }

    #[test]
    fn same_version_conflict_converges_and_is_reported() {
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
            Ok(Applied {
                outcome: ManifestOutcome::Stale,
                anomaly: Some(Anomaly::ConflictingVersion {
                    version: 1,
                    held: winner.hash(),
                    offered: loser.hash(),
                }),
            })
        );

        let mut second = ReleaseRecord::new(winner.key());
        second.apply_manifest(loser.clone()).unwrap();
        assert_eq!(
            second.apply_manifest(winner.clone()),
            Ok(Applied {
                outcome: ManifestOutcome::Accepted,
                anomaly: Some(Anomaly::ConflictingVersion {
                    version: 1,
                    held: loser.hash(),
                    offered: winner.hash(),
                }),
            })
        );

        assert_eq!(first, second);
        assert_eq!(first.live(AFTER), Some(&winner));
        assert_eq!(first.state_of(&loser, AFTER), Ok(ReleaseState::Superseded));

        // Hearing the same manifest again is not an anomaly.
        assert_eq!(first.apply_manifest(winner).unwrap().anomaly, None);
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
        assert!(record.manifests().is_empty());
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

    /// Twelve manifests: versions 1..=4, each at three release dates.
    fn pool(key: &SecretKey) -> Vec<SignedManifest> {
        (1..=4)
            .flat_map(|version| {
                [T, T + 3, T + 6]
                    .into_iter()
                    .map(move |at| (version, Timestamp(at)))
            })
            .map(|(version, at)| signed_sample(key, version, at))
            .collect()
    }

    #[derive(Clone, Debug)]
    enum Event {
        Manifest(usize),
        Revoke,
        Advance(u64),
        Prune,
    }

    fn arb_events() -> impl Strategy<Value = Vec<Event>> {
        proptest::collection::vec(
            prop_oneof![
                6 => (0usize..12).prop_map(Event::Manifest),
                1 => Just(Event::Revoke),
                6 => (0u64..3).prop_map(Event::Advance),
                1 => Just(Event::Prune),
            ],
            0..32,
        )
    }

    proptest! {
        /// Whatever order messages arrive in: each manifest's state only
        /// moves along the allowed edges; the live manifest is always the
        /// highest-ranking one whose date has passed among everything ever
        /// offered; and its rank never decreases.
        #[test]
        fn states_only_move_forward_and_live_matches_the_rule(events in arb_events()) {
            let key = secret(1);
            let pool = pool(&key);
            let mut record = ReleaseRecord::new(pool[0].key());
            let mut now = Timestamp(T - 2);
            let mut offered: Vec<&SignedManifest> = Vec::new();
            let mut states: Vec<ReleaseState> = pool
                .iter()
                .map(|m| record.state_of(m, now).unwrap())
                .collect();
            let mut highest_live: Option<Rank> = None;

            for event in events {
                match event {
                    Event::Manifest(i) => {
                        if record.apply_manifest(pool[i].clone()).is_ok() {
                            offered.push(&pool[i]);
                        }
                    }
                    Event::Revoke => { record.apply_revocation(revocation(&key)).unwrap(); }
                    Event::Advance(seconds) => now = Timestamp(now.0 + seconds),
                    Event::Prune => record.prune(now),
                }

                let expected_live = if record.is_revoked() {
                    None
                } else {
                    offered
                        .iter()
                        .filter(|m| m.release_at() <= now)
                        .max_by_key(|m| Rank::of(m))
                        .copied()
                };
                prop_assert_eq!(record.live(now), expected_live);

                if let Some(live) = record.live(now) {
                    let rank = Rank::of(live);
                    prop_assert!(highest_live.is_none_or(|highest| rank >= highest));
                    highest_live = Some(rank);
                }

                for (manifest, previous) in pool.iter().zip(states.iter_mut()) {
                    let next = record.state_of(manifest, now).unwrap();
                    prop_assert!(previous.can_become(next), "{:?} -> {:?}", previous, next);
                    *previous = next;
                }
            }
        }

        /// Two peers that hear the same manifests in different orders end up
        /// with identical records.
        #[test]
        fn arrival_order_does_not_matter(
            (indices, shuffled) in proptest::collection::vec(0usize..12, 0..12)
                .prop_flat_map(|v| (Just(v.clone()), Just(v).prop_shuffle()))
        ) {
            let key = secret(1);
            let pool = pool(&key);
            let mut a = ReleaseRecord::new(pool[0].key());
            let mut b = ReleaseRecord::new(pool[0].key());
            for i in indices {
                a.apply_manifest(pool[i].clone()).unwrap();
            }
            for i in shuffled {
                b.apply_manifest(pool[i].clone()).unwrap();
            }
            prop_assert_eq!(a, b);
        }
    }
}
