//! [`BlobTransport`] on top of `iroh` and `iroh-blobs`.
//!
//! Everything that names an `iroh_blobs` type lives in this file.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use iroh::endpoint::{presets, Connection};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey};
use iroh_blobs::api::remote::GetProgressItem;
use iroh_blobs::get::{fsm::DecodeError, GetError};
use iroh_blobs::provider::events::{
    AbortReason, EventMask, EventSender, ProviderMessage, RequestMode,
};
use iroh_blobs::store::fs::FsStore;
use iroh_blobs::ticket::BlobTicket;
use iroh_blobs::{BlobFormat, BlobsProtocol, Hash};
use n0_future::StreamExt;
use supersonic_core::types::Blake3Hash;

use crate::transport::{
    BlobTransport, FetchError, FetchStats, LocalBlob, PeerAddr, ServeGate, TransportError,
};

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
    /// Decides which blobs may be served.
    pub gate: ServeGate,
}

/// The iroh-blobs transport.
pub struct IrohBlobs {
    router: Router,
    store: FsStore,
    connections: Mutex<HashMap<EndpointId, Connection>>,
}

fn hash(root: Blake3Hash) -> Hash {
    Hash::from_bytes(*root.as_bytes())
}

fn err(error: impl fmt::Display) -> TransportError {
    TransportError(format!("{error:#}"))
}

pub(crate) fn format_peer_addr(addr: &PeerAddr, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    // A blob ticket for the all-zero hash: a compact, checksummed text form
    // of an endpoint address that iroh already knows how to parse.
    let ticket = BlobTicket::new(addr.0.clone(), Hash::from_bytes([0; 32]), BlobFormat::Raw);
    write!(f, "{ticket}")
}

pub(crate) fn parse_peer_addr(s: &str) -> Result<PeerAddr, TransportError> {
    let ticket: BlobTicket = s
        .trim()
        .parse()
        .map_err(|e| TransportError(format!("not a peer address: {e}")))?;
    Ok(PeerAddr(ticket.addr().clone()))
}

/// Answers every incoming get request by asking the gate. Requests for
/// anything other than one single blob are refused, since they could be
/// used to reach blobs the gate was not asked about.
fn gated_events(gate: ServeGate) -> EventSender {
    let mask = EventMask {
        get: RequestMode::Intercept,
        get_many: RequestMode::Disabled,
        push: RequestMode::Disabled,
        ..EventMask::DEFAULT
    };
    let (sender, mut receiver) = EventSender::channel(64, mask);
    n0_future::task::spawn(async move {
        while let Some(message) = receiver.recv().await {
            if let ProviderMessage::GetRequestReceived(message) = message {
                let request = &message.request;
                let allowed = request.ranges.is_blob()
                    && gate(&Blake3Hash::from_bytes(*request.hash.as_bytes()));
                let verdict = if allowed {
                    Ok(())
                } else {
                    Err(AbortReason::Permission)
                };
                message.tx.send(verdict).await.ok();
            }
        }
    });
    sender
}

impl IrohBlobs {
    /// Opens the store, binds the endpoint and starts serving.
    pub async fn start(config: IrohBlobsConfig) -> Result<Self, TransportError> {
        let store = FsStore::load(&config.store_dir).await.map_err(err)?;
        let secret = SecretKey::from_bytes(&config.node_key_seed);
        let builder = match config.reachability {
            Reachability::Direct => {
                Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled)
            }
            Reachability::PublicRelays => Endpoint::builder(presets::N0),
        };
        let endpoint = builder.secret_key(secret).bind().await.map_err(err)?;
        if config.reachability == Reachability::PublicRelays {
            endpoint.online().await;
        }
        let blobs = BlobsProtocol::new(&store, Some(gated_events(config.gate)));
        let router = Router::builder(endpoint)
            .accept(iroh_blobs::ALPN, blobs)
            .spawn();
        Ok(Self {
            router,
            store,
            connections: Mutex::new(HashMap::new()),
        })
    }

    async fn connection(&self, peer: &EndpointAddr) -> Result<Connection, FetchError> {
        let cached = self.connections.lock().unwrap().get(&peer.id).cloned();
        if let Some(connection) = cached {
            if connection.close_reason().is_none() {
                return Ok(connection);
            }
        }
        let connection = self
            .router
            .endpoint()
            .connect(peer.clone(), iroh_blobs::ALPN)
            .await
            .map_err(|e| FetchError::Unreachable(format!("{e:#}")))?;
        self.connections
            .lock()
            .unwrap()
            .insert(peer.id, connection.clone());
        Ok(connection)
    }

    fn forget_connection(&self, peer: &EndpointAddr) {
        self.connections.lock().unwrap().remove(&peer.id);
    }
}

/// Sorts an iroh-blobs failure into the categories callers act on.
fn classify(error: GetError) -> FetchError {
    let text = format!("{error:#}");
    match error {
        GetError::Decode { source, .. } => match source {
            DecodeError::LeafHashMismatch { .. } | DecodeError::ParentHashMismatch { .. } => {
                FetchError::Tampered(text)
            }
            DecodeError::ChunkNotFound { .. }
            | DecodeError::LeafNotFound { .. }
            | DecodeError::ParentNotFound { .. } => FetchError::Unavailable(text),
            _ => FetchError::Unreachable(text),
        },
        GetError::LocalFailure { .. } | GetError::IrpcSend { .. } => FetchError::Local(text),
        GetError::AtBlobHeaderNext { .. } => FetchError::Unavailable(text),
        _ => FetchError::Unreachable(text),
    }
}

impl BlobTransport for IrohBlobs {
    fn addr(&self) -> PeerAddr {
        PeerAddr(self.router.endpoint().addr())
    }

    async fn add_bytes(&self, data: Vec<u8>) -> Result<Blake3Hash, TransportError> {
        let tag = self.store.blobs().add_bytes(data).await.map_err(err)?;
        Ok(Blake3Hash::from_bytes(*tag.hash.as_bytes()))
    }

    async fn add_file(&self, path: &Path) -> Result<(Blake3Hash, u64), TransportError> {
        let path = std::path::absolute(path).map_err(err)?;
        let size = tokio::fs::metadata(&path).await.map_err(err)?.len();
        let tag = self.store.blobs().add_path(path).await.map_err(err)?;
        Ok((Blake3Hash::from_bytes(*tag.hash.as_bytes()), size))
    }

    async fn local(&self, root: Blake3Hash) -> Result<LocalBlob, TransportError> {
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
        self.store
            .blobs()
            .export(hash(root), target)
            .finish()
            .await
            .map_err(err)
    }

    async fn fetch(
        &self,
        peer: &PeerAddr,
        root: Blake3Hash,
        on_progress: &mut (dyn FnMut(u64) + Send),
    ) -> Result<FetchStats, FetchError> {
        let started = Instant::now();
        let connection = self.connection(&peer.0).await?;
        let mut stream = self.store.remote().fetch(connection, hash(root)).stream();
        let mut stats = FetchStats::default();
        let result = loop {
            match stream.next().await {
                Some(GetProgressItem::Progress(bytes)) => {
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
        stats.elapsed = started.elapsed();
        match result {
            Ok(()) => Ok(stats),
            Err(error) => {
                self.forget_connection(&peer.0);
                Err(error)
            }
        }
    }

    async fn shutdown(&self) {
        self.router.shutdown().await.ok();
    }
}
