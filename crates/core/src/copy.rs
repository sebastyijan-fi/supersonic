//! The state machine of a peer's local copy of a release.
//!
//! ```text
//! unverified -> verified -> playable -> expired | revoked
//! ```
//!
//! A [`LocalCopy`] is one peer's copy of one signed manifest at one bitrate:
//! one audio blob per track, plus the artwork. It records which audio chunks
//! have been verified and whether the artwork has. Its
//! [`CopyState`] is never stored: it is derived from the copy, the peer's
//! [`ReleaseRecord`] for the release and a `now` supplied by the caller.
//!
//! Fail-closed, in two separate questions:
//!
//! - **Playing.** A copy is playable only while its manifest is the live
//!   one, every chunk is verified and the release is not revoked. While a
//!   copy is still downloading, individual verified chunks may be played
//!   under the same conditions ([`LocalCopy::may_play_chunk`]).
//! - **Serving.** The unit of serving is the verified chunk
//!   ([`LocalCopy::may_serve_chunk`]). A peer may serve any verified chunk,
//!   of a complete or incomplete copy, as long as the manifest is on air
//!   (release date passed, not superseded), the release is not revoked, and
//!   the peer has checked for revocations within the grace period
//!   (ADR 0006). Nothing is served before the release date.

use crate::chunk::{self, ChunkError};
use crate::manifest::{Artwork, SignedManifest};
use crate::release::{Rank, ReleaseRecord};
use crate::types::{Blake3Hash, ReleaseKey, Timestamp};

/// Default revocation grace period: 24 hours. See ADR 0006.
pub const DEFAULT_REVOCATION_GRACE_SECS: u64 = 24 * 60 * 60;

/// The state of a local copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CopyState {
    /// Not every chunk has been verified yet.
    Unverified,
    /// Every chunk is verified, but the manifest's release date has not
    /// passed. Held, not played.
    Verified,
    /// Complete, and its manifest is the one on air. May be played.
    Playable,
    /// The copy's manifest has been replaced by a higher-ranking one that is
    /// now on air, or the peer's record does not hold the manifest at all.
    Expired,
    /// The release was revoked. The copy must be dropped.
    Revoked,
}

impl CopyState {
    /// Whether the copy may be played.
    pub fn is_playable(self) -> bool {
        self == CopyState::Playable
    }

    /// Whether the state machine allows moving from `self` to `next`.
    /// Staying in the same state is always allowed.
    pub fn can_become(self, next: CopyState) -> bool {
        use CopyState::*;
        self == next
            || matches!(
                (self, next),
                (Unverified, Verified | Playable)
                    | (Verified, Playable)
                    | (Unverified | Verified | Playable, Expired)
                    | (Unverified | Verified | Playable | Expired, Revoked)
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
    /// How long after `last_revocation_check` chunks may still be served.
    pub revocation_grace_secs: u64,
}

impl CopyContext<'_> {
    /// Whether the last revocation check is recent enough to serve. A peer
    /// that has never checked does not serve. Neither does a peer whose
    /// check is stamped later than `now`: its clock went backwards, so the
    /// age of the check is unknown, and unknown is stale.
    pub fn revocation_check_is_fresh(&self) -> bool {
        self.last_revocation_check
            .and_then(|checked| self.now.checked_since(checked))
            .is_some_and(|age| age <= self.revocation_grace_secs)
    }
}

/// Why a copy could not be created or a chunk not recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CopyError {
    /// Some track has no rendition at the requested bitrate.
    #[error("not every track has a rendition at that bitrate")]
    NoSuchRendition,
    /// A blob too large to track on this platform. Cannot happen for a
    /// validated manifest (sizes are capped), but is checked, not assumed.
    #[error("blob too large for this platform")]
    TooLarge,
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

/// The bitmap word holding the bit for chunk `index`, if it exists.
fn word_of(index: u64) -> Option<usize> {
    usize::try_from(index / 64).ok()
}

impl Blob {
    fn new(root: Blake3Hash, size: u64) -> Result<Self, CopyError> {
        let words = usize::try_from(chunk::chunk_count(size).div_ceil(64))
            .map_err(|_| CopyError::TooLarge)?;
        Ok(Blob {
            root,
            size,
            progress: Progress::Partial {
                verified: vec![0; words],
                count: 0,
            },
        })
    }

    fn chunk_count(&self) -> u64 {
        chunk::chunk_count(self.size)
    }

