//! Signing domains: the tags that are signed into every message.
//!
//! This module is the single place where the tags are defined. They contain
//! the product's working name and the protocol version.
//!
//! **The tags are frozen once real releases are signed.** Every signature
//! covers its tag, so changing a tag invalidates every signature made under
//! it. A rename of the product is therefore only free until launch. See
//! ADR 0003.

/// Domain tag for release manifests.
pub const MANIFEST_TAG: &str = "supersonic/manifest/v0";

/// Domain tag for revocations.
pub const REVOCATION_TAG: &str = "supersonic/revocation/v0";

/// Domain tag for artist genesis documents.
pub const GENESIS_TAG: &str = "supersonic/genesis/v0";

/// Domain tag for artist profiles.
pub const PROFILE_TAG: &str = "supersonic/profile/v0";

/// Domain tag for the statement that pairs an artist's device with an
/// origin.
pub const PAIRING_TAG: &str = "supersonic/pairing/v0";

/// Prefix of the hash that makes an artist id from a signed genesis
/// document. Not a signing domain: nothing is signed under it.
pub const ARTIST_ID_TAG: &str = "supersonic/artist/v0";

/// Signed by a feed's key over the feed's head (ADR 0024).
pub const FEED_TAG: &str = "supersonic/feed/v0";

/// The kind of message a signature is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    /// A release manifest.
    Manifest,
    /// A revocation.
    Revocation,
    /// An artist genesis document.
    Genesis,
    /// An artist profile.
    Profile,
    /// A pairing statement.
    Pairing,
    /// The head of a signed feed.
    Feed,
}

impl Domain {
    /// Every domain. Used to check that the tags stay distinct.
    pub const ALL: [Domain; 6] = [
        Domain::Manifest,
        Domain::Revocation,
        Domain::Genesis,
        Domain::Profile,
        Domain::Pairing,
        Domain::Feed,
    ];

    /// The domain tag. Never contains a zero byte.
    pub const fn tag(self) -> &'static str {
        match self {
            Domain::Manifest => MANIFEST_TAG,
            Domain::Revocation => REVOCATION_TAG,
            Domain::Genesis => GENESIS_TAG,
            Domain::Profile => PROFILE_TAG,
            Domain::Pairing => PAIRING_TAG,
            Domain::Feed => FEED_TAG,
        }
    }

    /// The exact bytes that are signed for `body` in this domain:
    /// `tag || 0x00 || body`.
    pub fn signing_input(self, body: &[u8]) -> Vec<u8> {
        let tag = self.tag().as_bytes();
        let mut input = Vec::with_capacity(tag.len() + 1 + body.len());
        input.extend_from_slice(tag);
        input.push(0);
        input.extend_from_slice(body);
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_distinct_versioned_and_have_no_zero_byte() {
        for (i, a) in Domain::ALL.iter().enumerate() {
            assert!(!a.tag().as_bytes().contains(&0));
            assert!(a.tag().ends_with(&format!("/v{}", crate::PROTOCOL_VERSION)));
            assert_ne!(a.tag(), ARTIST_ID_TAG);
            for b in &Domain::ALL[i + 1..] {
                assert_ne!(a.tag(), b.tag());
            }
        }
    }

    #[test]
    fn signing_input_layout() {
        assert_eq!(
            Domain::Manifest.signing_input(b"xy"),
            b"supersonic/manifest/v0\0xy"
        );
    }
}
