//! [`BlobTransport`] on top of `iroh` and `iroh-blobs`.
//!
//! Everything that names an `iroh_blobs` type lives in this file (and, for
//! tests, in `testing.rs`).

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use iroh::endpoint::{presets, BindOpts, Connection};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey, TransportAddr};
use iroh_blobs::api::remote::GetProgressItem;
use iroh_blobs::get::request::get_verified_size;
use iroh_blobs::get::{fsm, fsm::DecodeError, GetError};
use iroh_blobs::protocol::{ChunkRanges, ChunkRangesExt, GetRequest};
use iroh_blobs::provider::events::{
    AbortReason, ConnectMode, EventMask, EventSender, ProviderMessage, RequestMode,
};
use iroh_blobs::store::fs::options::Options;
use iroh_blobs::store::fs::FsStore;
use iroh_blobs::store::GcConfig;
use iroh_blobs::{BlobsProtocol, Hash};
use n0_future::StreamExt;
use supersonic_core::feed;
use supersonic_core::holders::{MAX_ANSWER_BYTES, MAX_REQUEST_BYTES};
use supersonic_core::identity::MAX_CHAIN_MESSAGE_BYTES;
use supersonic_core::operator;
use supersonic_core::pairing;
use supersonic_core::revocation::MAX_REVOCATION_BYTES;
use supersonic_core::types::{ArtistId, Blake3Hash, PublicKey, ReleaseId, ReleaseKey, Timestamp};

use crate::transport::{
    ArtistSource, BlobTransport, FeedService, FetchError, FetchStats, HolderService, LocalBlob,
    OriginService, PeerAddr, RevocationAnswer, RevocationSource, ServeGate, SizeLimit,
    TransportError,
};

/// Default limit on the time to establish a connection to a peer.
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Default limit on how long a peer may send nothing during a transfer.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(20);
/// Default limit on waiting for a relay when starting.
pub const DEFAULT_ONLINE_TIMEOUT: Duration = Duration::from_secs(3);
/// Default interval at which deleted blobs are reclaimed from disk.
pub const DEFAULT_GC_INTERVAL: Duration = Duration::from_secs(300);

/// The store keeps hashes for groups of this many bytes (16 chunks of
/// 1024 bytes, iroh-blobs' block size). Core's verification chunk
/// (`supersonic_core::chunk::CHUNK_SIZE`) is the same size.
const GROUP: u64 = 16 * 1024;
const _: () = assert!(GROUP == supersonic_core::chunk::CHUNK_SIZE);

/// Our own protocol for asking a peer about a revocation, on plain iroh
/// streams. One request per stream: the 32-byte artist id and the 16-byte
/// release id. The answer is one byte: 0 for "none known" followed by the
/// time that is good as of (8 bytes, big-endian seconds), 1 followed by the
/// signed revocation, or 2 for "cannot say".
const STATUS_ALPN: &[u8] = b"supersonic/revocation-status/0";
const STATUS_REQUEST_LEN: usize = 48;

/// Our own protocol for asking a peer what it holds of an artist's
/// identity. One request per stream: the 32-byte artist id. The answer is
/// one byte: 0 for "unknown here", or 1 followed by a chain message (the
/// genesis document and the profiles of the branch the peer holds).
const ARTIST_ALPN: &[u8] = b"supersonic/artist/0";

/// Our own protocol for telling an artist's origin what this node holds
/// and asking it who holds a blob. One request per stream, answered on
/// the same stream; both are the messages of `supersonic_core::holders`.
/// A request that is not answered gets an empty answer.
const HOLDERS_ALPN: &[u8] = b"supersonic/holders/0";

/// Our own protocol between an artist's device and the artist's origin:
/// pairing, and then what the device tells the origin to do. One request
/// per stream, answered on the same stream; both are the messages of
/// `supersonic_core::pairing`.
const ORIGIN_ALPN: &[u8] = b"supersonic/origin/0";

/// Our own protocol for asking a peer for the head of a signed feed
/// (ADR 0024): one request per stream, answered on the same stream; both
/// are the messages of `supersonic_core::feed`. The body is a blob.
const FEED_ALPN: &[u8] = b"supersonic/feed/0";

/// Most connections kept open for reuse.
const MAX_CACHED_CONNECTIONS: usize = 32;

/// How a node makes itself reachable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reachability {
    /// Direct connections only. The node contacts no third-party service;
    /// peers need its address, which includes its socket addresses. Works on
    /// one machine and on a LAN. The default.
    Direct,
    /// Use the public relay and address-lookup servers run by number 0 (the
    /// iroh maintainers) for NAT traversal. The node's public key and
    /// addresses become known to those servers.
    PublicRelays,
}

