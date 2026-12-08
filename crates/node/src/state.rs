//! The node's in-memory view: release records and local copies, and the
//! serve gate that is derived from them.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use supersonic_core::copy::{CopyContext, CopyState, LocalCopy};
use supersonic_core::holders::{self, HolderTable, Request};
use supersonic_core::identity::{
    ArtistRecord, ChainError, Endorsed, EndorsementError, EndorsementList, ProfileOutcome, Standing,
};
use supersonic_core::manifest::SignedManifest;
use supersonic_core::pairing::{self, Answer, PairingOffer, PushState, Refusal};
use supersonic_core::release::{Anomaly, Applied, ManifestOutcome, ReleaseError, ReleaseRecord};
use supersonic_core::revocation::SignedRevocation;
use supersonic_core::types::{ArtistId, Blake3Hash, PublicKey, ReleaseKey, Timestamp};
use supersonic_net::{PeerAddr, RevocationAnswer};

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

/// Why a manifest or revocation was not taken in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The release record refused it.
    Release(ReleaseError),
    /// Nothing is known of the artist it names: no genesis document.
    UnknownArtist(ArtistId),
    /// Its signer may not sign for the artist, by the profile held.
    NotAuthorized,
    /// Only the endorsement list the artist's profile names can say, and
    /// it is not here.
    NeedsEndorsements(Endorsed),
}

/// What a change of an artist's profile, or the arrival of an endorsement
/// list, leaves the node to do.
#[derive(Default)]
pub(crate) struct Rechecked {
    /// Manifests whose signature no longer counts. Their files go.
    pub(crate) removed: Vec<Blake3Hash>,
    /// Revocations that no longer count. Their files go.
    pub(crate) lifted: Vec<Blake3Hash>,
    /// The copies that were dropped: (manifest hash, bitrate).
    pub(crate) dropped: Vec<(Blake3Hash, u32)>,
    /// Blobs nothing standing names any more.
    pub(crate) orphans: Vec<Blake3Hash>,
}

/// A device that says it holds some of a blob, to be checked before it is
/// listed (or, if it is listed and was reported, before it stays).
#[derive(Clone, Debug)]
pub(crate) struct HolderCheck {
    pub(crate) holder: PublicKey,
    pub(crate) address: String,
    pub(crate) root: Blake3Hash,
}

/// Most checks waiting in all. An announcement that finds the queue full
/// is dropped; the device announces again on its next refresh.
const MAX_CHECKS: usize = 8192;
/// Most checks waiting for one device: one request's worth.
const MAX_CHECKS_PER_DEVICE: usize = holders::MAX_ROOTS_PER_REQUEST;
/// How long a device that failed a check is left alone.
const FAILED_CHECK_PAUSE_SECS: u64 = 10 * 60;
/// Most devices remembered as having failed.
const MAX_FAILED_CHECKS: usize = 1 << 16;

/// Something a paired device told this origin to do, waiting to be done.
pub(crate) enum OriginWork {
    /// Take in what is known of an artist.
    Artist(ArtistRecord),
    /// Record that a device speaks for an artist.
    Paired { artist: ArtistId, device: PublicKey },
    /// Fetch a release from the device.
    Fetch {
        manifest: Blake3Hash,
        source: PeerAddr,
        device: PublicKey,
    },
    /// Apply a revocation.
    Revocation(SignedRevocation),
    /// Take in the endorsement list an artist's profile names.
    Endorsements(ArtistId, EndorsementList),
}

/// Most artists one origin serves.
const MAX_PAIRED_ARTISTS: usize = 64;
/// Most things waiting to be done for paired devices.
const MAX_ORIGIN_WORK: usize = 256;
/// Most pushed releases whose outcome is remembered.
const MAX_PUSHES: usize = 1024;

