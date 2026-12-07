//! The state machine of a peer's local copy of a release.
//!
//! ```text
//! unverified -> verified -> playable (servable or not) -> expired | revoked
//! ```
//!
//! A [`LocalCopy`] is one peer's copy of one signed manifest at one bitrate:
//! one blob per track. It records which chunks have been verified. Its
//! [`CopyState`] is never stored: it is derived from the copy, the peer's
//! [`ReleaseRecord`] for the release and a `now` supplied by the caller.
//!
//! Fail-closed: a copy is playable only while its manifest is the current
//! one, every chunk is verified, the release date has passed and the release
//! is not revoked. It is served to others only if, in addition, the peer has
//! checked for revocations recently enough (ADR 0006).

use crate::chunk::{self, ChunkError, ChunkProof};
use crate::manifest::SignedManifest;
use crate::release::ReleaseRecord;
use crate::types::{Blake3Hash, ReleaseKey, Timestamp};

/// Default revocation grace period: 24 hours. See ADR 0006.
pub const DEFAULT_REVOCATION_GRACE_SECS: u64 = 24 * 60 * 60;

/// The state of a local copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CopyState {
    /// Not every chunk has been verified yet.
    Unverified,
    /// Every chunk is verified, but the release date has not passed.
    Verified,
    /// May be played. `servable` says whether it may also be served to other
    /// peers: only while the revocation check is fresh.
    Playable {
        /// Whether the copy may be served to other peers.
        servable: bool,
    },
    /// The copy's manifest is no longer the current one for the release.
    Expired,
    /// The release was revoked. The copy must be dropped.
    Revoked,
}

impl CopyState {
    /// Whether the copy may be played.
    pub fn is_playable(self) -> bool {
        matches!(self, CopyState::Playable { .. })
    }

    /// Whether the copy may be served to other peers.
    pub fn is_servable(self) -> bool {
        matches!(self, CopyState::Playable { servable: true })
    }

    /// Whether the state machine allows moving from `self` to `next`.
    /// Staying in the same state is always allowed.
    pub fn can_become(self, next: CopyState) -> bool {
        use CopyState::*;
        self == next
            || matches!(
                (self, next),
                (Unverified, Verified | Playable { .. })
                    | (Verified, Playable { .. })
                    // Servability comes and goes with network reachability.
                    | (Playable { .. }, Playable { .. })
                    | (Unverified | Verified | Playable { .. }, Expired)
                    | (Unverified | Verified | Playable { .. } | Expired, Revoked)
            )
    }
}

/// The inputs, besides the copy itself, that decide a copy's state.
#[derive(Clone, Copy, Debug)]
pub struct CopyContext<'a> {
    /// What this peer knows about the release.
    pub record: &'a ReleaseRecord,
    /// The current time.
    pub now: Timestamp,
    /// When this peer last successfully checked the network for
    /// revocations, if ever.
    pub last_revocation_check: Option<Timestamp>,
    /// How long after `last_revocation_check` copies stay servable.
    pub revocation_grace_secs: u64,
}