/// Configuration for [`IrohBlobs`].
pub struct IrohBlobsConfig {
    /// Directory for the blob store.
    pub store_dir: PathBuf,
    /// 32-byte seed of the node's network identity.
    pub node_key_seed: [u8; 32],
    /// How the node makes itself reachable.
    pub reachability: Reachability,
    /// The UDP port to listen on, on every interface. `None`: any free
    /// port. A server sets one, so that its firewall can let it through
    /// and its address stays the same.
    pub port: Option<u16>,
    /// The socket addresses to give out as this node's own, in place of
    /// those it finds on its interfaces: for a server with a public
    /// address, which should not hand out its private ones.
    pub advertise: Vec<SocketAddr>,
    /// Decides which blobs may be served.
    pub gate: ServeGate,
    /// Answers peers that ask about a revocation. By default this node
    /// cannot say anything about any release.
    pub revocations: RevocationSource,
    /// Answers peers that ask about an artist's identity. By default this
    /// node knows no artist.
    pub artists: ArtistSource,
    /// Answers the holders protocol. By default nothing is answered.
    pub holders: HolderService,
    /// Answers the origin protocol. By default nothing is answered.
    pub origin: OriginService,
    /// Answers a request for a feed's head. By default nothing is
    /// answered.
    pub feeds: FeedService,
    /// Limit on the time to establish a connection.
    pub connect_timeout: Duration,
    /// Limit on how long a peer may send nothing before it is given up on.
    pub idle_timeout: Duration,
    /// With public relays: how long starting waits to be connected to
    /// one. The node starts whether or not it is.
    pub online_timeout: Duration,
    /// With public relays: the relay servers to use in place of the
    /// public ones, as URLs. If any is given, no other third-party
    /// service is contacted either. Empty: the public ones.
    pub relays: Vec<String>,
    /// How often deleted blobs are reclaimed from disk.
    pub gc_interval: Duration,
}

impl IrohBlobsConfig {
    /// Direct connections and the default timeouts.
    pub fn new(store_dir: impl Into<PathBuf>, node_key_seed: [u8; 32], gate: ServeGate) -> Self {
        Self {
            store_dir: store_dir.into(),
            node_key_seed,
            reachability: Reachability::Direct,
            port: None,
            advertise: Vec::new(),
            gate,
            revocations: Arc::new(|_| RevocationAnswer::CannotSay),
            artists: Arc::new(|_| None),
            holders: Arc::new(|_, _| None),
            origin: Arc::new(|_, _| None),
            feeds: Arc::new(|_, _| None),
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            online_timeout: DEFAULT_ONLINE_TIMEOUT,
            relays: Vec::new(),
            gc_interval: DEFAULT_GC_INTERVAL,
        }
    }
}

/// The iroh-blobs transport.
pub struct IrohBlobs {
    router: Router,
    store: FsStore,
    /// Open connections by peer, for reuse. Bounded; closed ones are dropped
    /// whenever the cache is touched.
    connections: Mutex<Connections>,
    connect_timeout: Duration,
    idle_timeout: Duration,
    advertise: Vec<SocketAddr>,
}

/// Open connections, by peer and protocol.
type Connections = HashMap<(EndpointId, &'static [u8]), Connection>;

/// Serves [`STATUS_ALPN`].
#[derive(Clone)]
struct StatusHandler(RevocationSource);

impl fmt::Debug for StatusHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StatusHandler")
    }
}

impl ProtocolHandler for StatusHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
            // Anything but a well-formed request gets no answer.
            let Ok(request) = recv.read_to_end(STATUS_REQUEST_LEN).await else {
                continue;
            };
            let Some((artist, release_id)) = request.split_first_chunk::<32>() else {
                continue;
            };
            let Ok(release_id) = <[u8; 16]>::try_from(release_id) else {
                continue;
            };
            let release = ReleaseKey {
                artist_id: ArtistId::from_bytes(*artist),
                release_id: ReleaseId::from_bytes(release_id),
            };
            let answer = match (self.0)(&release) {
                RevocationAnswer::Revoked(revocation) => [&[1u8][..], &revocation].concat(),
                RevocationAnswer::NoneKnown(as_of) => [&[0u8][..], &as_of.0.to_be_bytes()].concat(),
                RevocationAnswer::CannotSay => vec![2],
            };
            send.write_all(&answer).await.ok();
            send.finish().ok();
        }
        Ok(())
    }
}

/// Serves [`ARTIST_ALPN`].
#[derive(Clone)]
struct ArtistHandler(ArtistSource);

impl fmt::Debug for ArtistHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ArtistHandler")
    }
}

impl ProtocolHandler for ArtistHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
            // Anything but a well-formed request gets no answer.
            let Ok(request) = recv.read_to_end(ArtistId::LEN).await else {
                continue;
            };
            let Ok(artist) = <[u8; 32]>::try_from(request) else {
                continue;
            };
            let answer = match (self.0)(&ArtistId::from_bytes(artist)) {
                Some(message) => [&[1u8][..], &message].concat(),
                None => vec![0],
            };
            send.write_all(&answer).await.ok();
            send.finish().ok();
        }
        Ok(())
    }
}