pub(crate) struct State {
    records: HashMap<ReleaseKey, ReleaseRecord>,
    /// Local copies by (manifest hash, bitrate).
    copies: HashMap<(Blake3Hash, u32), LocalCopy>,
    /// What this node knows of each artist: genesis document, the branch
    /// of the profile chain it keeps, the endorsement list.
    artists: HashMap<ArtistId, ArtistRecord>,
    /// The public halves of the artist signing keys this node holds.
    keys: HashSet<PublicKey>,
    /// Per release: when a remote peer last answered, in an exchange with
    /// this node, that it knows of no revocation. Never set from local
    /// data, never persisted.
    last_checks: HashMap<ReleaseKey, Timestamp>,
    anomalies: Vec<Anomaly>,
    /// This node's own key on the network, once the transport is up.
    me: Option<PublicKey>,
    /// Who has told this node that they hold which blob. Kept only for
    /// blobs this node answers for (see [`State::tracked_roots`]). In
    /// memory only.
    holders: HolderTable,
    /// What each device has asked of this node as a tracker.
    budget: holders::Budget,
    /// Announcements not yet listed: the announcer is checked first.
    checks: VecDeque<HolderCheck>,
    /// How many checks each device has waiting.
    checks_of: HashMap<PublicKey, usize>,
    /// Devices that failed a check, and when: they are not checked again
    /// for a while.
    failed_checks: HashMap<PublicKey, Timestamp>,
    /// How many lookups have been answered: which holders an answer
    /// names rotates with it.
    lookups: u64,
    /// Holders that lookups named to this node, by blob, as addresses.
    /// Tried when no origin answers. In memory only.
    remembered: HashMap<Blake3Hash, Vec<String>>,
    /// When this node started, for those it tells how it is doing.
    started_at: Option<Timestamp>,
    /// As an origin: the code on offer to pair with, if any.
    offer: Option<PairingOffer>,
    /// As an origin: per artist, the device that speaks for the artist.
    paired_devices: HashMap<ArtistId, PublicKey>,
    /// As an artist's device: per artist, the origins paired with.
    paired_origins: HashMap<ArtistId, Vec<PeerAddr>>,
    /// As an origin: what paired devices have asked for, in order.
    work: VecDeque<OriginWork>,
    /// As an origin: how far each pushed release is.
    pushes: HashMap<Blake3Hash, PushState>,
    revocation_grace_secs: u64,
}

impl State {
    pub(crate) fn new(revocation_grace_secs: u64) -> Self {
        Self {
            records: HashMap::new(),
            copies: HashMap::new(),
            artists: HashMap::new(),
            keys: HashSet::new(),
            last_checks: HashMap::new(),
            anomalies: Vec::new(),
            me: None,
            holders: HolderTable::default(),
            budget: holders::Budget::default(),
            checks: VecDeque::new(),
            checks_of: HashMap::new(),
            failed_checks: HashMap::new(),
            lookups: 0,
            remembered: HashMap::new(),
            started_at: None,
            offer: None,
            paired_devices: HashMap::new(),
            paired_origins: HashMap::new(),
            work: VecDeque::new(),
            pushes: HashMap::new(),
            revocation_grace_secs,
        }
    }

    pub(crate) fn set_identity(&mut self, me: PublicKey) {
        self.me = Some(me);
    }

    pub(crate) fn set_started(&mut self, at: Timestamp) {
        self.started_at = Some(at);
    }

    /// Whether this node is an origin for the artist: where the artist's
    /// releases are made (it holds the signing key), or a server the
    /// artist's device has paired with. An origin has nobody to ask about
    /// the artist's revocations: it is told.
    pub(crate) fn is_origin_for(&self, artist: &ArtistId) -> bool {
        self.is_authority(artist) || self.paired_devices.contains_key(artist)
    }

    /// Opens a new offer to pair, replacing any earlier one, and returns
    /// its code.
    pub(crate) fn offer_pairing(&mut self, random: &[u8; 32], now: Timestamp) -> String {
        let offer = PairingOffer::new(random, now);
        let code = pairing::display_code(offer.code());
        self.offer = Some(offer);
        code
    }

    pub(crate) fn set_paired_device(&mut self, artist: ArtistId, device: PublicKey) {
        self.paired_devices.insert(artist, device);
    }

    pub(crate) fn paired_artists(&self) -> Vec<ArtistId> {
        let mut artists: Vec<ArtistId> = self.paired_devices.keys().copied().collect();
        artists.sort_by_key(|artist| *artist.as_bytes());
        artists
    }

    pub(crate) fn speaks_for(&self, device: &PublicKey, artist: &ArtistId) -> bool {
        self.paired_devices.get(artist) == Some(device)
    }

    /// Records an origin this device has paired with for an artist.
    pub(crate) fn add_paired_origin(&mut self, artist: ArtistId, origin: PeerAddr) {
        let origins = self.paired_origins.entry(artist).or_default();
        origins.retain(|known| known.id() != origin.id());
        origins.push(origin);
    }

    pub(crate) fn paired_origins(&self, artist: &ArtistId) -> Vec<PeerAddr> {
        self.paired_origins.get(artist).cloned().unwrap_or_default()
    }

    /// Everything held that is signed in an artist's name.
    pub(crate) fn signed_of(
        &self,
        artist: &ArtistId,
    ) -> (Vec<SignedManifest>, Vec<SignedRevocation>) {
        let records = || {
            self.records
                .values()
                .filter(|record| record.key().artist_id == *artist)
        };
        (
            records()
                .flat_map(|record| record.manifests().to_vec())
                .collect(),
            records()
                .filter_map(|record| record.revocation().cloned())
                .collect(),
        )
    }

    /// The revocations held of an artist's releases.
    pub(crate) fn revocations_of(&self, artist: &ArtistId) -> Vec<SignedRevocation> {
        self.records
            .values()
            .filter(|record| record.key().artist_id == *artist)
            .filter_map(|record| record.revocation().cloned())
            .collect()
    }

    pub(crate) fn take_work(&mut self) -> Option<OriginWork> {
        self.work.pop_front()
    }