    fn is_verified(&self, index: u64) -> bool {
        match &self.progress {
            Progress::Complete => index < self.chunk_count(),
            Progress::Partial { verified, .. } => {
                index < self.chunk_count()
                    && word_of(index)
                        .and_then(|word| verified.get(word))
                        .is_some_and(|word| word & (1 << (index % 64)) != 0)
            }
        }
    }

    fn mark(&mut self, index: u64) -> Result<(), ChunkError> {
        let total = self.chunk_count();
        if index >= total {
            return Err(ChunkError::OutOfRange);
        }
        if let Progress::Partial { verified, count } = &mut self.progress {
            let word = word_of(index)
                .and_then(|word| verified.get_mut(word))
                .ok_or(ChunkError::OutOfRange)?;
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
    version: u64,
    manifest_hash: Blake3Hash,
    release_at: Timestamp,
    bitrate: u32,
    blobs: Vec<Blob>,
    artwork: Artwork,
    artwork_verified: bool,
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
                Blob::new(rendition.blake3_root, rendition.size)
            })
            .collect::<Result<_, CopyError>>()?;
        Ok(Self {
            key: manifest.key(),
            version: manifest.version(),
            manifest_hash: manifest.hash(),
            release_at: manifest.manifest().release_at,
            bitrate,
            blobs,
            artwork: manifest.manifest().artwork,
            artwork_verified: false,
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

    /// Verifies an encoded chunk (see [`chunk::encode_chunk`]) against the
    /// manifest's root and, only if it is genuine, records it as verified
    /// and returns its bytes. A rejected chunk changes nothing.
    pub fn accept_chunk(
        &mut self,
        track: usize,
        index: u64,
        encoded: &[u8],
    ) -> Result<Vec<u8>, CopyError> {
        let blob = self.blobs.get_mut(track).ok_or(CopyError::NoSuchTrack)?;
        let data = chunk::verify_chunk(&blob.root, blob.size, index, encoded)?;
        blob.mark(index)?;
        Ok(data)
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

    /// The BLAKE3 root of the release artwork, which is part of the copy.
    pub fn artwork(&self) -> Blake3Hash {
        self.artwork.blake3_root
    }

    /// The size of the artwork in bytes, as the manifest states it.
    pub fn artwork_size(&self) -> u64 {
        self.artwork.size
    }

    /// Records that the artwork has been fetched and verified against
    /// [`artwork`](Self::artwork). Same trust requirement as
    /// [`mark_chunk_verified`](Self::mark_chunk_verified), and the verified
    /// size must equal [`artwork_size`](Self::artwork_size). Artwork is
    /// small and never streamed, so it is tracked as a whole.
    pub fn mark_artwork_verified(&mut self) {
        self.artwork_verified = true;
    }

    /// Whether the artwork has been verified.
    pub fn is_artwork_verified(&self) -> bool {
        self.artwork_verified
    }

    /// Whether every chunk of one track has been verified.
    pub fn is_track_complete(&self, track: usize) -> bool {
        self.blobs
            .get(track)
            .is_some_and(|blob| blob.progress == Progress::Complete)
    }

    /// How many chunks of one track have been verified.
    pub fn verified_chunks(&self, track: usize) -> u64 {
        match self.blobs.get(track).map(|blob| (&blob.progress, blob)) {
            Some((Progress::Complete, blob)) => blob.chunk_count(),
            Some((Progress::Partial { count, .. }, _)) => *count,
            None => 0,
        }
    }

    /// Whether the copy is complete: every chunk of every track and the
    /// artwork have been verified.
    pub fn is_complete(&self) -> bool {
        self.artwork_verified
            && self
                .blobs
                .iter()
                .all(|blob| blob.progress == Progress::Complete)
    }

    /// Carries verified progress over from another copy of the same
    /// release, typically the copy of the previous version when upgrading.
    /// Every blob that is byte-identical in both (same root and size) keeps
    /// the chunks already verified, so unchanged tracks are not fetched
    /// again. Unchanged artwork carries over too. Returns the number of audio
    /// blobs that carried anything over.
    ///
    /// Sound because a chunk verified against a root is verified for every
    /// manifest that names that root.
    pub fn carry_over_from(&mut self, other: &LocalCopy) -> usize {
        let mut carried = 0;
        if other.artwork_verified && other.artwork == self.artwork {
            self.artwork_verified = true;
        }
        for blob in &mut self.blobs {
            let Some(source) = other
                .blobs
                .iter()
                .find(|source| source.root == blob.root && source.size == blob.size)
            else {
                continue;
            };
            let before = blob.progress.clone();
            for index in 0..source.chunk_count() {
                if source.is_verified(index) {
                    blob.mark(index).expect("same size, so same chunk count");
                }
            }
            if blob.progress != before {
                carried += 1;
            }
        }
        carried
    }

    /// Whether the record vouches for this copy's manifest at `now`: it
    /// holds the manifest and no higher-ranking manifest is on air.
    fn is_backed(&self, record: &ReleaseRecord, now: Timestamp) -> bool {
        record.key() == self.key
            && record.holds(&self.manifest_hash)
            && !record.is_superseded(Rank::new(self.version, self.manifest_hash), now)
    }

    /// The state of this copy.
    pub fn state(&self, ctx: &CopyContext<'_>) -> CopyState {
        if ctx.record.key() == self.key && ctx.record.is_revoked() {
            CopyState::Revoked
        } else if !self.is_backed(ctx.record, ctx.now) {
            CopyState::Expired
        } else if !self.is_complete() {
            CopyState::Unverified
        } else if ctx.now < self.release_at {
            CopyState::Verified
        } else {
            CopyState::Playable
        }
    }

    /// Whether one chunk may be played right now, even though the copy as a
    /// whole may still be downloading. This is what lets playback start as
    /// soon as the first chunks are verified: the chunk must be verified,
    /// the manifest on air (release date passed, not superseded), and the
    /// release not revoked.
    pub fn may_play_chunk(&self, track: usize, index: u64, ctx: &CopyContext<'_>) -> bool {
        !ctx.record.is_revoked()
            && self.is_backed(ctx.record, ctx.now)
            && ctx.now >= self.release_at
            && self.is_chunk_verified(track, index)
    }

    /// Whether one chunk may be served to another peer right now. The copy
    /// need not be complete. The chunk must be verified, the manifest on air
    /// (release date passed, not superseded), the release not revoked, and
    /// the revocation check fresh.
    ///
    /// No audio is served before the release date, by anyone, the artist's
    /// origin included: unencrypted audio on other people's devices ahead of
    /// release is a leak. Only the manifest may spread early.
    pub fn may_serve_chunk(&self, track: usize, index: u64, ctx: &CopyContext<'_>) -> bool {
        self.serving_allowed(ctx) && self.is_chunk_verified(track, index)
    }

    /// The part of [`may_serve_chunk`](Self::may_serve_chunk) that does not
    /// depend on the chunk: whether this copy's verified chunks may be
    /// served at all right now. For a transport that itself guarantees it
    /// only ever sends verified chunks.
    pub fn serving_allowed(&self, ctx: &CopyContext<'_>) -> bool {
        !ctx.record.is_revoked()
            && self.is_backed(ctx.record, ctx.now)
            && ctx.now >= self.release_at
            && ctx.revocation_check_is_fresh()
    }

    /// The BLAKE3 root and size of the blob held for each track, in track
    /// order.
    pub fn blobs(&self) -> impl Iterator<Item = (Blake3Hash, u64)> + '_ {
        self.blobs.iter().map(|blob| (blob.root, blob.size))
    }

    /// Records as verified every chunk of `track` that lies entirely within
    /// the given verified byte range of its blob. Same trust requirement as
    /// [`mark_chunk_verified`](Self::mark_chunk_verified).
    pub fn mark_range_verified(
        &mut self,
        track: usize,
        bytes: std::ops::Range<u64>,
    ) -> Result<(), CopyError> {
        let blob = self.blobs.get_mut(track).ok_or(CopyError::NoSuchTrack)?;
        let end = bytes.end.min(blob.size);
        let first = bytes.start.div_ceil(chunk::CHUNK_SIZE);
        // A chunk counts if it ends within the range; the last chunk of the
        // blob may be short.
        let last = if end == blob.size {
            blob.chunk_count()
        } else {
            end / chunk::CHUNK_SIZE
        };
        for index in first..last {
            blob.mark(index)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::{blob_root, encode_chunk, CHUNK_SIZE};
    use crate::keys::SecretKey;
    use crate::revocation::Revocation;
    use crate::testutil::{sample_manifest, secret, signed_sample, SAMPLE_RELEASE_AT};
    use proptest::prelude::*;

    const T: u64 = SAMPLE_RELEASE_AT.0;
    const BEFORE: Timestamp = Timestamp(T - 1);
    const AFTER: Timestamp = SAMPLE_RELEASE_AT;
    const GRACE: u64 = DEFAULT_REVOCATION_GRACE_SECS;

    fn signed(key: &SecretKey, version: u64) -> SignedManifest {
        signed_sample(key, version, SAMPLE_RELEASE_AT)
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
        copy.mark_artwork_verified();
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
        // Every audio chunk is in, but the artwork is part of the copy too.
        assert!(!copy.is_complete());
        assert_eq!(
            copy.state(&ctx(&record, AFTER, Some(AFTER))),
            CopyState::Unverified
        );
        assert_eq!(copy.artwork(), manifest.manifest().artwork.blake3_root);
        assert_eq!(copy.artwork_size(), manifest.manifest().artwork.size);
        copy.mark_artwork_verified();
        assert!(copy.is_artwork_verified());
        assert!(copy.is_complete());
        assert_eq!(
            copy.state(&ctx(&record, BEFORE, Some(BEFORE))),
            CopyState::Verified
        );
        assert_eq!(
            copy.state(&ctx(&record, AFTER, Some(AFTER))),
            CopyState::Playable
        );
    }

    #[test]
    fn nothing_is_played_or_served_before_the_release_date() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 128_000).unwrap();
        fill(&mut copy);

        // One second before the date, with a fresh revocation check: the
        // copy is complete and verified, yet no chunk is played or served.
        let now = ctx(&record, BEFORE, Some(BEFORE));
        assert_eq!(copy.state(&now), CopyState::Verified);
        assert!(!copy.state(&now).is_playable());
        for track in 0..2 {
            for index in 0..copy.chunk_count(track).unwrap() {
                assert!(!copy.may_play_chunk(track, index, &now));
                assert!(!copy.may_serve_chunk(track, index, &now));
            }
        }

        // At the date, both open up.
        let now = ctx(&record, AFTER, Some(AFTER));
        assert!(copy.may_play_chunk(0, 0, &now));
        assert!(copy.may_serve_chunk(0, 0, &now));
    }

    #[test]
    fn verified_chunks_of_an_incomplete_copy_are_served() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        copy.mark_chunk_verified(0, 1).unwrap();

        let now = ctx(&record, AFTER, Some(AFTER));
        assert_eq!(copy.state(&now), CopyState::Unverified);
        assert!(copy.may_serve_chunk(0, 1, &now));
        assert!(copy.may_play_chunk(0, 1, &now));
        // Unverified, out-of-range and unknown-track chunks are not.
        for (track, index) in [(0, 0), (1, 0), (0, 99), (9, 0)] {
            assert!(!copy.may_serve_chunk(track, index, &now));
            assert!(!copy.may_play_chunk(track, index, &now));
        }
    }

    #[test]
    fn offline_past_grace_stays_playable_but_is_not_served() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        fill(&mut copy);

        let checked = AFTER;
        let at = |offset: u64| Timestamp(T + offset);
        let fresh = ctx(&record, at(GRACE), Some(checked));
        assert_eq!(copy.state(&fresh), CopyState::Playable);
        assert!(copy.may_serve_chunk(0, 0, &fresh));

        let stale = ctx(&record, at(GRACE + 1), Some(checked));
        assert_eq!(copy.state(&stale), CopyState::Playable);
        assert!(copy.may_play_chunk(0, 0, &stale));
        assert!(!copy.may_serve_chunk(0, 0, &stale));

        // Never checked at all: playable, not served.
        let never = ctx(&record, AFTER, None);
        assert_eq!(copy.state(&never), CopyState::Playable);
        assert!(!copy.may_serve_chunk(0, 0, &never));

        // Back online: served again.
        assert!(copy.may_serve_chunk(0, 0, &ctx(&record, at(GRACE + 2), Some(at(GRACE + 2)))));
        // A check stamped in the future means the clock went back. Nothing
        // can be said about how old the check is, so it is stale.
        let clock_went_back = ctx(&record, AFTER, Some(at(10)));
        assert!(!clock_went_back.revocation_check_is_fresh());
        assert!(!copy.may_serve_chunk(0, 0, &clock_went_back));
        assert!(copy.may_play_chunk(0, 0, &clock_went_back));
    }