/// Why a copy could not be created or a chunk not recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CopyError {
    /// Some track has no rendition at the requested bitrate.
    #[error("not every track has a rendition at that bitrate")]
    NoSuchRendition,
    /// No track with that index.
    #[error("track index out of range")]
    NoSuchTrack,
    /// The chunk failed verification.
    #[error("chunk rejected: {0}")]
    Chunk(#[from] ChunkError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Progress {
    /// A bitmap of verified chunks and how many bits are set.
    Partial { verified: Vec<u64>, count: u64 },
    /// Every chunk verified. The bitmap is dropped to save memory.
    Complete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Blob {
    root: Blake3Hash,
    size: u64,
    progress: Progress,
}

impl Blob {
    fn chunk_count(&self) -> u64 {
        chunk::chunk_count(self.size)
    }

    fn is_verified(&self, index: u64) -> bool {
        match &self.progress {
            Progress::Complete => index < self.chunk_count(),
            Progress::Partial { verified, .. } => {
                index < self.chunk_count()
                    && verified[(index / 64) as usize] & (1 << (index % 64)) != 0
            }
        }
    }

    fn mark(&mut self, index: u64) -> Result<(), ChunkError> {
        let total = self.chunk_count();
        if index >= total {
            return Err(ChunkError::OutOfRange);
        }
        if let Progress::Partial { verified, count } = &mut self.progress {
            let word = &mut verified[(index / 64) as usize];
            let bit = 1 << (index % 64);
            if *word & bit == 0 {
                *word |= bit;
                *count += 1;
            }
            if *count == total {
                self.progress = Progress::Complete;
            }
        }
        Ok(())
    }
}

/// One peer's copy of one signed manifest at one bitrate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalCopy {
    key: ReleaseKey,
    manifest_hash: Blake3Hash,
    release_at: Timestamp,
    bitrate: u32,
    blobs: Vec<Blob>,
}

impl LocalCopy {
    /// Starts an empty copy of `manifest` at `bitrate`. Every track must
    /// have a rendition at exactly that bitrate.
    pub fn new(manifest: &SignedManifest, bitrate: u32) -> Result<Self, CopyError> {
        let blobs = manifest
            .manifest()
            .tracks
            .iter()
            .map(|track| {
                let rendition = track
                    .renditions
                    .iter()
                    .find(|rendition| rendition.bitrate == bitrate)
                    .ok_or(CopyError::NoSuchRendition)?;
                let words = chunk::chunk_count(rendition.size).div_ceil(64);
                Ok(Blob {
                    root: rendition.blake3_root,
                    size: rendition.size,
                    progress: Progress::Partial {
                        verified: vec![0; words as usize],
                        count: 0,
                    },
                })
            })
            .collect::<Result<_, CopyError>>()?;
        Ok(Self {
            key: manifest.key(),
            manifest_hash: manifest.hash(),
            release_at: manifest.manifest().release_at,
            bitrate,
            blobs,
        })
    }

    /// The release this is a copy of.
    pub fn key(&self) -> ReleaseKey {
        self.key
    }

    /// Hash of the signed manifest this is a copy of.
    pub fn manifest_hash(&self) -> Blake3Hash {
        self.manifest_hash
    }

    /// The bitrate of the renditions held.
    pub fn bitrate(&self) -> u32 {
        self.bitrate
    }

    /// Number of chunks in the blob for `track`.
    pub fn chunk_count(&self, track: usize) -> Option<u64> {
        self.blobs.get(track).map(Blob::chunk_count)
    }

    /// Verifies a chunk against the manifest's root and, only if it is
    /// genuine, records it as verified. A rejected chunk changes nothing.
    pub fn accept_chunk(
        &mut self,
        track: usize,
        index: u64,
        data: &[u8],
        proof: &ChunkProof,
    ) -> Result<(), CopyError> {
        let blob = self.blobs.get_mut(track).ok_or(CopyError::NoSuchTrack)?;
        chunk::verify_chunk(&blob.root, blob.size, index, data, proof)?;
        blob.mark(index)?;
        Ok(())
    }

    /// Records a chunk as verified without checking it here.
    ///
    /// For callers whose transport has already verified the chunk against
    /// the same root (verified streaming in the network layer), and for the
    /// simulator, which models verification without real bytes. Calling this
    /// for a chunk that was not verified breaks the fail-closed guarantee.
    pub fn mark_chunk_verified(&mut self, track: usize, index: u64) -> Result<(), CopyError> {
        let blob = self.blobs.get_mut(track).ok_or(CopyError::NoSuchTrack)?;
        blob.mark(index)?;
        Ok(())
    }

    /// Whether a particular chunk has been verified.
    pub fn is_chunk_verified(&self, track: usize, index: u64) -> bool {
        self.blobs
            .get(track)
            .is_some_and(|blob| blob.is_verified(index))
    }

