//! The node's in-memory view: release records and local copies, and the
//! serve gate that is derived from them.

use std::collections::{BTreeSet, HashMap, HashSet};

use supersonic_core::copy::{CopyContext, CopyState, LocalCopy};
use supersonic_core::manifest::SignedManifest;
use supersonic_core::release::{Applied, ReleaseError, ReleaseRecord};
use supersonic_core::types::{Blake3Hash, PublicKey, ReleaseKey, Timestamp};

use crate::ReleaseInfo;

/// The bitrates at which every track of the manifest has a rendition.
pub(crate) fn common_bitrates(manifest: &SignedManifest) -> Vec<u32> {
    let mut tracks = manifest.manifest().tracks.iter().map(|track| {
        track
            .renditions
            .iter()
            .map(|rendition| rendition.bitrate)
            .collect::<BTreeSet<u32>>()
    });
    let first = tracks.next().unwrap_or_default();
    tracks
        .fold(first, |common, bitrates| &common & &bitrates)
        .into_iter()
        .collect()
}

pub(crate) struct State {
    records: HashMap<ReleaseKey, ReleaseRecord>,
    /// Local copies by (manifest hash, bitrate).
    copies: HashMap<(Blake3Hash, u32), LocalCopy>,
    /// Artists whose secret key this node holds.
    authorities: HashSet<PublicKey>,
    /// When this node last synced release state from another peer.
    last_revocation_check: Option<Timestamp>,
    revocation_grace_secs: u64,
}

impl State {
    pub(crate) fn new(revocation_grace_secs: u64) -> Self {
        Self {
            records: HashMap::new(),
            copies: HashMap::new(),
            authorities: HashSet::new(),
            last_revocation_check: None,
            revocation_grace_secs,
        }
    }

    pub(crate) fn add_authority(&mut self, artist: PublicKey) {
        self.authorities.insert(artist);
    }

    pub(crate) fn note_revocation_check(&mut self, now: Timestamp) {
        self.last_revocation_check = Some(now);
    }

    pub(crate) fn apply_manifest(
        &mut self,
        manifest: SignedManifest,
    ) -> Result<Applied, ReleaseError> {
        self.records
            .entry(manifest.key())
            .or_insert_with(|| ReleaseRecord::new(manifest.key()))
            .apply_manifest(manifest)
    }

    pub(crate) fn manifests(&self) -> Vec<SignedManifest> {
        self.records
            .values()
            .flat_map(|record| record.manifests().iter().cloned())
            .collect()
    }

    pub(crate) fn manifest(&self, hash: &Blake3Hash) -> Option<SignedManifest> {
        self.records
            .values()
            .flat_map(|record| record.manifests())
            .find(|manifest| manifest.hash() == *hash)
            .cloned()
    }

    pub(crate) fn put_copy(&mut self, copy: LocalCopy) {
        self.copies
            .insert((copy.manifest_hash(), copy.bitrate()), copy);
    }

    /// Any other copy of the same release, to carry verified chunks over
    /// from when upgrading.
    pub(crate) fn copies_of(&self, key: ReleaseKey) -> Vec<LocalCopy> {
        self.copies
            .values()
            .filter(|copy| copy.key() == key)
            .cloned()
            .collect()
    }

    /// The context core needs to judge a copy of this release. The artist's
    /// own node is the authority on its releases, so its check is always
    /// fresh; any other node relies on its last sync with a peer.
    fn context<'a>(&self, record: &'a ReleaseRecord, now: Timestamp) -> CopyContext<'a> {
        let authoritative = self.authorities.contains(&record.key().artist_pubkey);
        CopyContext {
            record,
            now,
            last_revocation_check: if authoritative {
                Some(now)
            } else {
                self.last_revocation_check
            },
            revocation_grace_secs: self.revocation_grace_secs,
        }
    }

    pub(crate) fn copy_state(
        &self,
        manifest_hash: Blake3Hash,
        bitrate: u32,
        now: Timestamp,
    ) -> Option<CopyState> {
        let copy = self.copies.get(&(manifest_hash, bitrate))?;
        let record = self.records.get(&copy.key())?;
        Some(copy.state(&self.context(record, now)))
    }

    /// The serve gate. Fail-closed: a blob is served only if it is
    ///
    /// - a signed manifest of a release that is not revoked, or the artwork
    ///   such a manifest names (both may spread before the release date), or
    /// - an audio blob of a local copy for which core allows serving now.
    ///
    /// Anything this node cannot place is refused.
    pub(crate) fn may_serve(&self, root: &Blake3Hash, now: Timestamp) -> bool {
        let metadata = self
            .records
            .values()
            .filter(|record| !record.is_revoked())
            .flat_map(|record| record.manifests())
            .any(|manifest| {
                manifest.hash() == *root || manifest.manifest().artwork.blake3_root == *root
            });
        if metadata {
            return true;
        }
        self.copies.values().any(|copy| {
            copy.blobs().any(|(blob, _)| blob == *root)
                && self
                    .records
                    .get(&copy.key())
                    .is_some_and(|record| copy.serving_allowed(&self.context(record, now)))
        })
    }

    pub(crate) fn releases(&self, now: Timestamp) -> Vec<ReleaseInfo> {
        let mut releases: Vec<ReleaseInfo> = self
            .records
            .values()
            .flat_map(|record| {
                record.manifests().iter().map(move |manifest| {
                    let mut copies: Vec<(u32, CopyState)> = self
                        .copies
                        .values()
                        .filter(|copy| copy.manifest_hash() == manifest.hash())
                        .map(|copy| (copy.bitrate(), copy.state(&self.context(record, now))))
                        .collect();
                    copies.sort_unstable_by_key(|(bitrate, _)| *bitrate);
                    ReleaseInfo {
                        key: record.key(),
                        manifest_hash: manifest.hash(),
                        version: manifest.version(),
                        title: manifest.manifest().title.clone(),
                        state: record
                            .state_of(manifest, now)
                            .expect("manifest belongs to its own record"),
                        copies,
                    }
                })
            })
            .collect();
        releases.sort_by(|a, b| (&a.title, a.version).cmp(&(&b.title, b.version)));
        releases
    }
}