    #[test]
    fn revocation_drops_playback_and_serving() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let mut record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        fill(&mut copy);
        assert!(copy.may_play_chunk(0, 0, &ctx(&record, AFTER, Some(AFTER))));
        assert!(copy.may_serve_chunk(0, 0, &ctx(&record, AFTER, Some(AFTER))));

        revoke(&mut record, &key);
        let now = ctx(&record, AFTER, Some(AFTER));
        assert_eq!(copy.state(&now), CopyState::Revoked);
        assert!(!copy.state(&now).is_playable());
        assert!(!copy.may_play_chunk(0, 0, &now));
        assert!(!copy.may_serve_chunk(0, 0, &now));
    }

    #[test]
    fn new_version_expires_the_copy_once_it_is_on_air() {
        let key = secret(1);
        let v1 = signed_sample(&key, 1, Timestamp(T));
        let v2 = signed_sample(&key, 2, Timestamp(T + 100));
        let mut record = record_with(&v1);
        let mut old = LocalCopy::new(&v1, 64_000).unwrap();
        fill(&mut old);
        let mut new = LocalCopy::new(&v2, 64_000).unwrap();
        fill(&mut new);

        record.apply_manifest(v2).unwrap();

        // Before v2's date: v1 keeps playing and being served. v2 is held
        // but neither played nor served.
        let during = ctx(&record, Timestamp(T + 99), Some(Timestamp(T + 99)));
        assert_eq!(old.state(&during), CopyState::Playable);
        assert_eq!(new.state(&during), CopyState::Verified);
        assert!(old.may_serve_chunk(0, 0, &during));
        assert!(!new.may_serve_chunk(0, 0, &during));
        assert!(!new.may_play_chunk(0, 0, &during));

        // From v2's date: v1 is expired, v2 plays.
        let after = ctx(&record, Timestamp(T + 100), Some(Timestamp(T + 100)));
        assert_eq!(old.state(&after), CopyState::Expired);
        assert!(!old.may_play_chunk(0, 0, &after));
        assert!(!old.may_serve_chunk(0, 0, &after));
        assert_eq!(new.state(&after), CopyState::Playable);

        // The old manifest arriving again later does not bring it back.
        let at = Timestamp(T + 100);
        record.apply_manifest(v1).unwrap();
        assert_eq!(old.state(&ctx(&record, at, Some(at))), CopyState::Expired);
        // Nor does pruning change anything.
        record.prune(at);
        assert_eq!(old.state(&ctx(&record, at, Some(at))), CopyState::Expired);
        assert_eq!(new.state(&ctx(&record, at, Some(at))), CopyState::Playable);
    }

