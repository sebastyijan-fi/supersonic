//! The node's in-memory view: release records and local copies, and the
//! serve gate that is derived from them.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use supersonic_core::copy::{CopyContext, CopyState, LocalCopy};
use supersonic_core::feed::{
    self, Catalogue, CatalogueArtist, CatalogueRelease, FeedKind, ServerProfile,
};
use supersonic_core::holders::{self, HolderTable, Request};
use supersonic_core::identity::{
    ArtistRecord, ChainError, Endorsed, EndorsementError, EndorsementList, ProfileOutcome, Standing,
};
use supersonic_core::manifest::SignedManifest;
use supersonic_core::operator;
use supersonic_core::pairing::{self, Answer, PairingOffer, PushState, Refusal};
use supersonic_core::release::{Anomaly, Applied, ManifestOutcome, ReleaseError, ReleaseRecord};
use supersonic_core::revocation::SignedRevocation;
use supersonic_core::types::{ArtistId, Blake3Hash, PublicKey, ReleaseKey, Signature, Timestamp};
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
    /// Where the holder was seen to be, not where it said it is.
    pub(crate) address: String,
    pub(crate) root: Blake3Hash,
    source: Source,
}

/// Whom a limit is counted against. Keys cost nothing to make, so a
/// limit per key bounds an honest device and nobody else: where the
/// transport saw a network address, the limit is on that (a whole IPv4
/// address, the /64 of an IPv6 one). A peer seen only through a relay
/// is counted by its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Source {
    V4([u8; 4]),
    V6([u8; 8]),
    Device(PublicKey),
}

impl Source {
    pub(crate) fn of(peer: &PeerAddr) -> Self {
        let lowest = peer.direct().iter().map(std::net::SocketAddr::ip).min();
        match lowest {
            Some(std::net::IpAddr::V4(ip)) => Source::V4(ip.octets()),
            Some(std::net::IpAddr::V6(ip)) => {
                let mut prefix = [0; 8];
                prefix.copy_from_slice(&ip.octets()[..8]);
                Source::V6(prefix)
            }
            None => Source::Device(peer.id()),
        }
    }
}

/// Most checks waiting in all. An announcement that finds the queue full
/// is dropped; the device announces again on its next refresh.
const MAX_CHECKS: usize = 8192;
/// Most checks waiting for one source: one request's worth.
const MAX_CHECKS_PER_DEVICE: usize = holders::MAX_ROOTS_PER_REQUEST;
/// Most checks of one source made at once: what a source that answers
/// slowly, under however many keys, can keep busy.
const MAX_CHECKS_AT_ONCE_PER_SOURCE: usize = 2;
/// How long a device that failed a check is left alone.
const FAILED_CHECK_PAUSE_SECS: u64 = 10 * 60;
/// Most devices remembered as having failed.
const MAX_FAILED_CHECKS: usize = 1 << 16;

/// Something a paired device told this origin to do, waiting to be done.
pub(crate) enum OriginWork {
    /// Take in what is known of an artist.
    Artist(ArtistRecord),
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
/// Most things waiting to be done for paired devices, pushes apart.
const MAX_ORIGIN_WORK: usize = 256;
/// Most pushed releases whose outcome is remembered. More than all
/// devices together can have under way, so there is always an outcome
/// to forget when room is needed.
const MAX_PUSHES: usize = 4096;
/// Most pushes one device can have under way.
pub(crate) const MAX_PUSHES_IN_FLIGHT: usize = 16;
/// How long the outcome of a push is remembered.
const PUSH_OUTCOME_SECS: u64 = 7 * 24 * 60 * 60;

/// How far a release a device pushed is, and since when.
struct Push {
    state: PushState,
    at: Timestamp,
}

/// Something to tell an artist's origins when there is time: playing
/// does not wait for it.
pub(crate) enum Tell {
    /// That this node holds some of the tracks of a copy.
    Announce {
        manifest: Blake3Hash,
        bitrate: u32,
        trackers: Vec<PeerAddr>,
    },
    /// That a holder the origins named gave nothing of a blob.
    Report {
        root: Blake3Hash,
        holder: PublicKey,
        trackers: Vec<PeerAddr>,
    },
}

/// Most things waiting to be told. When there are more, the oldest is
/// dropped: announcing again later renews.
const MAX_TO_TELL: usize = 256;

/// An invite as the server keeps it: the hash of its token, never the
/// token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Invite {
    pub(crate) hash: Blake3Hash,
    pub(crate) note: String,
    pub(crate) quota_bytes: u64,
    pub(crate) expires_at: Timestamp,
    pub(crate) redeemed_by: Option<ArtistId>,
}

impl Invite {
    pub(crate) fn id(&self) -> operator::InviteId {
        self.hash.as_bytes()[..8].try_into().expect("8 of 32 bytes")
    }
}

