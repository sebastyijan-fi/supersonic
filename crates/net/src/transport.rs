//! The transport interface the rest of the system depends on.

use std::fmt;
use std::future::Future;
use std::net::SocketAddr;
use std::ops::Range;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use supersonic_core::types::{ArtistId, Blake3Hash, PublicKey, ReleaseKey, Timestamp};

/// Most addresses (socket addresses plus relays) in one [`PeerAddr`].
pub const MAX_PEER_ADDRS: usize = 16;
/// Longest accepted text form of a [`PeerAddr`], in bytes.
pub const MAX_PEER_ADDR_TEXT: usize = 2048;

/// How to reach a peer: its public key plus any addresses known for it.
///
/// Printable and parseable, so it can be handed around out of band until
/// peer discovery exists. The text form is our own and names no transport
/// library:
///
/// ```text
/// <public key, 64 hex digits>[@<address>[,<address>]...]
/// ```
///
/// where an address is a socket address (`192.0.2.7:4433`,
/// `[2001:db8::1]:4433`) or the `https://` URL of a relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerAddr {
    id: PublicKey,
    direct: Vec<SocketAddr>,
    relays: Vec<String>,
}

/// Why a string is not a peer address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PeerAddrError {
    /// Longer than [`MAX_PEER_ADDR_TEXT`].
    #[error("peer address is too long")]
    TooLong,
    /// The part before `@` is not a public key in hex.
    #[error("peer address does not start with a public key (64 hex digits)")]
    BadKey,
    /// An address is neither a socket address nor an `https://` relay URL.
    #[error("peer address contains something that is neither ip:port nor an https:// relay URL")]
    BadAddress,
    /// More than [`MAX_PEER_ADDRS`] addresses.
    #[error("peer address lists too many addresses")]
    TooManyAddresses,
}

impl PeerAddr {
    /// Builds an address from its parts. Addresses beyond
    /// [`MAX_PEER_ADDRS`] are dropped, socket addresses first.
    pub fn new(id: PublicKey, mut direct: Vec<SocketAddr>, mut relays: Vec<String>) -> Self {
        direct.truncate(MAX_PEER_ADDRS);
        relays.truncate(MAX_PEER_ADDRS - direct.len());
        Self { id, direct, relays }
    }

    /// The peer's public key: its identity on the network.
    pub fn id(&self) -> PublicKey {
        self.id
    }

    /// Socket addresses the peer may be reached at directly.
    pub fn direct(&self) -> &[SocketAddr] {
        &self.direct
    }

    /// URLs of relays the peer may be reached through.
    pub fn relays(&self) -> &[String] {
        &self.relays
    }

    /// A short, stable name for the peer (the start of its public key), for
    /// logs and reports.
    pub fn short_id(&self) -> String {
        let mut id = self.id.to_string();
        id.truncate(10);
        id
    }
}

impl fmt::Display for PeerAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.id)?;
        let direct = self.direct.iter().map(SocketAddr::to_string);
        for (n, addr) in direct.chain(self.relays.iter().cloned()).enumerate() {
            write!(f, "{}{addr}", if n == 0 { '@' } else { ',' })?;
        }
        Ok(())
    }
}

impl FromStr for PeerAddr {
    type Err = PeerAddrError;

    fn from_str(s: &str) -> Result<Self, PeerAddrError> {
        let s = s.trim();
        if s.len() > MAX_PEER_ADDR_TEXT {
            return Err(PeerAddrError::TooLong);
        }
        let (id, addrs) = s.split_once('@').unwrap_or((s, ""));
        let id = id.parse().map_err(|_| PeerAddrError::BadKey)?;
        let (mut direct, mut relays) = (Vec::new(), Vec::new());
        for addr in addrs.split(',').filter(|addr| !addr.is_empty()) {
            if direct.len() + relays.len() == MAX_PEER_ADDRS {
                return Err(PeerAddrError::TooManyAddresses);
            }
            if let Ok(socket) = addr.parse::<SocketAddr>() {
                direct.push(socket);
            } else if is_relay_url(addr) {
                relays.push(addr.to_owned());
            } else {
                return Err(PeerAddrError::BadAddress);
            }
        }
        Ok(Self { id, direct, relays })
    }
}