    #[test]
    fn upgrade_carries_over_unchanged_tracks() {
        let key = secret(1);
        let v1 = signed(&key, 1);
        // v2 replaces track 2's audio and leaves track 1 untouched.
        let mut next = sample_manifest(&key, 2);
        next.tracks[1].renditions[0].blake3_root = Blake3Hash::from_bytes([0x77; 32]);
        let v2 = next.sign(&key).unwrap();

        let mut old = LocalCopy::new(&v1, 64_000).unwrap();
        fill(&mut old);
        let mut new = LocalCopy::new(&v2, 64_000).unwrap();
        assert_eq!(new.carry_over_from(&old), 1);

        // Track 1 is complete without refetching; track 2 starts empty.
        for index in 0..3 {
            assert!(new.is_chunk_verified(0, index));
        }
        assert!(!new.is_chunk_verified(1, 0));
        assert!(!new.is_complete());
        // The artwork did not change, so it carried over as well.
        assert!(new.is_artwork_verified());
        new.mark_chunk_verified(1, 0).unwrap();
        new.mark_chunk_verified(1, 1).unwrap();
        assert!(new.is_complete());

        // Partial progress carries over as partial progress.
        let mut partial = LocalCopy::new(&v1, 64_000).unwrap();
        partial.mark_chunk_verified(0, 2).unwrap();
        let mut target = LocalCopy::new(&v2, 64_000).unwrap();
        assert_eq!(target.carry_over_from(&partial), 1);
        assert!(target.is_chunk_verified(0, 2));
        assert!(!target.is_chunk_verified(0, 0));

        // Nothing in common: nothing carried.
        let mut other_bitrate = LocalCopy::new(&v2, 128_000).unwrap();
        assert_eq!(other_bitrate.carry_over_from(&old), 0);
        assert!(!other_bitrate.is_chunk_verified(0, 0));
    }

