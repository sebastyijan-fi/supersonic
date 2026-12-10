//! Supersonic peer runtime: `core` + `net` + local storage.
//!
//! A [`Node`] owns a data directory and a [`BlobTransport`]. It keeps the
//! signed manifests and revocations it has verified, tracks its local
//! copies with the `core` state machines, and decides through `core` alone
//! what may be played and what may be served. The same runtime is the
//! artist's origin, a listener's peer and the always-on supporter node.
//!
//! Everything that reaches a node from outside is untrusted, signed or not
//! (`docs/spec/threats.md`): a manifest's sizes are capped by `core` before
//! the node sees them and are passed to the transport as hard limits, and
//! serving is decided per release, never by "some manifest names this blob".
//!
//! Core never reads the clock, so the node passes in the time. Tests can
//! supply their own clock.

mod fetch;
mod keys;
mod state;
mod storage;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use supersonic_core::copy::{CopyState, LocalCopy, DEFAULT_REVOCATION_GRACE_SECS};
use supersonic_core::feed::{self, Catalogue, FeedHead, FeedKind, SignedFeedHead};
use supersonic_core::identity::{
    ArtistRecord, ChainError, EndorsementError, EndorsementList, ProfileOutcome, SignedGenesis,
    MAX_CHAIN_MESSAGE_BYTES,
};
use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::{ManifestError, SignedManifest, MAX_MANIFEST_BYTES};
use supersonic_core::operator;
use supersonic_core::pairing;
use supersonic_core::release::{Anomaly, ManifestOutcome, ReleaseState};
use supersonic_core::revocation::{
    Revocation, RevocationError, SignedRevocation, MAX_REVOCATION_BYTES,
};
use supersonic_core::types::{ArtistId, Blake3Hash, PublicKey, ReleaseKey, Timestamp};
use supersonic_net::{
    BlobTransport, IrohBlobs, IrohBlobsConfig, PeerAddr, Reachability, SizeLimit, TransportError,
    DEFAULT_CONNECT_TIMEOUT, DEFAULT_GC_INTERVAL, DEFAULT_IDLE_TIMEOUT,
};

pub use fetch::{
    FetchEvent, FetchReport, Lookup, Part, PlayReport, RefreshReport, SourceOutcome, SourceReport,
    Told, DEFAULT_REFRESH_INTERVAL_SECS, SOURCE_STAGGER,
};
pub use keys::{Endorsable, EndorsableKind};
use state::{OriginWork, Rechecked, Refused, State};
pub use storage::{random_seed, KEY_FILES_ARE_PRIVATE};
use storage::{Pairing, Signed};

/// Supplies the current time to the node.
pub type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// The wall clock.
pub fn system_clock() -> Clock {
    Arc::new(|| {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp(since_epoch.as_secs())
    })
}

/// Configuration of a [`Node`].
pub struct NodeConfig {
    /// Directory holding the node's identity, manifests and blob store.
    pub data_dir: PathBuf,
    /// How the node makes itself reachable.
    pub reachability: Reachability,
    /// The UDP port to listen on. `None`: any free port.
    pub port: Option<u16>,
    /// The socket addresses to give out as this node's own, in place of
    /// those found on its interfaces. For a server with a public address.
    pub public_addresses: Vec<std::net::SocketAddr>,
    /// How long after the last revocation check chunks may still be served.
    pub revocation_grace_secs: u64,
    /// Source of the current time.
    pub clock: Clock,
    /// Limit on the time to establish a connection to a peer.
    pub connect_timeout: Duration,
    /// Limit on how long a peer may send nothing before it is given up on.
    pub idle_timeout: Duration,
    /// How often deleted blobs are reclaimed from disk.
    pub gc_interval: Duration,
    /// After how many seconds the node replaces its network identity with
    /// a new one, when it next starts (ADR 0021). 0: never. A node that
    /// holds an artist's key, or is paired (ADR 0022), keeps its identity
    /// whatever this says: it is an origin, or speaks to one, and its
    /// key is what the artist's profile or the pairing names. So does
    /// every node that is not a [`Role::Listener`].
    pub key_rotation_secs: u64,
    /// What the node is. `None`: what its data directory says it was
    /// made, and a listener if it says nothing. A role given here is
    /// written to the data directory and holds from then on.
    pub role: Option<Role>,
}

/// What a node is for. It decides one thing so far: whether the node's
/// key on the network is replaced from time to time (ADR 0021). An
/// artist's profile names origins and mirrors by key, so theirs must
/// stay, from the first start on: also before anyone has paired with
/// them or listed them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Someone's own device. Its key is rotated.
    Listener,
    /// A server artists pair with and push to.
    Origin,
    /// A server that keeps copies and is listed in artists' profiles
    /// without being paired with: run by a friend, a label, a community.
    Mirror,
}

impl Role {
    /// The word the role is stored and shown as.
    pub fn name(self) -> &'static str {
        match self {
            Role::Listener => "listener",
            Role::Origin => "origin",
            Role::Mirror => "mirror",
        }
    }

    /// The role a word names.
    pub fn from_name(name: &str) -> Option<Self> {
        [Role::Listener, Role::Origin, Role::Mirror]
            .into_iter()
            .find(|role| role.name() == name)
    }
}

impl NodeConfig {
    /// Defaults: direct connections only, the default grace period and
    /// timeouts, the wall clock.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            reachability: Reachability::Direct,
            port: None,
            public_addresses: Vec::new(),
            revocation_grace_secs: DEFAULT_REVOCATION_GRACE_SECS,
            clock: system_clock(),
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            gc_interval: DEFAULT_GC_INTERVAL,
            key_rotation_secs: DEFAULT_KEY_ROTATION_SECS,
            role: None,
        }
    }
}

/// How long a node keeps one network identity: a week (ADR 0021).
pub const DEFAULT_KEY_ROTATION_SECS: u64 = 7 * 24 * 60 * 60;