/// Serves [`HOLDERS_ALPN`] and [`ORIGIN_ALPN`]: a request of at most so
/// many bytes, handed to a service with the asker's key.
#[derive(Clone)]
struct ServiceHandler(HolderService, usize);

impl fmt::Debug for ServiceHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ServiceHandler")
    }
}

impl ProtocolHandler for ServiceHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        // The key the peer proved it holds when it connected.
        let key = PublicKey::from_bytes(*connection.remote_id().as_bytes());
        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
            // A request over the limit is not read to its end.
            let answer = match recv.read_to_end(self.1).await {
                Ok(request) => {
                    // The paths as they are now: a connection that began
                    // through a relay may have a direct one by this time.
                    let asker = observed(key, &connection);
                    (self.0)(&asker, &request).unwrap_or_default()
                }
                Err(_) => Vec::new(),
            };
            send.write_all(&answer).await.ok();
            send.finish().ok();
        }
        Ok(())
    }
}

/// A peer as this node sees it on an open connection: its key, and the
/// remote ends of the connection's open paths. QUIC has validated each
/// of them, so none is a claim.
fn observed(key: PublicKey, connection: &Connection) -> PeerAddr {
    let mut direct = Vec::new();
    let mut relays = Vec::new();
    for path in connection.paths().iter() {
        match path.remote_addr() {
            TransportAddr::Ip(addr) => {
                // An IPv4 peer on a dual-stack socket.
                let addr = SocketAddr::new(addr.ip().to_canonical(), addr.port());
                if !direct.contains(&addr) {
                    direct.push(addr);
                }
            }
            TransportAddr::Relay(url) => {
                let url = url.to_string();
                if !relays.contains(&url) {
                    relays.push(url);
                }
            }
            _ => {}
        }
    }
    PeerAddr::new(key, direct, relays)
}

fn hash(root: Blake3Hash) -> Hash {
    Hash::from_bytes(*root.as_bytes())
}

fn err(error: impl fmt::Display) -> TransportError {
    TransportError(format!("{error:#}"))
}

/// The store keeps a blob for as long as a tag names it. Ours are named
/// after the blob itself, so that deleting is removing one tag.
fn tag(root: Blake3Hash) -> String {
    format!("blob-{root}")
}

pub(crate) fn peer_addr(addr: &EndpointAddr) -> PeerAddr {
    PeerAddr::new(
        PublicKey::from_bytes(*addr.id.as_bytes()),
        addr.ip_addrs().copied().collect(),
        addr.relay_urls().map(|url| url.to_string()).collect(),
    )
}

fn endpoint_addr(peer: &PeerAddr) -> Result<EndpointAddr, FetchError> {
    let unreachable = |what: &str| FetchError::Unreachable(format!("peer address: {what}"));
    let id = EndpointId::from_bytes(peer.id().as_bytes())
        .map_err(|_| unreachable("not a valid public key"))?;
    let mut addrs: Vec<TransportAddr> = peer
        .direct()
        .iter()
        .copied()
        .map(TransportAddr::Ip)
        .collect();
    for relay in peer.relays() {
        let url: RelayUrl = relay.parse().map_err(|_| unreachable("bad relay URL"))?;
        addrs.push(TransportAddr::Relay(url));
    }
    Ok(EndpointAddr::from_parts(id, addrs))
}

/// Answers every incoming get request by asking the gate. Requests for
/// anything other than one single blob are refused, since they could be
/// used to reach blobs the gate was not asked about.
fn gated_events(gate: ServeGate) -> EventSender {
    let mask = EventMask {
        // So that the gate can be told who is asking.
        connected: ConnectMode::Intercept,
        get: RequestMode::Intercept,
        get_many: RequestMode::Disabled,
        push: RequestMode::Disabled,
        ..EventMask::DEFAULT
    };
    let (sender, mut receiver) = EventSender::channel(64, mask);
    n0_future::task::spawn(async move {
        // Who is on the other end of each open connection.
        let mut peers: HashMap<u64, PublicKey> = HashMap::new();
        while let Some(message) = receiver.recv().await {
            match message {
                ProviderMessage::ClientConnected(message) => {
                    if let Some(id) = message.endpoint_id {
                        peers.insert(message.connection_id, PublicKey::from_bytes(*id.as_bytes()));
                    }
                    message.tx.send(Ok(())).await.ok();
                }
                ProviderMessage::ConnectionClosed(message) => {
                    peers.remove(&message.connection_id);
                }
                ProviderMessage::GetRequestReceived(message) => {
                    let request = &message.request;
                    let asker = peers.get(&message.connection_id);
                    let allowed = request.ranges.is_blob()
                        && gate(&Blake3Hash::from_bytes(*request.hash.as_bytes()), asker);
                    let verdict = if allowed {
                        Ok(())
                    } else {
                        Err(AbortReason::Permission)
                    };
                    message.tx.send(verdict).await.ok();
                }
                _ => {}
            }
        }
    });
    sender
}