    /// Whether every chunk of every track has been verified.
    pub fn is_complete(&self) -> bool {
        self.blobs
            .iter()
            .all(|blob| blob.progress == Progress::Complete)
    }

    fn is_current(&self, record: &ReleaseRecord) -> bool {
        record.key() == self.key
            && record
                .current()
                .is_some_and(|current| current.hash() == self.manifest_hash)
    }

    /// The state of this copy.
    ///
    /// A copy whose manifest is not the record's current manifest is
    /// `Expired`; that includes a record for another release or one that has
    /// not seen the manifest at all.
    pub fn state(&self, ctx: &CopyContext<'_>) -> CopyState {
        if ctx.record.key() == self.key && ctx.record.is_revoked() {
            return CopyState::Revoked;
        }
        if !self.is_current(ctx.record) {
            return CopyState::Expired;
        }
        if !self.is_complete() {
            return CopyState::Unverified;
        }
        if ctx.now < self.release_at {
            return CopyState::Verified;
        }
        let servable = ctx
            .last_revocation_check
            .is_some_and(|checked| ctx.now.saturating_since(checked) <= ctx.revocation_grace_secs);
        CopyState::Playable { servable }
    }

    /// Whether one chunk may be played right now, even though the copy as a
    /// whole may still be downloading. This is what lets playback start as
    /// soon as the first chunks are verified: the chunk must be verified,
    /// the manifest current, the release date passed, and the release not
    /// revoked.
    pub fn may_play_chunk(&self, track: usize, index: u64, ctx: &CopyContext<'_>) -> bool {
        !ctx.record.is_revoked()
            && self.is_current(ctx.record)
            && ctx.now >= self.release_at
            && self.is_chunk_verified(track, index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::{blob_root, prove_chunk, CHUNK_SIZE};
    use crate::keys::SecretKey;
    use crate::revocation::Revocation;
    use crate::testutil::{sample_manifest, secret, SAMPLE_RELEASE_AT};
    use proptest::prelude::*;

    const BEFORE: Timestamp = Timestamp(SAMPLE_RELEASE_AT.0 - 1);
    const AFTER: Timestamp = SAMPLE_RELEASE_AT;
    const GRACE: u64 = DEFAULT_REVOCATION_GRACE_SECS;

    fn signed(key: &SecretKey, version: u64) -> SignedManifest {
        sample_manifest(key, version).sign(key).unwrap()
    }

    fn record_with(manifest: &SignedManifest) -> ReleaseRecord {
        let mut record = ReleaseRecord::new(manifest.key());
        record.apply_manifest(manifest.clone()).unwrap();
        record
    }

    fn revoke(record: &mut ReleaseRecord, key: &SecretKey) {
        let revocation = Revocation {
            artist_pubkey: key.public(),
            release_id: record.key().release_id,
            revoked_at: Timestamp(0),
        }
        .sign(key)
        .unwrap();
        record.apply_revocation(revocation).unwrap();
    }

    fn ctx(record: &ReleaseRecord, now: Timestamp, checked: Option<Timestamp>) -> CopyContext<'_> {
        CopyContext {
            record,
            now,
            last_revocation_check: checked,
            revocation_grace_secs: GRACE,
        }
    }

    fn fill(copy: &mut LocalCopy) {
        for track in 0..copy.blobs.len() {
            for index in 0..copy.chunk_count(track).unwrap() {
                copy.mark_chunk_verified(track, index).unwrap();
            }
        }
    }

    #[test]
    fn happy_path() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        assert_eq!(copy.chunk_count(0), Some(3));
        assert_eq!(copy.chunk_count(1), Some(2));
        assert_eq!(copy.chunk_count(2), None);

        assert_eq!(
            copy.state(&ctx(&record, AFTER, Some(AFTER))),
            CopyState::Unverified
        );

        // All but one chunk: still unverified, even after the release date.
        for (track, index) in [(0, 0), (0, 1), (0, 2), (1, 0)] {
            copy.mark_chunk_verified(track, index).unwrap();
        }
        assert!(!copy.is_complete());
        assert_eq!(
            copy.state(&ctx(&record, AFTER, Some(AFTER))),
            CopyState::Unverified
        );

        copy.mark_chunk_verified(1, 1).unwrap();
        assert!(copy.is_complete());
        assert_eq!(
            copy.state(&ctx(&record, BEFORE, Some(BEFORE))),
            CopyState::Verified
        );
        assert_eq!(
            copy.state(&ctx(&record, AFTER, Some(AFTER))),
            CopyState::Playable { servable: true }
        );
    }

