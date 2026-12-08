//! The node's in-memory view: release records and local copies, and the
//! serve gate that is derived from them.

use std::collections::{BTreeSet, HashMap, HashSet};

use supersonic_core::copy::{CopyContext, CopyState, LocalCopy};
use supersonic_core::manifest::SignedManifest;
use supersonic_core::release::{Anomaly, Applied, ManifestOutcome, ReleaseError, ReleaseRecord};
use supersonic_core::revocation::SignedRevocation;
use supersonic_core::types::{Blake3Hash, PublicKey, ReleaseKey, Timestamp};
use supersonic_net::RevocationAnswer;

use crate::ReleaseInfo;

/// Most anomalies remembered for reporting. Older ones are dropped.
const MAX_ANOMALIES: usize = 256;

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

/// The audio blobs a manifest names.
fn audio_of(manifest: &SignedManifest) -> impl Iterator<Item = Blake3Hash> + '_ {
    let tracks = &manifest.manifest().tracks;
    tracks
        .iter()
        .flat_map(|track| track.renditions.iter().map(|r| r.blake3_root))
}

/// The content a manifest names: its artwork and its audio.
fn content_of(manifest: &SignedManifest) -> impl Iterator<Item = Blake3Hash> + '_ {
    [manifest.manifest().artwork.blake3_root]
        .into_iter()
        .chain(audio_of(manifest))
}

/// What applying a revocation leaves the node to do.
pub(crate) struct Revoked {
    /// Whether the revocation was news.
    pub(crate) new: bool,
    /// Artwork and audio of the revoked release that no release still
    /// standing names. (Its manifests are kept: they travel on, together
    /// with the revocation.)
    pub(crate) orphans: Vec<Blake3Hash>,
    /// The copies that were dropped: (manifest hash, bitrate).
    pub(crate) dropped: Vec<(Blake3Hash, u32)>,
}

pub(crate) struct State {
    records: HashMap<ReleaseKey, ReleaseRecord>,
    /// Local copies by (manifest hash, bitrate).
    copies: HashMap<(Blake3Hash, u32), LocalCopy>,
    /// Artists whose secret key this node holds.
    authorities: HashSet<PublicKey>,
    /// Per release: when a remote peer last answered, in an exchange with
    /// this node, that it knows of no revocation. Never set from local
    /// data, never persisted.
    last_checks: HashMap<ReleaseKey, Timestamp>,
    anomalies: Vec<Anomaly>,
    revocation_grace_secs: u64,
}

impl State {
    pub(crate) fn new(revocation_grace_secs: u64) -> Self {
        Self {
            records: HashMap::new(),
            copies: HashMap::new(),
            authorities: HashSet::new(),
            last_checks: HashMap::new(),
            anomalies: Vec::new(),
            revocation_grace_secs,
        }
    }

    pub(crate) fn add_authority(&mut self, artist: PublicKey) {
        self.authorities.insert(artist);
    }

    /// Records a remote peer's answer that no revocation of `release` was
    /// known as of `as_of`. An older answer never replaces a newer one, and
    /// an answer from the future counts as from `now`.
    pub(crate) fn note_revocation_check(
        &mut self,
        release: ReleaseKey,
        as_of: Timestamp,
        now: Timestamp,
    ) {
        let as_of = as_of.min(now);
        let held = self.last_checks.entry(release).or_insert(as_of);
        // A held check stamped after the present is of unknown age.
        if *held > now || *held < as_of {
            *held = as_of;
        }
    }

