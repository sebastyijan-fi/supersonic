//! The contract on a real node: for listening.
//!
//! What works: following servers by link, their catalogues in the
//! library, release pages with covers, and playing, fetched as it plays
//! and decoded by the native player (ADR 0027). What a device holds is
//! shared with others by the node as always.
//!
//! What does not, yet, and says so when asked: publishing and identity
//! (the command line does those), pairing, pinning, and the sharing
//! limits.

use std::collections::HashMap;
use std::net::ToSocketAddrs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use supersonic_core::chunk::CHUNK_SIZE;
use supersonic_core::copy::CopyState;
use supersonic_core::feed::Catalogue;
use supersonic_core::link::{InviteLink, Link, OriginLink};
use supersonic_core::manifest::SignedManifest;
use supersonic_core::operator;
use supersonic_core::playback::Timeline;
use supersonic_core::types::{ArtistId, Blake3Hash, ReleaseKey};
use supersonic_net::{PeerAddr, Reachability};
use supersonic_node::{Node as Peer, NodeConfig, NodeError as PeerError, Part};
use supersonic_player::{Bytes, Item, Player, Source as TrackSource, State};
use tokio::runtime::{Handle, Runtime};
use tokio::task::JoinHandle;

use crate::contract::*;

mod publish;
mod studio;

/// How long a server is given to answer when a person is waiting.
const PATIENCE: Duration = Duration::from_secs(20);
/// How often followed servers are asked what they list.
const REFRESH: Duration = Duration::from_secs(15 * 60);
/// The storage limit until the person sets one.
const DEFAULT_STORAGE_CAP: u64 = 10_000_000_000;
/// The least the storage limit can be set to.
const LEAST_STORAGE_CAP: u64 = 1_000_000_000;
/// How often what is backed up is looked over for something missing.
const KEEP: Duration = Duration::from_secs(60);
/// How often the fetching follows the playhead.
const FOLLOW: Duration = Duration::from_millis(400);
/// How many releases of a server are looked up at once.
const AT_ONCE: usize = 4;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A link of a profile, as the screens have it.
fn shown_link(link: &supersonic_core::identity::ProfileLink) -> SupportLink {
    use supersonic_core::identity::LinkKind as Signed;
    SupportLink {
        label: link.label.clone(),
        url: link.url.clone(),
        kind: match link.kind {
            Signed::Support => LinkKind::Support,
            Signed::Social => LinkKind::Social,
            Signed::Other => LinkKind::Other,
        },
    }
}

