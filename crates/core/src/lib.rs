//! Supersonic protocol core.
//!
//! Manifests, hashing, signing, the release and local-copy state machines,
//! taste topology and fetch logic.
//!
//! This crate performs **no I/O** and depends on no async runtime: time,
//! randomness and the network are always passed in by the caller. That is
//! what lets `supersonic-sim` run this exact code deterministically.
//!
//! The normative description of everything here lives in `docs/spec`.

pub mod cache;
pub mod cbor;
pub mod chunk;
pub mod copy;
pub mod domain;
pub mod extensions;
pub mod feed;
pub mod fetch;
pub mod fixed;
pub mod holders;
pub mod identity;
pub mod keys;
pub mod link;
pub mod manifest;
pub mod operator;
pub mod pairing;
pub mod playback;
pub mod recovery_words;
pub mod release;
pub mod revocation;
mod schema;
pub mod topology;
pub mod types;

#[cfg(test)]
mod testutil;

pub use schema::SchemaError;

/// Version of the Supersonic wire protocol implemented by this crate.
///
/// Bumped whenever a change to `docs/spec` is not backwards compatible. It is
/// carried in every signed message and in the signing domain tags.
pub const PROTOCOL_VERSION: u64 = 0;
