//! Ed25519 signing with domain separation.
//!
//! Every signature covers `tag || 0x00 || body`, where `tag` names the kind
//! of message and the protocol version, and `body` is the canonical CBOR
//! encoding of the message without its signature field. Tags never contain a
//! zero byte, so no signing input for one domain can equal a signing input
//! for another: a signature made for one kind of message is never valid for
//! a different kind. Verification is strict (`verify_strict`): non-canonical
//! signatures and small-order keys are rejected. See ADR 0003.

use std::fmt;

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};

use crate::types::{PublicKey, Signature};

/// The kind of message a signature is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    /// A release manifest.
    Manifest,
    /// A revocation.
    Revocation,
}

impl Domain {
    /// The domain tag. Never contains a zero byte.
    pub const fn tag(self) -> &'static str {
        match self {
            Domain::Manifest => "supersonic/manifest/v0",
            Domain::Revocation => "supersonic/revocation/v0",
        }
    }

    /// The exact bytes that are signed for `body` in this domain.
    pub fn signing_input(self, body: &[u8]) -> Vec<u8> {
        let tag = self.tag().as_bytes();
        let mut input = Vec::with_capacity(tag.len() + 1 + body.len());
        input.extend_from_slice(tag);
        input.push(0);
        input.extend_from_slice(body);
        input
    }
}

/// The signature did not verify.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("signature verification failed")]
pub struct BadSignature;

/// An Ed25519 secret key.
///
/// Core has no randomness of its own: the caller supplies the 32-byte seed.
#[derive(Clone)]
pub struct SecretKey(SigningKey);

impl SecretKey {
    /// Builds the key from its 32-byte seed.
    pub fn from_seed(seed: [u8; 32]) -> Self {
        Self(SigningKey::from_bytes(&seed))
    }

    /// The matching public key.
    pub fn public(&self) -> PublicKey {
        PublicKey::from_bytes(self.0.verifying_key().to_bytes())
    }

    /// Signs `body` in `domain`. Crate-private so that every signature goes
    /// through a typed message and its own domain.
    pub(crate) fn sign(&self, domain: Domain, body: &[u8]) -> Signature {
        Signature::from_bytes(self.0.sign(&domain.signing_input(body)).to_bytes())
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretKey(public: {})", self.public())
    }
}

/// Strictly verifies `signature` over `body` in `domain`.
pub(crate) fn verify(
    key: &PublicKey,
    domain: Domain,
    body: &[u8],
    signature: &Signature,
) -> Result<(), BadSignature> {
    let key = VerifyingKey::from_bytes(key.as_bytes()).map_err(|_| BadSignature)?;
    let signature = ed25519_dalek::Signature::from_bytes(signature.as_bytes());
    key.verify_strict(&domain.signing_input(body), &signature)
        .map_err(|_| BadSignature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_distinct_and_have_no_zero_byte() {
        let tags = [Domain::Manifest.tag(), Domain::Revocation.tag()];
        assert_ne!(tags[0], tags[1]);
        for tag in tags {
            assert!(!tag.as_bytes().contains(&0));
            assert!(tag.ends_with(&format!("/v{}", crate::PROTOCOL_VERSION)));
        }
    }

    #[test]
    fn signature_is_bound_to_key_domain_and_body() {
        let key = SecretKey::from_seed([7; 32]);
        let other = SecretKey::from_seed([8; 32]);
        let signature = key.sign(Domain::Manifest, b"body");

        assert_eq!(
            verify(&key.public(), Domain::Manifest, b"body", &signature),
            Ok(())
        );
        assert_eq!(
            verify(&other.public(), Domain::Manifest, b"body", &signature),
            Err(BadSignature)
        );
        assert_eq!(
            verify(&key.public(), Domain::Revocation, b"body", &signature),
            Err(BadSignature)
        );
        assert_eq!(
            verify(&key.public(), Domain::Manifest, b"bodz", &signature),
            Err(BadSignature)
        );
    }

    #[test]
    fn small_order_public_key_is_rejected() {
        // The identity point: a valid encoding, but of small order. With it
        // an all-zero-ish signature would verify under non-strict rules.
        let mut identity = [0u8; 32];
        identity[0] = 1;
        let mut signature = [0u8; 64];
        signature[0] = 1;
        assert_eq!(
            verify(
                &PublicKey::from_bytes(identity),
                Domain::Manifest,
                b"anything",
                &Signature::from_bytes(signature)
            ),
            Err(BadSignature)
        );
    }

    #[test]
    fn debug_does_not_leak_the_seed() {
        let seed = [0xab; 32];
        let debug = format!("{:?}", SecretKey::from_seed(seed));
        assert!(!debug.contains("abababab"));
    }
}