    /// Applies a manifest to its release's record. Returns the record's
    /// verdict and the anomalies this manifest brought to light, which are
    /// also kept for reporting: two different manifests claiming one
    /// version, and audio that a release by another artist key already
    /// names.
    pub(crate) fn apply_manifest(
        &mut self,
        manifest: SignedManifest,
    ) -> Result<(Applied, Vec<Anomaly>), ReleaseError> {
        let key = manifest.key();
        let applied = self
            .records
            .entry(key)
            .or_insert_with(|| ReleaseRecord::new(key))
            .apply_manifest(manifest.clone())?;
        let mut anomalies: Vec<Anomaly> = applied.anomaly.into_iter().collect();
        if applied.outcome == ManifestOutcome::Accepted {
            for root in audio_of(&manifest) {
                let other = self
                    .records
                    .values()
                    .filter(|record| record.key().artist_pubkey != key.artist_pubkey)
                    .find(|record| {
                        let mut named = record.manifests().iter().flat_map(audio_of);
                        named.any(|blob| blob == root)
                    });
                if let Some(other) = other {
                    anomalies.push(Anomaly::DuplicateAudio {
                        blake3_root: root,
                        artists: [other.key().artist_pubkey, key.artist_pubkey],
                    });
                }
            }
        }
        anomalies.retain(|anomaly| !self.anomalies.contains(anomaly));
        anomalies.dedup();
        for anomaly in &anomalies {
            if self.anomalies.len() == MAX_ANOMALIES {
                self.anomalies.remove(0);
            }
            self.anomalies.push(*anomaly);
        }
        Ok((applied, anomalies))
    }

    /// What this node tells a peer that asks about a revocation of
    /// `release`. It hands over the revocation if it holds one. It says
    /// "none known" only when it can vouch for that: it is the artist's
    /// origin (as of now), or it holds an answer that is still fresh (as of
    /// that answer's own time, passed on unchanged). Otherwise it cannot
    /// say. So every "none known" traces back to an origin within the
    /// grace period, however many peers it passed through.
    pub(crate) fn revocation_answer(
        &self,
        release: &ReleaseKey,
        now: Timestamp,
    ) -> RevocationAnswer {
        let Some(record) = self.records.get(release) else {
            return RevocationAnswer::CannotSay;
        };
        if let Some(revocation) = record.revocation() {
            return RevocationAnswer::Revoked(revocation.as_bytes().to_vec());
        }
        let context = self.context(record, now);
        match context.last_revocation_check {
            Some(as_of)
                if !record.manifests().is_empty() && context.revocation_check_is_fresh() =>
            {
                RevocationAnswer::NoneKnown(as_of)
            }
            _ => RevocationAnswer::CannotSay,
        }
    }

    /// Applies a revocation: the release is revoked for good, its copies are
    /// dropped, and its blobs are handed back for deletion unless a release
    /// that still stands names them too.
    pub(crate) fn apply_revocation(
        &mut self,
        revocation: SignedRevocation,
    ) -> Result<Revoked, ReleaseError> {
        let key = revocation.key();
        let new = self
            .records
            .entry(key)
            .or_insert_with(|| ReleaseRecord::new(key))
            .apply_revocation(revocation)?;
        let standing: HashSet<Blake3Hash> = self
            .records
            .values()
            .filter(|record| !record.is_revoked())
            .flat_map(|record| record.manifests().iter().flat_map(content_of))
            .collect();
        let mut orphans: Vec<Blake3Hash> = self.records[&key]
            .manifests()
            .iter()
            .flat_map(content_of)
            .filter(|blob| !standing.contains(blob))
            .collect();
        orphans.sort_unstable();
        orphans.dedup();
        let dropped: Vec<(Blake3Hash, u32)> = self
            .copies
            .iter()
            .filter(|(_, copy)| copy.key() == key)
            .map(|(id, _)| *id)
            .collect();
        for id in &dropped {
            self.copies.remove(id);
        }
        self.last_checks.remove(&key);
        Ok(Revoked {
            new,
            orphans,
            dropped,
        })
    }

    /// Whether this node has a reason to keep the blob: it is a manifest
    /// held in a record, or content of a release that still stands. Such a
    /// blob must not be deleted on behalf of anything else.
    pub(crate) fn is_referenced(&self, root: &Blake3Hash) -> bool {
        self.records.values().any(|record| {
            let mut manifests = record.manifests().iter();
            manifests.any(|manifest| {
                manifest.hash() == *root
                    || (!record.is_revoked() && content_of(manifest).any(|blob| blob == *root))
            })
        })
    }

    pub(crate) fn is_revoked(&self, release: &ReleaseKey) -> bool {
        self.records
            .get(release)
            .is_some_and(ReleaseRecord::is_revoked)
    }

    pub(crate) fn knows(&self, release: &ReleaseKey) -> bool {
        self.records
            .get(release)
            .is_some_and(|record| !record.manifests().is_empty())
    }

    /// The highest-ranking manifest known for a release.
    pub(crate) fn latest(&self, release: &ReleaseKey) -> Option<SignedManifest> {
        self.records.get(release)?.latest().cloned()
    }