impl IrohBlobs {
    /// Opens the store, binds the endpoint and starts serving.
    pub async fn start(config: IrohBlobsConfig) -> Result<Self, TransportError> {
        let mut options = Options::new(&config.store_dir);
        options.gc = Some(GcConfig {
            interval: config.gc_interval,
            add_protected: None,
        });
        let store = FsStore::load_with_opts(config.store_dir.join("blobs.db"), options)
            .await
            .map_err(err)?;
        let secret = SecretKey::from_bytes(&config.node_key_seed);
        let builder = match config.reachability {
            Reachability::Direct => {
                Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled)
            }
            Reachability::PublicRelays if !config.relays.is_empty() => {
                let urls: Result<Vec<RelayUrl>, _> =
                    config.relays.iter().map(|url| url.parse()).collect();
                let urls = urls.map_err(|_| TransportError("bad relay URL".into()))?;
                Endpoint::builder(presets::Minimal)
                    .relay_mode(RelayMode::Custom(urls.into_iter().collect()))
            }
            Reachability::PublicRelays => Endpoint::builder(presets::N0),
        };
        let builder = match config.port {
            None => Ok(builder),
            // IPv4 has to be had; IPv6 is taken if the machine has it.
            Some(port) => builder
                .clear_ip_transports()
                .bind_addr((Ipv4Addr::UNSPECIFIED, port))
                .and_then(|builder| {
                    let optional = BindOpts::default().set_is_required(false);
                    builder.bind_addr_with_opts((Ipv6Addr::UNSPECIFIED, port), optional)
                }),
        };
        let builder = match builder {
            Ok(builder) => builder,
            Err(error) => {
                store.shutdown().await.ok();
                return Err(err(error));
            }
        };
        let endpoint = match builder.secret_key(secret).bind().await {
            Ok(endpoint) => endpoint,
            Err(error) => {
                // Do not leave the store's threads and files open behind a
                // start that failed.
                store.shutdown().await.ok();
                return Err(err(error));
            }
        };
        if config.reachability == Reachability::PublicRelays {
            // Not for ever: a node with no network still starts, and
            // plays what it holds. The relay connection is made when
            // there is a network again.
            tokio::time::timeout(config.online_timeout, endpoint.online())
                .await
                .ok();
        }
        let blobs = BlobsProtocol::new(&store, Some(gated_events(config.gate)));
        let router = Router::builder(endpoint)
            .accept(iroh_blobs::ALPN, blobs)
            .accept(STATUS_ALPN, StatusHandler(config.revocations))
            .accept(ARTIST_ALPN, ArtistHandler(config.artists))
            .accept(
                HOLDERS_ALPN,
                ServiceHandler(config.holders, MAX_REQUEST_BYTES),
            )
            .accept(
                ORIGIN_ALPN,
                ServiceHandler(
                    config.origin,
                    pairing::MAX_REQUEST_BYTES.max(operator::MAX_REQUEST_BYTES),
                ),
            )
            .accept(
                FEED_ALPN,
                ServiceHandler(config.feeds, feed::MAX_REQUEST_BYTES),
            )
            .spawn();
        Ok(Self {
            router,
            store,
            connections: Mutex::new(HashMap::new()),
            connect_timeout: config.connect_timeout,
            idle_timeout: config.idle_timeout,
            advertise: config.advertise,
        })
    }

    /// The connection cache. A panic elsewhere while it was held cannot have
    /// left it inconsistent (every use is one map operation), so a poisoned
    /// lock is simply taken over.
    fn cache(&self) -> MutexGuard<'_, Connections> {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    async fn connection(
        &self,
        peer: &PeerAddr,
        alpn: &'static [u8],
    ) -> Result<Connection, FetchError> {
        let addr = endpoint_addr(peer)?;
        let id = (addr.id, alpn);
        {
            let mut cache = self.cache();
            cache.retain(|_, connection| connection.close_reason().is_none());
            if let Some(connection) = cache.get(&id) {
                return Ok(connection.clone());
            }
        }
        let connecting = self.router.endpoint().connect(addr, alpn);
        let connection = match tokio::time::timeout(self.connect_timeout, connecting).await {
            Ok(Ok(connection)) => connection,
            Ok(Err(error)) => return Err(FetchError::Unreachable(format!("{error:#}"))),
            Err(_) => {
                return Err(FetchError::Unreachable(format!(
                    "no connection within {:?}",
                    self.connect_timeout
                )))
            }
        };
        let mut cache = self.cache();
        if cache.len() >= MAX_CACHED_CONNECTIONS && !cache.contains_key(&id) {
            // Full of live connections: make room. Whoever still uses the
            // evicted one keeps its own handle; it is just not reused.
            if let Some(evicted) = cache.keys().next().copied() {
                cache.remove(&evicted);
            }
        }
        cache.insert(id, connection.clone());
        Ok(connection)
    }

    /// Drops a connection that failed or stalled, and closes it so that the
    /// peer's side and any stuck stream are released.
    fn abandon(&self, connection: &Connection) {
        let id = connection.remote_id();
        self.cache().retain(|(peer, _), cached| {
            *peer != id || cached.stable_id() != connection.stable_id()
        });
        connection.close(0u32.into(), b"abandoned");
    }

    /// Runs one step of an exchange with a peer under the idle timeout.
    async fn within_idle<T>(&self, step: impl Future<Output = T>) -> Result<T, FetchError> {
        tokio::time::timeout(self.idle_timeout, step)
            .await
            .map_err(|_| {
                FetchError::Unreachable(format!("peer sent nothing for {:?}", self.idle_timeout))
            })
    }

    /// Asks the peer for the end of the blob and verifies it against the
    /// root, which establishes the blob's true size.
    async fn verified_size(
        &self,
        connection: &Connection,
        root: Blake3Hash,
    ) -> Result<u64, FetchError> {
        let asked = self
            .within_idle(get_verified_size(connection, &hash(root)))
            .await;
        match asked {
            Ok(Ok((size, _))) => Ok(size),
            Ok(Err(error)) => {
                self.abandon(connection);
                Err(classify(error))
            }
            Err(stalled) => {
                self.abandon(connection);
                Err(stalled)
            }
        }
    }
}

