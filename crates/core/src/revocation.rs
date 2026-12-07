//! Revocations: a signed statement by the artist that a release is
//! withdrawn.
//!
//! A revocation covers the whole release, every version, and is permanent
//! (ADR 0005). Revoked content must be dropped from playback and serving.
//! Like manifests, a [`SignedRevocation`] can only be obtained by signing or
//! by a fully verifying decode.

use std::collections::BTreeMap;

use crate::cbor::{CborError, Value};
use crate::domain::Domain;
use crate::keys::{self, SecretKey};
use crate::schema::{Fields, SchemaError};
use crate::types::{Blake3Hash, PublicKey, ReleaseId, ReleaseKey, Signature, Timestamp};
use crate::PROTOCOL_VERSION;

/// Largest accepted signed revocation, in bytes.
pub const MAX_REVOCATION_BYTES: usize = 256;

mod key {
    pub const FORMAT: u64 = 0;
    pub const ARTIST_PUBKEY: u64 = 1;
    pub const RELEASE_ID: u64 = 2;
    pub const REVOKED_AT: u64 = 3;
    pub const SIGNATURE: u64 = 4;
}

/// The unsigned body of a revocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revocation {
    /// The artist revoking the release.
    pub artist_pubkey: PublicKey,
    /// The release being revoked.
    pub release_id: ReleaseId,
    /// When the artist issued the revocation. Informational: a revocation
    /// takes effect as soon as a peer learns of it.
    pub revoked_at: Timestamp,
}