/// Why a node operation failed.
#[derive(Debug, thiserror::Error)]
pub enum NodeError {
    /// A filesystem error in the data directory.
    #[error("data directory: {0}")]
    Io(#[from] std::io::Error),
    /// The transport failed.
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// A manifest did not verify.
    #[error("manifest rejected: {0}")]
    Manifest(#[from] ManifestError),
    /// A revocation did not verify or could not be signed.
    #[error("revocation rejected: {0}")]
    Revocation(#[from] RevocationError),
    /// A file handed to `publish` is not what the manifest describes.
    #[error("{path} does not match the manifest: {reason}")]
    FileMismatch {
        /// The offending file.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// No manifest with that hash is held.
    #[error("no manifest {0} on this node")]
    UnknownManifest(Blake3Hash),
    /// Nothing is known about that release.
    #[error("no such release on this node")]
    UnknownRelease,
    /// This node does not hold the key that signs for that artist now.
    #[error("this node does not hold the signing key of artist {0}")]
    NoArtistKey(ArtistId),
    /// Nothing is known of the artist a manifest or revocation names, and
    /// no source could say: without the artist's genesis document nothing
    /// signed in the artist's name can be checked.
    #[error("artist {0} is not known to this node")]
    UnknownArtist(ArtistId),
    /// This node is where the release comes from (it holds the artist's
    /// key or is an origin for the artist), so its audio is not removed
    /// on request.
    #[error("this node is a source of the release and keeps its audio")]
    KeptAsSource,
    /// By the artist's profile as held here, the key that signed may not
    /// sign this for the artist.
    #[error("not signed by a key that may sign this for the artist")]
    NotAuthorized,
    /// Signed by an earlier key of the artist. Only the endorsement list
    /// the artist's profile names can say whether it counts, and no source
    /// supplied the list.
    #[error("signed by an earlier key of the artist, and the endorsement list is not here")]
    NeedsEndorsements,
    /// Profiles offered for an artist are not a valid chain.
    #[error("artist profile rejected: {0}")]
    Chain(#[from] ChainError),
    /// A profile could not be made: it breaks a limit of the format.
    #[error("the profile cannot be made: {0}")]
    Identity(#[from] supersonic_core::identity::IdentityError),
    /// An endorsement list is not the one the artist's profile names.
    #[error("endorsement list rejected: {0}")]
    Endorsements(#[from] EndorsementError),
    /// The release has no track with that number (counted from 0).
    #[error("the release has no track {0}")]
    NoSuchTrack(usize),
    /// That part of the track is not here, or may not be played now.
    #[error("that part of the track is not held, or may not be played now")]
    NotHeld,
    /// This node has not paired with an origin for the artist.
    #[error("no origin is paired for artist {0}")]
    NoOrigin(ArtistId),
    /// An origin refused, or its answer made no sense.
    #[error("the origin refused: {0}")]
    OriginRefused(String),
    /// The release has no rendition at that bitrate.
    #[error("the release has no {0} bit/s rendition for every track")]
    NoSuchBitrate(u32),
    /// The release is revoked.
    #[error("the release has been revoked")]
    Revoked,
    /// A catalogue could not be had from a server, or what it sent is
    /// not its catalogue.
    #[error("the server's catalogue: {0}")]
    Catalogue(String),
    /// The server was reached and has no catalogue: it hosts for
    /// nobody, or runs a build from before catalogues.
    #[error("the server answers, and has no catalogue")]
    NoCatalogue,
    /// The manifest is older than one this node already holds for the
    /// release and can never be on air again. It is not kept.
    #[error("the manifest is superseded by a version this node already holds")]
    Stale,
    /// No source could supply something that was needed.
    #[error("could not fetch {what} from any source{}", if why.is_empty() { String::new() } else { format!(" ({why})") })]
    NoSource {
        /// What could not be fetched.
        what: String,
        /// What each source that was asked said, for a person to read:
        /// empty if none was asked.
        why: String,
    },
    /// The blob a signed manifest names is not the size the manifest says.
    /// The manifest is lying or was made carelessly; either way no source
    /// can supply what it describes.
    #[error("{what} is {actual} bytes, but the manifest says {expected}")]
    SizeMismatch {
        /// Which blob.
        what: String,
        /// The size the manifest states (for a manifest: the maximum).
        expected: u64,
        /// The verified size of the blob with that root.
        actual: u64,
    },
    /// The copy may not be played, so it is not exported.
    #[error("the copy is not playable (state: {0:?})")]
    NotPlayable(CopyState),
}

impl From<Refused> for NodeError {
    fn from(refused: Refused) -> Self {
        match refused {
            // A record is looked up by the message's own release key, so
            // the only refusal a record makes is "revoked".
            Refused::Release(_) => NodeError::Revoked,
            Refused::UnknownArtist(artist) => NodeError::UnknownArtist(artist),
            Refused::NotAuthorized => NodeError::NotAuthorized,
            Refused::NeedsEndorsements(_) => NodeError::NeedsEndorsements,
        }
    }
}

/// A summary of one manifest held by the node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// The release.
    pub key: ReleaseKey,
    /// Hash of the signed manifest.
    pub manifest_hash: Blake3Hash,
    /// Release version.
    pub version: u64,
    /// Release title.
    pub title: String,
    /// The manifest's state right now.
    pub state: ReleaseState,
    /// The local copies of this manifest: bitrate and state.
    pub copies: Vec<(u32, CopyState)>,
}

/// A Supersonic peer.
pub struct Node<T: BlobTransport = IrohBlobs> {
    transport: T,
    state: Arc<Mutex<State>>,
    data_dir: PathBuf,
    clock: Clock,
    /// Files moved to `quarantine/` while starting.
    quarantined: Vec<PathBuf>,
    role: Role,
    /// This node's network key, as the key that signs its catalogue.
    feed_key: SecretKey,
}

/// How many pushed releases an origin fetches at once.
const FETCH_LANES: usize = 4;

/// The node's state behind its lock. Every update is applied in one call
/// that either completes or returns before changing anything, so a lock
/// poisoned by a panic elsewhere is taken over rather than propagated.
fn locked(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Node<IrohBlobs> {
    /// Opens (or creates) the node in `config.data_dir` and starts serving.
    pub async fn open(config: NodeConfig) -> Result<Self, NodeError> {
        std::fs::create_dir_all(&config.data_dir)?;
        let mut quarantined = Vec::new();
        let key_path = config.data_dir.join("node.key");
        let mut node_key_seed =
            storage::load_or_create_seed(&config.data_dir, &key_path, &mut quarantined)?;
        // A listener's identity is replaced when it is old (ADR 0021). An
        // origin's is what its artist's profile names, and stays.
        // So does a paired node's: the pairing was made with this key.
        let role = match config.role {
            Some(role) => {
                storage::store_role(&config.data_dir, role)?;
                role
            }
            None => storage::load_role(&config.data_dir)?.unwrap_or(Role::Listener),
        };
        let rotates = role == Role::Listener
            && !storage::holds_artist_keys(&config.data_dir)?
            && !storage::holds_pairings(&config.data_dir)?
            // A server knows its operator's app by this key.
            && storage::load_operated(&config.data_dir).is_empty();
        let period = if rotates { config.key_rotation_secs } else { 0 };
        if storage::rotate_seed_if_due(&key_path, period, (config.clock)().0)? {
            node_key_seed =
                storage::load_or_create_seed(&config.data_dir, &key_path, &mut quarantined)?;
        }
        let state = Arc::new(Mutex::new(State::new(config.revocation_grace_secs)));

        // The serve gate: every incoming request is decided by core state.
        let gate_state = state.clone();
        // And every question about a revocation is answered from it.
        let revocation_state = state.clone();
        // And every question about an artist's identity.
        let artist_state = state.clone();
        // And what a paired device tells this node, as an origin, to do.
        let origin_state = state.clone();
        let origin_clock = config.clock.clone();
        let origin_dir = config.data_dir.clone();

        let early_clock = config.clock.clone();
        // And every announcement of, and lookup for, who holds what.
        let holder_state = state.clone();
        // And every request for this node's catalogue.
        let feed_state = state.clone();
        let feed_key = SecretKey::from_seed(*node_key_seed);
        let holder_clock = config.clock.clone();
        let gate_clock = config.clock.clone();
        let status_clock = config.clock.clone();
        let transport = IrohBlobs::start(IrohBlobsConfig {
            reachability: config.reachability,
            connect_timeout: config.connect_timeout,
            idle_timeout: config.idle_timeout,
            gc_interval: config.gc_interval,
            port: config.port,
            advertise: config.public_addresses.clone(),
            revocations: Arc::new(move |release| {
                locked(&revocation_state).revocation_answer(release, status_clock())
            }),
            artists: Arc::new(move |artist| {
                locked(&artist_state)
                    .artist(artist)
                    .map(ArtistRecord::to_message)
            }),
            holders: Arc::new(move |asker, request| {
                locked(&holder_state).answer_holders(asker, request, holder_clock())
            }),
            feeds: Arc::new(move |_, request| locked(&feed_state).answer_feed(request)),
            origin: Arc::new(move |asker, request| {
                let mut state = locked(&origin_state);
                let now = origin_clock();
                let answer = state.answer_origin(asker, request, now).or_else(|| {
                    let random = zeroize::Zeroizing::new(storage::random_seed());
                    state.answer_admin(asker, request, now, &random)
                });
                // What an operator changed is on disk before the
                // operator is told it was done.
                let changes = state.take_admin_changes();
                let mut written = Ok(());
                if changes.operators {
                    written =
                        written.and(storage::store_operators(&origin_dir, &state.operators()));
                }
                if changes.invites {
                    written = written.and(storage::store_invites(&origin_dir, &state.invites()));
                }
                if let Some(profile) = &changes.profile {
                    written = written.and(storage::store_server_profile(&origin_dir, profile));
                    if written.is_ok() {
                        // In the catalogue at the next round of work.
                        state.set_server_profile(changes.profile.clone());
                    }
                }
                storage::append_admin_log(&origin_dir, &changes.log);
                if written.is_err() {
                    let busy = operator::Answer::Refused(operator::Refusal::Busy);
                    return Some(busy.encode());
                }
                // A pairing is on disk before the device is told it was
                // made: the device then relies on it.
                if let Some(pairing) = state.take_new_pairing() {
                    let device = PeerAddr::new(pairing.device, Vec::new(), Vec::new());
                    let stored = storage::store_pairing(
                        &origin_dir,
                        Pairing::Device,
                        &pairing.artist,
                        &device.to_string(),
                    );
                    if stored.is_err() {
                        state.undo_pairing(&pairing);
                        let busy = pairing::Answer::Refused(pairing::Refusal::Busy);
                        return Some(busy.encode());
                    }
                }
                answer
            }),
            ..IrohBlobsConfig::new(
                config.data_dir.join("blobs"),
                *node_key_seed,
                Arc::new(move |root, asker| {
                    let state = locked(&gate_state);
                    state.may_serve(root, gate_clock())
                        || state.may_send_early(root, asker, early_clock())
                }),
            )
        })
        .await?;

        locked(&state).set_identity(transport.addr().id());
        locked(&state).set_started((config.clock)());
        let mut node = Self {
            transport,
            state,
            data_dir: config.data_dir,
            clock: config.clock,
            quarantined,
            role,
            feed_key,
        };
        // The endpoint is bound and the store is open. If loading fails,
        // release both rather than leave them behind a failed start.
        if let Err(error) = node.load().await {
            node.transport.shutdown().await;
            return Err(error);
        }
        Ok(node)
    }
}

impl<T: BlobTransport> Node<T> {
    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.state)
    }

    /// Reloads keys, artists, manifests, revocations and copies from the
    /// data directory. Everything is verified again. A file that does not
    /// verify is quarantined and loading goes on.
    async fn load(&mut self) -> Result<(), NodeError> {
        let dir = self.data_dir.clone();
        let now = self.now();
        let mut quarantined = std::mem::take(&mut self.quarantined);

        for key in storage::load_artist_keys(&dir, &mut quarantined)? {
            self.state().add_key(key.public());
        }
        self.state().set_operators(storage::load_operators(&dir));
        self.state().set_invites(storage::load_invites(&dir));
        // Pairings. One that cannot be read is no pairing: the artist
        // pairs again.
        for (artist, text) in storage::load_pairings(&dir, Pairing::Device)? {
            let device = text.trim().parse::<PeerAddr>();
            if let (Ok(artist), Ok(device)) = (artist.parse::<ArtistId>(), device) {
                self.state().set_paired_device(artist, device.id());
            }
        }
        for (artist, text) in storage::load_pairings(&dir, Pairing::Origins)? {
            let Ok(artist) = artist.parse::<ArtistId>() else {
                continue;
            };
            for origin in text.lines().filter_map(|line| line.trim().parse().ok()) {
                self.state().add_paired_origin(artist, origin);
            }
        }
        // Artists first: nothing signed in an artist's name can be checked
        // without the genesis document and the profile chain.
        let artists = storage::load_signed(
            &dir,
            Signed::Artist,
            MAX_CHAIN_MESSAGE_BYTES,
            &mut quarantined,
        )?;
        for (path, bytes) in artists {
            let record = ArtistRecord::from_message(&bytes).ok().filter(|record| {
                let name = record.artist_id().to_string();
                path.file_stem().is_some_and(|stem| *stem == *name)
            });
            match record {
                Some(record) => {
                    self.state().adopt_artist(&record, now).ok();
                }
                None => quarantined.push(storage::quarantine(&dir, &path)?),
            }
        }
        // Their endorsement lists are blobs in the store.
        let known = self.state().artists();
        for record in known {
            let Some(named) = record.wanted_endorsements() else {
                continue;
            };
            // The empty list is never stored: there is nothing in it.
            if let Ok(empty) = EndorsementList::build([]) {
                if empty.named() == named {
                    self.state()
                        .set_endorsements(record.artist_id(), empty, now)
                        .ok();
                    continue;
                }
            }
            if !self.transport.local(named.hash).await?.complete {
                continue;
            }
            if let Ok(list) = EndorsementList::decode(&self.transport.read(named.hash).await?) {
                self.state()
                    .set_endorsements(record.artist_id(), list, now)
                    .ok();
            }
        }
        let manifests =
            storage::load_signed(&dir, Signed::Manifest, MAX_MANIFEST_BYTES, &mut quarantined)?;
        for (path, bytes) in manifests {
            let Ok(manifest) = SignedManifest::decode(&bytes) else {
                quarantined.push(storage::quarantine(&dir, &path)?);
                continue;
            };
            // Order does not matter: the record keeps what ranks.
            let restored = self.state().restore_manifest(manifest.clone(), now);
            match restored {
                // Its signature stopped counting just before the node last
                // stopped, and the file outlived that: finish the removal.
                Err(Refused::NotAuthorized) => {
                    std::fs::remove_file(&path)?;
                    self.discard(&[manifest.hash()]).await?;
                }
                // Nothing here can check it.
                Err(Refused::UnknownArtist(_)) => {
                    quarantined.push(storage::quarantine(&dir, &path)?);
                }
                _ => {}
            }
        }
        // Revocations after manifests, so that they also account for every
        // blob of what they revoke.
        let revocations = storage::load_signed(
            &dir,
            Signed::Revocation,
            MAX_REVOCATION_BYTES,
            &mut quarantined,
        )?;
        for (path, bytes) in revocations {
            let Ok(revocation) = SignedRevocation::decode(&bytes) else {
                quarantined.push(storage::quarantine(&dir, &path)?);
                continue;
            };
            // Deleting again finishes a deletion that was interrupted.
            match self.take_revocation(&revocation, true).await {
                Ok(_) => {}
                // A thief's revocation, lifted just before the node last
                // stopped.
                Err(NodeError::NotAuthorized) => std::fs::remove_file(&path)?,
                Err(NodeError::UnknownArtist(_)) => {
                    quarantined.push(storage::quarantine(&dir, &path)?);
                }
                Err(error) => return Err(error),
            }
        }
        for (manifest_hash, bitrate) in storage::marked_copies(&dir)? {
            let manifest = self.state().manifest(&manifest_hash);
            let copy = manifest
                .filter(|manifest| !self.state().is_revoked(&manifest.key()))
                .and_then(|manifest| LocalCopy::new(&manifest, bitrate).ok());
            match copy {
                Some(mut copy) => {
                    self.sync_copy(&mut copy).await?;
                    self.state().put_copy(copy);
                }
                None => storage::unmark_copy(&dir, manifest_hash, bitrate),
            }
        }
        self.quarantined = quarantined;
        let profile = storage::load_server_profile(&self.data_dir);
        self.state().set_server_profile(profile);
        self.refresh_catalogue().await?;
        Ok(())
    }

    /// What this server says of itself in its catalogue, if anything.
    pub fn server_profile(&self) -> Option<feed::ServerProfile> {
        self.state().server_profile()
    }

    /// Sets what this server says of itself: kept on disk, and in the
    /// catalogue from now on. Refused if a field is over its limit or
    /// the contact is not one (`docs/spec/feeds.md`, 3a).
    pub async fn set_server_profile(&self, profile: feed::ServerProfile) -> Result<(), NodeError> {
        if !profile.valid() {
            return Err(NodeError::Catalogue(
                "the server's name, description or contact is not valid".to_owned(),
            ));
        }
        storage::store_server_profile(&self.data_dir, &profile)?;
        self.state().set_server_profile(Some(profile));
        self.refresh_catalogue().await?;
        Ok(())
    }

    /// As an origin: brings the catalogue this node serves (ADR 0024) in
    /// line with what it hosts. `true` if a new one was signed. Done at
    /// start and whenever what a paired device asked for is done.
    pub async fn refresh_catalogue(&self) -> Result<bool, NodeError> {
        // Whoever is paired with an artist's device hosts for that
        // artist, whatever it was started as. A node that never was has
        // no catalogue.
        let hosts = self.role == Role::Origin
            || !self.state().paired_artists().is_empty()
            || self.state().catalogue_root().is_some();
        if !hosts || !self.state().take_hosted_changed() {
            return Ok(false);
        }
        let body = self
            .state()
            .hosted()
            .encode()
            .map_err(|error| NodeError::Catalogue(error.to_string()))?;
        let root = Blake3Hash::of(&body);
        let before = self.state().catalogue_root();
        if before == Some(root) {
            return Ok(false);
        }
        // The head last signed is kept, so that the sequence goes on
        // counting after a restart, and does not move when nothing did.
        let path = self.data_dir.join("catalogue.head");
        let kept = std::fs::read(&path)
            .ok()
            .and_then(|bytes| SignedFeedHead::decode(&bytes).ok())
            .filter(|head| head.head().key == self.feed_key.public());
        self.transport.add_bytes(body.clone()).await?;
        let (signed, new) = match kept {
            Some(head) if head.head().body_root == root => (head, false),
            kept => {
                let sequence = kept.map_or(1, |head| head.head().sequence + 1);
                let signed = SignedFeedHead::sign(
                    &self.feed_key,
                    FeedKind::Catalogue,
                    sequence,
                    self.now(),
                    &body,
                )
                .map_err(|error| NodeError::Catalogue(error.to_string()))?;
                storage::write_atomic(&path, &signed.encode())?;
                (signed, true)
            }
        };
        self.state().set_catalogue(signed.encode(), root);
        if let Some(before) = before {
            self.transport.delete(&[before]).await?;
        }
        Ok(new)
    }

    /// Asks an origin for its catalogue: what it says it hosts. The head
    /// must be signed by the origin's own key and the body must be the
    /// one the head names; an older list than one already seen from that
    /// origin is refused. Every entry is a hint: what a release is comes
    /// from its manifest, fetched and verified as always.
    pub async fn catalogue_of(
        &self,
        origin: &PeerAddr,
    ) -> Result<(FeedHead, Catalogue), NodeError> {
        let bad = |why: &str| NodeError::Catalogue(why.to_owned());
        let request = feed::encode_request(FeedKind::Catalogue, &origin.id());
        let answer = self
            .transport
            .feed(origin, request)
            .await
            .map_err(|error| match error {
                // Reached, and it said no (or does not know the
                // protocol, which a peer also says by refusing).
                supersonic_net::FetchError::Unavailable(_) => NodeError::NoCatalogue,
                error => NodeError::Catalogue(error.to_string()),
            })?;
        let signed = SignedFeedHead::decode(&answer)
            .map_err(|error| NodeError::Catalogue(error.to_string()))?;
        let head = signed.head().clone();
        if head.kind != FeedKind::Catalogue || head.key != origin.id() {
            return Err(bad("not signed by the server that was asked"));
        }
        // Our own catalogue is here already, and stays.
        let own = self.state().catalogue_root() == Some(head.body_root);
        if !own {
            self.transport
                .fetch(
                    origin,
                    head.body_root,
                    SizeLimit::Exactly(head.body_size),
                    &mut |_| {},
                )
                .await
                .map_err(|error| NodeError::Catalogue(error.to_string()))?;
        }
        let body = self.transport.read(head.body_root).await;
        if !own {
            self.transport.delete(&[head.body_root]).await?;
        }
        let body = body?;
        signed
            .check_body(&body)
            .and_then(|()| Catalogue::decode(&body))
            .map(|catalogue| (head.clone(), catalogue))
            .map_err(|error| NodeError::Catalogue(error.to_string()))
            .and_then(|read| {
                if self.state().note_feed(head.key, head.sequence) {
                    Ok(read)
                } else {
                    Err(bad("older than the list this server gave before"))
                }
            })
    }

    /// Brings a copy's verified marks in line with what the store holds.
    /// The store only ever holds bytes verified against their root; a blob
    /// whose size is not the one the manifest states counts for nothing.
    async fn sync_copy(&self, copy: &mut LocalCopy) -> Result<(), NodeError> {
        let blobs: Vec<(Blake3Hash, u64)> = copy.blobs().collect();
        for (track, (root, size)) in blobs.into_iter().enumerate() {
            let local = self.transport.local(root).await?;
            if local.size.is_some_and(|actual| actual != size) {
                continue;
            }
            for range in local.verified {
                copy.mark_range_verified(track, range).ok();
            }
        }
        let artwork = self.transport.local(copy.artwork()).await?;
        if artwork.complete && artwork.size == Some(copy.artwork_size()) {
            copy.mark_artwork_verified();
        }
        Ok(())
    }

    /// Starts keeping a copy: remembers it across restarts and records what
    /// the store already holds of it.
    async fn keep_copy(&self, mut copy: LocalCopy) -> Result<(), NodeError> {
        storage::mark_copy(&self.data_dir, copy.manifest_hash(), copy.bitrate())?;
        self.sync_copy(&mut copy).await?;
        self.state().put_copy(copy);
        Ok(())
    }

    /// The current time, from the node's clock.
    pub fn now(&self) -> Timestamp {
        (self.clock)()
    }

    /// What this node is: see [`Role`].
    pub fn role(&self) -> Role {
        self.role
    }

    /// This node's address, to hand to other peers.
    pub fn addr(&self) -> PeerAddr {
        self.transport.addr()
    }

    /// The transport, for callers that need direct access.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Files that could not be read or did not verify when the node
    /// started, and were moved to `quarantine/` in the data directory.
    pub fn quarantined(&self) -> &[PathBuf] {
        &self.quarantined
    }

    /// Things honest artists never cause, seen by this node: two different
    /// manifests claiming one version of a release, and the same audio
    /// under two different artist keys. Nothing is refused because of them.
    /// Kept in memory, to be reported to the index once there is one.
    pub fn anomalies(&self) -> Vec<Anomaly> {
        self.state().anomalies()
    }

    /// Stores an artist's signing key in the data directory. While that
    /// key is the one an artist's profile names as its signing key, this
    /// node is an authority for the artist's releases: the artist's own
    /// node is where a revocation is made, so its revocation check is
    /// always fresh. A recovery key is never given to a node.
    pub fn add_artist_key(&self, seed: [u8; 32]) -> Result<PublicKey, NodeError> {
        let seed = zeroize::Zeroizing::new(seed);
        let public = storage::store_artist_key(&self.data_dir, &seed)?;
        self.state().add_key(public);
        Ok(public)
    }

    /// The artist signing keys stored on this node.
    pub fn artist_keys(&self) -> Result<Vec<SecretKey>, NodeError> {
        Ok(storage::load_artist_keys(&self.data_dir, &mut Vec::new())?)
    }

    /// Makes an artist known to this node by the artist's genesis
    /// document. Returns the artist's id.
    pub async fn add_artist(&self, genesis: SignedGenesis) -> Result<ArtistId, NodeError> {
        let record = ArtistRecord::new(genesis);
        self.adopt_artist(&record).await?;
        Ok(record.artist_id())
    }

    /// What this node holds of an artist: the genesis document, the branch
    /// of the profile chain it keeps, and the endorsement list if it has
    /// the one the profile names.
    pub fn artist(&self, artist: &ArtistId) -> Option<ArtistRecord> {
        self.state().artist(artist).cloned()
    }

    /// Every artist known to this node.
    pub fn artists(&self) -> Vec<ArtistRecord> {
        self.state().artists()
    }

    /// Takes in what someone else holds of an artist (already checked link
    /// by link from its genesis document), from a peer or from the artist's
    /// own app after signing a new profile. Core's fork choice decides
    /// whether it replaces what is held here.
    ///
    /// If it does, everything held of the artist is checked against the
    /// new profile at once. Manifests whose signer may no longer sign for
    /// the artist are removed with their copies and audio; a revocation
    /// signed by a key now declared compromised, and not endorsed, is
    /// lifted. What only a missing endorsement list can settle is kept but
    /// neither served nor played until the list is here.
    pub async fn adopt_artist(&self, offered: &ArtistRecord) -> Result<ProfileOutcome, NodeError> {
        let artist = offered.artist_id();
        let (outcome, rechecked) = self.state().adopt_artist(offered, self.now())?;
        if matches!(outcome, ProfileOutcome::Adopted { .. }) {
            let message = self.state().artist(&artist).map(ArtistRecord::to_message);
            if let Some(message) = message {
                storage::store_signed(&self.data_dir, Signed::Artist, artist, &message)?;
            }
        }
        self.clean_up(rechecked).await?;
        Ok(outcome)
    }

    /// Hands the node the endorsement list an artist's profile names. It
    /// is kept as a blob, which other peers can fetch by its hash, and
    /// everything that waited for it is checked.
    pub async fn set_endorsements(
        &self,
        artist: ArtistId,
        list: EndorsementList,
    ) -> Result<(), NodeError> {
        let bytes = list.as_bytes().to_vec();
        let rechecked = self.state().set_endorsements(artist, list, self.now())?;
        // The empty list is never stored or fetched: its name says all.
        if !bytes.is_empty() {
            self.transport.add_bytes(bytes).await?;
        }
        self.clean_up(rechecked).await
    }

    /// Removes from disk what a recheck took out of the state.
    async fn clean_up(&self, rechecked: Rechecked) -> Result<(), NodeError> {
        for manifest in &rechecked.removed {
            storage::remove_signed(&self.data_dir, Signed::Manifest, manifest)?;
        }
        for revocation in &rechecked.lifted {
            storage::remove_signed(&self.data_dir, Signed::Revocation, revocation)?;
        }
        for (manifest_hash, bitrate) in &rechecked.dropped {
            storage::unmark_copy(&self.data_dir, *manifest_hash, *bitrate);
        }
        Ok(self.transport.delete(&rechecked.orphans).await?)
    }

    /// The highest-ranking manifest this node knows for a release.
    pub fn latest_manifest(&self, release: &ReleaseKey) -> Option<SignedManifest> {
        self.state().latest(release)
    }

    /// Publishes a release from this node: stores the signed manifest, the
    /// artwork and every rendition. `files` maps a rendition's BLAKE3 root
    /// to its file.
    ///
    /// Every file is hashed and measured against the manifest first, and the
    /// manifest is checked against what the node already knows. Only if all
    /// of it is right is anything stored.
    pub async fn publish(
        &self,
        manifest: &SignedManifest,
        files: &HashMap<Blake3Hash, PathBuf>,
        artwork: &Path,
    ) -> Result<(), NodeError> {
        let body = manifest.manifest();
        // What must be stored: (file, root, size, what it is).
        let mut wanted = vec![(
            artwork,
            body.artwork.blake3_root,
            body.artwork.size,
            "the artwork".to_owned(),
        )];
        for track in &body.tracks {
            for rendition in &track.renditions {
                let what = format!("\"{}\" at {} bit/s", track.title, rendition.bitrate);
                let path = files
                    .get(&rendition.blake3_root)
                    .ok_or(NodeError::NoSource {
                        what: what.clone(),
                        why: String::new(),
                    })?;
                wanted.push((path, rendition.blake3_root, rendition.size, what));
            }
        }
        let check = |path: &Path, root, size, what: &str, actual: (Blake3Hash, u64)| {
            let reason = if actual.0 != root {
                "hash"
            } else if actual.1 != size {
                "size"
            } else {
                return Ok(());
            };
            Err(NodeError::FileMismatch {
                path: path.to_owned(),
                reason: format!("its {reason} is not that of {what}"),
            })
        };
        for (path, root, size, what) in &wanted {
            check(path, *root, *size, what, storage::hash_file(path)?)?;
        }
        if self.state().is_revoked(&manifest.key()) {
            return Err(NodeError::Revoked);
        }

        // Store. A file can still change under us between the check and
        // now, so the store's own answer is checked too, and a failure
        // takes back what this call added.
        let mut added = Vec::new();
        let stored = async {
            for (path, root, size, what) in &wanted {
                if self.transport.local(*root).await?.complete {
                    continue;
                }
                let actual = self.transport.add_file(path).await?;
                added.push(actual.0);
                check(path, *root, *size, what, actual)?;
            }
            self.accept_manifest(manifest).await?;
            Ok::<(), NodeError>(())
        }
        .await;
        if let Err(error) = stored {
            self.discard(&added).await?;
            return Err(error);
        }
        for bitrate in state::common_bitrates(manifest) {
            let copy =
                LocalCopy::new(manifest, bitrate).map_err(|_| NodeError::NoSuchBitrate(bitrate))?;
            self.keep_copy(copy).await?;
        }
        Ok(())
    }

    /// Deletes blobs that turned out not to be wanted, sparing any that a
    /// standing release accounts for.
    async fn discard(&self, roots: &[Blake3Hash]) -> Result<(), NodeError> {
        let unreferenced: Vec<Blake3Hash> = {
            let state = self.state();
            roots
                .iter()
                .copied()
                .filter(|root| !state.is_referenced(root))
                .collect()
        };
        Ok(self.transport.delete(&unreferenced).await?)
    }

    /// Takes a verified manifest into the node: the release record, the
    /// data directory, and the blob store so that other peers can fetch it
    /// by hash.
    ///
    /// The manifest must be signed for its artist, by the profile this
    /// node holds (ADR 0017); a caller that can ask peers brings the profile
    /// up to date first. Then the record's verdict is acted on. A manifest
    /// of a revoked release is refused. A stale one (a higher version that this node holds is
    /// already on air, so this one never will be again) is refused and not
    /// kept. When two different manifests claim one version, the conflict
    /// is recorded for reporting whichever of them ranks higher.
    async fn accept_manifest(&self, manifest: &SignedManifest) -> Result<Vec<Anomaly>, NodeError> {
        let (applied, anomalies) = self.state().apply_manifest(manifest.clone(), self.now())?;
        if applied.outcome == ManifestOutcome::Stale {
            return Err(NodeError::Stale);
        }
        storage::store_signed(
            &self.data_dir,
            Signed::Manifest,
            manifest.hash(),
            manifest.as_bytes(),
        )?;
        let root = self
            .transport
            .add_bytes(manifest.as_bytes().to_vec())
            .await?;
        debug_assert_eq!(root, manifest.hash());
        Ok(anomalies)
    }

    /// Revokes a release of an artist whose signing key this node holds: signs the
    /// revocation, applies it here and returns it. Pushing it to other peers
    /// is the job of gossip (M4); until then a peer learns of it when it
    /// next asks this node, or any node that has heard, about the release.
    pub async fn revoke(&self, release: ReleaseKey) -> Result<SignedRevocation, NodeError> {
        if !self.state().knows(&release) {
            return Err(NodeError::UnknownRelease);
        }
        let artist = release.artist_id;
        let signing_key = self
            .state()
            .artist(&artist)
            .map(ArtistRecord::signing_key)
            .ok_or(NodeError::UnknownArtist(artist))?;
        let key = self
            .artist_keys()?
            .into_iter()
            .find(|key| key.public() == signing_key)
            .ok_or(NodeError::NoArtistKey(artist))?;
        let revocation = Revocation {
            artist_id: artist,
            release_id: release.release_id,
            revoked_at: self.now(),
        }
        .sign(&key);
        self.apply_revocation(&revocation).await?;
        // The artist's origins are told at once, as far as they can be
        // reached; `sync_origins` catches up the ones that were away.
        self.sync_origins(artist).await.ok();
        Ok(revocation)
    }

    /// Applies a verified revocation, from this node's own artist or from
    /// anyone else, if its signature counts for the artist by the profile
    /// held here. The release is revoked: its copies are dropped,
    /// and its artwork and audio are deleted from the store unless a release
    /// that still stands names them too. Its manifests and the revocation
    /// are kept and handed to peers that ask, so that the takedown spreads
    /// wherever the manifest does; the release stays revoked across
    /// restarts, and further manifests of it are refused. Returns whether
    /// the revocation was news.
    pub async fn apply_revocation(&self, revocation: &SignedRevocation) -> Result<bool, NodeError> {
        self.state().revocation_standing(revocation)?;
        self.take_revocation(revocation, false).await
    }

    async fn take_revocation(
        &self,
        revocation: &SignedRevocation,
        restoring: bool,
    ) -> Result<bool, NodeError> {
        if !restoring {
            // On disk first: once any effect is visible, a restart must
            // not forget the cause.
            storage::store_signed(
                &self.data_dir,
                Signed::Revocation,
                revocation.hash(),
                revocation.as_bytes(),
            )?;
        }
        let revoked = self
            .state()
            .apply_revocation(revocation.clone(), restoring)?;
        for (manifest_hash, bitrate) in &revoked.dropped {
            storage::unmark_copy(&self.data_dir, *manifest_hash, *bitrate);
        }
        self.transport.delete(&revoked.orphans).await?;
        Ok(revoked.new)
    }

    /// Removes a release's audio from this node, at once: for a listener
    /// who wants the space back, and for a cache that is over its limit.
    /// What the release is stays known (manifests, artwork, the artist),
    /// so it shows as before and can be fetched again. Returns whether
    /// there was anything to remove.
    ///
    /// Refused where this node is the release's source: it holds the
    /// artist's key, or it is an origin for the artist. Those copies are
    /// what everybody else's depend on.
    pub async fn remove_audio(&self, release: ReleaseKey) -> Result<bool, NodeError> {
        let removed = {
            let mut state = self.state();
            if !state.knows(&release) {
                return Err(NodeError::UnknownRelease);
            }
            if state.is_authority(&release.artist_id) || state.is_origin_for(&release.artist_id) {
                return Err(NodeError::KeptAsSource);
            }
            state.drop_audio(release)
        };
        for (manifest_hash, bitrate) in &removed.dropped {
            storage::unmark_copy(&self.data_dir, *manifest_hash, *bitrate);
        }
        self.transport.delete(&removed.orphans).await?;
        Ok(removed.new)
    }

    /// Every manifest held, with its state and local copies.
    pub fn releases(&self) -> Vec<ReleaseInfo> {
        self.state().releases(self.now())
    }

    /// The state of the local copy of a manifest at a bitrate, if any.
    pub fn copy_state(&self, manifest_hash: Blake3Hash, bitrate: u32) -> Option<CopyState> {
        self.state().copy_state(manifest_hash, bitrate, self.now())
    }

    /// Writes the tracks of a playable copy to `out_dir` as Ogg Opus files,
    /// and the artwork next to them. Refuses unless core says the copy is
    /// playable right now.
    pub async fn export(
        &self,
        manifest_hash: Blake3Hash,
        bitrate: u32,
        out_dir: &Path,
    ) -> Result<Vec<PathBuf>, NodeError> {
        let (manifest, copy_state) = {
            let state = self.state();
            let manifest = state
                .manifest(&manifest_hash)
                .ok_or(NodeError::UnknownManifest(manifest_hash))?;
            let copy_state = state
                .copy_state(manifest_hash, bitrate, self.now())
                .ok_or(NodeError::NoSuchBitrate(bitrate))?;
            (manifest, copy_state)
        };
        if !copy_state.is_playable() {
            return Err(NodeError::NotPlayable(copy_state));
        }
        std::fs::create_dir_all(out_dir)?;
        let mut written = Vec::new();
        for (number, track) in manifest.manifest().tracks.iter().enumerate() {
            let rendition = track
                .renditions
                .iter()
                .find(|rendition| rendition.bitrate == bitrate)
                .ok_or(NodeError::NoSuchBitrate(bitrate))?;
            let name = format!("{:02} {}.ogg", number + 1, storage::file_safe(&track.title));
            let path = out_dir.join(name);
            self.transport.export(rendition.blake3_root, &path).await?;
            written.push(path);
        }
        let artwork = out_dir.join("artwork");
        self.transport
            .export(manifest.manifest().artwork.blake3_root, &artwork)
            .await?;
        written.push(artwork);
        Ok(written)
    }

    /// As an origin: opens an offer to pair and returns the one-time code
    /// to show. It replaces any earlier offer, lasts a quarter of an hour,
    /// takes a few wrong tries, and is used up by the first device that
    /// pairs with it.
    pub fn offer_pairing(&self) -> String {
        let random = zeroize::Zeroizing::new(storage::random_seed());
        self.state().offer_pairing(&random, self.now())
    }

    /// As an origin: the artists a device has paired this node for.
    pub fn paired_artists(&self) -> Vec<ArtistId> {
        self.state().paired_artists()
    }

    /// As an artist's device: the origins paired with for an artist.
    pub fn paired_origins(&self, artist: &ArtistId) -> Vec<PeerAddr> {
        self.state().paired_origins(artist)
    }

    async fn ask_origin(
        &self,
        origin: &PeerAddr,
        request: pairing::Request,
    ) -> Result<pairing::Answer, NodeError> {
        let request = request
            .encode()
            .ok_or_else(|| NodeError::OriginRefused("the request cannot be sent".into()))?;
        let answer = self
            .transport
            .origin_request(origin, request)
            .await
            .map_err(|error| NodeError::OriginRefused(error.to_string()))?;
        pairing::Answer::decode(&answer)
            .map_err(|_| NodeError::OriginRefused("its answer is not one".into()))
    }

    /// As a server: opens a new offer to become its operator, replacing
    /// any earlier one, and returns the code. Good for a day, for one
    /// app, and for five wrong tries from anybody in all.
    pub fn offer_operator(&self) -> String {
        let random = zeroize::Zeroizing::new(storage::random_seed());
        self.state().offer_operator(&random, self.now())
    }

    /// As a server: the keys of the apps that administer it.
    pub fn operators(&self) -> Vec<PublicKey> {
        self.state().operators()
    }

    /// As a server: no app administers it any more, and here is a new
    /// code for one that shall. Invites and artists stay.
    pub fn reset_operators(&self) -> Result<String, NodeError> {
        storage::store_operators(&self.data_dir, &[])?;
        self.state().set_operators(Vec::new());
        storage::append_admin_log(
            &self.data_dir,
            &[format!(
                "{} every operator was removed, on the server",
                self.now().0
            )],
        );
        Ok(self.offer_operator())
    }

    /// As an operator's app: becomes the operator of the server at
    /// `server`, with the code the server printed. From then on this
    /// node keeps its network key: the server knows it by that.
    pub async fn pair_operator(&self, server: &PeerAddr, code: &str) -> Result<(), NodeError> {
        // Written down first: a key that rotated between the server's
        // yes and the note of it would be an operator nobody has.
        let before = storage::load_operated(&self.data_dir);
        let text = server.to_string();
        if !before.contains(&text) {
            let mut with = before.clone();
            with.push(text);
            storage::store_operated(&self.data_dir, &with)?;
        }
        let request = operator::Request::PairOperator {
            code: code.to_owned(),
        };
        if let Err(error) = self.ask_server(server, request).await {
            storage::store_operated(&self.data_dir, &before)?;
            return Err(error);
        }
        Ok(())
    }

    /// As an operator's app: the servers it runs.
    pub fn operated_servers(&self) -> Vec<PeerAddr> {
        storage::load_operated(&self.data_dir)
            .iter()
            .filter_map(|text| text.parse().ok())
            .collect()
    }

    /// As an operator's app, or an invited artist's device: asks the
    /// server at `server`.
    pub async fn ask_server(
        &self,
        server: &PeerAddr,
        request: operator::Request,
    ) -> Result<operator::Answer, NodeError> {
        let request = request
            .encode()
            .ok_or_else(|| NodeError::OriginRefused("the request cannot be sent".into()))?;
        let answer = self
            .transport
            .origin_request(server, request)
            .await
            .map_err(|error| NodeError::OriginRefused(error.to_string()))?;
        let answer = operator::Answer::decode(&answer)
            .map_err(|_| NodeError::OriginRefused("its answer is not one".into()))?;
        match answer {
            operator::Answer::Refused(why) => Err(NodeError::OriginRefused(
                match why {
                    operator::Refusal::NotOperator => "this app does not run that server",
                    operator::Refusal::BadCode => "the code is wrong, used or out of time",
                    operator::Refusal::Invalid => "what was sent does not check out",
                    operator::Refusal::Busy => "the server has too much of that, or too much to do",
                    operator::Refusal::BadInvite => {
                        "the invite is unknown, used, revoked or out of time"
                    }
                }
                .into(),
            )),
            answer => Ok(answer),
        }
    }

    /// As an artist's device: joins the server at `server` with an
    /// invite, for an artist whose signing key this node holds. What
    /// pairing does, with the invite's token in place of the code.
    pub async fn redeem_invite(
        &self,
        server: &PeerAddr,
        token: &operator::Token,
        artist: ArtistId,
    ) -> Result<(), NodeError> {
        let record = self
            .artist(&artist)
            .ok_or(NodeError::UnknownArtist(artist))?;
        let signing_key = record.signing_key();
        let key = self
            .artist_keys()?
            .into_iter()
            .find(|key| key.public() == signing_key)
            .ok_or(NodeError::NoArtistKey(artist))?;
        let me = self.transport.addr().id();
        let request = operator::Request::Redeem {
            token: *token,
            chain: record.to_message(),
            signature: pairing::sign_pairing(&key, &server.id(), &me, &artist),
        };
        self.ask_server(server, request).await?;
        self.remember_origin(artist, server)
    }

    fn remember_origin(&self, artist: ArtistId, origin: &PeerAddr) -> Result<(), NodeError> {
        self.state().add_paired_origin(artist, origin.clone());
        let text: Vec<String> = self
            .paired_origins(&artist)
            .iter()
            .map(PeerAddr::to_string)
            .collect();
        storage::store_pairing(&self.data_dir, Pairing::Origins, &artist, &text.join("\n"))?;
        Ok(())
    }

    /// As an artist's device: pairs with the origin at `origin`, using the
    /// code the origin showed, for an artist whose signing key this node
    /// holds. From then on the origin does what this device tells it
    /// about that artist, and this device sends it the artist's releases,
    /// also ahead of their date.
    ///
    /// The origin is dialled by the key in its address, so the code is
    /// sent to that server and no other.
    pub async fn pair(
        &self,
        origin: &PeerAddr,
        code: &str,
        artist: ArtistId,
    ) -> Result<(), NodeError> {
        let record = self
            .artist(&artist)
            .ok_or(NodeError::UnknownArtist(artist))?;
        let signing_key = record.signing_key();
        let key = self
            .artist_keys()?
            .into_iter()
            .find(|key| key.public() == signing_key)
            .ok_or(NodeError::NoArtistKey(artist))?;
        let me = self.transport.addr().id();
        let signature = pairing::sign_pairing(&key, &origin.id(), &me, &artist);
        let request = pairing::Request::Pair {
            code: code.to_owned(),
            chain: record.to_message(),
            signature,
        };
        match self.ask_origin(origin, request).await? {
            pairing::Answer::Ok => {}
            pairing::Answer::Refused(pairing::Refusal::BadCode) => {
                return Err(NodeError::OriginRefused(
                    "the code is wrong, used or out of time".into(),
                ))
            }
            other => return Err(NodeError::OriginRefused(format!("{other:?}"))),
        }
        self.remember_origin(artist, origin)
    }

    /// As an artist's device: brings the artist's paired origins up to
    /// date with the profile chain and every revocation held. Returns how
    /// many origins took all of it. An origin that is away is skipped;
    /// calling again later catches it up.
    pub async fn sync_origins(&self, artist: ArtistId) -> Result<usize, NodeError> {
        let record = self
            .artist(&artist)
            .ok_or(NodeError::UnknownArtist(artist))?;
        let revocations = self.state().revocations_of(&artist);
        let mut reached = 0;
        for origin in self.paired_origins(&artist) {
            let mut requests = vec![pairing::Request::Profile {
                chain: record.to_message(),
            }];
            // The list the profile names goes with it: the origin has
            // nobody else to ask for it once this device is off.
            if let Some(list) = record.endorsements() {
                requests.push(pairing::Request::Endorsements {
                    artist,
                    list: list.as_bytes().to_vec(),
                });
            }
            requests.extend(
                revocations
                    .iter()
                    .map(|revocation| pairing::Request::Revocation {
                        signed: revocation.as_bytes().to_vec(),
                    }),
            );
            let mut all = true;
            for request in requests {
                let answer = self.ask_origin(&origin, request).await;
                all &= matches!(answer, Ok(pairing::Answer::Ok));
            }
            reached += usize::from(all);
        }
        Ok(reached)
    }

    /// As an artist's device: tells every origin paired for the release's
    /// artist to fetch the release from this node, all renditions, also
    /// ahead of its release date. This node has to stay reachable until
    /// the origins have it ([`Node::push_status`]). Returns, per origin,
    /// whether it took the request.
    pub async fn push(
        &self,
        manifest_hash: Blake3Hash,
    ) -> Result<Vec<(PeerAddr, Result<(), String>)>, NodeError> {
        let manifest = self
            .state()
            .manifest(&manifest_hash)
            .ok_or(NodeError::UnknownManifest(manifest_hash))?;
        let artist = manifest.key().artist_id;
        let origins = self.paired_origins(&artist);
        if origins.is_empty() {
            return Err(NodeError::NoOrigin(artist));
        }
        self.sync_origins(artist).await?;
        let address = self.transport.addr().to_string();
        let mut results = Vec::new();
        for origin in origins {
            let request = pairing::Request::Push {
                manifest: manifest_hash,
                address: address.clone(),
            };
            let result = match self.ask_origin(&origin, request).await {
                Ok(pairing::Answer::Ok) => Ok(()),
                Ok(other) => Err(format!("{other:?}")),
                Err(error) => Err(error.to_string()),
            };
            results.push((origin, result));
        }
        Ok(results)
    }

    /// As an artist's device: how far each paired origin is with a
    /// release it was told to fetch. `None`: the origin did not answer.
    pub async fn push_status(
        &self,
        manifest_hash: Blake3Hash,
    ) -> Result<Vec<(PeerAddr, Option<pairing::PushState>)>, NodeError> {
        let manifest = self
            .state()
            .manifest(&manifest_hash)
            .ok_or(NodeError::UnknownManifest(manifest_hash))?;
        let mut states = Vec::new();
        for origin in self.paired_origins(&manifest.key().artist_id) {
            let request = pairing::Request::Status {
                manifest: manifest_hash,
            };
            let state = match self.ask_origin(&origin, request).await {
                Ok(pairing::Answer::Status(state)) => Some(state),
                _ => None,
            };
            states.push((origin, state));
        }
        Ok(states)
    }

    /// As an artist's device: asks each origin paired for the artist how
    /// it is doing. `None`: the origin did not answer, or does not know
    /// this device any more.
    pub async fn origin_health(
        &self,
        artist: &ArtistId,
    ) -> Vec<(PeerAddr, Option<pairing::Health>)> {
        let mut all = Vec::new();
        for origin in self.paired_origins(artist) {
            let health = match self.ask_origin(&origin, pairing::Request::Health).await {
                Ok(pairing::Answer::Health(health)) => Some(health),
                _ => None,
            };
            all.push((origin, health));
        }
        all
    }

    /// As an origin: does what paired devices have asked for since the
    /// last call (take in a profile, record a pairing, fetch a release,
    /// apply a revocation), in the order asked. Returns how many things
    /// were done. An origin calls this in a loop.
    pub async fn process_origin_work(&self) -> Result<usize, NodeError> {
        // What is quick (a profile, a revocation, an endorsement list) is
        // done in the order it came, one at a time. Pushed releases are
        // fetched several at once, so that one artist's long upload does
        // not hold up another's, and never before the quick work that
        // came with them.
        let in_order = tokio::sync::Mutex::new(());
        let fetching = std::sync::atomic::AtomicUsize::new(FETCH_LANES);
        let quick = || async {
            let _one_at_a_time = in_order.lock().await;
            let mut done = 0;
            loop {
                let work = self.state().take_work();
                let Some(work) = work else {
                    return done;
                };
                match work {
                    // Whatever is wrong with what a device sent is the
                    // device's to find out; it stops nothing else.
                    OriginWork::Artist(record) => {
                        self.adopt_artist(&record).await.ok();
                    }
                    OriginWork::Revocation(revocation) => {
                        self.apply_revocation(&revocation).await.ok();
                    }
                    // A list that is not the one the profile names is
                    // refused by core, and changes nothing.
                    OriginWork::Endorsements(artist, list) => {
                        self.set_endorsements(artist, list).await.ok();
                    }
                    OriginWork::Fetch { .. } => {}
                }
                done += 1;
            }
        };
        let fetch_lane = || async {
            let mut done = 0;
            loop {
                done += quick().await;
                let next = self.state().take_fetch();
                let Some(OriginWork::Fetch {
                    manifest,
                    source,
                    device,
                }) = next
                else {
                    fetching.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    return done;
                };
                let state = self.fetch_pushed(manifest, &source, &device).await;
                self.state()
                    .finish_fetch(device, manifest, state, self.now());
                done += 1;
            }
        };
        // While releases are fetched, quick work is still done as it
        // comes: a revocation does not wait for someone's album.
        let quick_lane = || async {
            let mut done = 0;
            loop {
                done += quick().await;
                if fetching.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                    return done;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        let done = tokio::join!(
            quick_lane(),
            fetch_lane(),
            fetch_lane(),
            fetch_lane(),
            fetch_lane()
        );
        // Not only after work from the queue: a revocation is applied as
        // it arrives.
        self.refresh_catalogue().await?;
        Ok(done.0 + done.1 + done.2 + done.3 + done.4)
    }

    /// Fetches a release a paired device pushed, every rendition, whether
    /// or not its date has passed. The manifest comes first and alone: a
    /// device may push only releases of an artist it speaks for.
    async fn fetch_pushed(
        &self,
        manifest_hash: Blake3Hash,
        source: &PeerAddr,
        device: &PublicKey,
    ) -> pairing::PushState {
        let failed = |why: String| pairing::PushState::Failed(why);
        let limit = SizeLimit::AtMost(MAX_MANIFEST_BYTES as u64);
        let known = self.state().manifest(&manifest_hash).is_some();
        if let Err(error) = self
            .transport
            .fetch(source, manifest_hash, limit, &mut |_| {})
            .await
        {
            return failed(format!("the manifest: {error}"));
        }
        let manifest = match self.transport.read(manifest_hash).await {
            Ok(bytes) => SignedManifest::decode(&bytes).ok(),
            Err(_) => None,
        };
        let allowed = manifest
            .as_ref()
            .is_some_and(|m| self.state().speaks_for(device, &m.key().artist_id));
        let Some(manifest) = manifest.filter(|_| allowed) else {
            if !known {
                self.discard(&[manifest_hash]).await.ok();
            }
            return failed("not a release of an artist that device speaks for".into());
        };
        // The bitrates every track has.
        let tracks = &manifest.manifest().tracks;
        let mut bitrates: Vec<u32> = tracks
            .first()
            .map(|track| track.renditions.iter().map(|r| r.bitrate).collect())
            .unwrap_or_default();
        bitrates.retain(|bitrate| {
            tracks
                .iter()
                .all(|track| track.renditions.iter().any(|r| r.bitrate == *bitrate))
        });
        // A release with no bitrate that every track has cannot be held
        // whole in any: saying it is held would be saying nothing.
        if bitrates.is_empty() {
            return failed("the release has no bitrate that every track has".into());
        }
        let fetched = self
            .fetch_early(manifest_hash, std::slice::from_ref(source), &bitrates)
            .await;
        match fetched {
            Ok(_) => pairing::PushState::Held,
            Err(error) => failed(format!("{error}")),
        }
    }

    /// The origins an artist's current profile lists, in the order to try
    /// them, as far as they are peer addresses.
    pub fn origins_of(&self, artist: &ArtistId) -> Vec<PeerAddr> {
        self.state().origins_of(artist)
    }

    /// As a tracker: checks the devices that have announced since the last
    /// call, and the listed ones that were reported, and lists those that
    /// pass. Returns how many checks were made. A node that tracks (an
    /// origin, a mirror) calls this in a loop.
    ///
    /// A check asks the device for one 1 KiB chunk of the blob, at a place
    /// picked at random, and verifies it against the blob's hash. A device
    /// that does not have that place is asked for the end of the blob
    /// instead, which every holder of any part has. Nothing is listed on
    /// a device's word.
    pub async fn check_announcers(&self) -> usize {
        let lane = || async {
            let mut made = 0;
            loop {
                let next = self.state().take_check(self.now());
                let Some((check, paused)) = next else {
                    return made;
                };
                let passed = !paused && self.holder_passes(&check).await;
                self.state().finish_check(&check, passed, self.now());
                made += 1;
            }
        };
        // Several at once: a device that is not there costs a connection
        // timeout, and should not hold up the others.
        let made = tokio::join!(
            lane(),
            lane(),
            lane(),
            lane(),
            lane(),
            lane(),
            lane(),
            lane()
        );
        made.0 + made.1 + made.2 + made.3 + made.4 + made.5 + made.6 + made.7
    }

    /// How many announcements wait to be checked.
    pub fn announcers_waiting(&self) -> usize {
        self.state().checks_waiting()
    }

    async fn holder_passes(&self, check: &state::HolderCheck) -> bool {
        let Ok(peer) = check.address.parse::<PeerAddr>() else {
            return false;
        };
        // The check needs the blob's size, and this node has it only if it
        // holds some of the blob: a tracker checks what it holds.
        let size = match self.transport.local(check.root).await {
            Ok(held) => held.size.filter(|size| *size > 0),
            Err(_) => None,
        };
        let Some(size) = size else {
            return false;
        };
        if peer.id() != check.holder {
            return false;
        }
        // Twice at most: a holder that was slow once is not dropped for
        // it. One that sends a wrong chunk gets no second try.
        for _ in 0..2 {
            let random = storage::random_seed();
            let mut pick = [0u8; 8];
            pick.copy_from_slice(&random[..8]);
            let offset = u64::from_le_bytes(pick) % size;
            match self.transport.probe(&peer, check.root, offset).await {
                Ok(()) => return true,
                // Not having that place is no fault in a device that holds
                // a part. The end of the blob is what every such device
                // has.
                Err(supersonic_net::FetchError::Unavailable(_)) => {
                    if self
                        .transport
                        .probe(&peer, check.root, size - 1)
                        .await
                        .is_ok()
                    {
                        return true;
                    }
                }
                Err(supersonic_net::FetchError::Tampered(_)) => return false,
                Err(_) => {}
            }
        }
        false
    }

    /// How many announcements of holders this node keeps, as an origin.
    /// Ones that no longer count are dropped first.
    pub fn holders_listed(&self) -> usize {
        let now = self.now();
        let mut state = self.state();
        state.expire_holders(now);
        state.holders_listed()
    }

    /// The artwork of a release, if it is here: the image file as the
    /// artist published it. It may be shown whether or not the release
    /// is out yet; not for a revoked release.
    pub async fn artwork(&self, manifest_hash: Blake3Hash) -> Result<Vec<u8>, NodeError> {
        let artwork = {
            let state = self.state();
            let manifest = state
                .manifest(&manifest_hash)
                .ok_or(NodeError::UnknownManifest(manifest_hash))?;
            if state.is_revoked(&manifest.key()) {
                return Err(NodeError::Revoked);
            }
            manifest.manifest().artwork
        };
        let bytes = self
            .transport
            .read(artwork.blake3_root)
            .await
            .map_err(|_| NodeError::NotHeld)?;
        if bytes.len() as u64 != artwork.size {
            return Err(NodeError::NotHeld);
        }
        Ok(bytes)
    }

    /// Whether the whole of a track is here in that bitrate.
    pub fn track_held(&self, manifest_hash: Blake3Hash, bitrate: u32, track: usize) -> bool {
        self.state()
            .copy(manifest_hash, bitrate)
            .is_some_and(|copy| copy.is_track_complete(track))
    }

    /// The signed manifest with that hash, if this node holds it.
    pub fn manifest(&self, manifest_hash: Blake3Hash) -> Option<SignedManifest> {
        self.state().manifest(&manifest_hash)
    }

    /// Reads the bytes in `range` of a track, for a player. The range is
    /// cut off at the end of the track. Refuses unless every byte of it is
    /// here and verified and core says it may be played right now: the
    /// copy need not be complete.
    pub async fn read_track(
        &self,
        manifest_hash: Blake3Hash,
        bitrate: u32,
        track: usize,
        range: std::ops::Range<u64>,
    ) -> Result<Vec<u8>, NodeError> {
        let (root, range) = {
            let state = self.state();
            let manifest = state
                .manifest(&manifest_hash)
                .ok_or(NodeError::UnknownManifest(manifest_hash))?;
            let rendition = manifest
                .manifest()
                .tracks
                .get(track)
                .ok_or(NodeError::NoSuchTrack(track))?
                .renditions
                .iter()
                .find(|rendition| rendition.bitrate == bitrate)
                .ok_or(NodeError::NoSuchBitrate(bitrate))?;
            let range = range.start..range.end.min(rendition.size);
            if !state.may_play(manifest_hash, bitrate, track, &range, self.now()) {
                return Err(NodeError::NotHeld);
            }
            (rendition.blake3_root, range)
        };
        // The copy's marks say it is here; the store has the last word.
        self.transport
            .read_range(root, range)
            .await
            .map_err(|_| NodeError::NotHeld)
    }

    /// Stops serving and closes the store.
    pub async fn shutdown(&self) {
        self.transport.shutdown().await;
    }
}