impl IrohBlobs {
    /// One request and one answer on one of our own protocols.
    async fn ask(
        &self,
        peer: &PeerAddr,
        alpn: &'static [u8],
        request: Vec<u8>,
        max_answer: usize,
    ) -> Result<Vec<u8>, FetchError> {
        let connection = self.connection(peer, alpn).await?;
        let exchange = async {
            let (mut send, mut recv) = connection.open_bi().await.map_err(|e| e.to_string())?;
            send.write_all(&request).await.map_err(|e| e.to_string())?;
            send.finish().map_err(|e| e.to_string())?;
            recv.read_to_end(max_answer)
                .await
                .map_err(|e| e.to_string())
        };
        match self.within_idle(exchange).await {
            Ok(Ok(answer)) if answer.is_empty() => Err(FetchError::Unavailable(
                "the peer does not answer that".into(),
            )),
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(error)) => {
                self.abandon(&connection);
                Err(FetchError::Unreachable(error))
            }
            Err(stalled) => {
                self.abandon(&connection);
                Err(stalled)
            }
        }
    }

    /// Whether this node keeps the blob: whether it carries our tag.
    ///
    /// A blob that was deleted stays in the store until the collector
    /// reclaims it. For this node it is gone from the moment its tag is:
    /// taking it for held, and so not fetching and tagging it again, left
    /// a release with blobs that vanished at the collector's next run
    /// (found 2026-12-08).
    async fn kept(&self, root: Blake3Hash) -> Result<bool, TransportError> {
        let found = self.store.tags().get(tag(root)).await.map_err(err)?;
        Ok(found.is_some())
    }

    /// An error unless this node keeps the blob.
    async fn held(&self, root: Blake3Hash) -> Result<(), TransportError> {
        if self.kept(root).await? {
            Ok(())
        } else {
            Err(TransportError("the blob is not held".to_owned()))
        }
    }

    /// Fetches what is missing of a blob, or of one range of it, from a
    /// peer. See [`BlobTransport::fetch`] and [`BlobTransport::fetch_range`].
    async fn fetch_part(
        &self,
        peer: &PeerAddr,
        root: Blake3Hash,
        limit: SizeLimit,
        range: Option<std::ops::Range<u64>>,
        on_progress: &mut (dyn FnMut(u64) + Send),
    ) -> Result<FetchStats, FetchError> {
        let started = Instant::now();
        let local = |error: TransportError| FetchError::Local(error.0);
        let mut stats = FetchStats::default();

        // Already here: nothing to ask anyone.
        let held = self.local(root).await.map_err(local)?;
        if held.complete {
            let size = held.size.unwrap_or_default();
            if !limit.allows(size) {
                return Err(FetchError::WrongSize { actual: size });
            }
            stats.elapsed = started.elapsed();
            return Ok(stats);
        }

        // The part asked for is already here: nothing to ask anyone.
        if let (Some(range), Some(size)) = (&range, held.size) {
            let wanted = range.start.min(size)..range.end.min(size);
            let covered = held
                .verified
                .iter()
                .any(|have| have.start <= wanted.start && wanted.end <= have.end);
            if wanted.is_empty() || covered {
                if !limit.allows(size) {
                    return Err(FetchError::WrongSize { actual: size });
                }
                stats.elapsed = started.elapsed();
                return Ok(stats);
            }
        }

        // Size first. The peer proves the blob's size by sending its last
        // chunk, which is verified against the root. Only if that size is
        // what the caller agreed to is any content requested.
        // A node that holds the blob's last chunk has that proof already,
        // and asks nobody for it again.
        let connection = self.connection(peer, iroh_blobs::ALPN).await?;
        let size = match held.size {
            Some(size) => size,
            None => self.verified_size(&connection, root).await?,
        };
        if !limit.allows(size) {
            return Err(FetchError::WrongSize { actual: size });
        }

        // Protect the blob before its first byte lands, so that partial
        // progress survives for the next source.
        let keep = self.store.tags().set(tag(root), hash(root)).await;
        keep.map_err(|error| FetchError::Local(format!("{error:#}")))?;

        let mut stream = match range {
            None => self
                .store
                .remote()
                .fetch(connection.clone(), hash(root))
                .stream(),
            Some(range) => {
                // Only what is asked for and not yet here.
                let wanted = range.start.min(size)..range.end.min(size);
                if wanted.is_empty() {
                    stats.elapsed = started.elapsed();
                    return Ok(stats);
                }
                // Whole groups: a group is the smallest piece that can be
                // verified, and so the smallest piece this node can pass
                // on to the next one.
                let wanted = wanted.start / GROUP * GROUP
                    ..wanted.end.div_ceil(GROUP).saturating_mul(GROUP).min(size);
                // The last chunk comes along, so that this node holds the
                // proof of the blob's size with whatever part it has, and
                // can give that proof to the next node.
                let last = ChunkRanges::bytes((size - 1) / GROUP * GROUP..size);
                let request =
                    GetRequest::blob_ranges(hash(root), ChunkRanges::bytes(wanted) | last);
                let here = self.store.remote().local_for_request(request).await;
                let here = here.map_err(|error| FetchError::Local(format!("{error:#}")))?;
                if here.is_complete() {
                    stats.elapsed = started.elapsed();
                    return Ok(stats);
                }
                self.store
                    .remote()
                    .execute_get(connection.clone(), here.missing())
                    .stream()
            }
        };
        let result = loop {
            let item = match self.within_idle(stream.next()).await {
                Ok(item) => item,
                Err(stalled) => break Err(stalled),
            };
            match item {
                Some(GetProgressItem::Progress(bytes)) => {
                    // Cannot happen once the size is verified, but the cap
                    // holds during the transfer regardless.
                    if bytes > limit.max() {
                        break Err(FetchError::WrongSize { actual: bytes });
                    }
                    if bytes > 0 && stats.time_to_first_bytes.is_none() {
                        stats.time_to_first_bytes = Some(started.elapsed());
                    }
                    stats.bytes = bytes;
                    on_progress(bytes);
                }
                Some(GetProgressItem::Done(_)) => break Ok(()),
                Some(GetProgressItem::Error(error)) => break Err(classify(error)),
                None => break Err(FetchError::Local("fetch ended without a result".into())),
            }
        };
        drop(stream);
        stats.elapsed = started.elapsed();
        match result {
            Ok(()) => Ok(stats),
            Err(error) => {
                self.abandon(&connection);
                if matches!(error, FetchError::WrongSize { .. }) {
                    self.delete(&[root]).await.map_err(local)?;
                }
                Err(error)
            }
        }
    }
}