    /// Every release this node holds a manifest of and no revocation.
    pub(crate) fn standing_releases(&self) -> Vec<ReleaseKey> {
        self.records
            .values()
            .filter(|record| !record.is_revoked() && !record.manifests().is_empty())
            .map(|record| record.key())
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

    pub(crate) fn copy(&self, manifest_hash: Blake3Hash, bitrate: u32) -> Option<LocalCopy> {
        self.copies.get(&(manifest_hash, bitrate)).cloned()
    }

    /// Every copy of a release, to carry verified chunks over from when
    /// upgrading.
    pub(crate) fn copies_of(&self, key: ReleaseKey) -> Vec<LocalCopy> {
        self.copies
            .values()
            .filter(|copy| copy.key() == key)
            .cloned()
            .collect()
    }

    pub(crate) fn anomalies(&self) -> Vec<Anomaly> {
        self.anomalies.clone()
    }

    /// The context core needs to judge a copy of this release. The artist's
    /// own node is where revocations of its releases are made, so its check
    /// is always fresh. Any other node has only what a remote peer last
    /// answered for this very release.
    fn context<'a>(&self, record: &'a ReleaseRecord, now: Timestamp) -> CopyContext<'a> {
        let authoritative = self.authorities.contains(&record.key().artist_pubkey);
        CopyContext {
            record,
            now,
            last_revocation_check: if authoritative {
                Some(now)
            } else {
                self.last_checks.get(&record.key()).copied()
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

    /// The serve gate. Fail-closed, and decided per release: that some
    /// signed manifest names a blob is never by itself a reason to serve it
    /// (anyone can sign a manifest naming any hash).
    ///
    /// A blob can have three roles, each given to it by a release:
    ///
    /// - **Audio** of a release. Served only if this node keeps a copy of
    ///   that release holding it and core allows serving from that copy
    ///   now: released, not superseded, not revoked, revocation check
    ///   fresh.
    /// - **Artwork** of a release. Served if that release is not revoked
    ///   and its revocation check is fresh. May travel before the release
    ///   date.
    /// - **Manifest** of any release this node has a record of. A manifest
    ///   is metadata; whoever receives it still checks for a revocation
    ///   before playing or serving, and a node that holds the revocation
    ///   hands it over when asked.
    ///
    /// Two rules keep one release from unlocking what another protects:
    ///
    /// 1. If any known manifest, of any release, revoked or not, names the
    ///    blob as audio, the audio rule alone decides. Audio that is not
    ///    out yet cannot be fetched as the "artwork" of a release made up
    ///    for the purpose.
    /// 2. If the blob is audio of an artist whose key this node holds, only
    ///    that artist's own releases decide. This node is where that audio
    ///    comes from; another key's manifest naming the same hash as one
    ///    of its tracks does not get to publish it early, or to keep it in
    ///    circulation after the artist revoked it.
    ///
    /// Anything this node cannot place is refused.
    pub(crate) fn may_serve(&self, root: &Blake3Hash, now: Timestamp) -> bool {
        // (named as audio by, allowed to be served as audio by): the
        // artists this node is the origin for, and everyone else.
        let (mut own, mut others) = ((false, false), (false, false));
        for record in self.records.values() {
            let side = if self.authorities.contains(&record.key().artist_pubkey) {
                &mut own
            } else {
                &mut others
            };
            for manifest in record.manifests() {
                for rendition in manifest
                    .manifest()
                    .tracks
                    .iter()
                    .flat_map(|t| &t.renditions)
                {
                    if rendition.blake3_root != *root {
                        continue;
                    }
                    side.0 = true;
                    side.1 |= self
                        .copies
                        .get(&(manifest.hash(), rendition.bitrate))
                        .is_some_and(|copy| copy.serving_allowed(&self.context(record, now)));
                }
            }
        }
        if own.0 {
            return own.1;
        }
        if others.0 {
            return others.1;
        }
        self.records.values().any(|record| {
            record.manifests().iter().any(|manifest| {
                manifest.hash() == *root
                    || (manifest.manifest().artwork.blake3_root == *root
                        && !record.is_revoked()
                        && self.context(record, now).revocation_check_is_fresh())
            })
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