    #[test]
    fn never_playable_before_release_date() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 128_000).unwrap();
        fill(&mut copy);
        let state = copy.state(&ctx(&record, BEFORE, Some(BEFORE)));
        assert_eq!(state, CopyState::Verified);
        assert!(!state.is_playable() && !state.is_servable());
        assert!(!copy.may_play_chunk(0, 0, &ctx(&record, BEFORE, Some(BEFORE))));
    }

    #[test]
    fn offline_past_grace_stays_playable_but_is_not_served() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        fill(&mut copy);

        let checked = AFTER;
        let at = |offset: u64| Timestamp(checked.0 + offset);
        assert_eq!(
            copy.state(&ctx(&record, at(GRACE), Some(checked))),
            CopyState::Playable { servable: true }
        );
        let stale = copy.state(&ctx(&record, at(GRACE + 1), Some(checked)));
        assert_eq!(stale, CopyState::Playable { servable: false });
        assert!(stale.is_playable() && !stale.is_servable());

        // Never checked at all: playable, not served.
        assert_eq!(
            copy.state(&ctx(&record, AFTER, None)),
            CopyState::Playable { servable: false }
        );
        // Back online: served again.
        assert_eq!(
            copy.state(&ctx(&record, at(GRACE + 2), Some(at(GRACE + 2)))),
            CopyState::Playable { servable: true }
        );
        // A check stamped in the future (clock moved back) counts as fresh.
        assert_eq!(
            copy.state(&ctx(&record, AFTER, Some(at(10)))),
            CopyState::Playable { servable: true }
        );
    }

    #[test]
    fn revocation_drops_playback_and_serving() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let mut record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        fill(&mut copy);
        assert!(copy.may_play_chunk(0, 0, &ctx(&record, AFTER, Some(AFTER))));

        revoke(&mut record, &key);
        let state = copy.state(&ctx(&record, AFTER, Some(AFTER)));
        assert_eq!(state, CopyState::Revoked);
        assert!(!state.is_playable() && !state.is_servable());
        assert!(!copy.may_play_chunk(0, 0, &ctx(&record, AFTER, Some(AFTER))));
    }

    #[test]
    fn new_version_expires_the_copy() {
        let key = secret(1);
        let v1 = signed(&key, 1);
        let mut record = record_with(&v1);
        let mut copy = LocalCopy::new(&v1, 64_000).unwrap();
        fill(&mut copy);

        record.apply_manifest(signed(&key, 2)).unwrap();
        assert_eq!(
            copy.state(&ctx(&record, AFTER, Some(AFTER))),
            CopyState::Expired
        );
        assert!(!copy.may_play_chunk(0, 0, &ctx(&record, AFTER, Some(AFTER))));

        // An older manifest arriving later does not bring it back.
        record.apply_manifest(v1).unwrap();
        assert_eq!(
            copy.state(&ctx(&record, AFTER, Some(AFTER))),
            CopyState::Expired
        );
    }

    #[test]
    fn copy_without_a_matching_record_is_not_playable() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        fill(&mut copy);

        let empty = ReleaseRecord::new(manifest.key());
        assert_eq!(
            copy.state(&ctx(&empty, AFTER, Some(AFTER))),
            CopyState::Expired
        );

        // A record for a different artist's release, even a revoked one,
        // says nothing about this copy except that it cannot vouch for it.
        let other_key = secret(2);
        let mut other = record_with(&signed(&other_key, 1));
        assert_eq!(
            copy.state(&ctx(&other, AFTER, Some(AFTER))),
            CopyState::Expired
        );
        revoke(&mut other, &other_key);
        assert_eq!(
            copy.state(&ctx(&other, AFTER, Some(AFTER))),
            CopyState::Expired
        );
    }

    #[test]
    fn streaming_plays_only_verified_chunks() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        copy.mark_chunk_verified(0, 0).unwrap();

        let now = ctx(&record, AFTER, None);
        assert_eq!(copy.state(&now), CopyState::Unverified);
        assert!(copy.may_play_chunk(0, 0, &now));
        assert!(!copy.may_play_chunk(0, 1, &now));
        assert!(!copy.may_play_chunk(1, 0, &now));
        assert!(!copy.may_play_chunk(0, 99, &now));
        assert!(!copy.may_play_chunk(9, 0, &now));
    }

    #[test]
    fn bad_indices_and_bitrates() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        assert_eq!(
            LocalCopy::new(&manifest, 96_000),
            Err(CopyError::NoSuchRendition)
        );
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        assert_eq!(copy.mark_chunk_verified(2, 0), Err(CopyError::NoSuchTrack));
        assert_eq!(
            copy.mark_chunk_verified(0, 3),
            Err(CopyError::Chunk(ChunkError::OutOfRange))
        );
        // Marking twice does not double count.
        copy.mark_chunk_verified(1, 0).unwrap();
        copy.mark_chunk_verified(1, 0).unwrap();
        assert!(!copy.is_complete());
    }

    /// A manifest whose renditions are real blobs, so chunks can be proven.
    fn real_release(key: &SecretKey) -> (SignedManifest, Vec<Vec<u8>>) {
        let mut manifest = sample_manifest(key, 1);
        let mut blobs = Vec::new();
        for (n, track) in manifest.tracks.iter_mut().enumerate() {
            let size = (n + 2) * CHUNK_SIZE as usize + 500;
            let mut data = vec![0u8; size];
            blake3::Hasher::new()
                .update(&[n as u8])
                .finalize_xof()
                .fill(&mut data);
            track.renditions.truncate(1);
            track.renditions[0].blake3_root = blob_root(&data);
            track.renditions[0].size = size as u64;
            blobs.push(data);
        }
        (manifest.sign(key).unwrap(), blobs)
    }

    fn chunk_of(data: &[u8], index: u64) -> &[u8] {
        let start = (index * CHUNK_SIZE) as usize;
        &data[start..data.len().min(start + CHUNK_SIZE as usize)]
    }

    #[test]
    fn tampered_chunk_is_rejected_and_blocks_playback() {
        let key = secret(1);
        let (manifest, blobs) = real_release(&key);
        let record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        let now = ctx(&record, AFTER, Some(AFTER));

        // Deliver everything, but one chunk has a single flipped bit.
        let (bad_track, bad_index) = (1, 2);
        for (track, data) in blobs.iter().enumerate() {
            for index in 0..copy.chunk_count(track).unwrap() {
                let proof = prove_chunk(data, index).unwrap();
                let mut chunk = chunk_of(data, index).to_vec();
                if (track, index) == (bad_track, bad_index) {
                    chunk[7] ^= 0x10;
                    assert_eq!(
                        copy.accept_chunk(track, index, &chunk, &proof),
                        Err(CopyError::Chunk(ChunkError::HashMismatch))
                    );
                } else {
                    assert_eq!(copy.accept_chunk(track, index, &chunk, &proof), Ok(()));
                }
            }
        }

        // The copy is not playable or servable, and that chunk never plays.
        assert!(!copy.is_chunk_verified(bad_track, bad_index));
        assert_eq!(copy.state(&now), CopyState::Unverified);
        assert!(!copy.may_play_chunk(bad_track, bad_index, &now));
        assert!(copy.may_play_chunk(bad_track, 0, &now));

        // A chunk from the wrong track is rejected too.
        let proof = prove_chunk(&blobs[0], 2).unwrap();
        assert!(copy
            .accept_chunk(bad_track, bad_index, chunk_of(&blobs[0], 2), &proof)
            .is_err());

        // The genuine chunk completes the copy.
        let proof = prove_chunk(&blobs[bad_track], bad_index).unwrap();
        copy.accept_chunk(
            bad_track,
            bad_index,
            chunk_of(&blobs[bad_track], bad_index),
            &proof,
        )
        .unwrap();
        assert_eq!(copy.state(&now), CopyState::Playable { servable: true });
    }

    #[test]
    fn transition_table() {
        use CopyState::*;
        let on = Playable { servable: true };
        let off = Playable { servable: false };
        let all = [Unverified, Verified, on, off, Expired, Revoked];
        let allowed = [
            (Unverified, Verified),
            (Unverified, on),
            (Unverified, off),
            (Unverified, Expired),
            (Unverified, Revoked),
            (Verified, on),
            (Verified, off),
            (Verified, Expired),
            (Verified, Revoked),
            (on, off),
            (on, Expired),
            (on, Revoked),
            (off, on),
            (off, Expired),
            (off, Revoked),
            (Expired, Revoked),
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
        Chunk(usize, u64),
        Advance(u64),
        RevocationCheck,
        NewVersion,
        Revoke,
    }

    proptest! {
        /// Under any interleaving of chunks arriving, time passing, the peer
        /// going on and offline, new versions and revocations, the copy only
        /// moves along allowed edges and the fail-closed rules always hold.
        #[test]
        fn fail_closed_invariants_hold(
            events in proptest::collection::vec(
                prop_oneof![
                    10 => (0usize..2, 0u64..3).prop_map(|(t, i)| Event::Chunk(t, i)),
                    6 => (0u64..GRACE).prop_map(Event::Advance),
                    3 => Just(Event::RevocationCheck),
                    1 => Just(Event::NewVersion),
                    1 => Just(Event::Revoke),
                ],
                0..40,
            )
        ) {
            let key = secret(1);
            let v1 = signed(&key, 1);
            let mut record = record_with(&v1);
            let mut copy = LocalCopy::new(&v1, 64_000).unwrap();
            let mut now = Timestamp(SAMPLE_RELEASE_AT.0 - GRACE);
            let mut checked = None;
            let mut previous = copy.state(&ctx(&record, now, checked));

            for event in events {
                match event {
                    Event::Chunk(track, index) => { let _ = copy.mark_chunk_verified(track, index); }
                    Event::Advance(seconds) => now = Timestamp(now.0 + seconds),
                    Event::RevocationCheck => checked = Some(now),
                    Event::NewVersion => {
                        let next = record.current().unwrap().version() + 1;
                        // Refused once the release is revoked.
                        let _ = record.apply_manifest(signed(&key, next));
                    }
                    Event::Revoke => revoke(&mut record, &key),
                }
                let state = copy.state(&ctx(&record, now, checked));
                prop_assert!(previous.can_become(state), "{:?} -> {:?}", previous, state);
                previous = state;

                if state.is_playable() {
                    prop_assert!(copy.is_complete());
                    prop_assert!(now >= SAMPLE_RELEASE_AT);
                    prop_assert!(!record.is_revoked());
                    prop_assert_eq!(record.current().unwrap().hash(), v1.hash());
                }
                if state.is_servable() {
                    prop_assert!(state.is_playable());
                    prop_assert!(now.saturating_since(checked.unwrap()) <= GRACE);
                }
                if record.is_revoked() {
                    prop_assert_eq!(state, CopyState::Revoked);
                }
                for track in 0..2 {
                    for index in 0..3 {
                        if copy.may_play_chunk(track, index, &ctx(&record, now, checked)) {
                            prop_assert!(copy.is_chunk_verified(track, index));
                            prop_assert!(now >= SAMPLE_RELEASE_AT);
                            prop_assert!(!record.is_revoked());
                        }
                    }
                }
            }
        }
    }
}