/// Sorts an iroh-blobs failure into the categories callers act on.
///
/// While decoding a response: a hash that does not match is tampering. A
/// response that simply ends ("not found") is how a refusal or a missing
/// blob looks on the wire, so it is unavailability. A broken connection is
/// unreachability. Anything else in a response is a malformed answer, and a
/// peer that answers with garbage is treated like one that tampers.
/// Asks for the chunk that holds byte `offset` of a blob and checks it
/// against the blob's hash as it arrives. Nothing is kept.
async fn get_one_chunk(connection: &Connection, hash: Hash, offset: u64) -> Result<(), GetError> {
    let ranges = ChunkRanges::bytes(offset..offset.saturating_add(1));
    let request = GetRequest::blob_ranges(hash, ranges);
    let connected = fsm::start(connection.clone(), request, Default::default())
        .next()
        .await?;
    let fsm::ConnectedNext::StartRoot(start) = connected.next().await? else {
        unreachable!("the request names the blob itself");
    };
    let (mut content, _size) = start.next().next().await?;
    let end = loop {
        match content.next().await {
            fsm::BlobContentNext::More((next, item)) => {
                item?;
                content = next;
            }
            fsm::BlobContentNext::Done(end) => break end,
        }
    };
    let fsm::EndBlobNext::Closing(closing) = end.next() else {
        unreachable!("the request names one blob");
    };
    closing.next().await?;
    Ok(())
}

/// Whether a read failed because the peer reset the stream, as opposed
/// to the connection being lost.
fn reset_by_peer(error: &std::io::Error) -> bool {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<iroh::endpoint::ReadError>())
        .is_some_and(|read| matches!(read, iroh::endpoint::ReadError::Reset(_)))
}

