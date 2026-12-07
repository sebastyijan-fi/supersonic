//! Supersonic protocol core.
//!
//! Manifests, hashing, signing, the release and local-copy state machines,
//! taste topology and fetch logic.
//!
//! This crate performs **no I/O** and depends on no async runtime: time,
//! randomness and the network are always passed in by the caller. That is
//! what lets `supersonic-sim` run this exact code deterministically.

/// Version of the Supersonic wire protocol implemented by this crate.
///
/// Bumped whenever a change to `docs/spec` is not backwards compatible.
pub const PROTOCOL_VERSION: u32 = 0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_version_is_pre_release() {
        assert_eq!(PROTOCOL_VERSION, 0);
    }
}
