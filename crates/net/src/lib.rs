//! Networking for Supersonic nodes.
//!
//! The rest of the system talks to the network through one narrow interface
//! that this project owns: [`BlobTransport`]. It moves content-addressed
//! blobs between peers, verifies them against their BLAKE3 root as they
//! arrive, never accepts more than the caller said to expect, never waits
//! forever, and only ever serves what its owner's gate allows.
//!
//! Today the one implementation, [`IrohBlobs`], uses the `iroh-blobs` crate
//! over iroh QUIC connections. iroh-blobs describes its current releases as
//! not yet production quality, so nothing outside this crate depends on it,
//! and no type or text format of it crosses this interface: if it is not
//! ready by launch it can be replaced by a small protocol of our own over
//! plain iroh streams without touching peers, manifests or `core`. See
//! ADR 0010.

mod iroh_backend;
pub mod store;
#[cfg(feature = "test-util")]
pub mod testing;
mod transport;

pub use iroh_backend::{
    IrohBlobs, IrohBlobsConfig, Reachability, DEFAULT_CONNECT_TIMEOUT, DEFAULT_GC_INTERVAL,
    DEFAULT_IDLE_TIMEOUT, DEFAULT_ONLINE_TIMEOUT,
};
pub use transport::{
    ArtistSource, BlobTransport, FeedService, FetchError, FetchStats, HolderService, LocalBlob,
    OriginService, PeerAddr, PeerAddrError, RevocationAnswer, RevocationSource, ServeGate,
    SizeLimit, TransportError,
};
