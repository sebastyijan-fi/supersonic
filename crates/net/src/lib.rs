//! Networking for Supersonic nodes.
//!
//! The rest of the system talks to the network through one narrow interface
//! that this project owns: [`BlobTransport`]. It moves content-addressed
//! blobs between peers, verifies them against their BLAKE3 root as they
//! arrive, and only ever serves what its owner's gate allows.
//!
//! Today the one implementation, [`IrohBlobs`], uses the `iroh-blobs` crate
//! over iroh QUIC connections. iroh-blobs describes its current releases as
//! not yet production quality, so nothing outside this crate depends on it:
//! if it is not ready by launch it can be replaced by a small protocol of
//! our own over plain iroh streams without touching peers, manifests or
//! `core`. See ADR 0010.

mod iroh_backend;
mod transport;

pub use iroh_backend::{IrohBlobs, IrohBlobsConfig, Reachability};
pub use transport::{
    BlobTransport, FetchError, FetchStats, LocalBlob, PeerAddr, ServeGate, TransportError,
};