/// A conservative shape check; the transport parses the URL properly before
/// using it.
fn is_relay_url(s: &str) -> bool {
    s.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~:/[]%".contains(&b))
    })
}

/// How large the caller expects a blob to be. Known before asking: every
/// blob but a manifest has its size stated in a manifest, and a manifest has
/// a fixed maximum. See `docs/spec/threats.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeLimit {
    /// The blob must have exactly this size.
    Exactly(u64),
    /// The blob must not be larger than this.
    AtMost(u64),
}

impl SizeLimit {
    /// Whether a blob of `size` bytes is acceptable.
    pub fn allows(self, size: u64) -> bool {
        match self {
            SizeLimit::Exactly(expected) => size == expected,
            SizeLimit::AtMost(max) => size <= max,
        }
    }

    /// The most bytes a transfer under this limit can deliver.
    pub fn max(self) -> u64 {
        match self {
            SizeLimit::Exactly(size) | SizeLimit::AtMost(size) => size,
        }
    }
}

/// Decides, at the moment a peer asks, whether the blob with this root may
/// be served to that peer. The peer is named by the key its connection
/// proved, or `None` if the transport could not tell who is asking; a
/// gate that serves something to particular peers only must refuse then.
/// The transport serves nothing the gate does not allow, and never
/// anything it has not itself verified.
pub type ServeGate = Arc<dyn Fn(&Blake3Hash, Option<&PublicKey>) -> bool + Send + Sync>;

/// What a node tells a peer that asks about a revocation of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevocationAnswer {
    /// The node holds a revocation: these are its signed bytes.
    Revoked(Vec<u8>),
    /// The node knows of none, as of the given time: now if it is the
    /// artist's origin, otherwise the time its own answer was good as of.
    /// The time is passed on unchanged, so an answer ages as it travels
    /// from peer to peer and cannot be renewed by peers asking each other.
    NoneKnown(Timestamp),
    /// The node cannot say: it does not know the release, or its own check
    /// has gone stale. Not evidence of anything.
    CannotSay,
}

/// Answers a peer's question "do you hold a revocation of this release?".
pub type RevocationSource = Arc<dyn Fn(&ReleaseKey) -> RevocationAnswer + Send + Sync>;

/// Answers a peer's question "what do you hold of this artist's identity?"
/// with a chain message (the genesis document and the profiles of the
/// branch held, as `ArtistRecord::to_message` in core makes it), or `None`
/// if the artist is unknown here.
pub type ArtistSource = Arc<dyn Fn(&ArtistId) -> Option<Vec<u8>> + Send + Sync>;

/// Answers a request on the holders protocol (an announcement, a
/// withdrawal or a lookup, as `supersonic_core::holders` encodes them)
/// from a peer. `None`: no answer; the request was not understood or
/// is not one this node answers.
///
/// The peer is given as the transport saw it: the key it proved it holds
/// when it connected, and the network paths the connection is open on
/// (socket addresses the peer answered from, relays it is reached
/// through). Nothing in it is the peer's own word.
pub type HolderService = Arc<dyn Fn(&PeerAddr, &[u8]) -> Option<Vec<u8>> + Send + Sync>;

/// Answers a request on the origin protocol (pairing, and what a paired
/// device tells its origin; `supersonic_core::pairing`) from a peer,
/// given as for [`HolderService`]. `None`: no answer.
pub type OriginService = HolderService;

/// Answers a request for the head of a signed feed
/// (`supersonic_core::feed`) from a peer, given as for [`HolderService`].
/// `None`: no such feed here.
pub type FeedService = HolderService;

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
    /// The peer sent data that does not hash to the requested root, or that
    /// is not a well-formed answer at all. The data was discarded. The peer
    /// should not be asked again.
    #[error("peer sent data that does not match the hash: {0}")]
    Tampered(String),
    /// The blob with this root verifiably has a size the caller did not
    /// allow. This is a fact about the root, not about the peer: no other
    /// source can supply it either. Nothing of it is kept.
    #[error("the blob is {actual} bytes, which is not the size expected")]
    WrongSize {
        /// The blob's real size, or the amount received when the transfer
        /// was cut off.
        actual: u64,
    },
    /// The peer does not have the blob, or refused to serve it.
    #[error("peer does not have the blob or refused to serve it: {0}")]
    Unavailable(String),
    /// The peer could not be reached, the connection failed, or the peer
    /// stopped answering.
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