fn hex8(id: &operator::InviteId) -> String {
    id.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What answering an admin request left to be written down.
pub(crate) struct AdminChanges {
    pub(crate) operators: bool,
    pub(crate) invites: bool,
    pub(crate) profile: Option<ServerProfile>,
    pub(crate) log: Vec<String>,
}

/// A pairing just made, to be written down before it is confirmed.
pub(crate) struct NewPairing {
    pub(crate) artist: ArtistId,
    pub(crate) device: PublicKey,
    /// The device that spoke for the artist until now.
    replaced: Option<PublicKey>,
}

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
    budget: holders::Budget<Source>,
    /// Announcements not yet listed: the announcer is checked first.
    checks: VecDeque<HolderCheck>,
    /// How many checks each source has waiting.
    checks_of: HashMap<Source, usize>,
    /// How many checks of each source are being made now.
    checking: HashMap<Source, usize>,
    /// Devices that failed a check, and when: they are not checked again
    /// for a while. By device, not by source: people behind one address
    /// do not answer for each other.
    failed_checks: HashMap<PublicKey, Timestamp>,
    /// Which releases have a manifest that names a blob (as audio, as
    /// artwork, or as the manifest itself), so that deciding about one
    /// blob does not mean reading every release. Kept in step with
    /// `records` by everything that changes them.
    named_by: HashMap<Blake3Hash, Vec<ReleaseKey>>,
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
    /// What this server says of itself in its catalogue.
    server_profile: Option<ServerProfile>,
    /// The standing offer to become this server's operator.
    operator_offer: Option<PairingOffer>,
    /// The network keys of the apps that administer this server.
    operators: HashSet<PublicKey>,
    operators_changed: bool,
    invites: Vec<Invite>,
    invites_changed: bool,
    /// A profile an operator set, to be written down and taken up.
    new_profile: Option<ServerProfile>,
    /// What operators did, to be appended to the log.
    admin_log: Vec<String>,
    /// As an origin: per artist, the device that speaks for the artist.
    paired_devices: HashMap<ArtistId, PublicKey>,
    /// As an artist's device: per artist, the origins paired with.
    paired_origins: HashMap<ArtistId, Vec<PeerAddr>>,
    /// As an origin: what paired devices have asked for, in order,
    /// pushes apart.
    work: VecDeque<OriginWork>,
    /// As an origin: the pushed releases not yet being fetched.
    fetches: VecDeque<OriginWork>,
    /// As an origin: how many releases are being fetched from each
    /// device now, and which.
    fetching_from: HashMap<PublicKey, usize>,
    fetching: HashSet<Blake3Hash>,
    /// As an origin: how far each pushed release is, by the device that
    /// pushed it. What one device pushed is nothing another can see or
    /// change.
    pushes: HashMap<(PublicKey, Blake3Hash), Push>,
    /// As an origin: a pairing made by the request just answered.
    new_pairing: Option<NewPairing>,
    /// As an origin: the catalogue this node serves, as its signed head
    /// and the root of its body.
    catalogue: Option<(Vec<u8>, Blake3Hash)>,
    /// Whether anything a catalogue is made from may have changed since
    /// one was last made.
    hosted_changed: bool,
    /// The highest sequence seen of each catalogue read. In memory only.
    feeds_seen: HashMap<PublicKey, u64>,
    /// What is waiting to be told to origins.
    to_tell: VecDeque<Tell>,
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
            named_by: HashMap::new(),
            checks: VecDeque::new(),
            checks_of: HashMap::new(),
            checking: HashMap::new(),
            failed_checks: HashMap::new(),
            lookups: 0,
            remembered: HashMap::new(),
            started_at: None,
            offer: None,
            server_profile: None,
            operator_offer: None,
            operators: HashSet::new(),
            operators_changed: false,
            invites: Vec::new(),
            invites_changed: false,
            new_profile: None,
            admin_log: Vec::new(),
            paired_devices: HashMap::new(),
            paired_origins: HashMap::new(),
            work: VecDeque::new(),
            fetches: VecDeque::new(),
            fetching_from: HashMap::new(),
            fetching: HashSet::new(),
            pushes: HashMap::new(),
            new_pairing: None,
            catalogue: None,
            hosted_changed: true,
            feeds_seen: HashMap::new(),
            to_tell: VecDeque::new(),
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
        self.hosted_changed = true;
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

    /// Notes something to tell origins later. An announcement of a copy
    /// that is already waiting replaces it.
    pub(crate) fn tell_later(&mut self, tell: Tell) {
        if let Tell::Announce {
            manifest, bitrate, ..
        } = &tell
        {
            self.to_tell.retain(|waiting| {
                !matches!(waiting, Tell::Announce { manifest: m, bitrate: b, .. }
                    if m == manifest && b == bitrate)
            });
        }
        if self.to_tell.len() >= MAX_TO_TELL {
            self.to_tell.pop_front();
        }
        self.to_tell.push_back(tell);
    }

    pub(crate) fn take_tell(&mut self) -> Option<Tell> {
        self.to_tell.pop_front()
    }

    pub(crate) fn take_work(&mut self) -> Option<OriginWork> {
        self.work.pop_front()
    }

    /// The next pushed release to fetch: the earliest one of the device
    /// that has the fewest being fetched now, so that one device's pushes
    /// do not hold up another's. A release that is being fetched for
    /// someone else waits for that to end.
    pub(crate) fn take_fetch(&mut self) -> Option<OriginWork> {
        let busy = |work: &OriginWork| match work {
            OriginWork::Fetch {
                manifest, device, ..
            } => (!self.fetching.contains(manifest))
                .then(|| self.fetching_from.get(device).copied().unwrap_or(0)),
            _ => None,
        };
        let index = (0..self.fetches.len())
            .filter_map(|index| busy(&self.fetches[index]).map(|busy| (busy, index)))
            .min()?
            .1;
        let work = self.fetches.remove(index)?;
        if let OriginWork::Fetch {
            manifest, device, ..
        } = &work
        {
            self.fetching.insert(*manifest);
            *self.fetching_from.entry(*device).or_default() += 1;
        }
        Some(work)
    }

    /// Records how the fetch of a pushed release ended.
    pub(crate) fn finish_fetch(
        &mut self,
        device: PublicKey,
        manifest: Blake3Hash,
        state: PushState,
        now: Timestamp,
    ) {
        self.fetching.remove(&manifest);
        if let Some(count) = self.fetching_from.get_mut(&device) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.fetching_from.remove(&device);
            }
        }
        if let Some(push) = self.pushes.get_mut(&(device, manifest)) {
            *push = Push { state, at: now };
        }
    }

    /// Makes room for one more push: outcomes older than
    /// [`PUSH_OUTCOME_SECS`] go, then the oldest outcome. A push under
    /// way is never forgotten.
    fn make_room_for_push(&mut self, now: Timestamp) {
        if self.pushes.len() < MAX_PUSHES {
            return;
        }
        let done = |push: &Push| push.state != PushState::Fetching;
        self.pushes
            .retain(|_, push| !done(push) || now.0.saturating_sub(push.at.0) < PUSH_OUTCOME_SECS);
        if self.pushes.len() < MAX_PUSHES {
            return;
        }
        let oldest = self
            .pushes
            .iter()
            .filter(|(_, push)| done(push))
            .min_by_key(|((device, manifest), push)| (push.at, *device, *manifest))
            .map(|(key, _)| *key);
        if let Some(oldest) = oldest {
            self.pushes.remove(&oldest);
        }
    }

    /// The pairing the request just answered made, if it made one: the
    /// caller writes it down before the answer goes out.
    pub(crate) fn take_new_pairing(&mut self) -> Option<NewPairing> {
        self.new_pairing.take()
    }

    /// Takes back a pairing that could not be written down.
    pub(crate) fn undo_pairing(&mut self, pairing: &NewPairing) {
        self.hosted_changed = true;
        match pairing.replaced {
            Some(device) => self.paired_devices.insert(pairing.artist, device),
            None => self.paired_devices.remove(&pairing.artist),
        };
    }

    /// Lets a device speak for an artist, once the code or the invite it
    /// came with has been found good: checks the artist's identity and
    /// the pairing statement, and records the pairing to be written
    /// down.
    fn admit(
        &mut self,
        asker: &PublicKey,
        me: &PublicKey,
        chain: &[u8],
        signature: &Signature,
        full: bool,
    ) -> Result<ArtistId, Refusal> {
        let Ok(offered) = ArtistRecord::from_message(chain) else {
            return Err(Refusal::Invalid);
        };
        let artist = offered.artist_id();
        // The key that must have signed is the artist's current one as
        // far as this node can tell: what it already holds counts, so
        // that an old chain does not bring an old key back.
        let mut known = self
            .artists
            .get(&artist)
            .cloned()
            .unwrap_or(offered.clone());
        if known.offer(offered.chain()).is_err() {
            return Err(Refusal::Invalid);
        }
        let signer = known.signing_key();
        if !pairing::pairing_is_signed(&signer, me, asker, &artist, signature) {
            return Err(Refusal::Invalid);
        }
        let new = !self.paired_devices.contains_key(&artist);
        if full || (new && self.paired_devices.len() >= MAX_PAIRED_ARTISTS) {
            return Err(Refusal::Busy);
        }
        self.hosted_changed = true;
        let replaced = self.paired_devices.insert(artist, *asker);
        self.work.push_back(OriginWork::Artist(offered));
        self.new_pairing = Some(NewPairing {
            artist,
            device: *asker,
            replaced,
        });
        Ok(artist)
    }

    /// Answers an operator's app, or an invited artist's device
    /// (`docs/spec/origin.md`, section 7). `None` for what is no such
    /// request. `random` is fresh randomness, for a token.
    pub(crate) fn answer_admin(
        &mut self,
        from: &PeerAddr,
        request: &[u8],
        now: Timestamp,
        random: &[u8; 32],
    ) -> Option<Vec<u8>> {
        use operator::{Answer, Refusal, Request};
        let asker = from.id();
        let me = self.me?;
        let request = Request::decode(request).ok()?;
        let refuse = |why| Some(Answer::Refused(why).encode());
        let who = asker.to_string();
        let who = &who[..16.min(who.len())];
        match request {
            Request::PairOperator { code } => {
                let Some(offer) = self.operator_offer.as_mut() else {
                    return refuse(Refusal::BadCode);
                };
                // A try at a code that is no longer open is not worth a
                // line: the log is not for filling from outside.
                let open = offer.is_open(now);
                if !offer.check(&code, now) {
                    if !open {
                        return refuse(Refusal::BadCode);
                    }
                    self.admin_log
                        .push(format!("{} - a wrong operator code from {who}", now.0));
                    return refuse(Refusal::BadCode);
                }
                if !self.operators.contains(&asker)
                    && self.operators.len() >= operator::MAX_OPERATORS
                {
                    return refuse(Refusal::Busy);
                }
                offer.close();
                self.operators.insert(asker);
                self.operators_changed = true;
                self.admin_log
                    .push(format!("{} {who} became an operator", now.0));
                Some(Answer::Ok.encode())
            }
            Request::Redeem {
                token,
                chain,
                signature,
            } => {
                let id = operator::invite_id(&token);
                let hash = Blake3Hash::of(&token);
                let open = self.invites.iter().position(|invite| {
                    invite.hash == hash && invite.redeemed_by.is_none() && now < invite.expires_at
                });
                let Some(at) = open else {
                    return refuse(Refusal::BadInvite);
                };
                let full = self.work.len() >= MAX_ORIGIN_WORK;
                let artist = match self.admit(&asker, &me, &chain, &signature, full) {
                    Ok(artist) => artist,
                    Err(pairing::Refusal::Busy) => return refuse(Refusal::Busy),
                    Err(_) => return refuse(Refusal::Invalid),
                };
                self.invites[at].redeemed_by = Some(artist);
                self.invites_changed = true;
                self.admin_log.push(format!(
                    "{} invite {} was used by artist {artist}",
                    now.0,
                    hex8(&id)
                ));
                Some(Answer::Ok.encode())
            }
            _ if !self.operators.contains(&asker) => refuse(Refusal::NotOperator),
            Request::SetProfile(profile) => {
                self.admin_log
                    .push(format!("{} {who} set the server's profile", now.0));
                self.new_profile = Some(profile);
                Some(Answer::Ok.encode())
            }
            Request::CreateInvite {
                note,
                quota_bytes,
                ttl_secs,
            } => {
                // Used and lapsed invites make room first, oldest first.
                self.invites
                    .retain(|invite| invite.redeemed_by.is_some() || now < invite.expires_at);
                if self.invites.len() >= operator::MAX_INVITES {
                    return refuse(Refusal::Busy);
                }
                let expires_at = Timestamp(now.0.saturating_add(ttl_secs));
                self.invites.push(Invite {
                    hash: Blake3Hash::of(random),
                    note,
                    quota_bytes,
                    expires_at,
                    redeemed_by: None,
                });
                self.invites_changed = true;
                self.admin_log.push(format!(
                    "{} {who} made invite {}",
                    now.0,
                    hex8(&operator::invite_id(random))
                ));
                Some(
                    Answer::Invite {
                        token: *random,
                        expires_at,
                    }
                    .encode(),
                )
            }
            Request::Invites => {
                let invites = self
                    .invites
                    .iter()
                    .map(|invite| operator::InviteInfo {
                        id: invite.id(),
                        note: invite.note.clone(),
                        quota_bytes: invite.quota_bytes,
                        expires_at: invite.expires_at,
                        redeemed_by: invite.redeemed_by,
                    })
                    .collect();
                Some(Answer::Invites(invites).encode())
            }
            Request::RevokeInvite { id } => {
                // Only one not yet used: who used one is a member, and
                // is removed as a member, not by the invite.
                let before = self.invites.len();
                self.invites
                    .retain(|invite| invite.id() != id || invite.redeemed_by.is_some());
                if self.invites.len() == before {
                    return refuse(Refusal::BadInvite);
                }
                self.invites_changed = true;
                self.admin_log
                    .push(format!("{} {who} revoked invite {}", now.0, hex8(&id)));
                Some(Answer::Ok.encode())
            }
            Request::Overview => {
                let mut artists: Vec<operator::HostedArtist> = self
                    .paired_devices
                    .keys()
                    .map(|artist| {
                        let mut hosted = operator::HostedArtist {
                            artist: *artist,
                            name: self
                                .artists
                                .get(artist)
                                .and_then(ArtistRecord::head)
                                .map(|head| head.profile().name.clone())
                                .unwrap_or_default(),
                            releases: 0,
                            complete: 0,
                            bytes: 0,
                        };
                        for record in self.records.values() {
                            if record.key().artist_id != *artist || record.is_revoked() {
                                continue;
                            }
                            let Some(manifest) = record.latest() else {
                                continue;
                            };
                            hosted.releases += 1;
                            if self.holds_whole(manifest) {
                                hosted.complete += 1;
                                let body = manifest.manifest();
                                hosted.bytes += body.artwork.size
                                    + body
                                        .tracks
                                        .iter()
                                        .flat_map(|track| track.renditions.iter())
                                        .map(|rendition| rendition.size)
                                        .sum::<u64>();
                            }
                        }
                        hosted
                    })
                    .collect();
                artists.sort_by_key(|artist| artist.artist);
                let overview = operator::Overview {
                    version: env!("CARGO_PKG_VERSION").to_owned(),
                    now,
                    started_at: self.started_at.unwrap_or(now),
                    profile: self.server_profile.clone(),
                    artists,
                };
                Some(Answer::Overview(overview).encode())
            }
        }
    }

    /// Opens a new offer to become this server's operator, replacing
    /// any earlier one, and returns its code.
    pub(crate) fn offer_operator(&mut self, random: &[u8; 32], now: Timestamp) -> String {
        let offer = PairingOffer::lasting(random, now, operator::OPERATOR_CODE_TTL_SECS);
        let code = pairing::display_code(offer.code());
        self.operator_offer = Some(offer);
        code
    }

    pub(crate) fn operators(&self) -> Vec<PublicKey> {
        let mut operators: Vec<PublicKey> = self.operators.iter().copied().collect();
        operators.sort_by_key(|key| *key.as_bytes());
        operators
    }

    pub(crate) fn set_operators(&mut self, operators: Vec<PublicKey>) {
        self.operators = operators.into_iter().collect();
    }

    pub(crate) fn invites(&self) -> Vec<Invite> {
        self.invites.clone()
    }

    pub(crate) fn set_invites(&mut self, invites: Vec<Invite>) {
        self.invites = invites;
    }

    /// What answering an admin request left to be written down.
    pub(crate) fn take_admin_changes(&mut self) -> AdminChanges {
        AdminChanges {
            operators: std::mem::take(&mut self.operators_changed),
            invites: std::mem::take(&mut self.invites_changed),
            profile: self.new_profile.take(),
            log: std::mem::take(&mut self.admin_log),
        }
    }

    /// As an origin: what this node hosts, as a catalogue lists it (ADR
    /// 0024): for each artist it is paired with, the latest version of
    /// each release that is not revoked and is held whole. A release
    /// whose date has not come is listed too.
    pub(crate) fn hosted(&self) -> Catalogue {
        let mut artists = Vec::new();
        for artist in self.paired_devices.keys() {
            // Without a profile there is no name to list under.
            let Some(profile) = self.artists.get(artist).and_then(ArtistRecord::head) else {
                continue;
            };
            let releases = self
                .records
                .values()
                .filter(|record| record.key().artist_id == *artist && !record.is_revoked())
                .filter_map(|record| record.latest())
                .filter(|manifest| self.holds_whole(manifest))
                .map(|manifest| CatalogueRelease {
                    release: manifest.key().release_id,
                    manifest_hash: manifest.hash(),
                    version: manifest.version(),
                    release_at: manifest.release_at(),
                    title: manifest.manifest().title.clone(),
                    tags: Vec::new(),
                })
                .collect();
            artists.push(CatalogueArtist {
                artist: *artist,
                name: profile.profile().name.clone(),
                releases,
            });
        }
        let mut catalogue = Catalogue {
            artists,
            profile: self.server_profile.clone(),
        };
        catalogue.sort();
        catalogue
    }

    pub(crate) fn server_profile(&self) -> Option<ServerProfile> {
        self.server_profile.clone()
    }

    pub(crate) fn set_server_profile(&mut self, profile: Option<ServerProfile>) {
        if self.server_profile != profile {
            self.server_profile = profile;
            self.hosted_changed = true;
        }
    }

    /// Whether what a catalogue is made from may have changed since
    /// this was last asked.
    pub(crate) fn take_hosted_changed(&mut self) -> bool {
        std::mem::take(&mut self.hosted_changed)
    }

    /// The root of the body of the catalogue served now.
    pub(crate) fn catalogue_root(&self) -> Option<Blake3Hash> {
        self.catalogue.as_ref().map(|(_, root)| *root)
    }

    pub(crate) fn set_catalogue(&mut self, signed_head: Vec<u8>, body: Blake3Hash) {
        self.catalogue = Some((signed_head, body));
    }

    /// Answers a request for a feed's head: this node's own catalogue,
    /// and nothing else.
    pub(crate) fn answer_feed(&self, request: &[u8]) -> Option<Vec<u8>> {
        let (kind, key) = feed::decode_request(request).ok()?;
        let (head, _) = self.catalogue.as_ref()?;
        (kind == FeedKind::Catalogue && Some(key) == self.me).then(|| head.clone())
    }

    /// Notes a catalogue's sequence. `false`: a higher one was seen from
    /// that key before, so this one is an old list.
    pub(crate) fn note_feed(&mut self, key: PublicKey, sequence: u64) -> bool {
        let seen = self.feeds_seen.entry(key).or_insert(sequence);
        if sequence < *seen {
            return false;
        }
        *seen = sequence;
        true
    }

    /// Whether every rendition of every track of a manifest is held
    /// whole.
    fn holds_whole(&self, manifest: &SignedManifest) -> bool {
        let mut bitrates: Vec<u32> = manifest
            .manifest()
            .tracks
            .iter()
            .flat_map(|track| track.renditions.iter().map(|r| r.bitrate))
            .collect();
        bitrates.sort_unstable();
        bitrates.dedup();
        !bitrates.is_empty()
            && bitrates.iter().all(|bitrate| {
                self.copies
                    .get(&(manifest.hash(), *bitrate))
                    .is_some_and(LocalCopy::is_complete)
            })
    }

    /// Answers one request on the origin protocol from the device whose
    /// key the transport authenticated. Nothing here touches the disk or
    /// the network: what a request asks for is checked, queued, and done
    /// by the node (`Node::process_origin_work`).
    pub(crate) fn answer_origin(
        &mut self,
        from: &PeerAddr,
        request: &[u8],
        now: Timestamp,
    ) -> Option<Vec<u8>> {
        let asker = &from.id();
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
                if let Err(why) = self.admit(asker, &me, &chain, &signature, full) {
                    return refuse(why);
                }
                if let Some(offer) = self.offer.as_mut() {
                    offer.close();
                }
                Some(Answer::Ok.encode())
            }
            pairing::Request::Push { manifest, address } => {
                if !self.paired_devices.values().any(|device| device == asker) {
                    return refuse(Refusal::NotPaired);
                }
                // The address a device gives must be its own. It is not
                // where the release is fetched from: that is where this
                // request came from, as the transport saw it, so that no
                // device can point this node at anyone else.
                if !address
                    .parse::<PeerAddr>()
                    .is_ok_and(|named| named.id() == *asker)
                {
                    return refuse(Refusal::Invalid);
                }
                let key = (*asker, manifest);
                let under_way = |push: &Push| push.state == PushState::Fetching;
                if self.pushes.get(&key).is_some_and(under_way) {
                    return Some(Answer::Ok.encode());
                }
                // Whether the release is of an artist the device speaks
                // for is known only once its manifest is here; until
                // then the device is held to a number of its own.
                let in_flight = self
                    .pushes
                    .iter()
                    .filter(|((device, _), push)| device == asker && under_way(push))
                    .count();
                if in_flight >= MAX_PUSHES_IN_FLIGHT {
                    return refuse(Refusal::Busy);
                }
                self.make_room_for_push(now);
                self.pushes.insert(
                    key,
                    Push {
                        state: PushState::Fetching,
                        at: now,
                    },
                );
                self.fetches.push_back(OriginWork::Fetch {
                    manifest,
                    source: from.clone(),
                    device: *asker,
                });
                Some(Answer::Ok.encode())
            }
            pairing::Request::Status { manifest } => {
                if !self.paired_devices.values().any(|device| device == asker) {
                    return refuse(Refusal::NotPaired);
                }
                // What this device pushed, as far as it got. Of what it
                // did not push it is told only what it could see for
                // itself: whether a release of an artist it speaks for
                // is here whole.
                let pushed = self.pushes.get(&(*asker, manifest));
                let state = match pushed {
                    Some(push) => push.state.clone(),
                    None => self
                        .manifest(&manifest)
                        .filter(|known| self.speaks_for(asker, &known.key().artist_id))
                        .filter(|known| self.holds_whole(known))
                        .map_or(PushState::Unknown, |_| PushState::Held),
                };
                Some(Answer::Status(state).encode())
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
                    complete += u64::from(self.holds_whole(manifest));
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
        self.naming(root).any(|record| {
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

    /// Whether this node answers lookups for a blob and takes
    /// announcements of it: the audio of a release of an artist it
    /// tracks, as far as other nodes may serve it now (released, not
    /// revoked, in good standing).
    fn tracks(&self, root: &Blake3Hash, now: Timestamp) -> bool {
        self.naming(root).any(|record| {
            !record.is_revoked()
                && self.tracks_artist(&record.key().artist_id)
                && self.in_good_standing(record, now)
                && record.manifests().iter().any(|manifest| {
                    now >= manifest.release_at() && audio_of(manifest).any(|blob| blob == *root)
                })
        })
    }

    /// The releases that have a manifest naming `root`, in any role.
    fn naming(&self, root: &Blake3Hash) -> impl Iterator<Item = &ReleaseRecord> {
        self.named_by
            .get(root)
            .into_iter()
            .flatten()
            .filter_map(|key| self.records.get(key))
    }

    /// The blobs a release's manifests name, in any role.
    fn named_in(record: Option<&ReleaseRecord>) -> HashSet<Blake3Hash> {
        record
            .into_iter()
            .flat_map(|record| record.manifests())
            .flat_map(|manifest| content_of(manifest).chain([manifest.hash()]))
            .collect()
    }

    /// Brings the index in step with one release whose manifests may
    /// have changed; `before` is what they named until now.
    fn reindex(&mut self, key: ReleaseKey, before: &HashSet<Blake3Hash>) {
        let after = Self::named_in(self.records.get(&key));
        for blob in before.difference(&after) {
            if let Some(keys) = self.named_by.get_mut(blob) {
                keys.retain(|known| *known != key);
                if keys.is_empty() {
                    self.named_by.remove(blob);
                }
            }
        }
        for blob in after.difference(before) {
            let keys = self.named_by.entry(*blob).or_default();
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        debug_assert!(self.index_holds());
    }

    /// What [`State::named_by`] has to be, from the records.
    fn index_of(
        records: &HashMap<ReleaseKey, ReleaseRecord>,
    ) -> HashMap<Blake3Hash, Vec<ReleaseKey>> {
        let mut index: HashMap<Blake3Hash, Vec<ReleaseKey>> = HashMap::new();
        for record in records.values() {
            for blob in Self::named_in(Some(record)) {
                index.entry(blob).or_default().push(record.key());
            }
        }
        index
    }

    /// The index is what the records say. Checked wherever records
    /// change, in builds with assertions.
    fn index_holds(&self) -> bool {
        let sorted = |index: &HashMap<Blake3Hash, Vec<ReleaseKey>>| {
            let mut all: Vec<(Blake3Hash, ReleaseKey)> = index
                .iter()
                .flat_map(|(blob, keys)| keys.iter().map(|key| (*blob, *key)))
                .collect();
            all.sort_unstable_by_key(|(blob, key)| {
                (
                    *blob.as_bytes(),
                    *key.artist_id.as_bytes(),
                    *key.release_id.as_bytes(),
                )
            });
            all
        };
        sorted(&self.named_by) == sorted(&Self::index_of(&self.records))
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
        from: &PeerAddr,
        request: &[u8],
        now: Timestamp,
    ) -> Option<Vec<u8>> {
        let asker = &from.id();
        let source = Source::of(from);
        match Request::decode(request).ok()? {
            Request::Announce { address, roots } => {
                let named: PeerAddr = address.parse().ok()?;
                if named.id() != *asker {
                    return None;
                }
                // Where the announcer says it is counts for nothing:
                // listeners would be sent there, and it could be anyone's
                // address. What is checked, and listed, is where this
                // request came from.
                let seen = from.to_string();
                if from.direct().is_empty() && from.relays().is_empty() {
                    return Some(holders::encode_count(0));
                }
                // Nothing is listed on the announcer's word. A holder
                // checked not long ago stays as it is; anything else
                // waits for `Node::check_announcers`.
                let paused = self.check_paused(asker, now);
                let mut taken = 0;
                for root in roots {
                    if !self.tracks(&root, now) || !self.budget.take_announcement(source, now) {
                        continue;
                    }
                    let listed = self.holders.checked_recently(*asker, root, now);
                    if listed || (!paused && self.queue_check(*asker, &seen, root, source)) {
                        taken += 1;
                    }
                }
                Some(holders::encode_count(taken))
            }
            Request::Report { root, holder } => {
                // The reporter's word drops nobody: the holder is checked
                // again, and dropped if it fails.
                if self.tracks(&root, now) && self.budget.take_report(source, now) {
                    if let Some(address) = self.holders.address_of(holder, root) {
                        let address = address.to_owned();
                        let listed_from = address
                            .parse::<PeerAddr>()
                            .map_or(Source::Device(holder), |peer| Source::of(&peer));
                        self.queue_check(holder, &address, root, listed_from);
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
                if !self.tracks(&root, now) {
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

    fn queue_check(
        &mut self,
        holder: PublicKey,
        address: &str,
        root: Blake3Hash,
        source: Source,
    ) -> bool {
        let waiting = self.checks_of.get(&source).copied().unwrap_or(0);
        if waiting >= MAX_CHECKS_PER_DEVICE {
            return false;
        }
        if self.checks.len() >= MAX_CHECKS {
            // Full. A few sources with long queues do not shut the
            // others out: the newest check of the source with the most
            // waiting gives way, unless that is no more than this
            // source would have.
            let heaviest = self
                .checks_of
                .iter()
                .max_by_key(|(source, count)| (**count, **source))
                .map(|(source, count)| (*source, *count));
            let Some((heaviest, count)) = heaviest else {
                return false;
            };
            if waiting + 1 >= count {
                return false;
            }
            let Some(index) = self.checks.iter().rposition(|c| c.source == heaviest) else {
                return false;
            };
            self.checks.remove(index);
            self.forget_check_of(&heaviest);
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
            source,
        });
        *self.checks_of.entry(source).or_default() += 1;
        true
    }

    fn forget_check_of(&mut self, source: &Source) {
        if let Some(count) = self.checks_of.get_mut(source) {
            *count -= 1;
            if *count == 0 {
                self.checks_of.remove(source);
            }
        }
    }

    /// The next announcement to check, if any. `None` for `paused` means
    /// the device failed a check a moment ago: the caller records this
    /// one as failed without asking again.
    pub(crate) fn take_check(&mut self, now: Timestamp) -> Option<(HolderCheck, bool)> {
        let at_once = |check: &HolderCheck| self.checking.get(&check.source).copied().unwrap_or(0);
        let index = self
            .checks
            .iter()
            .position(|check| at_once(check) < MAX_CHECKS_AT_ONCE_PER_SOURCE)?;
        let check = self.checks.remove(index)?;
        self.forget_check_of(&check.source);
        *self.checking.entry(check.source).or_default() += 1;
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
        if let Some(count) = self.checking.get_mut(&check.source) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.checking.remove(&check.source);
            }
        }
        if passed {
            // A blob this node stopped answering for meanwhile is not
            // listed.
            if self.tracks(&check.root, now) {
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
        self.hosted_changed = true;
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
        self.named_by = Self::index_of(&self.records);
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
        self.hosted_changed = true;
        let key = manifest.key();
        let before = Self::named_in(self.records.get(&key));
        let applied = self
            .records
            .entry(key)
            .or_insert_with(|| ReleaseRecord::new(key))
            .apply_manifest(manifest.clone());
        self.reindex(key, &before);
        let applied = applied.map_err(Refused::Release)?;
        let mut anomalies: Vec<Anomaly> = applied.anomaly.into_iter().collect();
        if applied.outcome == ManifestOutcome::Accepted {
            for root in audio_of(&manifest) {
                let other = self
                    .naming(&root)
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
        self.hosted_changed = true;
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

    /// Stops keeping the audio of a release: its copies go, and with them
    /// the audio no other standing release names. The manifests, the
    /// artwork and everything known about the release stay, so that it
    /// can be shown and fetched again.
    pub(crate) fn drop_audio(&mut self, key: ReleaseKey) -> Revoked {
        let elsewhere: HashSet<Blake3Hash> = self
            .records
            .iter()
            .filter(|(other, record)| **other != key && !record.is_revoked())
            .flat_map(|(_, record)| record.manifests().iter().flat_map(audio_of))
            .collect();
        let mut orphans: Vec<Blake3Hash> = self
            .records
            .get(&key)
            .into_iter()
            .flat_map(|record| record.manifests().iter().flat_map(audio_of))
            .filter(|blob| !elsewhere.contains(blob))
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
        if !dropped.is_empty() {
            self.hosted_changed = true;
        }
        Revoked {
            new: !dropped.is_empty(),
            orphans,
            dropped,
        }
    }

    /// Whether this node has a reason to keep the blob: it is a manifest
    /// held in a record, content of a release that still stands, or an
    /// endorsement list in use. Such a blob must not be deleted on behalf
    /// of anything else.
    pub(crate) fn is_referenced(&self, root: &Blake3Hash) -> bool {
        self.is_endorsement_list(root)
            || self.catalogue_root() == Some(*root)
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
        self.naming(hash)
            .flat_map(|record| record.manifests())
            .find(|manifest| manifest.hash() == *hash)
            .cloned()
    }

    pub(crate) fn put_copy(&mut self, copy: LocalCopy) {
        self.hosted_changed = true;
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
        for record in self.naming(root) {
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
        // This node's catalogue is public, like what it lists.
        if self.is_endorsement_list(root) || self.catalogue_root() == Some(*root) {
            return true;
        }
        self.naming(root).any(|record| {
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

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use supersonic_core::keys::SecretKey;
    use supersonic_core::pairing::Refusal;

    use super::*;

    const NOW: Timestamp = Timestamp(1_800_000_000);

    fn key(n: u16) -> PublicKey {
        let mut seed = [7; 32];
        seed[..2].copy_from_slice(&n.to_le_bytes());
        SecretKey::from_seed(seed).public()
    }

    fn seen(n: u16, ip: [u8; 4]) -> PeerAddr {
        PeerAddr::new(key(n), vec![SocketAddr::from((ip, 4000))], Vec::new())
    }

    /// The table of pushes makes room for ever: a device that has pushed
    /// thousands of releases, failed or not, is not refused the next.
    #[test]
    fn the_push_table_never_fills() {
        let mut state = State::new(0);
        state.set_identity(key(0));
        let device = seen(1, [192, 0, 2, 1]);
        state.set_paired_device(ArtistId::from_bytes([1; 32]), device.id());
        for n in 0..(MAX_PUSHES as u32 + 2000) {
            let manifest = Blake3Hash::of(&n.to_le_bytes());
            let push = pairing::Request::Push {
                manifest,
                address: device.to_string(),
            };
            let at = Timestamp(NOW.0 + u64::from(n));
            let answer = state.answer_origin(&device, &push.encode().unwrap(), at);
            assert_eq!(answer, Some(Answer::Ok.encode()), "push {n}");
            assert!(matches!(state.take_fetch(), Some(OriginWork::Fetch { .. })));
            let outcome = if n % 2 == 0 {
                PushState::Held
            } else {
                PushState::Failed("no".into())
            };
            state.finish_fetch(device.id(), manifest, outcome, at);
            assert!(state.pushes.len() <= MAX_PUSHES);
        }
        // The newest outcomes are the ones kept.
        let newest = Blake3Hash::of(&(MAX_PUSHES as u32 + 1999).to_le_bytes());
        assert!(state.pushes.contains_key(&(device.id(), newest)));
        assert!(!state
            .pushes
            .contains_key(&(device.id(), Blake3Hash::of(&0u32.to_le_bytes()))));
        // A device that is not paired is told so, whatever the table holds.
        let stranger = seen(2, [192, 0, 2, 2]);
        let push = pairing::Request::Push {
            manifest: newest,
            address: stranger.to_string(),
        };
        assert_eq!(
            state.answer_origin(&stranger, &push.encode().unwrap(), NOW),
            Some(Answer::Refused(Refusal::NotPaired).encode())
        );
    }

    /// Pushes are fetched for the device that has the fewest under way,
    /// and one release is never fetched twice at once.
    #[test]
    fn pushed_releases_are_fetched_in_turn_between_devices() {
        let mut state = State::new(0);
        state.set_identity(key(0));
        let (one, two) = (seen(1, [192, 0, 2, 1]), seen(2, [192, 0, 2, 2]));
        state.set_paired_device(ArtistId::from_bytes([1; 32]), one.id());
        state.set_paired_device(ArtistId::from_bytes([2; 32]), two.id());
        let mut push = |device: &PeerAddr, n: u8| {
            let request = pairing::Request::Push {
                manifest: Blake3Hash::of(&[n]),
                address: device.to_string(),
            };
            state.answer_origin(device, &request.encode().unwrap(), NOW)
        };
        for n in 0..4 {
            push(&one, n);
        }
        // The same release as the first device's first, and one more.
        push(&two, 0);
        push(&two, 9);
        let mut taken = Vec::new();
        for _ in 0..3 {
            let Some(OriginWork::Fetch {
                manifest, device, ..
            }) = state.take_fetch()
            else {
                panic!("nothing to fetch");
            };
            taken.push((device, manifest));
        }
        // The first device's first; then the second device's, but not
        // the release that is being fetched already; then the first's.
        assert_eq!(
            taken,
            vec![
                (one.id(), Blake3Hash::of(&[0])),
                (two.id(), Blake3Hash::of(&[9])),
                (one.id(), Blake3Hash::of(&[1])),
            ]
        );
        // That release is fetched for the second device once the first
        // fetch of it is over: each has one under way, so what came
        // first is next, and then the second device's.
        state.finish_fetch(one.id(), Blake3Hash::of(&[0]), PushState::Held, NOW);
        let mut next = || match state.take_fetch() {
            Some(OriginWork::Fetch {
                manifest, device, ..
            }) => (device, manifest),
            _ => panic!("nothing to fetch"),
        };
        assert_eq!(next(), (one.id(), Blake3Hash::of(&[2])));
        assert_eq!(next(), (two.id(), Blake3Hash::of(&[0])));
    }

    /// A few sources that fill the queue of checks do not shut out a
    /// newcomer, and one source keeps only so many checks busy at once,
    /// under however many keys.
    #[test]
    fn checks_are_shared_out_between_sources() {
        let mut state = State::new(0);
        let root = |n: u32| Blake3Hash::of(&n.to_le_bytes());
        // Eight addresses, each with as many checks waiting as one may.
        for ip in 0..8u8 {
            let source = Source::of(&seen(u16::from(ip), [198, 51, 100, ip]));
            for n in 0..MAX_CHECKS_PER_DEVICE as u32 {
                // A new key for every check: the limit is on the address.
                let holder = key(1000 + (u16::from(ip) << 10) + (n as u16 % 1000));
                assert!(state.queue_check(holder, "x", root(n), source));
            }
            assert!(!state.queue_check(key(9), "x", root(u32::MAX), source));
        }
        assert_eq!(state.checks.len(), MAX_CHECKS);
        // A ninth is taken all the same, at the cost of one of the eight.
        let newcomer = Source::of(&seen(99, [203, 0, 113, 9]));
        assert!(state.queue_check(key(99), "x", root(7), newcomer));
        assert_eq!(state.checks.len(), MAX_CHECKS);
        assert_eq!(state.checks_of[&newcomer], 1);
        // The first address has two checks made at once, not more: the
        // third check taken is another address's.
        let first = state.take_check(NOW).unwrap().0.source;
        assert_eq!(state.take_check(NOW).unwrap().0.source, first);
        let third = state.take_check(NOW).unwrap().0;
        assert_ne!(third.source, first);
        // When one of its two is done, the next of the first is taken.
        let again = HolderCheck {
            holder: key(1),
            address: "x".into(),
            root: root(0),
            source: first,
        };
        state.finish_check(&again, false, NOW);
        assert_eq!(state.take_check(NOW).unwrap().0.source, first);
    }

    #[test]
    fn a_source_is_an_address_where_one_was_seen() {
        let v4 = seen(1, [192, 0, 2, 1]);
        assert_eq!(Source::of(&v4), Source::V4([192, 0, 2, 1]));
        // Any key from that address is the same source.
        assert_eq!(Source::of(&seen(2, [192, 0, 2, 1])), Source::of(&v4));
        // The /64 of an IPv6 address.
        let v6 = |last: u16| {
            let ip = std::net::Ipv6Addr::new(0x2001, 0xdb8, 1, 2, 3, 4, 5, last);
            PeerAddr::new(key(3), vec![SocketAddr::from((ip, 1))], Vec::new())
        };
        assert_eq!(Source::of(&v6(1)), Source::of(&v6(2)));
        // A peer seen only through a relay is counted by its key.
        let relayed = PeerAddr::new(key(4), Vec::new(), vec!["https://relay.example/".into()]);
        assert_eq!(Source::of(&relayed), Source::Device(key(4)));
    }
}