/// Why a revocation could not be signed or accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RevocationError {
    /// Larger than [`MAX_REVOCATION_BYTES`].
    #[error("revocation larger than {MAX_REVOCATION_BYTES} bytes")]
    TooLarge,
    /// Not canonical CBOR.
    #[error("encoding: {0}")]
    Cbor(#[from] CborError),
    /// Canonical CBOR, but not shaped like a revocation.
    #[error("schema: {0}")]
    Schema(#[from] SchemaError),
    /// A protocol version this implementation does not speak.
    #[error("unsupported protocol version {0}")]
    UnsupportedVersion(u64),
    /// The signature does not verify against `artist_pubkey`.
    #[error("signature does not verify against the artist key")]
    BadSignature,
    /// Signing with a key other than `artist_pubkey`.
    #[error("signing key does not match `artist_pubkey`")]
    KeyMismatch,
}

impl Revocation {
    /// The release this revocation withdraws.
    pub fn key(&self) -> ReleaseKey {
        ReleaseKey {
            artist_pubkey: self.artist_pubkey,
            release_id: self.release_id,
        }
    }

    /// Signs the revocation with the artist's key.
    pub fn sign(self, key: &SecretKey) -> Result<SignedRevocation, RevocationError> {
        if key.public() != self.artist_pubkey {
            return Err(RevocationError::KeyMismatch);
        }
        let mut fields = self.to_fields();
        let signature = key.sign(Domain::Revocation, &Value::Map(fields.clone()).encode());
        fields.insert(key::SIGNATURE, Value::Bytes(signature.as_bytes().to_vec()));
        let bytes = Value::Map(fields).encode();
        Ok(SignedRevocation {
            hash: Blake3Hash::of(&bytes),
            revocation: self,
            signature,
            bytes,
        })
    }

    fn to_fields(self) -> BTreeMap<u64, Value> {
        BTreeMap::from([
            (key::FORMAT, Value::Uint(PROTOCOL_VERSION)),
            (
                key::ARTIST_PUBKEY,
                Value::Bytes(self.artist_pubkey.as_bytes().to_vec()),
            ),
            (
                key::RELEASE_ID,
                Value::Bytes(self.release_id.as_bytes().to_vec()),
            ),
            (key::REVOKED_AT, Value::Uint(self.revoked_at.0)),
        ])
    }
}

/// A revocation together with a verified artist signature.
#[derive(Clone, Debug)]
pub struct SignedRevocation {
    revocation: Revocation,
    signature: Signature,
    bytes: Vec<u8>,
    hash: Blake3Hash,
}

impl SignedRevocation {
    /// Decodes and fully verifies a signed revocation.
    pub fn decode(bytes: &[u8]) -> Result<Self, RevocationError> {
        if bytes.len() > MAX_REVOCATION_BYTES {
            return Err(RevocationError::TooLarge);
        }
        let Value::Map(mut map) = Value::decode(bytes)? else {
            return Err(SchemaError::NotAMap.into());
        };
        let signature = match map.remove(&key::SIGNATURE) {
            Some(Value::Bytes(signature)) => Signature::from_bytes(
                signature
                    .try_into()
                    .map_err(|_| SchemaError::WrongType(key::SIGNATURE))?,
            ),
            Some(_) => return Err(SchemaError::WrongType(key::SIGNATURE).into()),
            None => return Err(SchemaError::MissingField(key::SIGNATURE).into()),
        };
        let body = Value::Map(map);
        let body_bytes = body.encode();
        let mut fields = Fields::new(body)?;
        let format = fields.uint(key::FORMAT)?;
        if format != PROTOCOL_VERSION {
            return Err(RevocationError::UnsupportedVersion(format));
        }
        let revocation = Revocation {
            artist_pubkey: PublicKey::from_bytes(fields.bytes(key::ARTIST_PUBKEY)?),
            release_id: ReleaseId::from_bytes(fields.bytes(key::RELEASE_ID)?),
            revoked_at: Timestamp(fields.uint(key::REVOKED_AT)?),
        };
        fields.finish()?;
        keys::verify(
            &revocation.artist_pubkey,
            Domain::Revocation,
            &body_bytes,
            &signature,
        )
        .map_err(|_| RevocationError::BadSignature)?;
        Ok(SignedRevocation {
            revocation,
            signature,
            hash: Blake3Hash::of(bytes),
            bytes: bytes.to_vec(),
        })
    }

    /// The revocation body.
    pub fn revocation(&self) -> &Revocation {
        &self.revocation
    }

    /// The artist's signature.
    pub fn signature(&self) -> &Signature {
        &self.signature
    }

    /// The canonical wire encoding, signature included.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// BLAKE3 hash of the wire encoding.
    pub fn hash(&self) -> Blake3Hash {
        self.hash
    }

    /// The release this revocation withdraws.
    pub fn key(&self) -> ReleaseKey {
        self.revocation.key()
    }
}

impl PartialEq for SignedRevocation {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for SignedRevocation {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::SignedManifest;
    use crate::testutil::{sample_manifest, secret};
    use proptest::prelude::*;

    fn sample(key: &SecretKey) -> Revocation {
        Revocation {
            artist_pubkey: key.public(),
            release_id: ReleaseId::from_bytes([3; 16]),
            revoked_at: Timestamp(1_800_000_000),
        }
    }

    #[test]
    fn sign_then_decode_round_trips() {
        let key = secret(1);
        let signed = sample(&key).sign(&key).unwrap();
        let decoded = SignedRevocation::decode(signed.as_bytes()).unwrap();
        assert_eq!(decoded, signed);
        assert_eq!(decoded.revocation(), &sample(&key));
        assert_eq!(decoded.hash(), signed.hash());
        assert!(signed.as_bytes().len() <= MAX_REVOCATION_BYTES);
    }

    #[test]
    fn every_single_byte_change_is_rejected() {
        let key = secret(1);
        let signed = sample(&key).sign(&key).unwrap();
        for position in 0..signed.as_bytes().len() {
            for xor in [0x01, 0x80, 0xff] {
                let mut tampered = signed.as_bytes().to_vec();
                tampered[position] ^= xor;
                assert!(SignedRevocation::decode(&tampered).is_err());
            }
        }
    }

    #[test]
    fn wrong_key_is_rejected() {
        let artist = secret(1);
        let attacker = secret(2);
        assert_eq!(
            sample(&artist).sign(&attacker),
            Err(RevocationError::KeyMismatch)
        );

        // Names the artist, signed by the attacker.
        let mut fields = sample(&artist).to_fields();
        let forged = attacker.sign(Domain::Revocation, &Value::Map(fields.clone()).encode());
        fields.insert(key::SIGNATURE, Value::Bytes(forged.as_bytes().to_vec()));
        assert_eq!(
            SignedRevocation::decode(&Value::Map(fields).encode()),
            Err(RevocationError::BadSignature)
        );
    }

    #[test]
    fn manifest_signature_replayed_as_revocation_is_rejected() {
        let key = secret(1);
        let revocation = sample(&key);
        let body = Value::Map(revocation.to_fields()).encode();

        // The artist key signs the exact revocation body, but in the
        // manifest domain.
        let cross_domain = key.sign(Domain::Manifest, &body);
        let mut fields = revocation.to_fields();
        fields.insert(
            key::SIGNATURE,
            Value::Bytes(cross_domain.as_bytes().to_vec()),
        );
        assert_eq!(
            SignedRevocation::decode(&Value::Map(fields).encode()),
            Err(RevocationError::BadSignature)
        );

        // A whole signed manifest is not a revocation.
        let manifest: SignedManifest = sample_manifest(&key, 1).sign(&key).unwrap();
        assert!(SignedRevocation::decode(manifest.as_bytes()).is_err());
    }

    #[test]
    fn unknown_field_is_rejected_even_when_signed() {
        let key = secret(1);
        let mut fields = sample(&key).to_fields();
        fields.insert(9, Value::Uint(0));
        let signature = key.sign(Domain::Revocation, &Value::Map(fields.clone()).encode());
        fields.insert(key::SIGNATURE, Value::Bytes(signature.as_bytes().to_vec()));
        assert_eq!(
            SignedRevocation::decode(&Value::Map(fields).encode()),
            Err(RevocationError::Schema(SchemaError::UnknownField(9)))
        );
    }

    proptest! {
        #[test]
        fn arbitrary_revocations_round_trip(
            seed in any::<[u8; 32]>(),
            release_id in any::<[u8; 16]>(),
            revoked_at in any::<u64>(),
        ) {
            let key = SecretKey::from_seed(seed);
            let revocation = Revocation {
                artist_pubkey: key.public(),
                release_id: ReleaseId::from_bytes(release_id),
                revoked_at: Timestamp(revoked_at),
            };
            let signed = revocation.sign(&key).unwrap();
            let decoded = SignedRevocation::decode(signed.as_bytes()).unwrap();
            prop_assert_eq!(decoded.revocation(), &revocation);
            prop_assert_eq!(decoded.as_bytes(), signed.as_bytes());
        }
    }
}