    pub(crate) fn set_push_state(&mut self, manifest: Blake3Hash, state: PushState) {
        self.pushes.insert(manifest, state);
    }

    /// Answers one request on the origin protocol from the device whose
    /// key the transport authenticated. Nothing here touches the disk or
    /// the network: what a request asks for is checked, queued, and done
    /// by the node (`Node::process_origin_work`).
    pub(crate) fn answer_origin(
        &mut self,
        asker: &PublicKey,
        request: &[u8],
        now: Timestamp,
    ) -> Option<Vec<u8>> {
        let me = self.me?;
        let request = pairing::Request::decode(request).ok()?;
        let refuse = |why| Some(Answer::Refused(why).encode());
        let full = self.work.len() >= MAX_ORIGIN_WORK;
        match request {
            pairing::Request::Pair {
                code,
                chain,
                signature,
            } => {
                // The code first: without it nothing else is looked at,
                // and every try is counted.
                let Some(offer) = self.offer.as_mut() else {
                    return refuse(Refusal::BadCode);
                };
                if !offer.check(&code, now) {
                    return refuse(Refusal::BadCode);
                }
                let Ok(offered) = ArtistRecord::from_message(&chain) else {
                    return refuse(Refusal::Invalid);
                };
                let artist = offered.artist_id();
                // The key that must have signed is the artist's current
                // one as far as this node can tell: what it already
                // holds counts, so that an old chain does not bring an
                // old key back.
                let mut known = self
                    .artists
                    .get(&artist)
                    .cloned()
                    .unwrap_or(offered.clone());
                if known.offer(offered.chain()).is_err() {
                    return refuse(Refusal::Invalid);
                }
                let signer = known.signing_key();
                if !pairing::pairing_is_signed(&signer, &me, asker, &artist, &signature) {
                    return refuse(Refusal::Invalid);
                }
                let new = !self.paired_devices.contains_key(&artist);
                if full || (new && self.paired_devices.len() >= MAX_PAIRED_ARTISTS) {
                    return refuse(Refusal::Busy);
                }
                if let Some(offer) = self.offer.as_mut() {
                    offer.close();
                }
                self.paired_devices.insert(artist, *asker);
                self.work.push_back(OriginWork::Artist(offered));
                self.work.push_back(OriginWork::Paired {
                    artist,
                    device: *asker,
                });
                Some(Answer::Ok.encode())
            }
            pairing::Request::Push { manifest, address } => {
                if !self.paired_devices.values().any(|device| device == asker) {
                    return refuse(Refusal::NotPaired);
                }
                let Ok(source) = address.parse::<PeerAddr>() else {
                    return refuse(Refusal::Invalid);
                };
                if source.id() != *asker {
                    return refuse(Refusal::Invalid);
                }
                let known = self.pushes.contains_key(&manifest);
                if full || (!known && self.pushes.len() >= MAX_PUSHES) {
                    return refuse(Refusal::Busy);
                }
                if self.pushes.get(&manifest) != Some(&PushState::Fetching) {
                    self.pushes.insert(manifest, PushState::Fetching);
                    self.work.push_back(OriginWork::Fetch {
                        manifest,
                        source,
                        device: *asker,
                    });
                }
                Some(Answer::Ok.encode())
            }
            pairing::Request::Status { manifest } => {
                if !self.paired_devices.values().any(|device| device == asker) {
                    return refuse(Refusal::NotPaired);
                }
                let state = self.pushes.get(&manifest).cloned();
                Some(Answer::Status(state.unwrap_or(PushState::Unknown)).encode())
            }
            pairing::Request::Revocation { signed } => {
                let Ok(revocation) = SignedRevocation::decode(&signed) else {
                    return refuse(Refusal::Invalid);
                };
                if !self.speaks_for(asker, &revocation.key().artist_id) {
                    return refuse(Refusal::NotPaired);
                }
                if full {
                    return refuse(Refusal::Busy);
                }
                self.work.push_back(OriginWork::Revocation(revocation));
                Some(Answer::Ok.encode())
            }
            pairing::Request::Endorsements { artist, list } => {
                if !self.speaks_for(asker, &artist) {
                    return refuse(Refusal::NotPaired);
                }
                let Ok(list) = EndorsementList::decode(&list) else {
                    return refuse(Refusal::Invalid);
                };
                if full {
                    return refuse(Refusal::Busy);
                }
                self.work.push_back(OriginWork::Endorsements(artist, list));
                Some(Answer::Ok.encode())
            }
            pairing::Request::Health => {
                let spoken_for: Vec<ArtistId> = self
                    .paired_devices
                    .iter()
                    .filter(|(_, device)| *device == asker)
                    .map(|(artist, _)| *artist)
                    .collect();
                if spoken_for.is_empty() {
                    return refuse(Refusal::NotPaired);
                }
                let mut releases = 0;
                let mut complete = 0;
                for record in self.records.values() {
                    if !spoken_for.contains(&record.key().artist_id) || record.is_revoked() {
                        continue;
                    }
                    let Some(manifest) = record.manifests().last() else {
                        continue;
                    };
                    releases += 1;
                    let mut bitrates: Vec<u32> = manifest
                        .manifest()
                        .tracks
                        .iter()
                        .flat_map(|track| track.renditions.iter().map(|r| r.bitrate))
                        .collect();
                    bitrates.sort_unstable();
                    bitrates.dedup();
                    let whole = !bitrates.is_empty()
                        && bitrates.iter().all(|bitrate| {
                            self.copies
                                .get(&(manifest.hash(), *bitrate))
                                .is_some_and(LocalCopy::is_complete)
                        });
                    complete += u64::from(whole);
                }
                let health = pairing::Health {
                    version: env!("CARGO_PKG_VERSION").to_owned(),
                    now,
                    started_at: self.started_at.unwrap_or(now),
                    releases,
                    complete,
                    holders: self.holders.len() as u64,
                    checks_waiting: self.checks.len() as u64,
                };
                Some(Answer::Health(health).encode())
            }
            pairing::Request::Profile { chain } => {
                let Ok(offered) = ArtistRecord::from_message(&chain) else {
                    return refuse(Refusal::Invalid);
                };
                if !self.speaks_for(asker, &offered.artist_id()) {
                    return refuse(Refusal::NotPaired);
                }
                if full {
                    return refuse(Refusal::Busy);
                }
                self.work.push_back(OriginWork::Artist(offered));
                Some(Answer::Ok.encode())
            }
        }
    }