    #[test]
    fn copy_without_a_matching_record_is_not_playable_or_served() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        fill(&mut copy);

        let empty = ReleaseRecord::new(manifest.key());
        let now = ctx(&empty, AFTER, Some(AFTER));
        assert_eq!(copy.state(&now), CopyState::Expired);
        assert!(!copy.may_play_chunk(0, 0, &now));
        assert!(!copy.may_serve_chunk(0, 0, &now));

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
        assert!(!copy.may_serve_chunk(0, 0, &ctx(&other, AFTER, Some(AFTER))));
    }

    #[test]
    fn marking_byte_ranges_only_counts_whole_chunks() {
        let key = secret(1);
        let manifest = signed(&key, 1);
        // Track 0 is 40 000 bytes: chunks of 16 384, 16 384 and 7 232.
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        copy.mark_range_verified(0, 1..CHUNK_SIZE * 2 - 1).unwrap();
        assert!((0..3).all(|i| !copy.is_chunk_verified(0, i)));
        copy.mark_range_verified(0, CHUNK_SIZE..CHUNK_SIZE * 2)
            .unwrap();
        assert!(copy.is_chunk_verified(0, 1));
        assert!(!copy.is_chunk_verified(0, 0) && !copy.is_chunk_verified(0, 2));
        // The short last chunk counts once the range reaches the end.
        copy.mark_range_verified(0, CHUNK_SIZE * 2..39_999).unwrap();
        assert!(!copy.is_chunk_verified(0, 2));
        copy.mark_range_verified(0, CHUNK_SIZE * 2..u64::MAX)
            .unwrap();
        assert!(copy.is_chunk_verified(0, 2));
        copy.mark_range_verified(0, 0..40_000).unwrap();
        copy.mark_range_verified(1, 0..20_000).unwrap();
        copy.mark_artwork_verified();
        assert!(copy.is_complete());
        assert_eq!(
            copy.mark_range_verified(5, 0..1),
            Err(CopyError::NoSuchTrack)
        );
        assert_eq!(
            copy.blobs().map(|(_, size)| size).collect::<Vec<_>>(),
            [40_000, 20_000]
        );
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
    fn tampered_chunk_is_rejected_and_blocks_playback_and_serving() {
        let key = secret(1);
        let (manifest, blobs) = real_release(&key);
        let record = record_with(&manifest);
        let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
        copy.mark_artwork_verified();
        let now = ctx(&record, AFTER, Some(AFTER));

        // Deliver everything, but one chunk has a single flipped bit.
        let (bad_track, bad_index) = (1, 2);
        for (track, data) in blobs.iter().enumerate() {
            for index in 0..copy.chunk_count(track).unwrap() {
                let mut encoded = encode_chunk(data, index).unwrap();
                if (track, index) == (bad_track, bad_index) {
                    let last = encoded.len() - 1;
                    encoded[last] ^= 0x10;
                    assert_eq!(
                        copy.accept_chunk(track, index, &encoded),
                        Err(CopyError::Chunk(ChunkError::HashMismatch))
                    );
                } else {
                    assert_eq!(
                        copy.accept_chunk(track, index, &encoded).as_deref(),
                        Ok(chunk_of(data, index))
                    );
                }
            }
        }

        // The copy is not playable, and that chunk is never played or served.
        assert!(!copy.is_chunk_verified(bad_track, bad_index));
        assert_eq!(copy.state(&now), CopyState::Unverified);
        assert!(!copy.may_play_chunk(bad_track, bad_index, &now));
        assert!(!copy.may_serve_chunk(bad_track, bad_index, &now));
        assert!(copy.may_play_chunk(bad_track, 0, &now));

        // A chunk from the wrong track is rejected too.
        let wrong = encode_chunk(&blobs[0], 2).unwrap();
        assert!(copy.accept_chunk(bad_track, bad_index, &wrong).is_err());

        // The genuine chunk completes the copy.
        let genuine = encode_chunk(&blobs[bad_track], bad_index).unwrap();
        copy.accept_chunk(bad_track, bad_index, &genuine).unwrap();
        assert_eq!(copy.state(&now), CopyState::Playable);
    }

    #[test]
    fn transition_table() {
        use CopyState::*;
        let all = [Unverified, Verified, Playable, Expired, Revoked];
        let allowed = [
            (Unverified, Verified),
            (Unverified, Playable),
            (Unverified, Expired),
            (Unverified, Revoked),
            (Verified, Playable),
            (Verified, Expired),
            (Verified, Revoked),
            (Playable, Expired),
            (Playable, Revoked),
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
        /// A chunk of the copy of version `1 + n` arrives.
        Chunk(usize, usize, u64),
        Advance(u64),
        RevocationCheck,
        /// The next version is published, going on air this far from now.
        NewVersion(u64),
        Prune,
        Revoke,
    }

    proptest! {
        /// Under any interleaving of chunks arriving, time passing, the peer
        /// going on and offline, new versions (immediate or scheduled) and
        /// revocations, every copy only moves along allowed edges and the
        /// fail-closed rules always hold.
        #[test]
        fn fail_closed_invariants_hold(
            events in proptest::collection::vec(
                prop_oneof![
                    12 => (0usize..3, 0usize..2, 0u64..3).prop_map(|(c, t, i)| Event::Chunk(c, t, i)),
                    6 => (0u64..GRACE).prop_map(Event::Advance),
                    3 => Just(Event::RevocationCheck),
                    2 => (0u64..2 * GRACE).prop_map(Event::NewVersion),
                    1 => Just(Event::Prune),
                    1 => Just(Event::Revoke),
                ],
                0..48,
            )
        ) {
            let key = secret(1);
            let v1 = signed(&key, 1);
            let mut record = record_with(&v1);
            let mut manifests = vec![v1.clone()];
            let mut copies = vec![LocalCopy::new(&v1, 64_000).unwrap()];
            copies[0].mark_artwork_verified();
            let mut now = Timestamp(T - GRACE);
            let mut checked = None;
            let mut previous = vec![copies[0].state(&ctx(&record, now, checked))];

            for event in events {
                match event {
                    Event::Chunk(copy, track, index) => {
                        if let Some(copy) = copies.get_mut(copy) {
                            let _ = copy.mark_chunk_verified(track, index);
                        }
                    }
                    Event::Advance(seconds) => now = Timestamp(now.0 + seconds),
                    Event::RevocationCheck => checked = Some(now),
                    Event::NewVersion(delay) => {
                        let version = manifests.len() as u64 + 1;
                        let manifest = signed_sample(&key, version, Timestamp(now.0 + delay));
                        // Refused once the release is revoked.
                        if record.apply_manifest(manifest.clone()).is_ok() {
                            let mut copy = LocalCopy::new(&manifest, 64_000).unwrap();
                            copy.carry_over_from(copies.last().unwrap());
                            previous.push(copy.state(&ctx(&record, now, checked)));
                            copies.push(copy);
                            manifests.push(manifest);
                        }
                    }
                    Event::Prune => record.prune(now),
                    Event::Revoke => revoke(&mut record, &key),
                }

                let context = ctx(&record, now, checked);
                let mut playable = 0;
                for ((copy, manifest), previous) in
                    copies.iter().zip(&manifests).zip(previous.iter_mut())
                {
                    let state = copy.state(&context);
                    prop_assert!(previous.can_become(state), "{:?} -> {:?}", previous, state);
                    *previous = state;

                    if state.is_playable() {
                        playable += 1;
                        prop_assert!(copy.is_complete());
                        prop_assert!(now >= manifest.release_at());
                        prop_assert!(!record.is_revoked());
                        // Playable means: this is the manifest on air.
                        prop_assert_eq!(record.live(now), Some(manifest));
                    }
                    if record.is_revoked() {
                        prop_assert_eq!(state, CopyState::Revoked);
                    }
                    for track in 0..2 {
                        for index in 0..3 {
                            if copy.may_play_chunk(track, index, &context) {
                                prop_assert!(copy.is_chunk_verified(track, index));
                                prop_assert_eq!(record.live(now), Some(manifest));
                            }
                            if copy.may_serve_chunk(track, index, &context) {
                                prop_assert!(copy.is_chunk_verified(track, index));
                                prop_assert!(!record.is_revoked());
                                let checked = checked.unwrap();
                                prop_assert!(checked <= now && now.0 - checked.0 <= GRACE);
                                // Never before the release date.
                                prop_assert!(now >= manifest.release_at());
                                prop_assert_eq!(record.live(now), Some(manifest));
                                prop_assert!(!matches!(
                                    state,
                                    CopyState::Expired | CopyState::Revoked
                                ));
                            }
                        }
                    }
                }
                // At most one version of a release is playable at a time.
                prop_assert!(playable <= 1);
            }
        }
    }
}