fn classify(error: GetError) -> FetchError {
    let text = format!("{error:#}");
    match error {
        GetError::Decode { source, .. } => match source {
            DecodeError::ChunkNotFound { .. }
            | DecodeError::LeafNotFound { .. }
            | DecodeError::ParentNotFound { .. } => FetchError::Unavailable(text),
            // The peer reset the stream: that is its answer ("not this"),
            // and it can arrive while the header is read (below) or while
            // content is. Either way the peer is there. Taking the second
            // for a peer that is away failed holders that held a part
            // (found 2026-12-08).
            DecodeError::Read { source, .. } if reset_by_peer(&source) => {
                FetchError::Unavailable(text)
            }
            DecodeError::Read { .. } => FetchError::Unreachable(text),
            DecodeError::Write { .. } => FetchError::Local(text),
            _ => FetchError::Tampered(text),
        },
        GetError::LocalFailure { .. } | GetError::IrpcSend { .. } => FetchError::Local(text),
        GetError::AtBlobHeaderNext { .. } => FetchError::Unavailable(text),
        _ => FetchError::Unreachable(text),
    }
}

impl BlobTransport for IrohBlobs {
    fn addr(&self) -> PeerAddr {
        let found = peer_addr(&self.router.endpoint().addr());
        if self.advertise.is_empty() {
            return found;
        }
        PeerAddr::new(found.id(), self.advertise.clone(), found.relays().to_vec())
    }

    async fn add_bytes(&self, data: Vec<u8>) -> Result<Blake3Hash, TransportError> {
        let root = Blake3Hash::of(&data);
        self.store
            .blobs()
            .add_bytes(data)
            .with_named_tag(tag(root))
            .await
            .map_err(err)?;
        Ok(root)
    }

    async fn add_file(&self, path: &Path) -> Result<(Blake3Hash, u64), TransportError> {
        let path = std::path::absolute(path).map_err(err)?;
        // Held until the permanent tag exists, so the blob cannot be
        // reclaimed in between.
        let guard = self
            .store
            .blobs()
            .add_path(path)
            .temp_tag()
            .await
            .map_err(err)?;
        let root = Blake3Hash::from_bytes(*guard.hash().as_bytes());
        self.store
            .tags()
            .set(tag(root), guard.hash())
            .await
            .map_err(err)?;
        let size = self.local(root).await?.size.unwrap_or_default();
        Ok((root, size))
    }

    async fn local(&self, root: Blake3Hash) -> Result<LocalBlob, TransportError> {
        if !self.kept(root).await? {
            return Ok(LocalBlob {
                size: None,
                verified: Vec::new(),
                complete: false,
            });
        }
        let bitfield = self.store.blobs().observe(hash(root)).await.map_err(err)?;
        let size = bitfield.validated_size();
        // The boundaries alternate between the start and the end of a
        // verified range; a missing final end means "to the end".
        let end_of_blob = size.unwrap_or(u64::MAX);
        let verified = bitfield
            .ranges
            .boundaries()
            .chunks(2)
            .map(|pair| {
                let end = pair.get(1).map_or(u64::MAX, |end| end.to_bytes());
                pair[0].to_bytes()..end.min(end_of_blob)
            })
            .filter(|range| range.start < range.end)
            .collect();
        Ok(LocalBlob {
            size,
            verified,
            complete: bitfield.is_complete(),
        })
    }

    async fn read(&self, root: Blake3Hash) -> Result<Vec<u8>, TransportError> {
        self.held(root).await?;
        let bytes = self
            .store
            .blobs()
            .get_bytes(hash(root))
            .await
            .map_err(err)?;
        Ok(bytes.to_vec())
    }

    async fn export(&self, root: Blake3Hash, target: &Path) -> Result<u64, TransportError> {
        let target = std::path::absolute(target).map_err(err)?;
        self.held(root).await?;
        self.store
            .blobs()
            .export(hash(root), target)
            .finish()
            .await
            .map_err(err)
    }

    async fn delete(&self, roots: &[Blake3Hash]) -> Result<(), TransportError> {
        for root in roots {
            self.store.tags().delete(tag(*root)).await.map_err(err)?;
        }
        Ok(())
    }