/// A gig of a profile, as the screens have it.
fn shown_gig(gig: &supersonic_core::identity::Gig) -> Gig {
    Gig {
        date: gig.date.clone(),
        venue: gig.venue.clone(),
        city: gig.city.clone(),
        url: gig.url.clone(),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn not_built(what: &str) -> NodeError {
    NodeError::Busy {
        what: format!("{what} is not connected to the real node yet"),
    }
}

/// A release's id in the contract: artist id and release id.
fn release_id(key: &ReleaseKey) -> ReleaseId {
    format!("{}-{}", key.artist_id, key.release_id)
}

fn release_key(id: &str) -> Option<ReleaseKey> {
    let (artist, release) = id.split_once('-')?;
    Some(ReleaseKey {
        artist_id: artist.parse().ok()?,
        release_id: release.parse().ok()?,
    })
}

/// Where a server's node is: the link's host, looked up now.
fn addr_of(link: &OriginLink) -> Result<PeerAddr, NodeError> {
    let host = link.host.trim_matches(|c| c == '[' || c == ']');
    let found = (host, link.udp_port)
        .to_socket_addrs()
        .map_err(|_| NodeError::OriginOffline)?
        .collect::<Vec<_>>();
    if found.is_empty() {
        return Err(NodeError::OriginOffline);
    }
    Ok(PeerAddr::new(link.key, found, Vec::new()))
}

/// A server as its operator names it: its link, or the address the
/// server printed (`<key>@<ip>:<port>`).
fn server_from(text: &str) -> Result<OriginLink, NodeError> {
    let text = text.trim();
    if let Ok(link) = text.parse::<Link>() {
        return Ok(link.origin().clone());
    }
    let not_one = || NodeError::NotALink {
        message: "give the server's link, or the address it printed".to_owned(),
    };
    let addr: PeerAddr = text.parse().map_err(|_| not_one())?;
    let at = addr.direct().first().ok_or_else(not_one)?;
    Ok(OriginLink {
        host: match at.ip() {
            std::net::IpAddr::V4(ip) => ip.to_string(),
            std::net::IpAddr::V6(ip) => format!("[{ip}]"),
        },
        https_port: None,
        key: addr.id(),
        udp_port: at.port(),
    })
}

/// What a server's refusal, or its silence, is to the person.
fn operator_error(error: PeerError) -> NodeError {
    match error {
        PeerError::ServerRefused(why) => match why {
            operator::Refusal::NotOperator => NodeError::NotOperator,
            operator::Refusal::BadCode => NodeError::PairingRejected,
            operator::Refusal::BadInvite => NodeError::BadInvite,
            operator::Refusal::Invalid => NodeError::Busy {
                what: "the server did not accept that".to_owned(),
            },
            operator::Refusal::Busy => NodeError::Busy {
                what: "the server has too many of those, or too much to do".to_owned(),
            },
        },
        _ => NodeError::OriginOffline,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn operated_server(link: &OriginLink) -> OperatedServer {
    OperatedServer {
        id: link.key.to_string(),
        address: link.host.clone(),
        link: Link::Origin(link.clone()).to_string(),
    }
}

/// A server this device knows: followed, or only looked at.
#[derive(Clone)]
struct Server {
    link: OriginLink,
    catalogue: Catalogue,
    last_answered: Option<u64>,
    added: bool,
}

impl Server {
    fn id(&self) -> ServerId {
        self.link.key.to_string()
    }

    /// Where its node is: the link's host, looked up now.
    fn addr(&self) -> Result<PeerAddr, NodeError> {
        addr_of(&self.link)
    }

    fn summary(&self) -> ServerSummary {
        ServerSummary {
            id: self.id(),
            // Its own name for itself, if it gives one; else where it is.
            name: self
                .catalogue
                .profile
                .as_ref()
                .map_or_else(|| self.link.host.clone(), |profile| profile.name.clone()),
            link: Link::Origin(self.link.clone()).to_string(),
            added: self.added,
            artist_count: self.catalogue.artists.len() as u32,
            release_count: self
                .catalogue
                .artists
                .iter()
                .map(|artist| artist.releases.len() as u32)
                .sum(),
            last_answered: self.last_answered,
        }
    }
}

/// What the background work and the contract's methods both touch.
#[derive(Default)]
struct Known {
    /// By id.
    servers: HashMap<ServerId, Server>,
    /// Where each release can be had from.
    sources: HashMap<ReleaseKey, Vec<PeerAddr>>,
    /// The cover files written so far, by manifest hash.
    covers: HashMap<Blake3Hash, PathBuf>,
    /// The artists this device backs up: everything of theirs is
    /// fetched whole and kept.
    pinned: std::collections::HashSet<ArtistId>,
    /// When each release was last played, in Unix seconds: what has
    /// gone unplayed longest is the first to go when space is needed.
    played: HashMap<ReleaseKey, u64>,
    /// The artists followed: what they release is looked for and
    /// shown first.
    followed: std::collections::HashSet<ArtistId>,
    /// The releases on the shelf: fetched whole and kept.
    kept: std::collections::HashSet<ReleaseKey>,
    /// The release playing now, which is not removed for space.
    playing: Option<ReleaseKey>,
    /// The artist's own server, as last asked.
    own_origin: studio::OriginSeen,
}

/// What the app has in common with the tasks it starts.
struct Common {
    peer: Peer,
    known: Mutex<Known>,
    data_dir: PathBuf,
    /// Something the library shows has changed.
    library_changed: AtomicBool,
    /// The highest bitrate played and kept, in bits per second.
    quality: std::sync::atomic::AtomicU32,
    /// Wakes the task that fetches what is backed up and keeps the
    /// music here within the storage limit.
    keep: tokio::sync::Notify,
    /// The most music this device keeps, in bytes.
    storage_cap: std::sync::atomic::AtomicU64,
    /// The artist's own server began or stopped answering.
    origin_changed: AtomicBool,
    /// What the publishing job has to tell.
    publish: Mutex<publish::Job>,
}

impl Common {
    /// The latest manifest of every release known here.
    fn manifests(&self) -> Vec<SignedManifest> {
        let mut keys: Vec<ReleaseKey> = self.peer.releases().iter().map(|info| info.key).collect();
        keys.sort_by_key(|key| (*key.artist_id.as_bytes(), *key.release_id.as_bytes()));
        keys.dedup();
        keys.iter()
            .filter_map(|key| self.peer.latest_manifest(key))
            .collect()
    }

    /// The bytes of a release that are here: its whole tracks, in
    /// every bitrate. (Parts of tracks and covers are not counted.)
    fn stored(&self, manifest: &SignedManifest) -> u64 {
        let hash = manifest.hash();
        let tracks = manifest.manifest().tracks.iter().enumerate();
        tracks
            .flat_map(|(index, track)| {
                track
                    .renditions
                    .iter()
                    .filter(move |r| self.peer.track_held(hash, r.bitrate, index))
                    .map(|r| r.size)
            })
            .sum()
    }

    fn used(&self) -> u64 {
        let manifests = self.manifests();
        manifests.iter().map(|manifest| self.stored(manifest)).sum()
    }

    /// Brings what is kept here within the storage limit: while there
    /// is too much, the release that has gone unplayed longest is
    /// removed. Never one of an artist backed up, the one playing, or
    /// one this device is the source of. If those alone are over the
    /// limit, they stay, and nothing more is fetched for backing up.
    async fn make_room(&self) {
        let cap = self.storage_cap.load(Ordering::Relaxed);
        let mut spared = std::collections::HashSet::new();
        loop {
            let manifests = self.manifests();
            let sizes: Vec<u64> = manifests.iter().map(|m| self.stored(m)).collect();
            if sizes.iter().sum::<u64>() <= cap {
                return;
            }
            let oldest = {
                let known = locked(&self.known);
                manifests
                    .iter()
                    .zip(&sizes)
                    .filter(|(_, size)| **size > 0)
                    .map(|(manifest, _)| manifest.key())
                    .filter(|key| {
                        !known.pinned.contains(&key.artist_id)
                            && !known.kept.contains(key)
                            && known.playing != Some(*key)
                            && !spared.contains(key)
                    })
                    .min_by_key(|key| {
                        (
                            known.played.get(key).copied().unwrap_or(0),
                            *key.artist_id.as_bytes(),
                            *key.release_id.as_bytes(),
                        )
                    })
            };
            let Some(key) = oldest else {
                return;
            };
            if !matches!(self.peer.remove_audio(key).await, Ok(true)) {
                spared.insert(key);
            }
            self.library_changed.store(true, Ordering::Release);
        }
    }

    /// Writes down when each release was last played.
    fn save_played(&self) {
        let mut lines: Vec<String> = locked(&self.known)
            .played
            .iter()
            .map(|(key, at)| format!("{} {at}", release_id(key)))
            .collect();
        lines.sort();
        let temporary = self.data_dir.join("played.new");
        if std::fs::write(&temporary, lines.join("\n") + "\n").is_ok() {
            std::fs::rename(temporary, self.data_dir.join("played")).ok();
        }
    }
}

/// The bitrate to play or keep a release in: the best it has at or
/// below `most`, otherwise its lowest.
fn bitrate_of(manifest: &SignedManifest, most: u32) -> u32 {
    let bitrates: Vec<u32> = manifest
        .manifest()
        .tracks
        .first()
        .map(|track| track.renditions.iter().map(|r| r.bitrate).collect())
        .unwrap_or_default();
    bitrates
        .iter()
        .copied()
        .filter(|bitrate| *bitrate <= most)
        .max()
        .or(bitrates.iter().copied().min())
        .unwrap_or(most)
}

fn bitrate_for(quality: Quality) -> u32 {
    match quality {
        Quality::Standard => 128_000,
        Quality::DataSaver => 64_000,
    }
}

/// What is playing.
struct Session {
    manifest: SignedManifest,
    /// Which tracks were wholly on this device when this play began.
    /// A track fetched while it plays came from elsewhere, and is said
    /// to have, also once all of it has arrived.
    here_before: Vec<bool>,
    /// Follows the playhead with fetching. Stopped when this is dropped.
    follower: JoinHandle<()>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.follower.abort();
    }
}

/// The contract on a real node.
pub struct RealNode {
    runtime: Runtime,
    common: Arc<Common>,
    player: Arc<Player>,
    #[cfg(feature = "sound")]
    _device: Option<supersonic_player::device::Device>,
    /// Why there is no sound, if there is none.
    no_sound: Option<String>,
    session: Option<Session>,
    volume: u8,
    limits: SharingLimits,
    events: Vec<NodeEvent>,
    last_playback: Option<PlaybackState>,
    /// Releases being prepared, kept across restarts.
    drafts: Vec<publish::Kept>,
    refresher: JoinHandle<()>,
    keeper: JoinHandle<()>,
}

impl Drop for RealNode {
    fn drop(&mut self) {
        self.refresher.abort();
        self.keeper.abort();
        self.session = None;
        self.player.stop();
        let common = self.common.clone();
        self.runtime.block_on(async move {
            tokio::time::timeout(Duration::from_secs(5), common.peer.shutdown())
                .await
                .ok();
        });
    }
}

/// The file a cover is written to: named by the manifest, with an
/// extension that says what kind of image it is, which is how the
/// webview is told.
fn cover_path(dir: &Path, manifest: Blake3Hash, image: &[u8]) -> PathBuf {
    let extension = if image.starts_with(b"\x89PNG") {
        "png"
    } else if image.starts_with(b"\xff\xd8") {
        "jpg"
    } else if image.len() > 12 && &image[8..12] == b"WEBP" {
        "webp"
    } else if image.starts_with(b"GIF8") {
        "gif"
    } else {
        "img"
    };
    dir.join("covers").join(format!("{manifest}.{extension}"))
}

/// The address the webview shows a local file by (Tauri's asset
/// protocol). Not a network address: nothing listens.
fn asset_url(path: &Path) -> String {
    let mut encoded = String::new();
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    if cfg!(windows) {
        format!("http://asset.localhost/{encoded}")
    } else {
        format!("asset://localhost/{encoded}")
    }
}

impl Common {
    /// Asks a server what it lists, and fetches what each release is
    /// (manifest, artist, cover; no audio) for those not yet known.
    async fn look_at(&self, server: &mut Server) -> Result<(), NodeError> {
        let addr = server.addr()?;
        let (_, catalogue) = self
            .peer
            .catalogue_of(&addr)
            .await
            .map_err(|error| match error {
                PeerError::NoCatalogue => NodeError::NoCatalogue,
                _ => NodeError::OriginOffline,
            })?;
        server.catalogue = catalogue;
        server.last_answered = Some(now());
        let listed: Vec<(ReleaseKey, Blake3Hash)> = server
            .catalogue
            .artists
            .iter()
            .flat_map(|artist| {
                artist.releases.iter().map(|release| {
                    let key = ReleaseKey {
                        artist_id: artist.artist,
                        release_id: release.release,
                    };
                    (key, release.manifest_hash)
                })
            })
            .collect();
        for batch in listed.chunks(AT_ONCE) {
            let fetches = batch.iter().map(|(key, manifest)| {
                let addr = addr.clone();
                async move {
                    {
                        let mut known = locked(&self.known);
                        let sources = known.sources.entry(*key).or_default();
                        if !sources.contains(&addr) {
                            sources.push(addr.clone());
                        }
                    }
                    self.describe(*manifest, &[addr]).await.ok();
                }
            });
            n0_join(fetches).await;
        }
        self.library_changed.store(true, Ordering::Release);
        // Something new of an artist backed up may be listed.
        self.keep.notify_one();
        Ok(())
    }

    /// Asks an artist's own servers, as their profile names them, what
    /// they list of the artist, and fetches what each release is. Not
    /// those in `asked`, which were asked already.
    async fn look_for(&self, artist: ArtistId, asked: &[supersonic_core::types::PublicKey]) {
        for addr in self.peer.origins_of(&artist) {
            if asked.contains(&addr.id()) {
                continue;
            }
            let Ok((_, catalogue)) = self.peer.catalogue_of(&addr).await else {
                continue;
            };
            let theirs = catalogue.artists.iter().filter(|a| a.artist == artist);
            for release in theirs.flat_map(|a| a.releases.iter()) {
                let key = ReleaseKey {
                    artist_id: artist,
                    release_id: release.release,
                };
                {
                    let mut known = locked(&self.known);
                    let sources = known.sources.entry(key).or_default();
                    if !sources.contains(&addr) {
                        sources.push(addr.clone());
                    }
                }
                self.describe(release.manifest_hash, std::slice::from_ref(&addr))
                    .await
                    .ok();
            }
            self.library_changed.store(true, Ordering::Release);
            self.keep.notify_one();
        }
    }

    /// Makes sure what a release is, and its cover, are on this device.
    async fn describe(&self, manifest: Blake3Hash, sources: &[PeerAddr]) -> Result<(), PeerError> {
        let covered = locked(&self.known).covers.contains_key(&manifest);
        if covered && self.peer.manifest(manifest).is_some() {
            return Ok(());
        }
        self.peer.fetch_metadata(manifest, sources).await?;
        let image = self.peer.artwork(manifest).await?;
        let path = cover_path(&self.data_dir, manifest, &image);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, image)?;
        locked(&self.known).covers.insert(manifest, path);
        Ok(())
    }

    fn servers_file(&self) -> PathBuf {
        self.data_dir.join("servers")
    }

    /// Writes the list of followed servers: one link a line.
    fn store_servers(&self) -> std::io::Result<()> {
        let mut links: Vec<String> = locked(&self.known)
            .servers
            .values()
            .filter(|server| server.added)
            .map(|server| Link::Origin(server.link.clone()).to_string())
            .collect();
        links.sort();
        let temporary = self.data_dir.join("servers.new");
        std::fs::write(&temporary, links.join("\n") + "\n")?;
        std::fs::rename(temporary, self.servers_file())
    }
}

/// Runs a handful of futures side by side.
async fn n0_join<F: std::future::Future<Output = ()>>(futures: impl Iterator<Item = F>) {
    let mut set = Vec::new();
    for future in futures {
        set.push(Box::pin(future));
    }
    std::future::poll_fn(|context| {
        set.retain_mut(|future| future.as_mut().poll(context).is_pending());
        if set.is_empty() {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;
}

/// One track's bytes, read from the node as far as they have arrived.
struct NodeTrack {
    common: Arc<Common>,
    handle: Handle,
    manifest: Blake3Hash,
    bitrate: u32,
    track: usize,
    size: u64,
    duration_ms: u64,
    seek: Vec<u64>,
}

impl TrackSource for NodeTrack {
    fn size(&self) -> u64 {
        self.size
    }

    fn read(&mut self, offset: u64, most: usize) -> Bytes {
        // One verification chunk at a time: the node gives a range only
        // if all of it is here, and chunks arrive whole.
        let in_chunk = CHUNK_SIZE - offset % CHUNK_SIZE;
        let end = (offset + (most as u64).min(in_chunk)).min(self.size);
        let read = self.handle.block_on(self.common.peer.read_track(
            self.manifest,
            self.bitrate,
            self.track,
            offset..end,
        ));
        match read {
            Ok(bytes) if !bytes.is_empty() => Bytes::Some(bytes),
            Ok(_) | Err(PeerError::NotHeld) => Bytes::NotYet,
            Err(error) => Bytes::Failed(error.to_string()),
        }
    }

    fn start_of(&self, at_ms: u64) -> u64 {
        Timeline {
            size: self.size,
            duration_ms: self.duration_ms,
            seek: &self.seek,
        }
        .start_of(at_ms)
    }
}

impl RealNode {
    /// Opens the node in `data_dir`, creating it if need be, and the
    /// sound output if this build has one.
    pub fn open(data_dir: PathBuf) -> Result<Self, String> {
        Self::open_with(data_dir, true)
    }

    /// [`RealNode::open`], with or without the public relays. Without
    /// them the node reaches only what it can connect to directly:
    /// for tests, which stay on the machine.
    pub fn open_with(data_dir: PathBuf, relays: bool) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("supersonic-node")
            .build()
            .map_err(|error| error.to_string())?;
        let mut config = NodeConfig::new(data_dir.join("node"));
        // Relays, so that a device behind a home router can be reached
        // by those it shares with.
        if relays {
            config.reachability = Reachability::PublicRelays;
        }
        let peer = runtime
            .block_on(Peer::open(config))
            .map_err(|error| error.to_string())?;

        let mut known = Known::default();
        // The covers written before.
        if let Ok(files) = std::fs::read_dir(data_dir.join("covers")) {
            for file in files.flatten() {
                let path = file.path();
                let manifest = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .and_then(|stem| stem.parse::<Blake3Hash>().ok());
                if let Some(manifest) = manifest {
                    known.covers.insert(manifest, path);
                }
            }
        }
        // The servers followed before. What they list is asked for in
        // the background; until then they show as they were left.
        let followed = std::fs::read_to_string(data_dir.join("servers")).unwrap_or_default();
        for line in followed.lines() {
            if let Ok(Link::Origin(link)) = line.parse::<Link>() {
                let server = Server {
                    link,
                    catalogue: Catalogue::default(),
                    last_answered: None,
                    added: true,
                };
                known.servers.insert(server.id(), server);
            }
        }
        let backed_up = std::fs::read_to_string(data_dir.join("backed-up")).unwrap_or_default();
        known.pinned = backed_up
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect();
        let followed = std::fs::read_to_string(data_dir.join("followed")).unwrap_or_default();
        known.followed = followed
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect();
        let kept = std::fs::read_to_string(data_dir.join("kept")).unwrap_or_default();
        known.kept = kept.lines().filter_map(release_key).collect();
        let played = std::fs::read_to_string(data_dir.join("played")).unwrap_or_default();
        known.played = played
            .lines()
            .filter_map(|line| {
                let (id, at) = line.split_once(' ')?;
                Some((release_key(id)?, at.trim().parse().ok()?))
            })
            .collect();
        let storage_cap = std::fs::read_to_string(data_dir.join("storage-limit"))
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_STORAGE_CAP);
        let quality = std::fs::read_to_string(data_dir.join("quality"))
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
            .unwrap_or(128_000);
        let drafts = Self::load_drafts(&data_dir);
        let common = Arc::new(Common {
            peer,
            known: Mutex::new(known),
            data_dir,
            library_changed: AtomicBool::new(false),
            quality: std::sync::atomic::AtomicU32::new(quality),
            keep: tokio::sync::Notify::new(),
            storage_cap: std::sync::atomic::AtomicU64::new(storage_cap),
            origin_changed: AtomicBool::new(false),
            publish: Mutex::new(publish::Job::default()),
        });

        // Backing up: everything of a pinned artist that is out is
        // fetched whole, now and whenever something new of theirs is
        // listed.
        let keeping = common.clone();
        let keeper = runtime.spawn(async move {
            loop {
                let (pinned, kept) = {
                    let known = locked(&keeping.known);
                    (known.pinned.clone(), known.kept.clone())
                };
                let most = keeping.quality.load(Ordering::Relaxed);
                let mut keys: Vec<ReleaseKey> = keeping
                    .peer
                    .releases()
                    .iter()
                    .map(|info| info.key)
                    .filter(|key| pinned.contains(&key.artist_id) || kept.contains(key))
                    .collect();
                keys.sort_by_key(|key| (*key.artist_id.as_bytes(), *key.release_id.as_bytes()));
                keys.dedup();
                keeping.make_room().await;
                if let Some(artist) = keeping.own_artist() {
                    keeping.check_origin(artist).await;
                }
                for key in keys {
                    // What is backed up is not fetched past the limit.
                    if keeping.used() >= keeping.storage_cap.load(Ordering::Relaxed) {
                        break;
                    }
                    let Some(manifest) = keeping.peer.latest_manifest(&key) else {
                        continue;
                    };
                    let hash = manifest.hash();
                    let bitrate = bitrate_of(&manifest, most);
                    let tracks = manifest.manifest().tracks.len();
                    let whole =
                        (0..tracks).all(|track| keeping.peer.track_held(hash, bitrate, track));
                    if whole || manifest.release_at().0 > now() {
                        continue;
                    }
                    let mut sources = locked(&keeping.known)
                        .sources
                        .get(&key)
                        .cloned()
                        .unwrap_or_default();
                    if sources.is_empty() {
                        sources = keeping.peer.origins_of(&key.artist_id);
                    }
                    if sources.is_empty() {
                        continue;
                    }
                    let changed = &keeping.library_changed;
                    keeping
                        .peer
                        .fetch(hash, &sources, bitrate, &mut |_| {
                            changed.store(true, Ordering::Release);
                        })
                        .await
                        .ok();
                    changed.store(true, Ordering::Release);
                    keeping.make_room().await;
                }
                tokio::select! {
                    () = keeping.keep.notified() => {}
                    () = tokio::time::sleep(KEEP) => {}
                }
            }
        });

        let refreshing = common.clone();
        let refresher = runtime.spawn(async move {
            loop {
                let followed: Vec<Server> = locked(&refreshing.known)
                    .servers
                    .values()
                    .filter(|server| server.added)
                    .cloned()
                    .collect();
                for mut server in followed {
                    if refreshing.look_at(&mut server).await.is_ok() {
                        let mut known = locked(&refreshing.known);
                        // Unless it was removed in the meantime.
                        if let Some(kept) = known.servers.get_mut(&server.id()) {
                            server.added = kept.added;
                            *kept = server;
                        }
                    }
                }
                // What artists followed or backed up have released, asked
                // of their own servers where no followed server is one.
                let (artists, asked): (Vec<ArtistId>, Vec<_>) = {
                    let known = locked(&refreshing.known);
                    (
                        known.followed.union(&known.pinned).copied().collect(),
                        known
                            .servers
                            .values()
                            .filter(|server| server.added)
                            .map(|server| server.link.key)
                            .collect(),
                    )
                };
                for artist in artists {
                    refreshing.look_for(artist, &asked).await;
                }
                // What this device holds is told to the origins, so that
                // others can find it here.
                refreshing.peer.tell_trackers().await;
                tokio::time::sleep(REFRESH).await;
            }
        });

        let player = Arc::new(Player::new());
        #[cfg(feature = "sound")]
        let (device, no_sound) = match supersonic_player::device::Device::open(player.renderer()) {
            Ok(device) => (Some(device), None),
            Err(error) => (None, Some(error.to_string())),
        };
        #[cfg(not(feature = "sound"))]
        let no_sound = Some("this build has no sound output".to_owned());

        Ok(Self {
            runtime,
            common,
            player,
            #[cfg(feature = "sound")]
            _device: device,
            no_sound,
            session: None,
            volume: 80,
            limits: SharingLimits {
                storage_cap_bytes: storage_cap,
                monthly_upload_cap_bytes: 50 * 1024 * 1024 * 1024,
                wifi_only: false,
                quiet_hours: None,
            },
            events: Vec::new(),
            last_playback: None,
            drafts,
            refresher,
            keeper,
        })
    }

    fn peer(&self) -> &Peer {
        &self.common.peer
    }

    /// Runs something that talks to the network, for no longer than a
    /// person will wait.
    fn wait<T>(
        &self,
        work: impl std::future::Future<Output = Result<T, NodeError>>,
    ) -> Result<T, NodeError> {
        self.runtime.block_on(async {
            tokio::time::timeout(PATIENCE, work)
                .await
                .unwrap_or(Err(NodeError::OriginOffline))
        })
    }

    /// Follows a server that lists nothing yet, without asking it.
    fn remember_server(&mut self, link: &str) {
        let Ok(Link::Origin(origin)) = link.parse::<Link>() else {
            return;
        };
        locked(&self.common.known)
            .servers
            .entry(origin.key.to_string())
            .or_insert(Server {
                link: origin,
                catalogue: Catalogue::default(),
                last_answered: None,
                added: false,
            })
            .added = true;
        self.common.store_servers().ok();
        self.events.push(NodeEvent::LibraryChanged);
    }

    /// The servers this app runs, as written down when it paired.
    fn operated(&self) -> Vec<OriginLink> {
        std::fs::read_to_string(self.common.data_dir.join("operated"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| match line.trim().parse::<Link>() {
                Ok(Link::Origin(link)) => Some(link),
                _ => None,
            })
            .collect()
    }

    fn operated_link(&self, server_id: &str) -> Result<OriginLink, NodeError> {
        self.operated()
            .into_iter()
            .find(|link| link.key.to_string() == server_id)
            .ok_or(NodeError::NotOperator)
    }

    fn ask_operated(
        &self,
        link: &OriginLink,
        request: operator::Request,
    ) -> Result<operator::Answer, NodeError> {
        let addr = addr_of(link)?;
        self.wait(async {
            self.common
                .peer
                .ask_server(&addr, request)
                .await
                .map_err(operator_error)
        })
    }

    fn artist_name(&self, artist: &ArtistId) -> String {
        self.peer()
            .artist(artist)
            .and_then(|record| record.head().map(|head| head.profile().name.clone()))
            .unwrap_or_else(|| "Unknown artist".to_owned())
    }

    /// The newest version this device knows of every release.
    fn manifests(&self) -> Vec<SignedManifest> {
        self.common.manifests()
    }

    /// Removes a release's audio from this device, stopping it first
    /// if it is what plays.
    fn remove(&mut self, key: ReleaseKey) -> Result<(), NodeError> {
        if locked(&self.common.known).playing == Some(key) {
            self.session = None;
            self.player.stop();
            locked(&self.common.known).playing = None;
        }
        let common = self.common.clone();
        let removed = self
            .runtime
            .block_on(async move { common.peer.remove_audio(key).await });
        match removed {
            Ok(_) => Ok(()),
            Err(PeerError::KeptAsSource) => Err(NodeError::Busy {
                what: "this computer is where that release comes from, so it stays".to_owned(),
            }),
            Err(error) => Err(NodeError::Busy {
                what: format!("it could not be removed: {error}"),
            }),
        }
    }

    /// The bitrate a release is played and kept in, by the quality
    /// chosen.
    fn bitrate(&self, manifest: &SignedManifest) -> u32 {
        bitrate_of(manifest, self.common.quality.load(Ordering::Relaxed))
    }

    fn pinned(&self, artist: &ArtistId) -> bool {
        locked(&self.common.known).pinned.contains(artist)
    }

    fn set_pinned(&mut self, id: &str, pinned: bool) -> Result<ArtistSummary, NodeError> {
        let missing = || NodeError::NotFound {
            what: format!("artist {id}"),
        };
        let artist: ArtistId = id.parse().map_err(|_| missing())?;
        self.peer().artist(&artist).ok_or_else(missing)?;
        let list = {
            let mut known = locked(&self.common.known);
            if pinned {
                known.pinned.insert(artist);
            } else {
                known.pinned.remove(&artist);
            }
            let mut list: Vec<String> = known.pinned.iter().map(ArtistId::to_string).collect();
            list.sort();
            list
        };
        let file = self.common.data_dir.join("backed-up");
        let temporary = self.common.data_dir.join("backed-up.new");
        std::fs::write(&temporary, list.join("\n") + "\n")
            .and_then(|()| std::fs::rename(temporary, file))
            .map_err(|error| NodeError::Busy {
                what: format!("the list of artists backed up could not be written: {error}"),
            })?;
        self.common.keep.notify_one();
        self.events.push(NodeEvent::LibraryChanged);
        let releases: Vec<ReleaseSummary> = self
            .manifests()
            .iter()
            .filter(|manifest| manifest.key().artist_id == artist)
            .map(|manifest| self.summary(manifest))
            .collect();
        Ok(self.artist_summary(&artist, &releases))
    }

    fn summary(&self, manifest: &SignedManifest) -> ReleaseSummary {
        let body = manifest.manifest();
        let key = manifest.key();
        let hash = manifest.hash();
        let infos = self.peer().releases();
        let info = infos.iter().find(|info| info.manifest_hash == hash);
        let revoked = info.is_some_and(|info| {
            matches!(info.state, supersonic_core::release::ReleaseState::Revoked)
        });
        let copies = info.map(|info| info.copies.as_slice()).unwrap_or_default();
        let bitrate = self.bitrate(manifest);
        let whole =
            (0..body.tracks.len()).all(|track| self.peer().track_held(hash, bitrate, track));
        let some = (0..body.tracks.len()).any(|track| self.peer().track_held(hash, bitrate, track));
        let held = if whole && !body.tracks.is_empty() {
            Held::Complete
        } else if some
            || copies
                .iter()
                .any(|(_, state)| *state == CopyState::Playable)
        {
            Held::Partial
        } else {
            Held::None
        };
        let own = self
            .peer()
            .artist_keys()
            .map(|keys| {
                let signer = manifest.signer();
                keys.iter().any(|key| key.public() == signer)
            })
            .unwrap_or(false);
        // One look, let go of before anything else is asked.
        let (artwork, kept) = {
            let known = locked(&self.common.known);
            (
                known.covers.get(&hash).map(|path| asset_url(path)),
                known.kept.contains(&key),
            )
        };
        ReleaseSummary {
            id: release_id(&key),
            artist_id: key.artist_id.to_string(),
            artist_name: self.artist_name(&key.artist_id),
            title: body.title.clone(),
            kind: match body.kind {
                supersonic_core::manifest::ReleaseKind::Single => ReleaseKind::Single,
                supersonic_core::manifest::ReleaseKind::Ep => ReleaseKind::Ep,
                supersonic_core::manifest::ReleaseKind::Album => ReleaseKind::Album,
            },
            release_at: body.release_at.0,
            artwork,
            track_count: body.tracks.len() as u32,
            own,
            state: if revoked {
                ReleaseState::Revoked
            } else if body.release_at.0 > now() {
                ReleaseState::Scheduled
            } else {
                ReleaseState::Live
            },
            held,
            kept,
        }
    }

    fn set_followed(&mut self, id: &str, followed: bool) -> Result<ArtistSummary, NodeError> {
        let missing = || NodeError::NotFound {
            what: format!("artist {id}"),
        };
        let artist: ArtistId = id.parse().map_err(|_| missing())?;
        self.peer().artist(&artist).ok_or_else(missing)?;
        let list = {
            let mut known = locked(&self.common.known);
            if followed {
                known.followed.insert(artist);
            } else {
                known.followed.remove(&artist);
            }
            let mut list: Vec<String> = known.followed.iter().map(ArtistId::to_string).collect();
            list.sort();
            list
        };
        let temporary = self.common.data_dir.join("followed.new");
        std::fs::write(&temporary, list.join("\n") + "\n")
            .and_then(|()| std::fs::rename(temporary, self.common.data_dir.join("followed")))
            .map_err(|error| NodeError::Busy {
                what: format!("the list of artists followed could not be written: {error}"),
            })?;
        self.events.push(NodeEvent::LibraryChanged);
        let releases: Vec<ReleaseSummary> = self
            .manifests()
            .iter()
            .filter(|manifest| manifest.key().artist_id == artist)
            .map(|manifest| self.summary(manifest))
            .collect();
        Ok(self.artist_summary(&artist, &releases))
    }

    fn set_kept(&mut self, id: &str, kept: bool) -> Result<ReleaseSummary, NodeError> {
        let manifest = self.known_release(id)?;
        let list = {
            let mut known = locked(&self.common.known);
            if kept {
                known.kept.insert(manifest.key());
            } else {
                known.kept.remove(&manifest.key());
            }
            let mut list: Vec<String> = known.kept.iter().map(release_id).collect();
            list.sort();
            list
        };
        let temporary = self.common.data_dir.join("kept.new");
        std::fs::write(&temporary, list.join("\n") + "\n")
            .and_then(|()| std::fs::rename(temporary, self.common.data_dir.join("kept")))
            .map_err(|error| NodeError::Busy {
                what: format!("the shelf could not be written: {error}"),
            })?;
        self.common.keep.notify_one();
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.summary(&manifest))
    }

    /// The releases a server lists that this device knows, newest first.
    fn listed(&self, server: &Server) -> Vec<ReleaseSummary> {
        let mut releases: Vec<ReleaseSummary> = server
            .catalogue
            .artists
            .iter()
            .flat_map(|artist| {
                artist.releases.iter().filter_map(|release| {
                    // Only what was fetched and verified is shown: the
                    // catalogue's own words are hints.
                    let manifest = self.peer().manifest(release.manifest_hash)?;
                    (manifest.key().artist_id == artist.artist).then(|| self.summary(&manifest))
                })
            })
            .collect();
        releases.sort_by(|a, b| b.release_at.cmp(&a.release_at).then(a.title.cmp(&b.title)));
        releases
    }

    fn server_details(&self, server: &Server) -> ServerDetails {
        ServerDetails {
            summary: server.summary(),
            releases: self.listed(server),
            address: server.link.host.clone(),
            description: server
                .catalogue
                .profile
                .as_ref()
                .map(|profile| profile.description.clone())
                .unwrap_or_default(),
            contact: server
                .catalogue
                .profile
                .as_ref()
                .map(|profile| profile.contact.clone()),
        }
    }

    fn artist_summary(&self, artist: &ArtistId, releases: &[ReleaseSummary]) -> ArtistSummary {
        let id = artist.to_string();
        ArtistSummary {
            name: self.artist_name(artist),
            pinned: self.pinned(artist),
            followed: locked(&self.common.known).followed.contains(artist),
            release_count: releases.iter().filter(|r| r.artist_id == id).count() as u32,
            held_bytes: self
                .manifests()
                .iter()
                .filter(|manifest| manifest.key().artist_id == *artist)
                .map(|manifest| self.common.stored(manifest))
                .sum(),
            id,
        }
    }

    /// Reads a link and asks its server what it lists.
    fn visit(&self, link: &str) -> Result<(Link, Server), NodeError> {
        let link: Link = link
            .parse()
            .map_err(
                |error: supersonic_core::link::LinkError| NodeError::NotALink {
                    message: error.to_string(),
                },
            )?;
        let origin = link.origin().clone();
        let id = origin.key.to_string();
        let mut server = locked(&self.common.known)
            .servers
            .get(&id)
            .cloned()
            .unwrap_or(Server {
                link: origin.clone(),
                catalogue: Catalogue::default(),
                last_answered: None,
                added: false,
            });
        // The link just given says where the server is now.
        server.link = origin;
        self.wait(self.common.look_at(&mut server))?;
        locked(&self.common.known)
            .servers
            .insert(id, server.clone());
        Ok((link, server))
    }

    fn state(&self) -> PlaybackState {
        let status = self.player.status();
        let track = self.session.as_ref().and_then(|session| {
            let index = status.token? as usize;
            let body = session.manifest.manifest();
            let track = body.tracks.get(index)?;
            let summary = self.summary(&session.manifest);
            Some((
                NowPlaying {
                    release_id: summary.id,
                    track_index: index as u32,
                    title: track.title.clone(),
                    artist_name: summary.artist_name,
                    release_title: summary.title,
                    duration_ms: track.duration_ms,
                    artwork: summary.artwork,
                },
                body.tracks.len(),
                session.here_before.get(index).copied().unwrap_or(false),
            ))
        });
        let playing = track
            .as_ref()
            .map(|(now, count, _)| (now.track_index as usize, *count));
        PlaybackState {
            status: match (status.state, &track) {
                (_, None) | (State::Stopped, _) => PlaybackStatus::Stopped,
                (State::Loading, _) => PlaybackStatus::Loading,
                (State::Playing, _) => PlaybackStatus::Playing,
                (State::Paused, _) => PlaybackStatus::Paused,
            },
            position_ms: if track.is_some() {
                status.position_ms
            } else {
                0
            },
            volume: self.volume,
            source: track.as_ref().map(|(_, _, held)| {
                if *held {
                    Source::Device
                } else {
                    Source::Origin
                }
            }),
            has_next: playing.is_some_and(|(index, count)| index + 1 < count),
            has_previous: playing.is_some_and(|(index, _)| index > 0),
            track: track.map(|(now, _, _)| now),
        }
    }

    fn start(&mut self, manifest: SignedManifest, first: usize) -> Result<(), NodeError> {
        let body = manifest.manifest();
        if first >= body.tracks.len() {
            return Err(NodeError::NotFound {
                what: format!("track {}", first + 1),
            });
        }
        if body.release_at.0 > now() {
            return Err(NodeError::Unavailable);
        }
        let hash = manifest.hash();
        let bitrate = self.bitrate(&manifest);
        let mut items = Vec::new();
        for (index, track) in body.tracks.iter().enumerate().skip(first) {
            let Some(rendition) = track.renditions.iter().find(|r| r.bitrate == bitrate) else {
                return Err(NodeError::Unavailable);
            };
            // Album gain: the release plays in its own order.
            let gain = body.playback_gain_centi_db(index, true).unwrap_or(0);
            items.push(Item {
                token: index as u64,
                source: Box::new(NodeTrack {
                    common: self.common.clone(),
                    handle: self.runtime.handle().clone(),
                    manifest: hash,
                    bitrate,
                    track: index,
                    size: rendition.size,
                    duration_ms: track.duration_ms,
                    seek: rendition.seek.clone(),
                }),
                gain: 10f32.powf(gain as f32 / 2000.0),
            });
        }
        let sources = locked(&self.common.known)
            .sources
            .get(&manifest.key())
            .cloned()
            .unwrap_or_default();
        let common = self.common.clone();
        let player = self.player.clone();
        let tracks = body.tracks.len();
        // Before anything of this play is fetched.
        let here_before: Vec<bool> = (0..tracks)
            .map(|track| self.peer().track_held(hash, bitrate, track))
            .collect();
        let follower = self.runtime.spawn(async move {
            let mut heard: Option<u64> = None;
            let mut listened = Duration::ZERO;
            let mut before = Instant::now();
            loop {
                let status = player.status();
                let elapsed = before.elapsed();
                before = Instant::now();
                if let Some(token) = status.token {
                    if heard != Some(token) {
                        heard = Some(token);
                        listened = Duration::ZERO;
                    } else if status.state == State::Playing {
                        listened += elapsed;
                    }
                    let track = token as usize;
                    let part = Part::Playing {
                        playhead_ms: status.position_ms,
                        listened_ms: listened.as_millis() as u64,
                    };
                    // Whatever fails here is tried again at the next
                    // round; the player waits meanwhile and says so.
                    common
                        .peer
                        .play(hash, &sources, bitrate, track, part, &mut |_| {})
                        .await
                        .ok();
                    if track + 1 < tracks {
                        common
                            .peer
                            .play(hash, &sources, bitrate, track + 1, Part::Next, &mut |_| {})
                            .await
                            .ok();
                    }
                }
                tokio::time::sleep(FOLLOW).await;
            }
        });
        self.player.set_volume(f32::from(self.volume) / 100.0);
        self.player.play(items, 0);
        {
            let mut known = locked(&self.common.known);
            known.playing = Some(manifest.key());
            known.played.insert(manifest.key(), now());
        }
        self.common.save_played();
        // Room is made for what this play fetches.
        self.common.keep.notify_one();
        self.session = Some(Session {
            manifest,
            here_before,
            follower,
        });
        Ok(())
    }

    fn known_release(&self, id: &str) -> Result<SignedManifest, NodeError> {
        release_key(id)
            .and_then(|key| self.peer().latest_manifest(&key))
            .ok_or_else(|| NodeError::NotFound {
                what: format!("release {id}"),
            })
    }
}

impl Node for RealNode {
    fn library(&self) -> Library {
        let all: Vec<ReleaseSummary> = self
            .manifests()
            .iter()
            .map(|manifest| self.summary(manifest))
            .collect();
        let (servers, mut listed): (Vec<ServerSummary>, Vec<ReleaseSummary>) = {
            let followed: Vec<Server> = locked(&self.common.known)
                .servers
                .values()
                .filter(|server| server.added)
                .cloned()
                .collect();
            let mut servers: Vec<ServerSummary> = followed.iter().map(Server::summary).collect();
            servers.sort_by(|a, b| a.name.cmp(&b.name));
            let listed = followed
                .iter()
                .flat_map(|server| self.listed(server))
                .collect();
            (servers, listed)
        };
        listed.sort_by(|a, b| b.release_at.cmp(&a.release_at).then(a.title.cmp(&b.title)));
        listed.dedup_by(|a, b| a.id == b.id);
        let mut artists: Vec<ArtistSummary> = self
            .peer()
            .artists()
            .iter()
            .map(|record| self.artist_summary(&record.artist_id(), &all))
            .collect();
        artists.sort_by(|a, b| a.name.cmp(&b.name));
        Library {
            own_releases: all.iter().filter(|release| release.own).cloned().collect(),
            pinned_artists: artists
                .iter()
                .filter(|artist| artist.pinned)
                .cloned()
                .collect(),
            held_releases: all
                .iter()
                .filter(|release| !release.own && release.held != Held::None)
                .cloned()
                .collect(),
            artists,
            servers,
            listed_releases: listed,
            kept_releases: {
                let mut kept: Vec<ReleaseSummary> =
                    all.iter().filter(|release| release.kept).cloned().collect();
                kept.sort_by(|a, b| a.title.cmp(&b.title));
                kept
            },
            recent_releases: {
                let played = locked(&self.common.known).played.clone();
                let mut recent: Vec<(u64, ReleaseSummary)> = all
                    .iter()
                    .filter(|release| release.held != Held::None && !release.own)
                    .filter_map(|release| {
                        let at = played.get(&release_key(&release.id)?)?;
                        Some((*at, release.clone()))
                    })
                    .collect();
                recent.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.title.cmp(&b.1.title)));
                recent.into_iter().take(24).map(|(_, r)| r).collect()
            },
        }
    }

    fn release(&self, id: &str) -> Result<ReleaseDetails, NodeError> {
        let manifest = self.known_release(id)?;
        let body = manifest.manifest();
        let hash = manifest.hash();
        let bitrate = self.bitrate(&manifest);
        let summary = self.summary(&manifest);
        let profile = self
            .peer()
            .artist(&body.artist_id)
            .and_then(|record| record.head().map(|head| head.profile().clone()));
        let more = self
            .manifests()
            .iter()
            .filter(|other| {
                other.key().artist_id == body.artist_id && other.key() != manifest.key()
            })
            .map(|other| self.summary(other))
            .collect();
        Ok(ReleaseDetails {
            tracks: body
                .tracks
                .iter()
                .enumerate()
                .map(|(index, track)| TrackInfo {
                    index: index as u32,
                    title: track.title.clone(),
                    duration_ms: track.duration_ms,
                    held: self.peer().track_held(hash, bitrate, index),
                })
                .collect(),
            credits: body
                .credits
                .iter()
                .map(|credit| Credit {
                    name: credit.name.clone(),
                    role: credit.role.clone(),
                })
                .collect(),
            size_bytes: body
                .tracks
                .iter()
                .filter_map(|track| track.renditions.iter().find(|r| r.bitrate == bitrate))
                .map(|rendition| rendition.size)
                .sum(),
            artist_pinned: self.pinned(&body.artist_id),
            description: None,
            liner_notes: (!body.note.is_empty()).then(|| body.note.clone()),
            support_links: profile
                .map(|profile| profile.links.iter().map(shown_link).collect())
                .unwrap_or_default(),
            more_from_artist: more,
            summary,
        })
    }

    fn artist(&self, id: &str) -> Result<ArtistDetails, NodeError> {
        let missing = || NodeError::NotFound {
            what: format!("artist {id}"),
        };
        let artist: ArtistId = id.parse().map_err(|_| missing())?;
        let record = self.peer().artist(&artist).ok_or_else(missing)?;
        let releases: Vec<ReleaseSummary> = self
            .manifests()
            .iter()
            .filter(|manifest| manifest.key().artist_id == artist)
            .map(|manifest| self.summary(manifest))
            .collect();
        Ok(ArtistDetails {
            summary: self.artist_summary(&artist, &releases),
            bio: record
                .head()
                .map(|head| head.profile().about.clone())
                .filter(|about| !about.is_empty()),
            // A gig counts until the day after: somewhere it is still
            // that day.
            gigs: record
                .head()
                .map(|head| {
                    let gigs: Vec<Gig> = head.profile().gigs.iter().map(shown_gig).collect();
                    upcoming(&gigs, &day_of(now().saturating_sub(86_400)))
                })
                .unwrap_or_default(),
            support_links: record
                .head()
                .map(|head| head.profile().links.iter().map(shown_link).collect())
                .unwrap_or_default(),
            releases,
        })
    }

    fn play(&mut self, release_id: &str, track_index: u32) -> Result<PlaybackState, NodeError> {
        // A build with sound that found no output says so. A build
        // without (the tests) plays to nobody.
        if let (true, Some(why)) = (cfg!(feature = "sound"), &self.no_sound) {
            return Err(NodeError::Busy { what: why.clone() });
        }
        let manifest = self.known_release(release_id)?;
        self.start(manifest, track_index as usize)?;
        Ok(self.state())
    }

    fn pause(&mut self) -> PlaybackState {
        self.player.set_paused(true);
        self.state()
    }

    fn resume(&mut self) -> PlaybackState {
        self.player.set_paused(false);
        self.state()
    }

    fn seek(&mut self, position_ms: u64) -> PlaybackState {
        self.player.seek(position_ms);
        self.state()
    }

    fn next(&mut self) -> PlaybackState {
        let state = self.state();
        if let (Some(track), true) = (&state.track, state.has_next) {
            let manifest = self
                .session
                .as_ref()
                .map(|session| session.manifest.clone());
            if let Some(manifest) = manifest {
                self.start(manifest, track.track_index as usize + 1).ok();
            }
        }
        self.state()
    }

    fn previous(&mut self) -> PlaybackState {
        let state = self.state();
        if let Some(track) = &state.track {
            // As players do: back to the start of this track first.
            if state.position_ms > 3_000 || track.track_index == 0 {
                self.player.seek(0);
            } else if let Some(manifest) = self
                .session
                .as_ref()
                .map(|session| session.manifest.clone())
            {
                self.start(manifest, track.track_index as usize - 1).ok();
            }
        }
        self.state()
    }

    fn set_volume(&mut self, volume: u8) -> PlaybackState {
        self.volume = volume.min(100);
        self.player.set_volume(f32::from(self.volume) / 100.0);
        self.state()
    }

    fn playback(&self) -> PlaybackState {
        self.state()
    }

    fn pin_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError> {
        self.set_pinned(artist_id, true)
    }

    /// Stops keeping up with the artist. Nothing is deleted by this:
    /// their music becomes ordinary cache, and goes when space is
    /// needed and it has gone unplayed longest.
    fn unpin_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError> {
        self.set_pinned(artist_id, false)
    }

    fn follow_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError> {
        self.set_followed(artist_id, true)
    }

    fn unfollow_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError> {
        self.set_followed(artist_id, false)
    }

    fn front_page(&self) -> FrontPage {
        let library = self.library();
        let theirs: std::collections::HashSet<String> = library
            .artists
            .iter()
            .filter(|artist| artist.followed || artist.pinned)
            .map(|artist| artist.id.clone())
            .collect();
        let mut known: Vec<ReleaseSummary> = self
            .manifests()
            .iter()
            .map(|manifest| self.summary(manifest))
            .filter(|release| !release.own && release.state != ReleaseState::Revoked)
            .collect();
        known.sort_by(|a, b| b.release_at.cmp(&a.release_at).then(a.title.cmp(&b.title)));
        let out = |release: &&ReleaseSummary| release.state == ReleaseState::Live;
        let mut out_soon: Vec<ReleaseSummary> = known
            .iter()
            .filter(|release| release.state == ReleaseState::Scheduled)
            .cloned()
            .collect();
        out_soon.reverse();
        out_soon.truncate(FRONT_PAGE_LIMIT);
        FrontPage {
            from_artists: known
                .iter()
                .filter(out)
                .filter(|release| theirs.contains(&release.artist_id))
                .take(FRONT_PAGE_LIMIT)
                .cloned()
                .collect(),
            from_servers: library
                .listed_releases
                .iter()
                .filter(out)
                .filter(|release| !theirs.contains(&release.artist_id))
                .take(FRONT_PAGE_LIMIT)
                .cloned()
                .collect(),
            out_soon,
        }
    }

    fn keep_release(&mut self, release_id: &str) -> Result<ReleaseSummary, NodeError> {
        self.set_kept(release_id, true)
    }

    fn unkeep_release(&mut self, release_id: &str) -> Result<ReleaseSummary, NodeError> {
        self.set_kept(release_id, false)
    }

    /// Plain matching over what is known here. The full-text store
    /// comes with the index (ADR 0028).
    fn search(&self, query: &str) -> SearchResults {
        let mut found = SearchResults::default();
        if query.trim().is_empty() {
            return found;
        }
        let library = self.library();
        found.artists = library
            .artists
            .into_iter()
            .filter(|artist| matches_query(&artist.name, query))
            .take(SEARCH_LIMIT)
            .collect();
        found.servers = self
            .servers()
            .into_iter()
            .filter(|server| matches_query(&server.name, query))
            .take(SEARCH_LIMIT)
            .collect();
        for manifest in self.manifests() {
            let body = manifest.manifest();
            let credited = body
                .credits
                .iter()
                .any(|credit| matches_query(&credit.name, query));
            let mut summary = None;
            if (credited || matches_query(&body.title, query))
                && found.releases.len() < SEARCH_LIMIT
            {
                found.releases.push(
                    summary
                        .get_or_insert_with(|| self.summary(&manifest))
                        .clone(),
                );
            }
            for (index, track) in body.tracks.iter().enumerate() {
                if found.tracks.len() < SEARCH_LIMIT && matches_query(&track.title, query) {
                    found.tracks.push(TrackHit {
                        release: summary
                            .get_or_insert_with(|| self.summary(&manifest))
                            .clone(),
                        track_index: index as u32,
                        title: track.title.clone(),
                        duration_ms: track.duration_ms,
                    });
                }
            }
        }
        found
    }

    /// Removing is said outright, so it also takes the release off the
    /// shelf.
    fn remove_release(&mut self, release_id: &str) -> Result<ReleaseSummary, NodeError> {
        let manifest = self.known_release(release_id)?;
        if self.pinned(&manifest.key().artist_id) {
            return Err(NodeError::Busy {
                what: "this artist is backed up; stop backing them up first".to_owned(),
            });
        }
        self.set_kept(release_id, false)?;
        self.remove(manifest.key())?;
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.summary(&manifest))
    }

    /// Everything of the artist, and the backup with it: otherwise it
    /// would all be fetched again.
    fn remove_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError> {
        self.set_pinned(artist_id, false)?;
        let theirs: Vec<SignedManifest> = self
            .manifests()
            .into_iter()
            .filter(|manifest| manifest.key().artist_id.to_string() == artist_id)
            .collect();
        for manifest in &theirs {
            self.set_kept(&release_id(&manifest.key()), false)?;
            self.remove(manifest.key())?;
        }
        self.events.push(NodeEvent::LibraryChanged);
        self.set_pinned(artist_id, false)
    }

    fn operated_servers(&self) -> Vec<OperatedServer> {
        self.operated().iter().map(operated_server).collect()
    }

    fn pair_operator(&mut self, address: &str, code: &str) -> Result<OperatedServer, NodeError> {
        let link = server_from(address)?;
        let addr = addr_of(&link)?;
        self.wait(async {
            self.common
                .peer
                .pair_operator(&addr, code)
                .await
                .map_err(operator_error)
        })?;
        let mut links = self.operated();
        links.retain(|known| known.key != link.key);
        links.push(link.clone());
        let text: String = links
            .iter()
            .map(|link| format!("{}\n", Link::Origin(link.clone())))
            .collect();
        std::fs::write(self.common.data_dir.join("operated"), text).map_err(|error| {
            NodeError::Busy {
                what: format!("the server could not be written down: {error}"),
            }
        })?;
        Ok(operated_server(&link))
    }

    fn operator_overview(&self, server_id: &str) -> Result<OperatorOverview, NodeError> {
        let link = self.operated_link(server_id)?;
        let overview = self.ask_operated(&link, operator::Request::Overview)?;
        let invites = self.ask_operated(&link, operator::Request::Invites)?;
        let (operator::Answer::Overview(overview), operator::Answer::Invites(invites)) =
            (overview, invites)
        else {
            return Err(NodeError::OriginOffline);
        };
        let mut invites: Vec<ServerInvite> = invites
            .into_iter()
            .map(|invite| ServerInvite {
                id: hex(&invite.id),
                note: invite.note,
                expires_at: invite.expires_at.0,
                lapsed: invite.redeemed_by.is_none() && invite.expires_at <= overview.now,
                used_by: invite.redeemed_by.map(|artist| artist.to_string()),
            })
            .collect();
        // Open ones first, the soonest to lapse on top; then used; then
        // lapsed.
        invites.sort_by_key(|invite| (invite.used_by.is_some(), invite.lapsed, invite.expires_at));
        let profile = overview
            .profile
            .unwrap_or(supersonic_core::feed::ServerProfile {
                name: String::new(),
                description: String::new(),
                contact: String::new(),
            });
        Ok(OperatorOverview {
            server: operated_server(&link),
            name: profile.name,
            description: profile.description,
            contact: profile
                .contact
                .strip_prefix("mailto:")
                .unwrap_or(&profile.contact)
                .to_owned(),
            version: overview.version,
            up_secs: overview.now.0.saturating_sub(overview.started_at.0),
            artists: overview
                .artists
                .into_iter()
                .map(|artist| HostedArtist {
                    artist_id: artist.artist.to_string(),
                    name: artist.name,
                    release_count: artist.releases.min(u64::from(u32::MAX)) as u32,
                    complete_count: artist.complete.min(u64::from(u32::MAX)) as u32,
                    bytes: artist.bytes,
                })
                .collect(),
            invites,
        })
    }

    fn set_server_profile(
        &mut self,
        server_id: &str,
        profile: ServerProfileInput,
    ) -> Result<OperatorOverview, NodeError> {
        let link = self.operated_link(server_id)?;
        let mut problems = Vec::new();
        let contact = supersonic_core::feed::contact_from(&profile.contact);
        if contact.is_none() {
            problems.push(Problem {
                field: "contact".to_owned(),
                message: "An email address, or a web address that begins with https://.".to_owned(),
                severity: Severity::Error,
            });
        }
        let profile = supersonic_core::feed::ServerProfile {
            name: profile.name.trim().to_owned(),
            description: profile.description.trim().to_owned(),
            contact: contact.unwrap_or_else(|| "https://invalid.example".to_owned()),
        };
        if !profile.valid() && problems.is_empty() {
            problems.push(Problem {
                field: "name".to_owned(),
                message: "A name of one line, and a description of at most 1,000 characters."
                    .to_owned(),
                severity: Severity::Error,
            });
        }
        if !problems.is_empty() {
            return Err(NodeError::Invalid { problems });
        }
        self.ask_operated(&link, operator::Request::SetProfile(profile))?;
        self.operator_overview(server_id)
    }

    fn create_invite(
        &mut self,
        server_id: &str,
        note: &str,
        days: u32,
    ) -> Result<NewInvite, NodeError> {
        let link = self.operated_link(server_id)?;
        let note: String = note.trim().chars().filter(|c| !c.is_control()).collect();
        if note.len() > operator::MAX_NOTE_BYTES {
            return Err(NodeError::Invalid {
                problems: vec![Problem {
                    field: "note".to_owned(),
                    message: "The note is too long.".to_owned(),
                    severity: Severity::Error,
                }],
            });
        }
        let days = u64::from(days.clamp(1, 90));
        let request = operator::Request::CreateInvite {
            note,
            quota_bytes: 0,
            ttl_secs: days * 24 * 60 * 60,
        };
        let operator::Answer::Invite { token, expires_at } = self.ask_operated(&link, request)?
        else {
            return Err(NodeError::OriginOffline);
        };
        Ok(NewInvite {
            id: hex(&operator::invite_id(&token)),
            link: InviteLink {
                origin: link,
                token,
            }
            .to_string(),
            expires_at: expires_at.0,
        })
    }

    fn revoke_invite(
        &mut self,
        server_id: &str,
        invite_id: &str,
    ) -> Result<OperatorOverview, NodeError> {
        let link = self.operated_link(server_id)?;
        let id: Option<operator::InviteId> = (invite_id.len() == 16)
            .then(|| {
                (0..16)
                    .step_by(2)
                    .map(|at| u8::from_str_radix(invite_id.get(at..at + 2)?, 16).ok())
                    .collect::<Option<Vec<u8>>>()
            })
            .flatten()
            .and_then(|bytes| bytes.try_into().ok());
        let id = id.ok_or(NodeError::BadInvite)?;
        self.ask_operated(&link, operator::Request::RevokeInvite { id })?;
        self.operator_overview(server_id)
    }

    fn quality(&self) -> Quality {
        if self.common.quality.load(Ordering::Relaxed) <= 64_000 {
            Quality::DataSaver
        } else {
            Quality::Standard
        }
    }

    /// From the next track started. What is held in the other bitrate
    /// stays, and shows as not held while this one is chosen.
    fn set_quality(&mut self, quality: Quality) -> Quality {
        self.common
            .quality
            .store(bitrate_for(quality), Ordering::Relaxed);
        std::fs::write(
            self.common.data_dir.join("quality"),
            bitrate_for(quality).to_string(),
        )
        .ok();
        self.common.keep.notify_one();
        self.events.push(NodeEvent::LibraryChanged);
        quality
    }

    fn read_folder(&self, path: &str) -> Result<FolderDraft, NodeError> {
        self.folder(path)
    }

    fn create_draft(&mut self, input: DraftInput) -> Result<Draft, NodeError> {
        self.new_draft(input)
    }

    fn update_draft(&mut self, id: &str, input: DraftInput) -> Result<Draft, NodeError> {
        self.change_draft(id, input)
    }

    fn validate_draft(&self, id: &str) -> Result<Validation, NodeError> {
        self.validate(id)
    }

    fn publish_draft(&mut self, id: &str) -> Result<(), NodeError> {
        self.start_publish(id)
    }

    fn discard_draft(&mut self, id: &str) -> Result<(), NodeError> {
        self.drop_draft(id)
    }

    /// A pairing code names no server, so the app cannot use one: an
    /// artist joins with an invite link, which does.
    fn pair_origin(&mut self, _: &str) -> Result<OriginStatus, NodeError> {
        Err(NodeError::Busy {
            what: "in the app a server is joined with an invite link; a pairing code is for \
                   the command line"
                .to_owned(),
        })
    }

    fn join_server(&mut self, invite: &str) -> Result<OriginStatus, NodeError> {
        self.join(invite)
    }

    /// Leaving a server is not built: nothing changes.
    fn unpair_origin(&mut self) -> OriginStatus {
        self.origin()
    }

    fn origin_status(&self) -> OriginStatus {
        self.origin()
    }

    fn sharing_limits(&self) -> SharingLimits {
        self.limits.clone()
    }

    /// The storage limit is kept to. The limits on uploading are not
    /// connected yet, and changing them is refused rather than
    /// accepted and ignored.
    fn set_sharing_limits(&mut self, limits: SharingLimits) -> Result<SharingLimits, NodeError> {
        let rest = |limits: &SharingLimits| {
            (
                limits.monthly_upload_cap_bytes,
                limits.wifi_only,
                limits.quiet_hours,
            )
        };
        if rest(&limits) != rest(&self.limits) {
            return Err(not_built("limits on uploading"));
        }
        if limits.storage_cap_bytes < LEAST_STORAGE_CAP {
            return Err(NodeError::Invalid {
                problems: vec![Problem {
                    field: "storageCapBytes".to_owned(),
                    message: "Allow at least 1 GB of storage.".to_owned(),
                    severity: Severity::Error,
                }],
            });
        }
        std::fs::write(
            self.common.data_dir.join("storage-limit"),
            limits.storage_cap_bytes.to_string(),
        )
        .map_err(|error| NodeError::Busy {
            what: format!("the limit could not be written: {error}"),
        })?;
        self.common
            .storage_cap
            .store(limits.storage_cap_bytes, Ordering::Relaxed);
        self.limits = limits;
        self.common.keep.notify_one();
        self.events.push(NodeEvent::Sharing(self.sharing_usage()));
        Ok(self.limits.clone())
    }

    fn sharing_usage(&self) -> SharingUsage {
        SharingUsage {
            // Whole tracks, in every bitrate; parts of tracks and covers
            // are not counted yet.
            storage_used_bytes: self.common.used(),
            uploaded_bytes_this_month: 0,
            peers_connected: 0,
            paused: None,
        }
    }

    fn open_link(&mut self, link: &str) -> Result<Opened, NodeError> {
        let (link, server) = self.visit(link)?;
        match link {
            Link::Origin(_) => Ok(Opened::Server(self.server_details(&server))),
            Link::Release {
                artist, release, ..
            } => {
                let key = ReleaseKey {
                    artist_id: artist,
                    release_id: release,
                };
                let missing = NodeError::NotFound {
                    what: "that release on this server".to_owned(),
                };
                if server.catalogue.find(&artist, &release).is_none() {
                    return Err(missing);
                }
                // Listed, and by now fetched and verified, or it is
                // not shown.
                match self.peer().latest_manifest(&key) {
                    Some(_) => Ok(Opened::Release(release_id(&key))),
                    None => Err(missing),
                }
            }
        }
    }

    fn add_server(&mut self, link: &str) -> Result<ServerDetails, NodeError> {
        let (_, mut server) = self.visit(link)?;
        server.added = true;
        locked(&self.common.known)
            .servers
            .insert(server.id(), server.clone());
        self.common
            .store_servers()
            .map_err(|error| NodeError::Busy {
                what: format!("the list of servers could not be written: {error}"),
            })?;
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.server_details(&server))
    }

    fn servers(&self) -> Vec<ServerSummary> {
        self.library().servers
    }

    fn server(&self, id: &str) -> Result<ServerDetails, NodeError> {
        let server = locked(&self.common.known).servers.get(id).cloned();
        server
            .map(|server| self.server_details(&server))
            .ok_or_else(|| NodeError::NotFound {
                what: format!("server {id}"),
            })
    }

    fn remove_server(&mut self, id: &str) -> Result<(), NodeError> {
        let removed = locked(&self.common.known).servers.remove(id);
        if removed.is_none() {
            return Err(NodeError::NotFound {
                what: format!("server {id}"),
            });
        }
        self.common
            .store_servers()
            .map_err(|error| NodeError::Busy {
                what: format!("the list of servers could not be written: {error}"),
            })?;
        self.events.push(NodeEvent::LibraryChanged);
        Ok(())
    }

    fn artist_page(&self) -> Result<ArtistPage, NodeError> {
        self.page()
    }

    fn set_artist_page(&mut self, page: ArtistPage) -> Result<ArtistPage, NodeError> {
        self.set_page(page)
    }

    fn identity(&self) -> IdentityStatus {
        self.identity_status()
    }

    fn create_identity(&mut self, name: &str) -> Result<IdentityStatus, NodeError> {
        self.make_identity(name)
    }

    fn export_recovery_backup(&self) -> Result<RecoveryBackup, NodeError> {
        self.backup()
    }

    fn confirm_recovery_backup(&mut self, words: &[String]) -> Result<IdentityStatus, NodeError> {
        self.confirm_backup(words)
    }

    fn tick(&mut self, _: u64) {
        self.collect_publish();
        if self.common.origin_changed.swap(false, Ordering::AcqRel) {
            self.events.push(NodeEvent::Origin(self.origin()));
        }
        if self.common.library_changed.swap(false, Ordering::AcqRel) {
            self.events.push(NodeEvent::LibraryChanged);
        }
        let state = self.state();
        if self.last_playback.as_ref() != Some(&state) {
            // A track that came to be held shows in the library.
            let held_changed =
                self.last_playback.as_ref().map(|last| last.source) != Some(state.source);
            if held_changed {
                self.events.push(NodeEvent::LibraryChanged);
            }
            self.events.push(NodeEvent::Playback(state.clone()));
            self.last_playback = Some(state);
        }
    }

    fn take_events(&mut self) -> Vec<NodeEvent> {
        std::mem::take(&mut self.events)
    }
}
