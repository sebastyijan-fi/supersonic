//! The transport interface the rest of the system depends on.

use std::fmt;
use std::future::Future;
use std::ops::Range;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use supersonic_core::types::Blake3Hash;

/// How to reach a peer: its public key plus any addresses known for it.
///
/// Printable and parseable, so it can be handed around out of band until
/// peer discovery exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerAddr(pub(crate) iroh::EndpointAddr);

impl PeerAddr {
    /// A short, stable name for the peer (the start of its public key), for
    /// logs and reports.
    pub fn short_id(&self) -> String {
        self.0.id.fmt_short().to_string()
    }
}

impl fmt::Display for PeerAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        crate::iroh_backend::format_peer_addr(self, f)
    }
}

impl FromStr for PeerAddr {
    type Err = TransportError;

    fn from_str(s: &str) -> Result<Self, TransportError> {
        crate::iroh_backend::parse_peer_addr(s)
    }
}

/// Decides, at the moment a peer asks, whether the blob with this root may
/// be served. The transport serves nothing the gate does not allow, and
/// never anything it has not itself verified.
pub type ServeGate = Arc<dyn Fn(&Blake3Hash) -> bool + Send + Sync>;

/// What the local store holds of one blob.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalBlob {
    /// The blob's total size, once known and verified.
    pub size: Option<u64>,
    /// The byte ranges present. Everything in the store has been verified
    /// against the blob's root.
    pub verified: Vec<Range<u64>>,
    /// Whether the whole blob is present.
    pub complete: bool,
}

/// Outcome of a successful fetch from one peer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FetchStats {
    /// Verified payload bytes received from this peer.
    pub bytes: u64,
    /// Time from asking the peer to the first verified bytes, if any bytes
    /// were needed.
    pub time_to_first_bytes: Option<Duration>,
    /// Total time spent on this fetch.
    pub elapsed: Duration,
}

/// Why a fetch from one peer failed. Bytes verified before the failure stay
/// in the local store, so a later fetch from another peer resumes.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// The peer sent data that does not hash to the requested root. The data
    /// was discarded. The peer should not be asked again.
    #[error("peer sent data that does not match the hash: {0}")]
    Tampered(String),
    /// The peer does not have the blob, or refused to serve it.
    #[error("peer does not have the blob or refused to serve it: {0}")]
    Unavailable(String),
    /// The peer could not be reached, or the connection failed.
    #[error("could not reach the peer: {0}")]
    Unreachable(String),
    /// A local failure (storage, shutdown).
    #[error("local failure: {0}")]
    Local(String),
}

/// A failure of the transport itself, not of a particular peer.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("transport: {0}")]
pub struct TransportError(pub String);

/// Moves verified, content-addressed blobs between peers.
///
/// Everything a node needs from the network in order to seed and fetch
/// releases, and nothing else. Implementations must uphold two guarantees:
///
/// - **Verified in:** bytes received from a peer are checked against the
///   requested BLAKE3 root before they are stored or reported. A mismatch
///   surfaces as [`FetchError::Tampered`].
/// - **Gated out:** a blob is served to a peer only if the [`ServeGate`]
///   allows it at that moment, and only ranges that are verified locally.
pub trait BlobTransport: Send + Sync {
    /// This node's own address, to hand to other peers.
    fn addr(&self) -> PeerAddr;

    /// Adds a blob from memory and returns its root.
    fn add_bytes(
        &self,
        data: Vec<u8>,
    ) -> impl Future<Output = Result<Blake3Hash, TransportError>> + Send;

    /// Adds a blob from a file and returns its root and size.
    fn add_file(
        &self,
        path: &Path,
    ) -> impl Future<Output = Result<(Blake3Hash, u64), TransportError>> + Send;

    /// What the local store holds of the blob with this root.
    fn local(
        &self,
        root: Blake3Hash,
    ) -> impl Future<Output = Result<LocalBlob, TransportError>> + Send;

    /// Reads a complete local blob into memory.
    fn read(
        &self,
        root: Blake3Hash,
    ) -> impl Future<Output = Result<Vec<u8>, TransportError>> + Send;

    /// Writes a complete local blob to a file and returns its size.
    fn export(
        &self,
        root: Blake3Hash,
        target: &Path,
    ) -> impl Future<Output = Result<u64, TransportError>> + Send;

    /// Fetches whatever is still missing of a blob from one peer, verifying
    /// as it goes. `on_progress` is called with the running total of
    /// verified bytes received in this call.
    fn fetch(
        &self,
        peer: &PeerAddr,
        root: Blake3Hash,
        on_progress: &mut (dyn FnMut(u64) + Send),
    ) -> impl Future<Output = Result<FetchStats, FetchError>> + Send;

    /// Stops serving and closes the store.
    fn shutdown(&self) -> impl Future<Output = ()> + Send;
}