    async fn revocation(
        &self,
        peer: &PeerAddr,
        release: ReleaseKey,
    ) -> Result<RevocationAnswer, FetchError> {
        let connection = self.connection(peer, STATUS_ALPN).await?;
        let exchange = async {
            let (mut send, mut recv) = connection.open_bi().await.map_err(|e| e.to_string())?;
            let request = [
                &release.artist_id.as_bytes()[..],
                &release.release_id.as_bytes()[..],
            ]
            .concat();
            send.write_all(&request).await.map_err(|e| e.to_string())?;
            send.finish().map_err(|e| e.to_string())?;
            recv.read_to_end(1 + MAX_REVOCATION_BYTES)
                .await
                .map_err(|e| e.to_string())
        };
        let answer = match self.within_idle(exchange).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(error)) => {
                self.abandon(&connection);
                return Err(FetchError::Unreachable(error));
            }
            Err(stalled) => {
                self.abandon(&connection);
                return Err(stalled);
            }
        };
        match answer.split_first() {
            Some((0, as_of)) => match <[u8; 8]>::try_from(as_of) {
                Ok(as_of) => Ok(RevocationAnswer::NoneKnown(Timestamp(u64::from_be_bytes(
                    as_of,
                )))),
                Err(_) => Err(FetchError::Tampered(
                    "not an answer to a revocation query".into(),
                )),
            },
            Some((1, revocation)) if !revocation.is_empty() => {
                Ok(RevocationAnswer::Revoked(revocation.to_vec()))
            }
            Some((2, [])) => Ok(RevocationAnswer::CannotSay),
            _ => Err(FetchError::Tampered(
                "not an answer to a revocation query".into(),
            )),
        }
    }

    async fn artist(
        &self,
        peer: &PeerAddr,
        artist: ArtistId,
    ) -> Result<Option<Vec<u8>>, FetchError> {
        let connection = self.connection(peer, ARTIST_ALPN).await?;
        let exchange = async {
            let (mut send, mut recv) = connection.open_bi().await.map_err(|e| e.to_string())?;
            send.write_all(artist.as_bytes())
                .await
                .map_err(|e| e.to_string())?;
            send.finish().map_err(|e| e.to_string())?;
            recv.read_to_end(1 + MAX_CHAIN_MESSAGE_BYTES)
                .await
                .map_err(|e| e.to_string())
        };
        let answer = match self.within_idle(exchange).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(error)) => {
                self.abandon(&connection);
                return Err(FetchError::Unreachable(error));
            }
            Err(stalled) => {
                self.abandon(&connection);
                return Err(stalled);
            }
        };
        match answer.split_first() {
            Some((0, [])) => Ok(None),
            Some((1, message)) if !message.is_empty() => Ok(Some(message.to_vec())),
            _ => Err(FetchError::Tampered(
                "not an answer to an artist query".into(),
            )),
        }
    }

    async fn holders(&self, peer: &PeerAddr, request: Vec<u8>) -> Result<Vec<u8>, FetchError> {
        self.ask(peer, HOLDERS_ALPN, request, MAX_ANSWER_BYTES)
            .await
    }

    async fn origin_request(
        &self,
        peer: &PeerAddr,
        request: Vec<u8>,
    ) -> Result<Vec<u8>, FetchError> {
        // The operator's answers are the larger of the two kinds this
        // stream carries; each kind checks its own limit when read.
        self.ask(peer, ORIGIN_ALPN, request, operator::MAX_ANSWER_BYTES)
            .await
    }

    async fn feed(&self, peer: &PeerAddr, request: Vec<u8>) -> Result<Vec<u8>, FetchError> {
        self.ask(peer, FEED_ALPN, request, feed::MAX_SIGNED_HEAD_BYTES)
            .await
    }

    async fn fetch(
        &self,
        peer: &PeerAddr,
        root: Blake3Hash,
        limit: SizeLimit,
        on_progress: &mut (dyn FnMut(u64) + Send),
    ) -> Result<FetchStats, FetchError> {
        self.fetch_part(peer, root, limit, None, on_progress).await
    }

    async fn reach(&self, peer: &PeerAddr) -> Result<(), FetchError> {
        self.connection(peer, iroh_blobs::ALPN).await.map(|_| ())
    }

    async fn probe(
        &self,
        peer: &PeerAddr,
        root: Blake3Hash,
        offset: u64,
    ) -> Result<(), FetchError> {
        let connection = self.connection(peer, iroh_blobs::ALPN).await?;
        let asked = self
            .within_idle(get_one_chunk(&connection, hash(root), offset))
            .await;
        match asked {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(error)) => {
                self.abandon(&connection);
                Err(classify(error))
            }
            Err(stalled) => {
                self.abandon(&connection);
                Err(stalled)
            }
        }
    }

    async fn fetch_range(
        &self,
        peer: &PeerAddr,
        root: Blake3Hash,
        limit: SizeLimit,
        range: std::ops::Range<u64>,
        on_progress: &mut (dyn FnMut(u64) + Send),
    ) -> Result<FetchStats, FetchError> {
        self.fetch_part(peer, root, limit, Some(range), on_progress)
            .await
    }

    async fn read_range(
        &self,
        root: Blake3Hash,
        range: std::ops::Range<u64>,
    ) -> Result<Vec<u8>, TransportError> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        self.held(root).await?;
        let length = usize::try_from(range.end.saturating_sub(range.start)).map_err(err)?;
        let mut reader = self.store.blobs().reader(hash(root));
        reader
            .seek(std::io::SeekFrom::Start(range.start))
            .await
            .map_err(err)?;
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes).await.map_err(err)?;
        Ok(bytes)
    }

    async fn shutdown(&self) {
        let connections: Vec<Connection> = self.cache().drain().map(|(_, c)| c).collect();
        for connection in connections {
            connection.close(0u32.into(), b"shutdown");
        }
        self.router.shutdown().await.ok();
        self.store.shutdown().await.ok();
    }
}