/// Moves verified, content-addressed blobs between peers, and lets a peer
/// ask another what it knows about a release being revoked.
///
/// Everything a node needs from the network in order to seed and fetch
/// releases, and nothing else. Implementations must uphold four guarantees:
///
/// - **Verified in:** bytes received from a peer are checked against the
///   requested BLAKE3 root before they are stored or reported. A mismatch
///   surfaces as [`FetchError::Tampered`].
/// - **Bounded in:** no more than the caller's [`SizeLimit`] is accepted,
///   and the limit is enforced before and during the transfer, not after.
/// - **Bounded in time:** connecting, and waiting for a peer that has gone
///   quiet, both time out.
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

    /// Removes blobs from the local store. They stop being readable at once
    /// or shortly after; the space is reclaimed by the store in its own
    /// time. Unknown roots are ignored.
    fn delete(
        &self,
        roots: &[Blake3Hash],
    ) -> impl Future<Output = Result<(), TransportError>> + Send;

    /// Asks a peer, now, whether it holds a revocation of `release`.
    /// A revocation in the answer is not yet verified: the caller decodes
    /// and checks it. A real exchange with the peer every time: nothing
    /// held locally can answer it.
    fn revocation(
        &self,
        peer: &PeerAddr,
        release: ReleaseKey,
    ) -> impl Future<Output = Result<RevocationAnswer, FetchError>> + Send;

    /// Asks a peer for what it holds of an artist's identity: a chain
    /// message, or `None` if the peer does not know the artist. Nothing in
    /// the answer is verified yet: the caller decodes it, checks the chain
    /// and compares the artist it describes with the one asked about. At
    /// most the largest chain message core allows is accepted.
    fn artist(
        &self,
        peer: &PeerAddr,
        artist: ArtistId,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, FetchError>> + Send;

    /// Fetches whatever is still missing of a blob from one peer, verifying
    /// as it goes. The blob's size is established and checked against
    /// `limit` before any of its content is requested. `on_progress` is
    /// called with the running total of verified bytes received in this
    /// call.
    fn fetch(
        &self,
        peer: &PeerAddr,
        root: Blake3Hash,
        limit: SizeLimit,
        on_progress: &mut (dyn FnMut(u64) + Send),
    ) -> impl Future<Output = Result<FetchStats, FetchError>> + Send;

    /// Sends a peer one request on the holders protocol and returns its
    /// answer, undecoded and unverified: at most the largest answer core
    /// allows. The peer learns this node's key from the connection.
    fn holders(
        &self,
        peer: &PeerAddr,
        request: Vec<u8>,
    ) -> impl Future<Output = Result<Vec<u8>, FetchError>> + Send;

    /// Sends a peer one request on the origin protocol and returns its
    /// answer, undecoded: at most the largest answer core allows.
    fn origin_request(
        &self,
        peer: &PeerAddr,
        request: Vec<u8>,
    ) -> impl Future<Output = Result<Vec<u8>, FetchError>> + Send;

    /// Asks a peer for the head of a signed feed and returns its answer,
    /// undecoded and unverified: at most the largest signed head core
    /// allows.
    fn feed(
        &self,
        peer: &PeerAddr,
        request: Vec<u8>,
    ) -> impl Future<Output = Result<Vec<u8>, FetchError>> + Send;

    /// Opens a connection to `peer`, or finds one open, and keeps it for
    /// the requests that follow. For a caller with several sources that
    /// wants to know which answers first before it asks any of them for
    /// data.
    fn reach(&self, peer: &PeerAddr) -> impl Future<Output = Result<(), FetchError>> + Send;

    /// Asks `peer` for the 1 KiB chunk of `root` that holds byte `offset`,
    /// verifies it against the root, and keeps nothing: a check that the
    /// peer holds that part of the blob, for a caller that knows the
    /// blob's size and picks an offset inside it. Succeeds only if the
    /// peer sent the genuine chunk.
    fn probe(
        &self,
        peer: &PeerAddr,
        root: Blake3Hash,
        offset: u64,
    ) -> impl Future<Output = Result<(), FetchError>> + Send;

    /// Like [`BlobTransport::fetch`], for the bytes in `range` only (as far
    /// as the blob goes): what a player asks for as it plays. The transport
    /// may fetch a little more than asked, up to the boundaries of its
    /// verification chunks. What is already held of the range is not
    /// fetched again.
    fn fetch_range(
        &self,
        peer: &PeerAddr,
        root: Blake3Hash,
        limit: SizeLimit,
        range: std::ops::Range<u64>,
        on_progress: &mut (dyn FnMut(u64) + Send),
    ) -> impl Future<Output = Result<FetchStats, FetchError>> + Send;

    /// Reads `range` of a blob from the local store. Fails unless every
    /// byte of it is held (and so verified). For a player, which reads a
    /// track while the rest of it is still on its way.
    fn read_range(
        &self,
        root: Blake3Hash,
        range: std::ops::Range<u64>,
    ) -> impl Future<Output = Result<Vec<u8>, TransportError>> + Send;

    /// Stops serving and closes the store.
    fn shutdown(&self) -> impl Future<Output = ()> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> PublicKey {
        PublicKey::from_bytes([0xab; 32])
    }

    #[test]
    fn peer_addr_text_round_trips() {
        let bare = PeerAddr::new(key(), vec![], vec![]);
        assert_eq!(bare.to_string(), "ab".repeat(32));
        assert_eq!(bare.to_string().parse(), Ok(bare.clone()));
        assert_eq!(bare.short_id(), "ababababab");

        let full = PeerAddr::new(
            key(),
            vec![
                "192.0.2.7:4433".parse().unwrap(),
                "[2001:db8::1]:9".parse().unwrap(),
            ],
            vec!["https://relay.example.org/".to_owned()],
        );
        let text = full.to_string();
        assert_eq!(
            text,
            format!(
                "{}@192.0.2.7:4433,[2001:db8::1]:9,https://relay.example.org/",
                "ab".repeat(32)
            )
        );
        assert_eq!(text.parse(), Ok(full));
        assert_eq!(
            format!("  {text}\n")
                .parse::<PeerAddr>()
                .unwrap()
                .direct()
                .len(),
            2
        );
    }

    #[test]
    fn peer_addr_rejects_what_it_does_not_understand() {
        let id = "ab".repeat(32);
        let parse = |s: &str| s.parse::<PeerAddr>();
        assert_eq!(parse(""), Err(PeerAddrError::BadKey));
        assert_eq!(parse("abcd"), Err(PeerAddrError::BadKey));
        assert_eq!(parse(&format!("{id}zz")), Err(PeerAddrError::BadKey));
        assert_eq!(
            parse(&format!("{id}@nonsense")),
            Err(PeerAddrError::BadAddress)
        );
        assert_eq!(
            parse(&format!("{id}@1.2.3.4")),
            Err(PeerAddrError::BadAddress)
        );
        assert_eq!(
            parse(&format!("{id}@http://plain.example/")),
            Err(PeerAddrError::BadAddress)
        );
        assert_eq!(
            parse(&format!("{id}@https://a b/")),
            Err(PeerAddrError::BadAddress)
        );
        assert_eq!(
            parse(&format!("{id}@https://")),
            Err(PeerAddrError::BadAddress)
        );
        let many = vec!["1.2.3.4:5"; MAX_PEER_ADDRS + 1].join(",");
        assert_eq!(
            parse(&format!("{id}@{many}")),
            Err(PeerAddrError::TooManyAddresses)
        );
        let long = format!("{id}@https://{}/", "a".repeat(MAX_PEER_ADDR_TEXT));
        assert_eq!(parse(&long), Err(PeerAddrError::TooLong));
        // The old form, an iroh-blobs ticket, is not a peer address.
        assert_eq!(
            parse("blobabqkkrt6upclaytejhwn3rcd"),
            Err(PeerAddrError::BadKey)
        );
    }

    #[test]
    fn size_limits() {
        assert!(SizeLimit::Exactly(10).allows(10));
        assert!(!SizeLimit::Exactly(10).allows(9));
        assert!(!SizeLimit::Exactly(10).allows(11));
        assert!(SizeLimit::AtMost(10).allows(0));
        assert!(SizeLimit::AtMost(10).allows(10));
        assert!(!SizeLimit::AtMost(10).allows(11));
        assert_eq!(SizeLimit::AtMost(10).max(), 10);
    }
}