    /// The one case in which audio leaves a node before its release date:
    /// the artist's own device sending a release to an origin it has
    /// paired with for that artist, so that the origin has it when the
    /// date comes. The origin does not serve it before then either.
    ///
    /// Only for a release this node holds the signing key for, that is
    /// not revoked and counts for the artist, from a copy held here, to a
    /// peer whose key the transport has proved.
    pub(crate) fn may_send_early(
        &self,
        root: &Blake3Hash,
        asker: Option<&PublicKey>,
        now: Timestamp,
    ) -> bool {
        let Some(asker) = asker else {
            return false;
        };
        self.records.values().any(|record| {
            let artist = record.key().artist_id;
            self.is_authority(&artist)
                && !record.is_revoked()
                && self.in_good_standing(record, now)
                && self
                    .paired_origins(&artist)
                    .iter()
                    .any(|origin| origin.id() == *asker)
                && record.manifests().iter().any(|manifest| {
                    manifest
                        .manifest()
                        .tracks
                        .iter()
                        .flat_map(|track| &track.renditions)
                        .any(|rendition| {
                            rendition.blake3_root == *root
                                && self
                                    .copies
                                    .contains_key(&(manifest.hash(), rendition.bitrate))
                        })
                })
        })
    }

    /// The origins an artist's current profile lists, in its order, as
    /// far as they are addresses this node can read.
    pub(crate) fn origins_of(&self, artist: &ArtistId) -> Vec<PeerAddr> {
        self.artists
            .get(artist)
            .and_then(ArtistRecord::head)
            .map(|profile| {
                profile
                    .profile()
                    .origins
                    .iter()
                    .filter_map(|origin| origin.parse().ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether this node keeps the list of holders for an artist: it is
    /// where the artist's releases are made, or the artist's current
    /// profile lists it among the origins.
    fn tracks_artist(&self, artist: &ArtistId) -> bool {
        self.is_origin_for(artist)
            || self.me.is_some_and(|me| {
                self.origins_of(artist)
                    .iter()
                    .any(|origin| origin.id() == me)
            })
    }

    /// The blobs this node answers lookups for and takes announcements
    /// of: the audio of releases of artists it tracks, as far as other
    /// nodes may serve it now (released, not revoked, in good standing).
    fn tracked_roots(&self, now: Timestamp) -> HashSet<Blake3Hash> {
        let mut roots = HashSet::new();
        for record in self.records.values() {
            if record.is_revoked()
                || !self.tracks_artist(&record.key().artist_id)
                || !self.in_good_standing(record, now)
            {
                continue;
            }
            for manifest in record.manifests() {
                if now < manifest.release_at() {
                    continue;
                }
                roots.extend(
                    manifest
                        .manifest()
                        .tracks
                        .iter()
                        .flat_map(|track| &track.renditions)
                        .map(|rendition| rendition.blake3_root),
                );
            }
        }
        roots
    }

    /// Answers one request on the holders protocol from the peer whose
    /// key the transport authenticated. `None`: not a request, or not one
    /// this node answers.
    ///
    /// An announcement counts only if the address it gives names the key
    /// that made it, so that nobody is listed by anyone else, and only for
    /// blobs this node tracks. A lookup for any other blob gets no answer,
    /// which tells the asker to try elsewhere; a tracked blob that nobody
    /// has announced gets an empty list.
    pub(crate) fn answer_holders(
        &mut self,
        asker: &PublicKey,
        request: &[u8],
        now: Timestamp,
    ) -> Option<Vec<u8>> {
        match Request::decode(request).ok()? {
            Request::Announce { address, roots } => {
                let named: PeerAddr = address.parse().ok()?;
                if named.id() != *asker {
                    return None;
                }
                // Nothing is listed on the announcer's word. A holder
                // checked not long ago stays as it is; anything else
                // waits for `Node::check_announcers`.
                let tracked = self.tracked_roots(now);
                let paused = self.check_paused(asker, now);
                let mut taken = 0;
                for root in roots {
                    if !tracked.contains(&root) || !self.budget.take_announcement(*asker, now) {
                        continue;
                    }
                    let listed = self.holders.checked_recently(*asker, root, now);
                    if listed || (!paused && self.queue_check(*asker, &address, root)) {
                        taken += 1;
                    }
                }
                Some(holders::encode_count(taken))
            }
            Request::Report { root, holder } => {
                // The reporter's word drops nobody: the holder is checked
                // again, and dropped if it fails.
                if self.tracked_roots(now).contains(&root) && self.budget.take_report(*asker, now) {
                    if let Some(address) = self.holders.address_of(holder, root) {
                        let address = address.to_owned();
                        self.queue_check(holder, &address, root);
                    }
                }
                Some(holders::encode_count(0))
            }
            Request::Withdraw { roots } => {
                for root in roots {
                    self.holders.withdraw(*asker, root);
                }
                Some(holders::encode_count(0))
            }
            Request::Lookup { root, max } => {
                if !self.tracked_roots(now).contains(&root) {
                    return None;
                }
                self.lookups = self.lookups.wrapping_add(1);
                let found = self
                    .holders
                    .lookup(root, *asker, usize::from(max), now, self.lookups);
                Some(holders::encode_holders(&found))
            }
        }
    }

    fn check_paused(&self, device: &PublicKey, now: Timestamp) -> bool {
        self.failed_checks
            .get(device)
            .is_some_and(|at| *at <= now && now.0 - at.0 < FAILED_CHECK_PAUSE_SECS)
    }

    fn queue_check(&mut self, holder: PublicKey, address: &str, root: Blake3Hash) -> bool {
        let waiting = self.checks_of.get(&holder).copied().unwrap_or(0);
        if self.checks.len() >= MAX_CHECKS || waiting >= MAX_CHECKS_PER_DEVICE {
            return false;
        }
        if waiting > 0
            && self
                .checks
                .iter()
                .any(|check| check.holder == holder && check.root == root)
        {
            return true;
        }
        self.checks.push_back(HolderCheck {
            holder,
            address: address.to_owned(),
            root,
        });
        *self.checks_of.entry(holder).or_default() += 1;
        true
    }

    /// The next announcement to check, if any. `None` for `paused` means
    /// the device failed a check a moment ago: the caller records this
    /// one as failed without asking again.
    pub(crate) fn take_check(&mut self, now: Timestamp) -> Option<(HolderCheck, bool)> {
        let check = self.checks.pop_front()?;
        if let Some(count) = self.checks_of.get_mut(&check.holder) {
            *count -= 1;
            if *count == 0 {
                self.checks_of.remove(&check.holder);
            }
        }
        let paused = self.check_paused(&check.holder, now);
        Some((check, paused))
    }

    /// How many announcements wait to be checked.
    pub(crate) fn checks_waiting(&self) -> usize {
        self.checks.len()
    }

    /// Records how a check came out: a holder that passed is listed (or
    /// stays listed, for a day from now); one that failed is dropped for
    /// that blob and left alone for a while.
    pub(crate) fn finish_check(&mut self, check: &HolderCheck, passed: bool, now: Timestamp) {
        if passed {
            // A blob this node stopped answering for meanwhile is not
            // listed.
            if self.tracked_roots(now).contains(&check.root) {
                self.holders
                    .announce(check.holder, &check.address, check.root, now);
            }
            return;
        }
        self.holders.withdraw(check.holder, check.root);
        if self.failed_checks.len() >= MAX_FAILED_CHECKS {
            self.failed_checks
                .retain(|_, at| *at <= now && now.0 - at.0 < FAILED_CHECK_PAUSE_SECS);
            if self.failed_checks.len() >= MAX_FAILED_CHECKS {
                self.failed_checks.clear();
            }
        }
        self.failed_checks.insert(check.holder, now);
    }

    /// How many announcements this node keeps.
    pub(crate) fn holders_listed(&self) -> usize {
        self.holders.len()
    }

    /// Drops announcements that no longer count.
    pub(crate) fn expire_holders(&mut self, now: Timestamp) {
        self.holders.expire(now);
    }

    /// Remembers the holders a lookup named for a blob, newest first.
    pub(crate) fn remember_holders(&mut self, root: Blake3Hash, found: &[PeerAddr]) {
        // A bound on what lookups can make this node keep.
        const BLOBS: usize = 4096;
        const PER_BLOB: usize = 4;
        if found.is_empty() {
            return;
        }
        if self.remembered.len() >= BLOBS && !self.remembered.contains_key(&root) {
            self.remembered.clear();
        }
        let list = self.remembered.entry(root).or_default();
        let mut merged: Vec<String> = found.iter().map(PeerAddr::to_string).collect();
        for address in list.drain(..) {
            let known = address.parse::<PeerAddr>().ok().map(|addr| addr.id());
            if !found.iter().any(|addr| Some(addr.id()) == known) {
                merged.push(address);
            }
        }
        merged.truncate(PER_BLOB);
        *list = merged;
    }

    /// The holders remembered for a blob.
    pub(crate) fn remembered_holders(&self, root: &Blake3Hash) -> Vec<PeerAddr> {
        self.remembered
            .get(root)
            .map(|list| list.iter().filter_map(|a| a.parse().ok()).collect())
            .unwrap_or_default()
    }

    pub(crate) fn add_key(&mut self, key: PublicKey) {
        self.keys.insert(key);
    }

    /// Whether this node is where the artist's releases are made: it holds
    /// the key that signs for the artist now.
    pub(crate) fn is_authority(&self, artist: &ArtistId) -> bool {
        self.artists
            .get(artist)
            .is_some_and(|record| self.keys.contains(&record.signing_key()))
    }

    pub(crate) fn artist(&self, artist: &ArtistId) -> Option<&ArtistRecord> {
        self.artists.get(artist)
    }

    pub(crate) fn artists(&self) -> Vec<ArtistRecord> {
        self.artists.values().cloned().collect()
    }

    /// Takes in what another party holds of an artist, already checked
    /// link by link from its genesis document. If it outranks what is held
    /// here (or nothing was), it is adopted and everything held of the
    /// artist is rechecked against it.
    pub(crate) fn adopt_artist(
        &mut self,
        offered: &ArtistRecord,
        now: Timestamp,
    ) -> Result<(ProfileOutcome, Rechecked), ChainError> {
        let artist = offered.artist_id();
        let list_before = self
            .artists
            .get(&artist)
            .and_then(|held| held.endorsements())
            .map(|list| list.named().hash);
        let outcome = match self.artists.get_mut(&artist) {
            Some(held) => held.offer(offered.chain())?,
            None => {
                self.artists.insert(artist, offered.clone());
                ProfileOutcome::Adopted {
                    replaced_branch: false,
                }
            }
        };
        let mut rechecked = match outcome {
            ProfileOutcome::Adopted { .. } => self.recheck(artist, now),
            _ => Rechecked::default(),
        };
        // The list the earlier profile named, if the new one names another.
        rechecked
            .orphans
            .extend(list_before.filter(|list| !self.is_referenced(list)));
        Ok((outcome, rechecked))
    }

    /// Hands over the endorsement list an artist's profile names, and
    /// rechecks what waited for it.
    pub(crate) fn set_endorsements(
        &mut self,
        artist: ArtistId,
        list: EndorsementList,
        now: Timestamp,
    ) -> Result<Rechecked, EndorsementError> {
        self.artists
            .get_mut(&artist)
            .ok_or(EndorsementError::NotTheListNamed)?
            .set_endorsements(list)?;
        Ok(self.recheck(artist, now))
    }

    /// Brings every release of `artist` in line with the profile held:
    /// manifests and revocations whose signature no longer counts go, with
    /// the copies and blobs that only they accounted for.
    fn recheck(&mut self, artist: ArtistId, now: Timestamp) -> Rechecked {
        let mut rechecked = Rechecked::default();
        let Some(artist_record) = self.artists.get(&artist) else {
            return rechecked;
        };
        // Content of what is removed, to be orphaned unless still named.
        let mut released: Vec<Blake3Hash> = Vec::new();
        for record in self.records.values_mut() {
            if record.key().artist_id != artist {
                continue;
            }
            let before: Vec<SignedManifest> = record.manifests().to_vec();
            let was_revoked = record.is_revoked();
            let change = record.recheck(artist_record, now);
            for manifest in before.iter().filter(|m| change.removed.contains(&m.hash())) {
                released.push(manifest.hash());
                // Of a revoked release the content is gone already.
                if !was_revoked {
                    released.extend(content_of(manifest));
                }
            }
            rechecked.removed.extend(change.removed);
            rechecked
                .lifted
                .extend(change.lifted.iter().map(SignedRevocation::hash));
        }
        self.copies.retain(|id, _| {
            let keep = !rechecked.removed.contains(&id.0);
            if !keep {
                rechecked.dropped.push(*id);
            }
            keep
        });
        self.records
            .retain(|_, record| !record.manifests().is_empty() || record.is_revoked());
        released.sort_unstable();
        released.dedup();
        rechecked.orphans = released
            .into_iter()
            .filter(|root| !self.is_referenced(root))
            .collect();
        rechecked
    }

    /// Whether `manifest`'s signature counts for its artist now.
    pub(crate) fn manifest_standing(
        &self,
        manifest: &SignedManifest,
        now: Timestamp,
    ) -> Result<(), Refused> {
        let artist = manifest.key().artist_id;
        let record = self
            .artists
            .get(&artist)
            .ok_or(Refused::UnknownArtist(artist))?;
        match record.manifest_standing(manifest, now) {
            Standing::Valid => Ok(()),
            Standing::NotAuthorized => Err(Refused::NotAuthorized),
            Standing::NeedsEndorsements(named) => Err(Refused::NeedsEndorsements(named)),
        }
    }

    /// Whether `revocation`'s signature counts for its artist now.
    pub(crate) fn revocation_standing(&self, revocation: &SignedRevocation) -> Result<(), Refused> {
        let artist = revocation.key().artist_id;
        let record = self
            .artists
            .get(&artist)
            .ok_or(Refused::UnknownArtist(artist))?;
        match record.revocation_standing(revocation) {
            Standing::Valid => Ok(()),
            Standing::NotAuthorized => Err(Refused::NotAuthorized),
            Standing::NeedsEndorsements(named) => Err(Refused::NeedsEndorsements(named)),
        }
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

    /// Applies a manifest to its release's record, if its signature counts
    /// for the artist. Returns the record's verdict and the anomalies this
    /// manifest brought to light, which are also kept for reporting: two
    /// different manifests claiming one version, and audio that a release
    /// of another artist already names.
    pub(crate) fn apply_manifest(
        &mut self,
        manifest: SignedManifest,
        now: Timestamp,
    ) -> Result<(Applied, Vec<Anomaly>), Refused> {
        self.manifest_standing(&manifest, now)?;
        self.insert_manifest(manifest)
    }

    /// Takes back a manifest this node accepted before it last stopped.
    /// Unlike a new one, it is also kept while only a missing endorsement
    /// list can say whether its signature counts: that is how the record
    /// stood when the node stopped, and nothing of the release is served
    /// or played until the list is here.
    pub(crate) fn restore_manifest(
        &mut self,
        manifest: SignedManifest,
        now: Timestamp,
    ) -> Result<(), Refused> {
        match self.manifest_standing(&manifest, now) {
            Ok(()) | Err(Refused::NeedsEndorsements(_)) => {
                self.insert_manifest(manifest).map(|_| ())
            }
            Err(refused) => Err(refused),
        }
    }

    fn insert_manifest(
        &mut self,
        manifest: SignedManifest,
    ) -> Result<(Applied, Vec<Anomaly>), Refused> {
        let key = manifest.key();
        let applied = self
            .records
            .entry(key)
            .or_insert_with(|| ReleaseRecord::new(key))
            .apply_manifest(manifest.clone())
            .map_err(Refused::Release)?;
        let mut anomalies: Vec<Anomaly> = applied.anomaly.into_iter().collect();
        if applied.outcome == ManifestOutcome::Accepted {
            for root in audio_of(&manifest) {
                let other = self
                    .records
                    .values()
                    .filter(|record| record.key().artist_id != key.artist_id)
                    .find(|record| {
                        let mut named = record.manifests().iter().flat_map(audio_of);
                        named.any(|blob| blob == root)
                    });
                if let Some(other) = other {
                    anomalies.push(Anomaly::DuplicateAudio {
                        blake3_root: root,
                        artists: [other.key().artist_id, key.artist_id],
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

    /// Applies a revocation, if its signature counts for the artist: the
    /// release is revoked, its copies are dropped, and its blobs are handed
    /// back for deletion unless a release that still stands names them too.
    ///
    /// `restoring` is for a revocation this node accepted before it last
    /// stopped. Like a manifest then, it is also kept while only a missing
    /// endorsement list can say whether its signature counts; the release
    /// stays revoked in the meantime, as it was.
    pub(crate) fn apply_revocation(
        &mut self,
        revocation: SignedRevocation,
        restoring: bool,
    ) -> Result<Revoked, Refused> {
        match self.revocation_standing(&revocation) {
            Err(Refused::NeedsEndorsements(_)) if restoring => {}
            standing => standing?,
        }
        let key = revocation.key();
        let new = self
            .records
            .entry(key)
            .or_insert_with(|| ReleaseRecord::new(key))
            .apply_revocation(revocation)
            .map_err(Refused::Release)?;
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
    /// held in a record, content of a release that still stands, or an
    /// endorsement list in use. Such a blob must not be deleted on behalf
    /// of anything else.
    pub(crate) fn is_referenced(&self, root: &Blake3Hash) -> bool {
        self.is_endorsement_list(root)
            || self.records.values().any(|record| {
                let mut manifests = record.manifests().iter();
                manifests.any(|manifest| {
                    manifest.hash() == *root
                        || (!record.is_revoked() && content_of(manifest).any(|blob| blob == *root))
                })
            })
    }

    /// Whether the blob is the endorsement list of an artist's profile as
    /// held here.
    fn is_endorsement_list(&self, root: &Blake3Hash) -> bool {
        self.artists.values().any(|artist| {
            artist
                .endorsements()
                .is_some_and(|list| list.named().hash == *root)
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

    /// Whether every manifest the record holds is signed for the artist as
    /// the profile held says. Not so only in between: a new profile names
    /// an endorsement list that has not arrived. Then nothing of the
    /// release is served or played.
    fn in_good_standing(&self, record: &ReleaseRecord, now: Timestamp) -> bool {
        record
            .manifests()
            .iter()
            .all(|manifest| self.manifest_standing(manifest, now).is_ok())
    }

    /// The context core needs to judge a copy of this release. The artist's
    /// own node is where revocations of its releases are made, so its check
    /// is always fresh. Any other node has only what a remote peer last
    /// answered for this very release.
    fn context<'a>(&self, record: &'a ReleaseRecord, now: Timestamp) -> CopyContext<'a> {
        let authoritative = self.is_origin_for(&record.key().artist_id);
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

    /// Whether fetching for a copy can go straight on: the copy is kept,
    /// its release is released, on air, in good standing, not revoked, and
    /// the last revocation check is fresh. Otherwise the manifest, the
    /// artist and the revocation have to be asked about first.
    pub(crate) fn ready_to_fetch(
        &self,
        manifest_hash: Blake3Hash,
        bitrate: u32,
        now: Timestamp,
    ) -> bool {
        let Some(copy) = self.copies.get(&(manifest_hash, bitrate)) else {
            return false;
        };
        self.records.get(&copy.key()).is_some_and(|record| {
            self.in_good_standing(record, now) && copy.serving_allowed(&self.context(record, now))
        })
    }

    /// Whether the bytes in `range` of a track of a copy may be played
    /// right now: core's rule for every verification chunk the range
    /// touches, and the release in good standing with its artist's
    /// profile. An empty range may never be played.
    pub(crate) fn may_play(
        &self,
        manifest_hash: Blake3Hash,
        bitrate: u32,
        track: usize,
        range: &std::ops::Range<u64>,
        now: Timestamp,
    ) -> bool {
        let Some(copy) = self.copies.get(&(manifest_hash, bitrate)) else {
            return false;
        };
        let Some(record) = self.records.get(&copy.key()) else {
            return false;
        };
        if range.start >= range.end || !self.in_good_standing(record, now) {
            return false;
        }
        let context = self.context(record, now);
        let chunk = supersonic_core::chunk::CHUNK_SIZE;
        (range.start / chunk..=(range.end - 1) / chunk)
            .all(|index| copy.may_play_chunk(track, index, &context))
    }

    pub(crate) fn copy_state(
        &self,
        manifest_hash: Blake3Hash,
        bitrate: u32,
        now: Timestamp,
    ) -> Option<CopyState> {
        let copy = self.copies.get(&(manifest_hash, bitrate))?;
        let record = self.records.get(&copy.key())?;
        Some(self.state_of(copy, record, now))
    }

    /// The state of a copy. Core judges it against the release record; on
    /// top of that, a copy that core would play is only held while a
    /// manifest of its release is not known to be signed for the artist.
    fn state_of(&self, copy: &LocalCopy, record: &ReleaseRecord, now: Timestamp) -> CopyState {
        match copy.state(&self.context(record, now)) {
            CopyState::Playable if !self.in_good_standing(record, now) => CopyState::Verified,
            state => state,
        }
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
    /// Before any of that: nothing of a release is served while one of its
    /// manifests is not known to be signed for the artist (a profile names
    /// an endorsement list that is not here yet). And one more kind of blob
    /// is served: the endorsement list of an artist's profile as held here,
    /// which is public and which whoever got the profile from this node
    /// needs next.
    ///
    /// Anything this node cannot place is refused.
    pub(crate) fn may_serve(&self, root: &Blake3Hash, now: Timestamp) -> bool {
        // (named as audio by, allowed to be served as audio by): the
        // artists this node is the origin for, and everyone else.
        let (mut own, mut others) = ((false, false), (false, false));
        for record in self.records.values() {
            let side = if self.is_origin_for(&record.key().artist_id) {
                &mut own
            } else {
                &mut others
            };
            let good = self.in_good_standing(record, now);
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
                    side.1 |= good
                        && self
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
        if self.is_endorsement_list(root) {
            return true;
        }
        self.records.values().any(|record| {
            record.manifests().iter().any(|manifest| {
                manifest.hash() == *root
                    || (manifest.manifest().artwork.blake3_root == *root
                        && !record.is_revoked()
                        && self.in_good_standing(record, now)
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
                        .map(|copy| (copy.bitrate(), self.state_of(copy, record, now)))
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
