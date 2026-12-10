//! Artist identity: the genesis document, the profile chain, which branch
//! of it a node keeps, and whose signature counts for an artist (ADR 0017).
//!
//! An artist is not a key. An artist is an [`ArtistId`]: the hash of a
//! **genesis document** signed once. Everything that changes afterwards,
//! above all the keys, is in a chain of signed **profiles** that starts at
//! the genesis document. An [`ArtistRecord`] holds the branch of that chain
//! a node believes, and answers the question every manifest and revocation
//! raises: does this signature count for this artist?
//!
//! As everywhere in core, a [`SignedGenesis`] or [`SignedProfile`] can only
//! be obtained by signing or by a decode that checks encoding, limits and
//! the signature. That proves the document is well-formed and signed by the
//! key it names as its signer. Whether that key *may* sign for the artist
//! is decided by the chain, in [`ArtistRecord::offer`].
//!
//! Wire formats and rules: `docs/spec/identity.md`.

use std::collections::BTreeMap;

use crate::cbor::{CborError, Value};
use crate::domain::{Domain, ARTIST_ID_TAG};
use crate::extensions::{Extensions, ExtensionsError};
use crate::keys::{self, SecretKey};
use crate::manifest::SignedManifest;
use crate::revocation::SignedRevocation;
use crate::schema::{take_signature, Fields, SchemaError};
use crate::types::{ArtistId, Blake3Hash, PublicKey, Signature, Timestamp};
use crate::PROTOCOL_VERSION;

/// Largest accepted signed genesis document, in bytes.
pub const MAX_GENESIS_BYTES: usize = 512;
/// Largest accepted signed profile, in bytes: 16 KiB.
pub const MAX_PROFILE_BYTES: usize = 48 * 1024;
/// Highest profile version. A chain is verified from the genesis document,
/// so its length has to be bounded; see `docs/spec/identity.md`.
pub const MAX_PROFILE_VERSION: u64 = 4096;
/// The most the signed profiles of one chain may add up to, in bytes:
/// 4 MiB. With [`MAX_PROFILE_VERSION`] it bounds what a node fetches and
/// keeps for one artist. A profile that would take its chain past this is
/// not valid.
pub const MAX_PROFILE_CHAIN_BYTES: usize = 4 << 20;
/// Largest chain message: a genesis document and a chain of the greatest
/// size, with the framing of [`ArtistRecord::to_message`].
pub const MAX_CHAIN_MESSAGE_BYTES: usize = MAX_PROFILE_CHAIN_BYTES + (32 << 10);
/// Most delegated keys in one profile.
pub const MAX_DELEGATES: usize = 16;
/// Most previous signing keys in one profile.
pub const MAX_PREVIOUS_KEYS: usize = 32;
/// Most origins in one profile.
pub const MAX_ORIGINS: usize = 8;
/// Longest origin address, in bytes.
pub const MAX_ORIGIN_BYTES: usize = 512;
/// Most links in one profile.
pub const MAX_LINKS: usize = 16;
/// Longest text the artist writes about themselves, in bytes.
pub const MAX_ABOUT_BYTES: usize = 4096;
/// Largest photo of the artist, in bytes: as for artwork.
pub const MAX_PHOTO_BYTES: u64 = 16 << 20;
/// Most gigs in one profile.
pub const MAX_GIGS: usize = 24;
/// Longest name of a gig's venue, in bytes.
pub const MAX_VENUE_BYTES: usize = 96;
/// Longest name of a gig's city, in bytes.
pub const MAX_CITY_BYTES: usize = 64;
/// Longest link label, in bytes.
pub const MAX_LINK_LABEL_BYTES: usize = 64;
/// Longest address of a link or of a gig's tickets, in bytes.
pub const MAX_LINK_URL_BYTES: usize = 512;
/// The furthest a `publish` delegation may reach beyond the date of the
/// profile that grants it, in seconds: one year (366 days).
pub const MAX_PUBLISH_DELEGATION_SECS: u64 = 366 * 24 * 60 * 60;
/// Longest artist name, in bytes.
pub const MAX_NAME_BYTES: usize = 256;
/// Most entries in an endorsement list.
pub const MAX_ENDORSEMENTS: usize = 16_384;
/// Largest endorsement list, in bytes: 512 KiB.
pub const MAX_ENDORSEMENT_LIST_BYTES: u64 = (MAX_ENDORSEMENTS * Blake3Hash::LEN) as u64;

mod key {
    pub const FORMAT: u64 = 0;

    pub const GENESIS_SIGNING_KEY: u64 = 1;
    pub const GENESIS_RECOVERY_KEY: u64 = 2;
    pub const GENESIS_CREATED_AT: u64 = 3;
    pub const GENESIS_NONCE: u64 = 4;
    pub const GENESIS_SIGNATURE: u64 = 5;
    pub const GENESIS_RECOVERY_SIGNATURE: u64 = 6;

    pub const ARTIST_ID: u64 = 1;
    pub const VERSION: u64 = 2;
    pub const PREVIOUS: u64 = 3;
    pub const ISSUED_AT: u64 = 4;
    pub const SIGNING_KEY: u64 = 5;
    pub const RECOVERY_KEY: u64 = 6;
    pub const DELEGATED: u64 = 7;
    pub const PREVIOUS_KEYS: u64 = 8;
    pub const ENDORSED: u64 = 9;
    pub const ORIGINS: u64 = 10;
    pub const LINKS: u64 = 11;
    pub const NAME: u64 = 12;
    pub const EXTENSIONS: u64 = 13;
    pub const SIGNER: u64 = 14;
    pub const SIGNATURE: u64 = 15;

    pub const DELEGATE_KEY: u64 = 0;
    pub const DELEGATE_SCOPE: u64 = 1;
    pub const DELEGATE_EXPIRES_AT: u64 = 2;

    pub const PREVIOUS_KEY: u64 = 0;
    pub const PREVIOUS_STATE: u64 = 1;

    pub const ENDORSED_HASH: u64 = 0;
    pub const ENDORSED_SIZE: u64 = 1;

    pub const LINK_LABEL: u64 = 0;
    pub const LINK_URL: u64 = 1;
    pub const LINK_KIND: u64 = 2;

    pub const ABOUT: u64 = 16;
    pub const PHOTO: u64 = 17;
    pub const GIGS: u64 = 18;

    pub const PHOTO_HASH: u64 = 0;
    pub const PHOTO_SIZE: u64 = 1;

    pub const GIG_DATE: u64 = 0;
    pub const GIG_VENUE: u64 = 1;
    pub const GIG_CITY: u64 = 2;
    pub const GIG_URL: u64 = 3;
}

/// Why a genesis document or a profile could not be signed or accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IdentityError {
    /// Larger than the limit for its kind.
    #[error("document larger than its limit")]
    TooLarge,
    /// Not canonical CBOR.
    #[error("encoding: {0}")]
    Cbor(#[from] CborError),
    /// Canonical CBOR, but not shaped like the document.
    #[error("schema: {0}")]
    Schema(#[from] SchemaError),
    /// A protocol version this implementation does not speak.
    #[error("unsupported protocol version {0}")]
    UnsupportedVersion(u64),
    /// The fields are not well-formed.
    #[error("invalid: {0}")]
    Invalid(#[from] ProfileError),
    /// The extension map is not acceptable.
    #[error("extensions: {0}")]
    Extensions(#[from] ExtensionsError),
    /// A signature does not verify against the key the document names.
    #[error("signature does not verify")]
    BadSignature,
    /// Signing a genesis document with keys other than the two it names.
    #[error("the keys are not the ones the genesis document names")]
    KeyMismatch,
}

/// Fields of a genesis document or profile that are not well-formed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    /// The signing key and the recovery key are the same key. Then nobody
    /// could tell a recovery from a routine change.
    #[error("the signing key and the recovery key must differ")]
    SameKeys,
    /// A version of zero (that is the genesis document) or above
    /// [`MAX_PROFILE_VERSION`].
    #[error("version must be between 1 and {MAX_PROFILE_VERSION}")]
    BadVersion,
    /// The name is empty, longer than [`MAX_NAME_BYTES`], or has control
    /// characters.
    #[error("the name must be 1 to {MAX_NAME_BYTES} bytes without control characters")]
    BadName,
    /// Too many delegates; delegates not sorted by key and scope, or one
    /// listed twice; or a delegate that is the signing or recovery key.
    #[error("delegates are too many, unsorted, repeated or name the artist's own keys")]
    BadDelegates,
    /// A `publish` delegation that reaches more than
    /// [`MAX_PUBLISH_DELEGATION_SECS`] beyond the profile's own date.
    #[error("a publish delegation reaches more than a year ahead")]
    DelegationTooLong,
    /// Too many previous keys; not sorted, or one listed twice; or one that
    /// is the signing or recovery key.
    #[error("previous keys are too many, unsorted, repeated or still in use")]
    BadPreviousKeys,
    /// There are previous keys and no endorsement list is named; or the
    /// size named is not a whole number of hashes, or is above the limit.
    #[error("the endorsement list is missing or its size is not acceptable")]
    BadEndorsed,
    /// Too many origins, one that is empty, too long or has control
    /// characters, or one listed twice.
    #[error("origins are too many, repeated or not well-formed")]
    BadOrigins,
    /// Too many links, or a label or address that is empty, too long or
    /// has control characters.
    #[error("links are too many or not well-formed")]
    BadLinks,
    /// The text about the artist is too long or has control characters
    /// other than line breaks.
    #[error("the text about the artist is too long or not well-formed")]
    BadAbout,
    /// A photo that is empty or larger than [`MAX_PHOTO_BYTES`].
    #[error("the photo's size must be between 1 and {MAX_PHOTO_BYTES} bytes")]
    BadPhoto,
    /// Too many gigs, or one whose date is not a day of the calendar, or
    /// whose venue, city or address is too long or not well-formed.
    #[error("gigs are too many or not well-formed")]
    BadGigs,
}

/// Text of several lines: within `max` bytes, and no control characters
/// but the line feed. May be empty.
pub(crate) fn is_prose(text: &str, max: usize) -> bool {
    text.len() <= max && !text.chars().any(|c| c.is_control() && c != '\n')
}

/// Whether `text` is a day of the calendar written `YYYY-MM-DD`. Which
/// months have 31 days is not checked: a reader shows what is written.
fn is_date(text: &str) -> bool {
    let b = text.as_bytes();
    let digits = |range: std::ops::Range<usize>| b[range].iter().all(u8::is_ascii_digit);
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !digits(0..4)
        || !digits(5..7)
        || !digits(8..10)
    {
        return false;
    }
    let number = |range: std::ops::Range<usize>| text[range].parse::<u32>().unwrap_or(0);
    (1..=12).contains(&number(5..7)) && (1..=31).contains(&number(8..10))
}

fn public_key(fields: &mut Fields, key: u64) -> Result<PublicKey, SchemaError> {
    Ok(PublicKey::from_bytes(fields.bytes(key)?))
}

fn bytes(b: &[u8]) -> Value {
    Value::Bytes(b.to_vec())
}

fn is_line(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}

// ---------------------------------------------------------------------
// Genesis
// ---------------------------------------------------------------------

/// The unsigned body of an artist genesis document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Genesis {
    /// The first key that signs manifests, revocations and profiles.
    pub signing_key: PublicKey,
    /// The key that has the last word on the identity. Kept offline.
    pub recovery_key: PublicKey,
    /// When the identity was created. Informational.
    pub created_at: Timestamp,
    /// Random bytes, so that the same keys at the same second still give a
    /// different identity. Supplied by the caller: core has no randomness.
    pub nonce: [u8; 16],
}

impl Genesis {
    fn to_fields(self) -> BTreeMap<u64, Value> {
        BTreeMap::from([
            (key::FORMAT, Value::Uint(PROTOCOL_VERSION)),
            (key::GENESIS_SIGNING_KEY, bytes(self.signing_key.as_bytes())),
            (
                key::GENESIS_RECOVERY_KEY,
                bytes(self.recovery_key.as_bytes()),
            ),
            (key::GENESIS_CREATED_AT, Value::Uint(self.created_at.0)),
            (key::GENESIS_NONCE, bytes(&self.nonce)),
        ])
    }

    /// Signs the genesis document with both keys it names. The recovery
    /// key signs too, once, so that an identity cannot be created with a
    /// recovery key nobody holds.
    pub fn sign(
        self,
        signing: &SecretKey,
        recovery: &SecretKey,
    ) -> Result<SignedGenesis, IdentityError> {
        if self.signing_key == self.recovery_key {
            return Err(ProfileError::SameKeys.into());
        }
        if signing.public() != self.signing_key || recovery.public() != self.recovery_key {
            return Err(IdentityError::KeyMismatch);
        }
        let mut fields = self.to_fields();
        let body = Value::Map(fields.clone()).encode();
        fields.insert(
            key::GENESIS_SIGNATURE,
            bytes(signing.sign(Domain::Genesis, &body).as_bytes()),
        );
        fields.insert(
            key::GENESIS_RECOVERY_SIGNATURE,
            bytes(recovery.sign(Domain::Genesis, &body).as_bytes()),
        );
        Ok(SignedGenesis::from_parts(self, Value::Map(fields).encode()))
    }
}

/// A genesis document with both signatures verified.
#[derive(Clone, Debug)]
pub struct SignedGenesis {
    genesis: Genesis,
    bytes: Vec<u8>,
    hash: Blake3Hash,
    artist_id: ArtistId,
}

impl SignedGenesis {
    fn from_parts(genesis: Genesis, bytes: Vec<u8>) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(ARTIST_ID_TAG.as_bytes());
        hasher.update(&bytes);
        SignedGenesis {
            genesis,
            hash: Blake3Hash::of(&bytes),
            artist_id: ArtistId::from_bytes(*hasher.finalize().as_bytes()),
            bytes,
        }
    }

    /// Decodes and fully verifies a signed genesis document.
    pub fn decode(bytes: &[u8]) -> Result<Self, IdentityError> {
        if bytes.len() > MAX_GENESIS_BYTES {
            return Err(IdentityError::TooLarge);
        }
        let Value::Map(mut map) = Value::decode(bytes)? else {
            return Err(SchemaError::NotAMap.into());
        };
        let signature = take_signature(&mut map, key::GENESIS_SIGNATURE)?;
        let recovery_signature = take_signature(&mut map, key::GENESIS_RECOVERY_SIGNATURE)?;
        let body = Value::Map(map);
        let body_bytes = body.encode();
        let mut fields = Fields::new(body)?;
        let format = fields.uint(key::FORMAT)?;
        if format != PROTOCOL_VERSION {
            return Err(IdentityError::UnsupportedVersion(format));
        }
        let genesis = Genesis {
            signing_key: public_key(&mut fields, key::GENESIS_SIGNING_KEY)?,
            recovery_key: public_key(&mut fields, key::GENESIS_RECOVERY_KEY)?,
            created_at: Timestamp(fields.uint(key::GENESIS_CREATED_AT)?),
            nonce: fields.bytes(key::GENESIS_NONCE)?,
        };
        fields.finish()?;
        if genesis.signing_key == genesis.recovery_key {
            return Err(ProfileError::SameKeys.into());
        }
        for (key, signature) in [
            (&genesis.signing_key, &signature),
            (&genesis.recovery_key, &recovery_signature),
        ] {
            keys::verify(key, Domain::Genesis, &body_bytes, signature)
                .map_err(|_| IdentityError::BadSignature)?;
        }
        Ok(Self::from_parts(genesis, bytes.to_vec()))
    }

    /// The body.
    pub fn genesis(&self) -> &Genesis {
        &self.genesis
    }

    /// The canonical wire encoding, signatures included.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// BLAKE3 hash of the wire encoding: what the first profile names as
    /// its predecessor.
    pub fn hash(&self) -> Blake3Hash {
        self.hash
    }

    /// The artist this document creates:
    /// `BLAKE3("supersonic/artist/v0" || wire encoding)`.
    pub fn artist_id(&self) -> ArtistId {
        self.artist_id
    }
}

impl PartialEq for SignedGenesis {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for SignedGenesis {}

// ---------------------------------------------------------------------
// Profile
// ---------------------------------------------------------------------

/// What a delegated key may sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DelegateScope {
    /// Manifests: a label or distributor publishing for the artist. Not
    /// revocations, not profiles.
    Publish,
    /// Freshness statements only (ADR 0014).
    Status,
}

impl DelegateScope {
    fn code(self) -> u64 {
        match self {
            DelegateScope::Publish => 0,
            DelegateScope::Status => 1,
        }
    }

    fn from_code(code: u64) -> Option<Self> {
        match code {
            0 => Some(DelegateScope::Publish),
            1 => Some(DelegateScope::Status),
            _ => None,
        }
    }
}

/// A key the artist lets sign some things, until a date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delegate {
    /// The delegated key.
    pub key: PublicKey,
    /// What it may sign.
    pub scope: DelegateScope,
    /// From this moment on it may not.
    pub expires_at: Timestamp,
}

/// What the artist says about an earlier signing key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// Replaced in the ordinary way.
    Retired,
    /// Lost or stolen.
    Compromised,
}

impl KeyState {
    fn code(self) -> u64 {
        match self {
            KeyState::Retired => 0,
            KeyState::Compromised => 1,
        }
    }

    fn from_code(code: u64) -> Option<Self> {
        match code {
            0 => Some(KeyState::Retired),
            1 => Some(KeyState::Compromised),
            _ => None,
        }
    }
}

/// An earlier signing key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviousKey {
    /// The key.
    pub key: PublicKey,
    /// Retired or compromised.
    pub state: KeyState,
}

/// Names an endorsement list: a blob, by hash and size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endorsed {
    /// BLAKE3 hash of the list.
    pub hash: Blake3Hash,
    /// Its size in bytes: 32 per entry.
    pub size: u64,
}

/// What a link of the artist's is for. A client may show the kinds
/// apart ("support the artist", "find them elsewhere").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LinkKind {
    /// Somewhere to support the artist: a shop, donations, tickets.
    #[default]
    Support,
    /// Where else the artist is: a website, a newsletter, an account.
    Social,
    /// Anything else.
    Other,
}

impl LinkKind {
    /// On the wire. Support is written by leaving the field out.
    fn code(self) -> Option<u64> {
        match self {
            LinkKind::Support => None,
            LinkKind::Social => Some(1),
            LinkKind::Other => Some(2),
        }
    }
}

/// A link the artist shows: a shop, donations, a website, an account
/// somewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileLink {
    /// What the link is called.
    pub label: String,
    /// Where it leads. The artist's own text: a client decides which
    /// addresses it is willing to open (`https` only, in ours).
    pub url: String,
    /// What it is for.
    pub kind: LinkKind,
}

/// A photo of the artist: a blob, named as artwork is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Photo {
    /// BLAKE3 root hash of the image.
    pub hash: Blake3Hash,
    /// Its size in bytes.
    pub size: u64,
}

/// Somewhere the artist plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gig {
    /// The day, `YYYY-MM-DD`, as it is where the gig is.
    pub date: String,
    /// Where: the venue, or the name of the event.
    pub venue: String,
    /// The city or place. May be empty.
    pub city: String,
    /// Where tickets or more are found. May be empty. The artist's own
    /// text, as a link's address is.
    pub url: String,
}

/// The unsigned body of an artist profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// The artist.
    pub artist_id: ArtistId,
    /// One more than the predecessor's. The genesis document is version 0.
    pub version: u64,
    /// Hash of the predecessor: a signed profile, or the signed genesis
    /// document.
    pub previous: Blake3Hash,
    /// When this profile was made, by its signer's clock. Delegations are
    /// measured from it.
    pub issued_at: Timestamp,
    /// The key that signs manifests, revocations and profiles from now on.
    pub signing_key: PublicKey,
    /// The key that has the last word. Only it can replace itself.
    pub recovery_key: PublicKey,
    /// Delegated keys, sorted by key and then scope.
    pub delegated: Vec<Delegate>,
    /// Earlier signing keys, sorted by key.
    pub previous_keys: Vec<PreviousKey>,
    /// The endorsement list: which manifests and revocations signed by keys
    /// no longer in use the artist stands by.
    pub endorsed: Option<Endorsed>,
    /// The artist's origins and mirrors, in the order to try them.
    pub origins: Vec<String>,
    /// The artist's links, in display order.
    pub links: Vec<ProfileLink>,
    /// What the artist says about themselves. Empty if nothing.
    pub about: String,
    /// A photo of the artist.
    pub photo: Option<Photo>,
    /// Where the artist plays, in display order.
    pub gigs: Vec<Gig>,
    /// What the artist is called: 1 to [`MAX_NAME_BYTES`] bytes, no
    /// control characters. Every profile has one; the artist may change
    /// it. A name is a label, not an identity: two artists may have the
    /// same one, and only the artist id tells them apart.
    pub name: String,
    /// Extensions, under the rules of ADR 0018.
    pub extensions: Extensions,
}

impl Profile {
    /// Checks that the fields are well-formed. Whether the profile may
    /// follow its predecessor is a question for [`ArtistRecord::offer`].
    pub fn validate(&self) -> Result<(), IdentityError> {
        if self.version == 0 || self.version > MAX_PROFILE_VERSION {
            return Err(ProfileError::BadVersion.into());
        }
        if self.signing_key == self.recovery_key {
            return Err(ProfileError::SameKeys.into());
        }
        if !is_line(&self.name, MAX_NAME_BYTES) {
            return Err(ProfileError::BadName.into());
        }
        let own = |key: &PublicKey| *key == self.signing_key || *key == self.recovery_key;

        if self.delegated.len() > MAX_DELEGATES
            || self.delegated.iter().any(|d| own(&d.key))
            || self
                .delegated
                .windows(2)
                .any(|pair| (pair[0].key, pair[0].scope) >= (pair[1].key, pair[1].scope))
        {
            return Err(ProfileError::BadDelegates.into());
        }
        if self.delegated.iter().any(|d| {
            d.scope == DelegateScope::Publish
                && d.expires_at.0 > self.issued_at.0.saturating_add(MAX_PUBLISH_DELEGATION_SECS)
        }) {
            return Err(ProfileError::DelegationTooLong.into());
        }

        if self.previous_keys.len() > MAX_PREVIOUS_KEYS
            || self.previous_keys.iter().any(|p| own(&p.key))
            || self
                .previous_keys
                .windows(2)
                .any(|pair| pair[0].key >= pair[1].key)
        {
            return Err(ProfileError::BadPreviousKeys.into());
        }
        match &self.endorsed {
            None if !self.previous_keys.is_empty() => {
                return Err(ProfileError::BadEndorsed.into());
            }
            Some(endorsed)
                if endorsed.size > MAX_ENDORSEMENT_LIST_BYTES
                    || !endorsed.size.is_multiple_of(Blake3Hash::LEN as u64) =>
            {
                return Err(ProfileError::BadEndorsed.into());
            }
            _ => {}
        }

        if self.origins.len() > MAX_ORIGINS
            || !self.origins.iter().all(|o| is_line(o, MAX_ORIGIN_BYTES))
            || self
                .origins
                .iter()
                .enumerate()
                .any(|(n, origin)| self.origins[..n].contains(origin))
        {
            return Err(ProfileError::BadOrigins.into());
        }
        if self.links.len() > MAX_LINKS
            || !self.links.iter().all(|link| {
                is_line(&link.label, MAX_LINK_LABEL_BYTES) && is_line(&link.url, MAX_LINK_URL_BYTES)
            })
        {
            return Err(ProfileError::BadLinks.into());
        }
        if !is_prose(&self.about, MAX_ABOUT_BYTES) {
            return Err(ProfileError::BadAbout.into());
        }
        if self
            .photo
            .is_some_and(|photo| photo.size == 0 || photo.size > MAX_PHOTO_BYTES)
        {
            return Err(ProfileError::BadPhoto.into());
        }
        let line_or_empty = |text: &str, max: usize| text.is_empty() || is_line(text, max);
        if self.gigs.len() > MAX_GIGS
            || !self.gigs.iter().all(|gig| {
                is_date(&gig.date)
                    && is_line(&gig.venue, MAX_VENUE_BYTES)
                    && line_or_empty(&gig.city, MAX_CITY_BYTES)
                    && line_or_empty(&gig.url, MAX_LINK_URL_BYTES)
            })
        {
            return Err(ProfileError::BadGigs.into());
        }
        self.extensions.validate()?;
        Ok(())
    }

    /// Signs the profile. Any key can sign; whether the signature counts
    /// is decided against the predecessor, by [`ArtistRecord::offer`].
    pub fn sign(self, key: &SecretKey) -> Result<SignedProfile, IdentityError> {
        self.validate()?;
        let signer = key.public();
        let mut fields = self.to_fields();
        fields.insert(key::SIGNER, bytes(signer.as_bytes()));
        let signature = key.sign(Domain::Profile, &Value::Map(fields.clone()).encode());
        fields.insert(key::SIGNATURE, bytes(signature.as_bytes()));
        let bytes = Value::Map(fields).encode();
        if bytes.len() > MAX_PROFILE_BYTES {
            return Err(IdentityError::TooLarge);
        }
        Ok(SignedProfile {
            hash: Blake3Hash::of(&bytes),
            profile: self,
            signer,
            signature,
            bytes,
        })
    }

    fn to_fields(&self) -> BTreeMap<u64, Value> {
        let delegated = self
            .delegated
            .iter()
            .map(|delegate| {
                Value::Map(BTreeMap::from([
                    (key::DELEGATE_KEY, bytes(delegate.key.as_bytes())),
                    (key::DELEGATE_SCOPE, Value::Uint(delegate.scope.code())),
                    (key::DELEGATE_EXPIRES_AT, Value::Uint(delegate.expires_at.0)),
                ]))
            })
            .collect();
        let previous_keys = self
            .previous_keys
            .iter()
            .map(|previous| {
                Value::Map(BTreeMap::from([
                    (key::PREVIOUS_KEY, bytes(previous.key.as_bytes())),
                    (key::PREVIOUS_STATE, Value::Uint(previous.state.code())),
                ]))
            })
            .collect();
        let links = self
            .links
            .iter()
            .map(|link| {
                let mut map = BTreeMap::from([
                    (key::LINK_LABEL, Value::Text(link.label.clone())),
                    (key::LINK_URL, Value::Text(link.url.clone())),
                ]);
                if let Some(code) = link.kind.code() {
                    map.insert(key::LINK_KIND, Value::Uint(code));
                }
                Value::Map(map)
            })
            .collect();
        let mut fields = BTreeMap::from([
            (key::FORMAT, Value::Uint(PROTOCOL_VERSION)),
            (key::ARTIST_ID, bytes(self.artist_id.as_bytes())),
            (key::VERSION, Value::Uint(self.version)),
            (key::PREVIOUS, bytes(self.previous.as_bytes())),
            (key::ISSUED_AT, Value::Uint(self.issued_at.0)),
            (key::SIGNING_KEY, bytes(self.signing_key.as_bytes())),
            (key::RECOVERY_KEY, bytes(self.recovery_key.as_bytes())),
            (key::DELEGATED, Value::Array(delegated)),
            (key::PREVIOUS_KEYS, Value::Array(previous_keys)),
            (
                key::ORIGINS,
                Value::Array(self.origins.iter().cloned().map(Value::Text).collect()),
            ),
            (key::LINKS, Value::Array(links)),
            (key::NAME, Value::Text(self.name.clone())),
        ]);
        if let Some(endorsed) = &self.endorsed {
            fields.insert(
                key::ENDORSED,
                Value::Map(BTreeMap::from([
                    (key::ENDORSED_HASH, bytes(endorsed.hash.as_bytes())),
                    (key::ENDORSED_SIZE, Value::Uint(endorsed.size)),
                ])),
            );
        }
        // What the artist has not filled in is not there at all: there
        // is one way to write each profile.
        if !self.about.is_empty() {
            fields.insert(key::ABOUT, Value::Text(self.about.clone()));
        }
        if let Some(photo) = &self.photo {
            fields.insert(
                key::PHOTO,
                Value::Map(BTreeMap::from([
                    (key::PHOTO_HASH, bytes(photo.hash.as_bytes())),
                    (key::PHOTO_SIZE, Value::Uint(photo.size)),
                ])),
            );
        }
        if !self.gigs.is_empty() {
            let gigs = self
                .gigs
                .iter()
                .map(|gig| {
                    let mut map = BTreeMap::from([
                        (key::GIG_DATE, Value::Text(gig.date.clone())),
                        (key::GIG_VENUE, Value::Text(gig.venue.clone())),
                    ]);
                    if !gig.city.is_empty() {
                        map.insert(key::GIG_CITY, Value::Text(gig.city.clone()));
                    }
                    if !gig.url.is_empty() {
                        map.insert(key::GIG_URL, Value::Text(gig.url.clone()));
                    }
                    Value::Map(map)
                })
                .collect();
            fields.insert(key::GIGS, Value::Array(gigs));
        }
        if let Some(extensions) = self.extensions.to_value() {
            fields.insert(key::EXTENSIONS, extensions);
        }
        fields
    }

    /// Reads the body from a decoded map that no longer holds the signer
    /// and the signature.
    fn from_fields(mut fields: Fields) -> Result<Self, IdentityError> {
        let format = fields.uint(key::FORMAT)?;
        if format != PROTOCOL_VERSION {
            return Err(IdentityError::UnsupportedVersion(format));
        }
        let profile = Profile {
            artist_id: ArtistId::from_bytes(fields.bytes(key::ARTIST_ID)?),
            version: fields.uint(key::VERSION)?,
            previous: Blake3Hash::from_bytes(fields.bytes(key::PREVIOUS)?),
            issued_at: Timestamp(fields.uint(key::ISSUED_AT)?),
            signing_key: public_key(&mut fields, key::SIGNING_KEY)?,
            recovery_key: public_key(&mut fields, key::RECOVERY_KEY)?,
            delegated: fields
                .array(key::DELEGATED)?
                .into_iter()
                .map(delegate_from_value)
                .collect::<Result<_, _>>()?,
            previous_keys: fields
                .array(key::PREVIOUS_KEYS)?
                .into_iter()
                .map(previous_key_from_value)
                .collect::<Result<_, _>>()?,
            endorsed: fields
                .optional(key::ENDORSED)
                .map(endorsed_from_value)
                .transpose()?,
            origins: fields
                .array(key::ORIGINS)?
                .into_iter()
                .map(|value| match value {
                    Value::Text(text) => Ok(text),
                    _ => Err(SchemaError::WrongType(key::ORIGINS)),
                })
                .collect::<Result<_, _>>()?,
            links: fields
                .array(key::LINKS)?
                .into_iter()
                .map(link_from_value)
                .collect::<Result<_, _>>()?,
            about: optional_text(&mut fields, key::ABOUT)?,
            photo: fields
                .optional(key::PHOTO)
                .map(photo_from_value)
                .transpose()?,
            gigs: match fields.optional(key::GIGS) {
                None => Vec::new(),
                // Written only when there are some.
                Some(Value::Array(gigs)) if !gigs.is_empty() => gigs
                    .into_iter()
                    .map(gig_from_value)
                    .collect::<Result<_, _>>()?,
                Some(Value::Array(_)) => return Err(SchemaError::OutOfRange(key::GIGS).into()),
                Some(_) => return Err(SchemaError::WrongType(key::GIGS).into()),
            },
            name: fields.text(key::NAME)?,
            extensions: Extensions::from_value(fields.optional(key::EXTENSIONS))?,
        };
        fields.finish()?;
        Ok(profile)
    }
}

fn delegate_from_value(value: Value) -> Result<Delegate, SchemaError> {
    let mut fields = Fields::new(value)?;
    let delegate = Delegate {
        key: public_key(&mut fields, key::DELEGATE_KEY)?,
        scope: DelegateScope::from_code(fields.uint(key::DELEGATE_SCOPE)?)
            .ok_or(SchemaError::OutOfRange(key::DELEGATE_SCOPE))?,
        expires_at: Timestamp(fields.uint(key::DELEGATE_EXPIRES_AT)?),
    };
    fields.finish()?;
    Ok(delegate)
}

fn previous_key_from_value(value: Value) -> Result<PreviousKey, SchemaError> {
    let mut fields = Fields::new(value)?;
    let previous = PreviousKey {
        key: public_key(&mut fields, key::PREVIOUS_KEY)?,
        state: KeyState::from_code(fields.uint(key::PREVIOUS_STATE)?)
            .ok_or(SchemaError::OutOfRange(key::PREVIOUS_STATE))?,
    };
    fields.finish()?;
    Ok(previous)
}

fn endorsed_from_value(value: Value) -> Result<Endorsed, SchemaError> {
    let mut fields = Fields::new(value)?;
    let endorsed = Endorsed {
        hash: Blake3Hash::from_bytes(fields.bytes(key::ENDORSED_HASH)?),
        size: fields.uint(key::ENDORSED_SIZE)?,
    };
    fields.finish()?;
    Ok(endorsed)
}

/// A text that is left out when empty: present and empty is not a way
/// to write it.
fn optional_text(fields: &mut Fields, key: u64) -> Result<String, SchemaError> {
    match fields.optional(key) {
        None => Ok(String::new()),
        Some(Value::Text(text)) if !text.is_empty() => Ok(text),
        Some(Value::Text(_)) => Err(SchemaError::OutOfRange(key)),
        Some(_) => Err(SchemaError::WrongType(key)),
    }
}

fn link_from_value(value: Value) -> Result<ProfileLink, SchemaError> {
    let mut fields = Fields::new(value)?;
    let link = ProfileLink {
        label: fields.text(key::LINK_LABEL)?,
        url: fields.text(key::LINK_URL)?,
        kind: match fields.optional(key::LINK_KIND) {
            None => LinkKind::Support,
            Some(Value::Uint(1)) => LinkKind::Social,
            Some(Value::Uint(2)) => LinkKind::Other,
            Some(Value::Uint(_)) => return Err(SchemaError::OutOfRange(key::LINK_KIND)),
            Some(_) => return Err(SchemaError::WrongType(key::LINK_KIND)),
        },
    };
    fields.finish()?;
    Ok(link)
}

fn photo_from_value(value: Value) -> Result<Photo, SchemaError> {
    let mut fields = Fields::new(value)?;
    let photo = Photo {
        hash: Blake3Hash::from_bytes(fields.bytes(key::PHOTO_HASH)?),
        size: fields.uint(key::PHOTO_SIZE)?,
    };
    fields.finish()?;
    Ok(photo)
}

fn gig_from_value(value: Value) -> Result<Gig, SchemaError> {
    let mut fields = Fields::new(value)?;
    let gig = Gig {
        date: fields.text(key::GIG_DATE)?,
        venue: fields.text(key::GIG_VENUE)?,
        city: optional_text(&mut fields, key::GIG_CITY)?,
        url: optional_text(&mut fields, key::GIG_URL)?,
    };
    fields.finish()?;
    Ok(gig)
}

/// A profile that is well-formed and signed by the key it names as its
/// signer. Whether that signer may sign for the artist is not settled by
/// holding one: see [`ArtistRecord::offer`].
#[derive(Clone, Debug)]
pub struct SignedProfile {
    profile: Profile,
    signer: PublicKey,
    signature: Signature,
    bytes: Vec<u8>,
    hash: Blake3Hash,
}

impl SignedProfile {
    /// Decodes a signed profile, checking encoding, limits and that the
    /// signature is the named signer's.
    pub fn decode(bytes: &[u8]) -> Result<Self, IdentityError> {
        if bytes.len() > MAX_PROFILE_BYTES {
            return Err(IdentityError::TooLarge);
        }
        let Value::Map(mut map) = Value::decode(bytes)? else {
            return Err(SchemaError::NotAMap.into());
        };
        let signature = take_signature(&mut map, key::SIGNATURE)?;
        // The signer is part of what is signed.
        let body_bytes = Value::Map(map.clone()).encode();
        let mut fields = Fields::new(Value::Map(map))?;
        let signer = public_key(&mut fields, key::SIGNER)?;
        let profile = Profile::from_fields(fields)?;
        profile.validate()?;
        keys::verify(&signer, Domain::Profile, &body_bytes, &signature)
            .map_err(|_| IdentityError::BadSignature)?;
        Ok(SignedProfile {
            profile,
            signer,
            signature,
            hash: Blake3Hash::of(bytes),
            bytes: bytes.to_vec(),
        })
    }

    /// The body.
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// The key that signed.
    pub fn signer(&self) -> PublicKey {
        self.signer
    }

    /// The signature.
    pub fn signature(&self) -> &Signature {
        &self.signature
    }

    /// The canonical wire encoding, signature included.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// BLAKE3 hash of the wire encoding: what the next profile names as
    /// its predecessor.
    pub fn hash(&self) -> Blake3Hash {
        self.hash
    }
}

impl PartialEq for SignedProfile {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for SignedProfile {}

// ---------------------------------------------------------------------
// Endorsement list
// ---------------------------------------------------------------------

/// An endorsement list that is not acceptable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EndorsementError {
    /// Not a whole number of hashes, or more than [`MAX_ENDORSEMENTS`].
    #[error("the list is not a whole number of hashes or is too long")]
    BadSize,
    /// Hashes not strictly ascending.
    #[error("the hashes are not strictly ascending")]
    Unsorted,
    /// Not the list the artist's current profile names.
    #[error("not the list the profile names")]
    NotTheListNamed,
}

/// The hashes of the manifests and revocations, signed by keys no longer in
/// use, that an artist stands by.
///
/// On the wire: the 32-byte hashes one after another, strictly ascending.
/// A plain blob, named in the profile by its BLAKE3 hash and size, and
/// fetched like any other blob.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndorsementList {
    bytes: Vec<u8>,
    hash: Blake3Hash,
}

impl EndorsementList {
    /// Builds the list for these hashes, in any order, repeats ignored.
    pub fn build(hashes: impl IntoIterator<Item = Blake3Hash>) -> Result<Self, EndorsementError> {
        let mut hashes: Vec<Blake3Hash> = hashes.into_iter().collect();
        hashes.sort_unstable();
        hashes.dedup();
        if hashes.len() > MAX_ENDORSEMENTS {
            return Err(EndorsementError::BadSize);
        }
        let bytes: Vec<u8> = hashes.iter().flat_map(|hash| *hash.as_bytes()).collect();
        Ok(Self {
            hash: Blake3Hash::of(&bytes),
            bytes,
        })
    }

    /// Reads a list, accepting only the one canonical form.
    pub fn decode(bytes: &[u8]) -> Result<Self, EndorsementError> {
        let (entries, rest) = bytes.as_chunks::<{ Blake3Hash::LEN }>();
        if !rest.is_empty() || entries.len() > MAX_ENDORSEMENTS {
            return Err(EndorsementError::BadSize);
        }
        if entries.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(EndorsementError::Unsorted);
        }
        Ok(Self {
            hash: Blake3Hash::of(bytes),
            bytes: bytes.to_vec(),
        })
    }

    /// The wire form.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// How a profile names this list.
    pub fn named(&self) -> Endorsed {
        Endorsed {
            hash: self.hash,
            size: self.bytes.len() as u64,
        }
    }

    /// The number of hashes.
    pub fn len(&self) -> usize {
        self.bytes.len() / Blake3Hash::LEN
    }

    /// Whether the list is empty.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Whether `hash` is in the list.
    pub fn contains(&self, hash: &Blake3Hash) -> bool {
        let entry = |n: usize| &self.bytes[n * Blake3Hash::LEN..(n + 1) * Blake3Hash::LEN];
        let (mut low, mut high) = (0, self.len());
        while low < high {
            let middle = low + (high - low) / 2;
            match entry(middle).cmp(&hash.as_bytes()[..]) {
                std::cmp::Ordering::Equal => return true,
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
            }
        }
        false
    }
}

// ---------------------------------------------------------------------
// The chain, and whose signature counts
// ---------------------------------------------------------------------

/// The position of a profile among all valid profiles of its artist: the
/// number of recovery-signed profiles on its path from the genesis
/// document, then its version. The profile of the highest rank wins.
///
/// A thief holding the signing key can grow a branch of any length, so
/// length alone cannot decide. Only the holder of the recovery key can
/// raise the first number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProfileRank {
    /// Profiles signed by the recovery key, on the path from the genesis
    /// document up to and including this profile.
    pub recovery_signed: u64,
    /// The profile's version. Zero is the genesis document.
    pub version: u64,
}

/// Why a chain of profiles is not a valid path from an artist's genesis
/// document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChainError {
    /// A profile names another artist.
    #[error("profile {0} in the chain is for another artist")]
    WrongArtist(usize),
    /// A profile's version is not its place in the chain.
    #[error("profile {0} in the chain has the wrong version")]
    WrongVersion(usize),
    /// A profile does not name the one before it as its predecessor.
    #[error("profile {0} in the chain does not follow the one before it")]
    BrokenLink(usize),
    /// A profile is signed by a key that is neither the signing key nor
    /// the recovery key of the one before it.
    #[error("profile {0} in the chain is not signed by its predecessor's keys")]
    NotAuthorized(usize),
    /// A profile signed by the signing key names a different recovery key.
    /// Only the recovery key may replace itself.
    #[error("profile {0} in the chain changes the recovery key without the recovery key")]
    RecoveryKeyNotItsOwn(usize),
    /// With this profile the chain is longer than [`MAX_PROFILE_VERSION`]
    /// profiles or larger than [`MAX_PROFILE_CHAIN_BYTES`].
    #[error("profile {0} takes the chain past its size limit")]
    TooLong(usize),
}

/// Why a chain message is not an artist's genesis document and chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChainMessageError {
    /// Larger than [`MAX_CHAIN_MESSAGE_BYTES`].
    #[error("chain message too large")]
    TooLarge,
    /// Not the canonical encoding of an array of byte strings starting
    /// with a genesis document.
    #[error("not a chain message")]
    Malformed,
    /// A document in it does not decode.
    #[error("document {0} of the chain message: {1}")]
    Document(usize, IdentityError),
    /// The profiles are not a valid path from the genesis document.
    #[error("chain: {0}")]
    Chain(#[from] ChainError),
}

/// What happened to a chain offered to an [`ArtistRecord`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileOutcome {
    /// The chain's last profile outranks the one held and is now held.
    Adopted {
        /// The chain does not continue the branch that was held: it left it
        /// at an earlier profile. After a recovery that is as it should be.
        /// Without one, a signing key signed two successors of one profile,
        /// which an honest artist's software does not do.
        replaced_branch: bool,
    },
    /// Every profile in the chain is already on the branch held.
    Known,
    /// A valid chain whose last profile ranks below the one held. Ignored.
    Outranked,
    /// A valid chain whose last profile has the same rank as the one held
    /// and is not it. The one held is kept. An anomaly: with the recovery
    /// key in one pair of hands this does not happen.
    Conflict {
        /// The profile held.
        held: Blake3Hash,
        /// The last profile of the chain offered.
        offered: Blake3Hash,
    },
}

/// Whether a signature counts for an artist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It does.
    Valid,
    /// It does not.
    NotAuthorized,
    /// It depends on the endorsement list the artist's profile names,
    /// which this record does not hold yet. Until it does, treat the
    /// message as not valid, and do not discard it.
    NeedsEndorsements(Endorsed),
}

/// What one party knows about one artist: the genesis document, the branch
/// of the profile chain it keeps, and the endorsement list if the profile
/// names one and it has been fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtistRecord {
    genesis: SignedGenesis,
    /// The branch held: versions 1, 2, ... in order.
    chain: Vec<SignedProfile>,
    /// Profiles on `chain` signed by the recovery key.
    recovery_signed: u64,
    endorsements: Option<EndorsementList>,
}

impl ArtistRecord {
    /// A record that knows only the genesis document.
    pub fn new(genesis: SignedGenesis) -> Self {
        Self {
            genesis,
            chain: Vec::new(),
            recovery_signed: 0,
            endorsements: None,
        }
    }

    /// The artist.
    pub fn artist_id(&self) -> ArtistId {
        self.genesis.artist_id()
    }

    /// The genesis document.
    pub fn genesis(&self) -> &SignedGenesis {
        &self.genesis
    }

    /// The branch held, from version 1 on. Together with the genesis
    /// document this is what another node needs in order to check the
    /// profile held.
    pub fn chain(&self) -> &[SignedProfile] {
        &self.chain
    }

    /// The profile held, unless only the genesis document is known.
    pub fn head(&self) -> Option<&SignedProfile> {
        self.chain.last()
    }

    /// Hash of the profile held, or of the genesis document.
    pub fn head_hash(&self) -> Blake3Hash {
        self.head().map_or(self.genesis.hash(), SignedProfile::hash)
    }

    /// The rank of the profile held.
    pub fn rank(&self) -> ProfileRank {
        ProfileRank {
            recovery_signed: self.recovery_signed,
            version: self.chain.len() as u64,
        }
    }

    /// The key that signs for the artist now.
    pub fn signing_key(&self) -> PublicKey {
        self.head()
            .map_or(self.genesis.genesis.signing_key, |head| {
                head.profile.signing_key
            })
    }

    /// The recovery key now.
    pub fn recovery_key(&self) -> PublicKey {
        self.head()
            .map_or(self.genesis.genesis.recovery_key, |head| {
                head.profile.recovery_key
            })
    }

    /// A draft of the next profile on the branch held: everything as it is
    /// now, one version on. Change what is to change, then sign. The
    /// draft of an artist's first profile has no name yet and does not
    /// validate until it is given one.
    pub fn next_profile(&self, issued_at: Timestamp) -> Profile {
        let mut profile = match self.head() {
            Some(head) => head.profile.clone(),
            None => Profile {
                artist_id: self.artist_id(),
                version: 0,
                previous: self.genesis.hash(),
                issued_at,
                signing_key: self.genesis.genesis.signing_key,
                recovery_key: self.genesis.genesis.recovery_key,
                delegated: Vec::new(),
                previous_keys: Vec::new(),
                endorsed: None,
                origins: Vec::new(),
                links: Vec::new(),
                about: String::new(),
                photo: None,
                gigs: Vec::new(),
                // The first profile has to be given one.
                name: String::new(),
                extensions: Extensions::new(),
            },
        };
        profile.version += 1;
        profile.previous = self.head_hash();
        profile.issued_at = issued_at;
        profile
    }

    /// Offers a chain of profiles: versions 1, 2, ... up to the profile the
    /// offerer holds, each following the one before, the first following
    /// the genesis document.
    ///
    /// The chain is checked link by link. If its last profile outranks the
    /// one held, the record switches to it. The result does not depend on
    /// the order in which chains are offered, except between two chains of
    /// exactly equal rank, where the first one seen is kept and the other
    /// reported.
    pub fn offer(&mut self, chain: &[SignedProfile]) -> Result<ProfileOutcome, ChainError> {
        let mut previous_hash = self.genesis.hash();
        let mut signing_key = self.genesis.genesis.signing_key;
        let mut recovery_key = self.genesis.genesis.recovery_key;
        let mut recovery_signed = 0;
        let mut size = 0usize;
        for (index, signed) in chain.iter().enumerate() {
            let profile = &signed.profile;
            size = size.saturating_add(signed.bytes.len());
            if index as u64 >= MAX_PROFILE_VERSION || size > MAX_PROFILE_CHAIN_BYTES {
                return Err(ChainError::TooLong(index));
            }
            if profile.artist_id != self.artist_id() {
                return Err(ChainError::WrongArtist(index));
            }
            if profile.version != index as u64 + 1 {
                return Err(ChainError::WrongVersion(index));
            }
            if profile.previous != previous_hash {
                return Err(ChainError::BrokenLink(index));
            }
            let by_recovery = signed.signer == recovery_key;
            if !by_recovery && signed.signer != signing_key {
                return Err(ChainError::NotAuthorized(index));
            }
            if profile.recovery_key != recovery_key && !by_recovery {
                return Err(ChainError::RecoveryKeyNotItsOwn(index));
            }
            recovery_signed += u64::from(by_recovery);
            previous_hash = signed.hash;
            signing_key = profile.signing_key;
            recovery_key = profile.recovery_key;
        }

        let shared = chain
            .iter()
            .zip(&self.chain)
            .take_while(|(offered, held)| offered.hash == held.hash)
            .count();
        if shared == chain.len() {
            return Ok(ProfileOutcome::Known);
        }
        let offered = ProfileRank {
            recovery_signed,
            version: chain.len() as u64,
        };
        match offered.cmp(&self.rank()) {
            std::cmp::Ordering::Less => Ok(ProfileOutcome::Outranked),
            std::cmp::Ordering::Equal => Ok(ProfileOutcome::Conflict {
                held: self.head_hash(),
                offered: previous_hash,
            }),
            std::cmp::Ordering::Greater => {
                let replaced_branch = shared < self.chain.len();
                self.chain = chain.to_vec();
                self.recovery_signed = recovery_signed;
                let named = self.head().and_then(|head| head.profile.endorsed);
                if self.endorsements.as_ref().map(EndorsementList::named) != named {
                    self.endorsements = None;
                }
                Ok(ProfileOutcome::Adopted { replaced_branch })
            }
        }
    }

    /// What one node sends another so that it can check the profile held:
    /// a CBOR array of byte strings, the signed genesis document first and
    /// then the signed profiles of the branch held, in order.
    pub fn to_message(&self) -> Vec<u8> {
        let mut documents = vec![Value::Bytes(self.genesis.bytes.clone())];
        documents.extend(self.chain.iter().map(|p| Value::Bytes(p.bytes.clone())));
        Value::Array(documents).encode()
    }

    /// Reads a chain message and checks everything in it: the genesis
    /// document, every profile, and that the profiles are a valid path
    /// from the genesis document. The record returned holds that branch.
    ///
    /// The message says who the artist is; the caller compares
    /// [`ArtistRecord::artist_id`] with the artist it asked about.
    pub fn from_message(bytes: &[u8]) -> Result<Self, ChainMessageError> {
        if bytes.len() > MAX_CHAIN_MESSAGE_BYTES {
            return Err(ChainMessageError::TooLarge);
        }
        let Ok(Value::Array(documents)) = Value::decode(bytes) else {
            return Err(ChainMessageError::Malformed);
        };
        if documents.len() as u64 > MAX_PROFILE_VERSION + 1 {
            return Err(ChainMessageError::Malformed);
        }
        let mut documents = documents.into_iter().map(|document| match document {
            Value::Bytes(bytes) => Ok(bytes),
            _ => Err(ChainMessageError::Malformed),
        });
        let genesis = documents.next().ok_or(ChainMessageError::Malformed)??;
        let genesis =
            SignedGenesis::decode(&genesis).map_err(|e| ChainMessageError::Document(0, e))?;
        let mut chain = Vec::new();
        for (index, document) in documents.enumerate() {
            chain.push(
                SignedProfile::decode(&document?)
                    .map_err(|e| ChainMessageError::Document(index + 1, e))?,
            );
        }
        let mut record = ArtistRecord::new(genesis);
        record.offer(&chain)?;
        Ok(record)
    }

    /// The endorsement list the profile held names, if it names one.
    pub fn endorsed(&self) -> Option<Endorsed> {
        self.head().and_then(|head| head.profile.endorsed)
    }

    /// The endorsement list the profile held names and this record does
    /// not hold yet: the blob to fetch.
    pub fn wanted_endorsements(&self) -> Option<Endorsed> {
        self.endorsed().filter(|_| self.endorsements.is_none())
    }

    /// The endorsement list held, if any.
    pub fn endorsements(&self) -> Option<&EndorsementList> {
        self.endorsements.as_ref()
    }

    /// Hands over the endorsement list the profile held names.
    pub fn set_endorsements(&mut self, list: EndorsementList) -> Result<(), EndorsementError> {
        if self.endorsed() != Some(list.named()) {
            return Err(EndorsementError::NotTheListNamed);
        }
        self.endorsements = Some(list);
        Ok(())
    }

    fn endorsement_of(&self, hash: &Blake3Hash) -> Standing {
        match (self.endorsed(), &self.endorsements) {
            (None, _) => Standing::NotAuthorized,
            (Some(_), Some(list)) if list.contains(hash) => Standing::Valid,
            (Some(_), Some(_)) => Standing::NotAuthorized,
            (Some(named), None) => Standing::NeedsEndorsements(named),
        }
    }

    /// Whether `manifest`'s signature counts for this artist at `now`.
    ///
    /// It counts if the signer is the signing key of the profile held; or a
    /// `publish` delegate in it that has not expired; or if the artist
    /// endorses this exact manifest, whoever signed it. The last is what
    /// keeps releases signed by earlier keys, and by delegates whose time
    /// has run out.
    pub fn manifest_standing(&self, manifest: &SignedManifest, now: Timestamp) -> Standing {
        if manifest.key().artist_id != self.artist_id() {
            return Standing::NotAuthorized;
        }
        let signer = manifest.signer();
        if signer == self.signing_key() {
            return Standing::Valid;
        }
        let delegated = self.head().is_some_and(|head| {
            head.profile.delegated.iter().any(|delegate| {
                delegate.key == signer
                    && delegate.scope == DelegateScope::Publish
                    && now < delegate.expires_at
            })
        });
        if delegated {
            return Standing::Valid;
        }
        self.endorsement_of(&manifest.hash())
    }

    /// Whether `revocation`'s signature counts for this artist.
    ///
    /// Only signing keys revoke. A revocation by the signing key of the
    /// profile held counts. So does one by a previous signing key, with one
    /// exception: if that key is marked compromised, the revocation counts
    /// only if the artist endorses it. A thief's revocations stop counting
    /// once the artist has recovered; everything else stays revoked.
    pub fn revocation_standing(&self, revocation: &SignedRevocation) -> Standing {
        if revocation.key().artist_id != self.artist_id() {
            return Standing::NotAuthorized;
        }
        let signer = revocation.signer();
        if signer == self.signing_key() {
            return Standing::Valid;
        }
        let previous = self.head().and_then(|head| {
            head.profile
                .previous_keys
                .iter()
                .find(|previous| previous.key == signer)
        });
        match previous {
            None => Standing::NotAuthorized,
            Some(PreviousKey {
                state: KeyState::Retired,
                ..
            }) => Standing::Valid,
            Some(PreviousKey {
                state: KeyState::Compromised,
                ..
            }) => self.endorsement_of(&revocation.hash()),
        }
    }

    /// The keys whose freshness statements count for this artist at `now`
    /// (ADR 0014): the signing key and the unexpired `status` delegates.
    pub fn status_signers(&self, now: Timestamp) -> Vec<PublicKey> {
        let mut signers = vec![self.signing_key()];
        if let Some(head) = self.head() {
            signers.extend(
                head.profile
                    .delegated
                    .iter()
                    .filter(|d| d.scope == DelegateScope::Status && now < d.expires_at)
                    .map(|d| d.key),
            );
        }
        signers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The next profile, with a name if it is the artist's first.
    fn draft(record: &ArtistRecord, issued_at: Timestamp) -> Profile {
        let mut profile = record.next_profile(issued_at);
        if profile.name.is_empty() {
            profile.name = "Aava".into();
        }
        profile
    }

    use crate::extensions::ExtensionValue;
    use crate::manifest::Manifest;
    use crate::release::ReleaseRecord;
    use crate::revocation::Revocation;
    use crate::testutil::{sample_manifest, secret};
    use crate::types::ReleaseId;
    use proptest::prelude::*;

    const NOW: Timestamp = Timestamp(1_800_000_000);

    fn genesis(signing: &SecretKey, recovery: &SecretKey) -> SignedGenesis {
        Genesis {
            signing_key: signing.public(),
            recovery_key: recovery.public(),
            created_at: Timestamp(1_700_000_000),
            nonce: [7; 16],
        }
        .sign(signing, recovery)
        .unwrap()
    }

    /// An artist with signing key 1 and recovery key 2.
    fn artist() -> ArtistRecord {
        ArtistRecord::new(genesis(&secret(1), &secret(2)))
    }

    /// Signs the next profile of `record` with `signer`, after `edit`, and
    /// makes the record adopt it.
    fn advance(
        record: &mut ArtistRecord,
        signer: &SecretKey,
        edit: impl FnOnce(&mut Profile),
    ) -> SignedProfile {
        let mut profile = draft(record, NOW);
        edit(&mut profile);
        let signed = profile.sign(signer).unwrap();
        let mut chain = record.chain().to_vec();
        chain.push(signed.clone());
        assert_eq!(
            record.offer(&chain),
            Ok(ProfileOutcome::Adopted {
                replaced_branch: false
            })
        );
        signed
    }

    /// Replaces the signing key by `new`, marking the old one.
    fn rotate(profile: &mut Profile, new: &SecretKey, state: KeyState) {
        profile.previous_keys.push(PreviousKey {
            key: profile.signing_key,
            state,
        });
        profile.previous_keys.sort_by_key(|previous| previous.key);
        profile.signing_key = new.public();
        if profile.endorsed.is_none() {
            profile.endorsed = Some(EndorsementList::build([]).unwrap().named());
        }
    }

    fn manifest_for(record: &ArtistRecord, key: &SecretKey, version: u64) -> SignedManifest {
        Manifest {
            artist_id: record.artist_id(),
            ..sample_manifest(key, version)
        }
        .sign(key)
        .unwrap()
    }

    fn revocation_for(record: &ArtistRecord, key: &SecretKey) -> SignedRevocation {
        Revocation {
            artist_id: record.artist_id(),
            release_id: ReleaseId::from_bytes([9; 16]),
            revoked_at: NOW,
        }
        .sign(key)
    }

    fn endorse(record: &mut ArtistRecord, signer: &SecretKey, hashes: &[Blake3Hash]) {
        let list = EndorsementList::build(hashes.iter().copied()).unwrap();
        let named = list.named();
        advance(record, signer, |profile| profile.endorsed = Some(named));
        record.set_endorsements(list).unwrap();
    }

    // ---- genesis ----

    #[test]
    fn genesis_round_trips_and_names_the_artist() {
        let signed = genesis(&secret(1), &secret(2));
        let decoded = SignedGenesis::decode(signed.as_bytes()).unwrap();
        assert_eq!(decoded, signed);
        assert_eq!(decoded.genesis(), signed.genesis());
        assert!(signed.as_bytes().len() <= MAX_GENESIS_BYTES);

        // The id is the tagged hash of the signed bytes, and nothing else.
        let mut input = b"supersonic/artist/v0".to_vec();
        input.extend_from_slice(signed.as_bytes());
        assert_eq!(
            signed.artist_id().as_bytes(),
            blake3::hash(&input).as_bytes()
        );
        assert_ne!(signed.artist_id().as_bytes(), signed.hash().as_bytes());

        // Signing is deterministic; a different nonce is a different artist.
        assert_eq!(genesis(&secret(1), &secret(2)), signed);
        let other = Genesis {
            nonce: [8; 16],
            ..*signed.genesis()
        }
        .sign(&secret(1), &secret(2))
        .unwrap();
        assert_ne!(other.artist_id(), signed.artist_id());
    }

    #[test]
    fn genesis_needs_both_keys_and_two_different_ones() {
        let body = Genesis {
            signing_key: secret(1).public(),
            recovery_key: secret(2).public(),
            created_at: NOW,
            nonce: [0; 16],
        };
        assert_eq!(
            body.sign(&secret(1), &secret(3)),
            Err(IdentityError::KeyMismatch)
        );
        assert_eq!(
            body.sign(&secret(3), &secret(2)),
            Err(IdentityError::KeyMismatch)
        );
        let same = Genesis {
            recovery_key: secret(1).public(),
            ..body
        };
        assert_eq!(
            same.sign(&secret(1), &secret(1)),
            Err(IdentityError::Invalid(ProfileError::SameKeys))
        );

        // Hand-made: the recovery signature made by a key that is not the
        // recovery key named. Nobody may create an identity whose recovery
        // key they do not hold.
        let mut fields = body.to_fields();
        let bytes_of = Value::Map(fields.clone()).encode();
        fields.insert(
            key::GENESIS_SIGNATURE,
            bytes(secret(1).sign(Domain::Genesis, &bytes_of).as_bytes()),
        );
        fields.insert(
            key::GENESIS_RECOVERY_SIGNATURE,
            bytes(secret(3).sign(Domain::Genesis, &bytes_of).as_bytes()),
        );
        assert_eq!(
            SignedGenesis::decode(&Value::Map(fields.clone()).encode()),
            Err(IdentityError::BadSignature)
        );
        fields.remove(&key::GENESIS_RECOVERY_SIGNATURE);
        assert_eq!(
            SignedGenesis::decode(&Value::Map(fields).encode()),
            Err(IdentityError::Schema(SchemaError::MissingField(
                key::GENESIS_RECOVERY_SIGNATURE
            )))
        );
    }

    #[test]
    fn every_single_byte_change_to_a_genesis_is_rejected() {
        let signed = genesis(&secret(1), &secret(2));
        for position in 0..signed.as_bytes().len() {
            for xor in [0x01, 0x80, 0xff] {
                let mut tampered = signed.as_bytes().to_vec();
                tampered[position] ^= xor;
                assert!(SignedGenesis::decode(&tampered).is_err(), "{position}");
            }
        }
        assert_eq!(
            SignedGenesis::decode(&vec![0; MAX_GENESIS_BYTES + 1]),
            Err(IdentityError::TooLarge)
        );
    }

    // ---- profile ----

    fn full_profile(record: &ArtistRecord) -> Profile {
        let mut profile = draft(record, NOW);
        profile.delegated = vec![
            Delegate {
                key: secret(20).public(),
                scope: DelegateScope::Publish,
                expires_at: Timestamp(NOW.0 + 1000),
            },
            Delegate {
                key: secret(21).public(),
                scope: DelegateScope::Status,
                expires_at: Timestamp(u64::MAX),
            },
        ];
        profile
            .delegated
            .sort_by_key(|delegate| (delegate.key, delegate.scope));
        profile.previous_keys = vec![PreviousKey {
            key: secret(30).public(),
            state: KeyState::Compromised,
        }];
        profile.endorsed = Some(EndorsementList::build([]).unwrap().named());
        profile.origins = vec!["https://origin.example".into(), "mirror.example".into()];
        profile.links = vec![
            ProfileLink {
                label: "Shop".into(),
                url: "https://shop.example/aava".into(),
                kind: LinkKind::Support,
            },
            ProfileLink {
                label: "Newsletter".into(),
                url: "https://aava.example/letter".into(),
                kind: LinkKind::Social,
            },
        ];
        profile.about = "From the north.\nPlays what the weather suggests.".into();
        profile.photo = Some(Photo {
            hash: Blake3Hash::from_bytes([7; 32]),
            size: 48_000,
        });
        profile.gigs = vec![
            Gig {
                date: "2027-03-14".into(),
                venue: "Klubi".into(),
                city: "Tampere".into(),
                url: "https://tickets.example/klubi".into(),
            },
            Gig {
                date: "2027-04-02".into(),
                venue: "A living room".into(),
                city: String::new(),
                url: String::new(),
            },
        ];
        profile.name = "Aava Ääni".into();
        profile.extensions.insert(
            "contact",
            ExtensionValue::Text("mailto:aava@example.org".into()),
        );
        profile
    }

    #[test]
    fn profile_round_trips() {
        let record = artist();
        let profile = full_profile(&record);
        let signed = profile.clone().sign(&secret(1)).unwrap();
        let decoded = SignedProfile::decode(signed.as_bytes()).unwrap();
        assert_eq!(decoded, signed);
        assert_eq!(decoded.profile(), &profile);
        assert_eq!(decoded.signer(), secret(1).public());
        assert_eq!(decoded.hash(), signed.hash());
        assert_eq!(
            Value::decode(signed.as_bytes()).unwrap().encode(),
            signed.as_bytes()
        );
    }

    #[test]
    fn every_single_byte_change_to_a_profile_is_rejected() {
        let signed = full_profile(&artist()).sign(&secret(1)).unwrap();
        for position in 0..signed.as_bytes().len() {
            for xor in [0x01, 0x80, 0xff] {
                let mut tampered = signed.as_bytes().to_vec();
                tampered[position] ^= xor;
                assert!(SignedProfile::decode(&tampered).is_err(), "{position}");
            }
        }
        for len in 0..signed.as_bytes().len() {
            assert!(SignedProfile::decode(&signed.as_bytes()[..len]).is_err());
        }
    }

    #[test]
    fn profile_validation_rules() {
        let record = artist();
        let check = |edit: fn(&mut Profile), expected: ProfileError| {
            let mut profile = full_profile(&artist());
            edit(&mut profile);
            assert_eq!(
                profile.validate(),
                Err(IdentityError::Invalid(expected)),
                "{expected:?}"
            );
            assert_eq!(
                profile.sign(&secret(1)),
                Err(IdentityError::Invalid(expected))
            );
        };
        assert_eq!(full_profile(&record).validate(), Ok(()));
        assert_eq!(draft(&record, NOW).validate(), Ok(()));

        check(|p| p.version = 0, ProfileError::BadVersion);
        check(
            |p| p.version = MAX_PROFILE_VERSION + 1,
            ProfileError::BadVersion,
        );
        check(|p| p.recovery_key = p.signing_key, ProfileError::SameKeys);
        // A name: there, of a sensible length, on one line.
        check(|p| p.name.clear(), ProfileError::BadName);
        check(
            |p| p.name = "a".repeat(MAX_NAME_BYTES + 1),
            ProfileError::BadName,
        );
        check(|p| p.name = "two\nlines".into(), ProfileError::BadName);
        let mut longest = draft(&record, NOW);
        longest.name = "a".repeat(MAX_NAME_BYTES);
        assert_eq!(longest.validate(), Ok(()));
        // The draft of a first profile has none, and says so.
        assert_eq!(
            record.next_profile(NOW).validate(),
            Err(ProfileError::BadName.into())
        );
        check(|p| p.delegated.reverse(), ProfileError::BadDelegates);
        check(
            |p| p.delegated[1] = p.delegated[0],
            ProfileError::BadDelegates,
        );
        check(
            |p| p.delegated[0].key = p.signing_key,
            ProfileError::BadDelegates,
        );
        check(
            |p| p.delegated[0].key = p.recovery_key,
            ProfileError::BadDelegates,
        );
        check(
            |p| {
                p.delegated = (0..=MAX_DELEGATES as u8)
                    .map(|n| Delegate {
                        key: PublicKey::from_bytes([n; 32]),
                        scope: DelegateScope::Status,
                        expires_at: NOW,
                    })
                    .collect()
            },
            ProfileError::BadDelegates,
        );
        check(
            |p| {
                let publish = p
                    .delegated
                    .iter_mut()
                    .find(|d| d.scope == DelegateScope::Publish)
                    .unwrap();
                publish.expires_at = Timestamp(NOW.0 + MAX_PUBLISH_DELEGATION_SECS + 1);
            },
            ProfileError::DelegationTooLong,
        );
        check(
            |p| p.previous_keys[0].key = p.signing_key,
            ProfileError::BadPreviousKeys,
        );
        check(
            |p| p.previous_keys.push(p.previous_keys[0]),
            ProfileError::BadPreviousKeys,
        );
        check(
            |p| {
                p.previous_keys = (0..=MAX_PREVIOUS_KEYS as u8)
                    .map(|n| PreviousKey {
                        key: PublicKey::from_bytes([n; 32]),
                        state: KeyState::Retired,
                    })
                    .collect()
            },
            ProfileError::BadPreviousKeys,
        );
        check(|p| p.endorsed = None, ProfileError::BadEndorsed);
        check(
            |p| p.endorsed.as_mut().unwrap().size = 33,
            ProfileError::BadEndorsed,
        );
        check(
            |p| p.endorsed.as_mut().unwrap().size = MAX_ENDORSEMENT_LIST_BYTES + 32,
            ProfileError::BadEndorsed,
        );
        check(|p| p.origins.push(String::new()), ProfileError::BadOrigins);
        check(
            |p| p.origins.push(p.origins[0].clone()),
            ProfileError::BadOrigins,
        );
        check(
            |p| p.origins.push("line\nbreak".into()),
            ProfileError::BadOrigins,
        );
        check(
            |p| p.origins.push("x".repeat(MAX_ORIGIN_BYTES + 1)),
            ProfileError::BadOrigins,
        );
        check(
            |p| p.origins = (0..=MAX_ORIGINS).map(|n| format!("o{n}")).collect(),
            ProfileError::BadOrigins,
        );
        check(|p| p.links[0].label.clear(), ProfileError::BadLinks);
        check(
            |p| p.links[0].url = "x".repeat(MAX_LINK_URL_BYTES + 1),
            ProfileError::BadLinks,
        );
        check(
            |p| p.links[0].label = "tab\there".into(),
            ProfileError::BadLinks,
        );
        check(
            |p| {
                let link = p.links[0].clone();
                p.links = vec![link; MAX_LINKS + 1];
            },
            ProfileError::BadLinks,
        );

        check(
            |p| p.about = "x".repeat(MAX_ABOUT_BYTES + 1),
            ProfileError::BadAbout,
        );
        check(|p| p.about = "a\tb".into(), ProfileError::BadAbout);
        check(
            |p| p.photo.as_mut().unwrap().size = 0,
            ProfileError::BadPhoto,
        );
        check(
            |p| p.photo.as_mut().unwrap().size = MAX_PHOTO_BYTES + 1,
            ProfileError::BadPhoto,
        );
        check(
            |p| p.gigs[0].date = "2027-3-14".into(),
            ProfileError::BadGigs,
        );
        check(
            |p| p.gigs[0].date = "2027-13-01".into(),
            ProfileError::BadGigs,
        );
        check(
            |p| p.gigs[0].date = "2027-00-10".into(),
            ProfileError::BadGigs,
        );
        check(
            |p| p.gigs[0].date = "2027-01-32".into(),
            ProfileError::BadGigs,
        );
        check(
            |p| p.gigs[0].date = "14.3.2027".into(),
            ProfileError::BadGigs,
        );
        check(|p| p.gigs[0].date.clear(), ProfileError::BadGigs);
        check(|p| p.gigs[0].venue.clear(), ProfileError::BadGigs);
        check(
            |p| p.gigs[0].city = "x".repeat(MAX_CITY_BYTES + 1),
            ProfileError::BadGigs,
        );
        check(|p| p.gigs[0].url = "a\nb".into(), ProfileError::BadGigs);
        check(
            |p| {
                let gig = p.gigs[0].clone();
                p.gigs = vec![gig; MAX_GIGS + 1];
            },
            ProfileError::BadGigs,
        );

        // A publish delegation may reach exactly a year; a status
        // delegation as far as it likes. A profile with no previous keys
        // may still name an endorsement list.
        let mut profile = draft(&record, NOW);
        profile.delegated = vec![Delegate {
            key: secret(20).public(),
            scope: DelegateScope::Publish,
            expires_at: Timestamp(NOW.0 + MAX_PUBLISH_DELEGATION_SECS),
        }];
        profile.endorsed = Some(EndorsementList::build([]).unwrap().named());
        assert_eq!(profile.validate(), Ok(()));

        let mut profile = draft(&record, NOW);
        profile
            .extensions
            .insert("Bad Key", ExtensionValue::Uint(1));
        assert_eq!(
            profile.validate(),
            Err(IdentityError::Extensions(ExtensionsError::BadKey))
        );
    }

    /// A profile that is correctly signed but not well-formed is refused
    /// at the door, as a manifest is.
    #[test]
    fn correctly_signed_but_malformed_profiles_are_rejected() {
        let record = artist();
        let sign_fields = |mut fields: BTreeMap<u64, Value>| {
            fields.insert(key::SIGNER, bytes(secret(1).public().as_bytes()));
            let signature = secret(1).sign(Domain::Profile, &Value::Map(fields.clone()).encode());
            fields.insert(key::SIGNATURE, bytes(signature.as_bytes()));
            Value::Map(fields).encode()
        };
        let base = full_profile(&record).to_fields();
        assert!(SignedProfile::decode(&sign_fields(base.clone())).is_ok());

        let mut unknown = base.clone();
        unknown.insert(99, Value::Uint(1));
        assert_eq!(
            SignedProfile::decode(&sign_fields(unknown)),
            Err(IdentityError::Schema(SchemaError::UnknownField(99)))
        );
        let mut future = base.clone();
        future.insert(key::FORMAT, Value::Uint(1));
        assert_eq!(
            SignedProfile::decode(&sign_fields(future)),
            Err(IdentityError::UnsupportedVersion(1))
        );
        let mut zero = base.clone();
        zero.insert(key::VERSION, Value::Uint(0));
        assert_eq!(
            SignedProfile::decode(&sign_fields(zero)),
            Err(IdentityError::Invalid(ProfileError::BadVersion))
        );
        let mut scope = base.clone();
        scope.insert(
            key::DELEGATED,
            Value::Array(vec![Value::Map(BTreeMap::from([
                (key::DELEGATE_KEY, bytes(&[5; 32])),
                (key::DELEGATE_SCOPE, Value::Uint(2)),
                (key::DELEGATE_EXPIRES_AT, Value::Uint(0)),
            ]))]),
        );
        assert_eq!(
            SignedProfile::decode(&sign_fields(scope)),
            Err(IdentityError::Schema(SchemaError::OutOfRange(
                key::DELEGATE_SCOPE
            )))
        );
        let mut empty_extensions = base.clone();
        empty_extensions.insert(key::EXTENSIONS, Value::Array(vec![]));
        assert_eq!(
            SignedProfile::decode(&sign_fields(empty_extensions)),
            Err(IdentityError::Extensions(ExtensionsError::Malformed))
        );

        // The largest well-formed profile fits the size limit with room to
        // spare, so the limit refuses nothing the other limits allow.
        let mut largest = draft(&record, NOW);
        largest.delegated = (0..MAX_DELEGATES as u8)
            .map(|n| Delegate {
                key: PublicKey::from_bytes([n + 100; 32]),
                scope: DelegateScope::Status,
                expires_at: Timestamp(u64::MAX),
            })
            .collect();
        largest.previous_keys = (0..MAX_PREVIOUS_KEYS as u8)
            .map(|n| PreviousKey {
                key: PublicKey::from_bytes([n + 150; 32]),
                state: KeyState::Retired,
            })
            .collect();
        largest.endorsed = Some(Endorsed {
            hash: Blake3Hash::from_bytes([1; 32]),
            size: MAX_ENDORSEMENT_LIST_BYTES,
        });
        largest.origins = (0..MAX_ORIGINS)
            .map(|n| format!("{n}{}", "o".repeat(MAX_ORIGIN_BYTES - 1)))
            .collect();
        largest.links = (0..MAX_LINKS)
            .map(|_| ProfileLink {
                label: "l".repeat(MAX_LINK_LABEL_BYTES),
                url: "u".repeat(MAX_LINK_URL_BYTES),
                kind: LinkKind::Other,
            })
            .collect();
        largest.about = "a".repeat(MAX_ABOUT_BYTES);
        largest.photo = Some(Photo {
            hash: Blake3Hash::from_bytes([2; 32]),
            size: MAX_PHOTO_BYTES,
        });
        largest.gigs = (0..MAX_GIGS)
            .map(|_| Gig {
                date: "2027-12-31".into(),
                venue: "v".repeat(MAX_VENUE_BYTES),
                city: "c".repeat(MAX_CITY_BYTES),
                url: "u".repeat(MAX_LINK_URL_BYTES),
            })
            .collect();
        for n in 0..crate::extensions::MAX_EXTENSIONS {
            largest
                .extensions
                .insert(format!("k{n:02}"), ExtensionValue::Text("x".repeat(55)));
        }
        let size = largest.sign(&secret(1)).unwrap().as_bytes().len();
        assert!(
            (32_000..MAX_PROFILE_BYTES).contains(&size),
            "largest profile is {size} bytes"
        );
    }

    /// One kind of signed document is never accepted as another.
    #[test]
    fn documents_do_not_pass_for_each_other() {
        let record = artist();
        let profile = full_profile(&record).sign(&secret(1)).unwrap();
        let manifest = manifest_for(&record, &secret(1), 1);
        let revocation = revocation_for(&record, &secret(1));
        assert!(SignedGenesis::decode(profile.as_bytes()).is_err());
        assert!(SignedGenesis::decode(manifest.as_bytes()).is_err());
        assert!(SignedProfile::decode(record.genesis().as_bytes()).is_err());
        assert!(SignedProfile::decode(manifest.as_bytes()).is_err());
        assert!(SignedProfile::decode(revocation.as_bytes()).is_err());
        assert!(SignedManifest::decode(profile.as_bytes()).is_err());
        assert!(SignedRevocation::decode(profile.as_bytes()).is_err());

        // The exact profile body, signed by the right key in the manifest
        // domain: not a profile.
        let mut fields = full_profile(&record).to_fields();
        fields.insert(key::SIGNER, bytes(secret(1).public().as_bytes()));
        let wrong_domain = secret(1).sign(Domain::Manifest, &Value::Map(fields.clone()).encode());
        fields.insert(key::SIGNATURE, bytes(wrong_domain.as_bytes()));
        assert_eq!(
            SignedProfile::decode(&Value::Map(fields).encode()),
            Err(IdentityError::BadSignature)
        );
    }

    // ---- the chain: the cases ADR 0017 lists ----

    #[test]
    fn a_routine_rotation() {
        let mut record = artist();
        assert_eq!(record.signing_key(), secret(1).public());
        assert_eq!(
            record.rank(),
            ProfileRank {
                recovery_signed: 0,
                version: 0
            }
        );
        advance(&mut record, &secret(1), |p| {
            rotate(p, &secret(3), KeyState::Retired)
        });
        assert_eq!(record.signing_key(), secret(3).public());
        assert_eq!(record.recovery_key(), secret(2).public());
        assert_eq!(
            record.rank(),
            ProfileRank {
                recovery_signed: 0,
                version: 1
            }
        );
        // The retired key signs no further profile.
        let stale = draft(&record, NOW).sign(&secret(1)).unwrap();
        let mut chain = record.chain().to_vec();
        chain.push(stale);
        assert_eq!(record.offer(&chain), Err(ChainError::NotAuthorized(1)));
        // The new one does.
        advance(&mut record, &secret(3), |p| p.origins.push("o".into()));
        assert_eq!(record.rank().version, 2);
    }

    /// The artist's branch and the thief's, after the signing key (1) was
    /// stolen: the thief is three profiles ahead, and the artist answers
    /// with one profile signed by the recovery key (2).
    fn stolen() -> (ArtistRecord, Vec<SignedProfile>, Vec<SignedProfile>) {
        let mut thief = artist();
        advance(&mut thief, &secret(1), |p| {
            rotate(p, &secret(66), KeyState::Retired)
        });
        advance(&mut thief, &secret(66), |p| p.origins.push("evil".into()));
        advance(&mut thief, &secret(66), |p| p.origins.push("evil2".into()));

        let mut owner = artist();
        advance(&mut owner, &secret(2), |p| {
            rotate(p, &secret(3), KeyState::Compromised)
        });
        (artist(), thief.chain().to_vec(), owner.chain().to_vec())
    }

    #[test]
    fn one_recovery_signed_profile_overrides_a_thief_three_ahead() {
        let (mut node, thief, owner) = stolen();
        assert_eq!(
            node.offer(&thief),
            Ok(ProfileOutcome::Adopted {
                replaced_branch: false
            })
        );
        assert_eq!(node.signing_key(), secret(66).public());
        assert_eq!(
            node.offer(&owner),
            Ok(ProfileOutcome::Adopted {
                replaced_branch: true
            })
        );
        assert_eq!(node.signing_key(), secret(3).public());
        assert_eq!(
            node.rank(),
            ProfileRank {
                recovery_signed: 1,
                version: 1
            }
        );
        // The thief's longer branch no longer gets in, nor any extension.
        assert_eq!(node.offer(&thief), Ok(ProfileOutcome::Outranked));
        let mut longer = artist();
        longer.offer(&thief).unwrap();
        for _ in 0..20 {
            advance(&mut longer, &secret(66), |_| {});
        }
        assert_eq!(node.offer(longer.chain()), Ok(ProfileOutcome::Outranked));
        assert_eq!(node.signing_key(), secret(3).public());
    }

    #[test]
    fn the_branches_in_either_order_end_in_the_same_state() {
        let (node, thief, owner) = stolen();
        let (mut first, mut second) = (node.clone(), node);
        first.offer(&thief).unwrap();
        first.offer(&owner).unwrap();
        second.offer(&owner).unwrap();
        assert_eq!(second.offer(&thief), Ok(ProfileOutcome::Outranked));
        assert_eq!(first, second);
    }

    #[test]
    fn a_routine_rotation_after_a_recovery_is_like_any_other() {
        let (mut node, thief, owner) = stolen();
        node.offer(&thief).unwrap();
        node.offer(&owner).unwrap();
        // The recovered artist rotates again, with the new signing key.
        let mut artist = artist();
        artist.offer(&owner).unwrap();
        advance(&mut artist, &secret(3), |p| {
            rotate(p, &secret(4), KeyState::Retired)
        });
        assert_eq!(
            node.offer(artist.chain()),
            Ok(ProfileOutcome::Adopted {
                replaced_branch: false
            })
        );
        assert_eq!(node.signing_key(), secret(4).public());
        assert_eq!(
            node.rank(),
            ProfileRank {
                recovery_signed: 1,
                version: 2
            }
        );
    }

    #[test]
    fn the_thief_cannot_extend_the_recovered_branch() {
        let (_, _, owner) = stolen();
        let mut node = artist();
        node.offer(&owner).unwrap();
        for stolen_key in [secret(1), secret(66)] {
            let forged = draft(&node, NOW).sign(&stolen_key).unwrap();
            let mut chain = owner.clone();
            chain.push(forged);
            assert_eq!(node.offer(&chain), Err(ChainError::NotAuthorized(1)));
        }
        assert_eq!(node.chain(), &owner[..]);
    }

    #[test]
    fn the_signing_key_cannot_change_the_recovery_key() {
        let mut node = artist();
        let lockout = {
            let mut profile = draft(&node, NOW);
            profile.recovery_key = secret(66).public();
            profile.sign(&secret(1)).unwrap()
        };
        assert_eq!(
            node.offer(&[lockout]),
            Err(ChainError::RecoveryKeyNotItsOwn(0))
        );
        assert_eq!(node.head(), None);

        // The recovery key can, and the new one is then the recovery key.
        advance(&mut node, &secret(2), |p| {
            p.recovery_key = secret(5).public()
        });
        assert_eq!(node.recovery_key(), secret(5).public());
        let by_old = draft(&node, NOW).sign(&secret(2)).unwrap();
        let mut chain = node.chain().to_vec();
        chain.push(by_old);
        assert_eq!(node.offer(&chain), Err(ChainError::NotAuthorized(1)));
        advance(&mut node, &secret(5), |_| {});
        assert_eq!(
            node.rank(),
            ProfileRank {
                recovery_signed: 2,
                version: 2
            }
        );
    }

    #[test]
    fn equal_rank_siblings_are_an_anomaly_and_the_first_is_kept() {
        let sibling = |origin: &str| {
            let mut profile = draft(&artist(), NOW);
            profile.origins.push(origin.into());
            profile.sign(&secret(2)).unwrap()
        };
        let (a, b) = (sibling("a"), sibling("b"));
        let mut node = artist();
        node.offer(std::slice::from_ref(&a)).unwrap();
        assert_eq!(
            node.offer(std::slice::from_ref(&b)),
            Ok(ProfileOutcome::Conflict {
                held: a.hash(),
                offered: b.hash()
            })
        );
        assert_eq!(node.head(), Some(&a));
        // The same with the signing key: two successors of one profile.
        let sibling = |origin: &str| {
            let mut profile = draft(&artist(), NOW);
            profile.origins.push(origin.into());
            profile.sign(&secret(1)).unwrap()
        };
        let (c, d) = (sibling("c"), sibling("d"));
        let mut node = artist();
        node.offer(std::slice::from_ref(&c)).unwrap();
        assert!(matches!(
            node.offer(std::slice::from_ref(&d)),
            Ok(ProfileOutcome::Conflict { .. })
        ));
        // A longer branch through the other sibling wins, and is reported
        // as having replaced the branch held.
        let mut other = artist();
        other.offer(std::slice::from_ref(&d)).unwrap();
        advance(&mut other, &secret(1), |_| {});
        assert_eq!(
            node.offer(other.chain()),
            Ok(ProfileOutcome::Adopted {
                replaced_branch: true
            })
        );
    }

    #[test]
    fn chains_that_are_not_paths_from_the_genesis_are_refused() {
        let mut record = artist();
        let first = advance(&mut record, &secret(1), |_| {});
        let second = advance(&mut record, &secret(1), |_| {});
        let mut node = artist();

        // Known, in whole or in part; an empty chain is known too.
        assert_eq!(node.offer(&[]), Ok(ProfileOutcome::Known));
        node.offer(record.chain()).unwrap();
        assert_eq!(node.offer(record.chain()), Ok(ProfileOutcome::Known));
        assert_eq!(
            node.offer(std::slice::from_ref(&first)),
            Ok(ProfileOutcome::Known)
        );

        let mut node = artist();
        assert_eq!(
            node.offer(std::slice::from_ref(&second)),
            Err(ChainError::WrongVersion(0))
        );
        assert_eq!(
            node.offer(&[first.clone(), first.clone()]),
            Err(ChainError::WrongVersion(1))
        );
        // Right version, wrong predecessor.
        let mut unlinked = draft(&record, NOW);
        unlinked.version = 2;
        unlinked.previous = Blake3Hash::from_bytes([0; 32]);
        assert_eq!(
            node.offer(&[first.clone(), unlinked.sign(&secret(1)).unwrap()]),
            Err(ChainError::BrokenLink(1))
        );
        // Another artist's profile.
        let mut other = ArtistRecord::new(genesis(&secret(1), &secret(9)));
        let foreign = advance(&mut other, &secret(1), |_| {});
        assert_eq!(node.offer(&[foreign]), Err(ChainError::WrongArtist(0)));
        // A stranger's signature.
        let stranger = draft(&node, NOW).sign(&secret(50)).unwrap();
        assert_eq!(node.offer(&[stranger]), Err(ChainError::NotAuthorized(0)));
        assert_eq!(node, artist());
    }

    // ---- whose signature counts ----

    #[test]
    fn manifests_count_by_current_key_delegate_or_endorsement() {
        let mut record = artist();
        let by_first = manifest_for(&record, &secret(1), 1);
        let by_stranger = manifest_for(&record, &secret(50), 1);
        assert_eq!(record.manifest_standing(&by_first, NOW), Standing::Valid);
        assert_eq!(
            record.manifest_standing(&by_stranger, NOW),
            Standing::NotAuthorized
        );
        // Another artist's manifest never counts here.
        assert_eq!(
            record.manifest_standing(
                &sample_manifest(&secret(1), 1).sign(&secret(1)).unwrap(),
                NOW
            ),
            Standing::NotAuthorized
        );

        // After a rotation the old key's manifest needs the list...
        let list = EndorsementList::build([by_first.hash()]).unwrap();
        let named = list.named();
        advance(&mut record, &secret(1), |p| {
            rotate(p, &secret(3), KeyState::Retired);
            p.endorsed = Some(named);
        });
        assert_eq!(
            record.manifest_standing(&by_first, NOW),
            Standing::NeedsEndorsements(named)
        );
        assert_eq!(record.wanted_endorsements(), Some(named));
        // ... and with the list, what is in it counts and nothing else.
        assert_eq!(
            record.set_endorsements(EndorsementList::build([]).unwrap()),
            Err(EndorsementError::NotTheListNamed)
        );
        record.set_endorsements(list).unwrap();
        assert_eq!(record.wanted_endorsements(), None);
        assert_eq!(record.manifest_standing(&by_first, NOW), Standing::Valid);
        let later_by_old_key = manifest_for(&record, &secret(1), 2);
        assert_eq!(
            record.manifest_standing(&later_by_old_key, NOW),
            Standing::NotAuthorized
        );
        assert_eq!(
            record.manifest_standing(&manifest_for(&record, &secret(3), 2), NOW),
            Standing::Valid
        );
        // A profile that keeps the same list keeps the list; one that
        // names another drops it.
        advance(&mut record, &secret(3), |p| p.origins.push("o".into()));
        assert!(record.endorsements().is_some());
        advance(&mut record, &secret(3), |p| {
            p.endorsed = Some(
                EndorsementList::build([Blake3Hash::of(b"x")])
                    .unwrap()
                    .named(),
            )
        });
        assert!(record.endorsements().is_none());
    }

    #[test]
    fn a_publish_delegate_signs_manifests_until_it_expires_and_nothing_else() {
        let mut record = artist();
        let (label, status) = (secret(20), secret(21));
        let expires = Timestamp(NOW.0 + 100);
        advance(&mut record, &secret(1), |p| {
            p.delegated = vec![
                Delegate {
                    key: label.public(),
                    scope: DelegateScope::Publish,
                    expires_at: expires,
                },
                Delegate {
                    key: status.public(),
                    scope: DelegateScope::Status,
                    expires_at: expires,
                },
            ];
            p.delegated.sort_by_key(|d| (d.key, d.scope));
        });
        let by_label = manifest_for(&record, &label, 1);
        assert_eq!(record.manifest_standing(&by_label, NOW), Standing::Valid);
        assert_eq!(
            record.manifest_standing(&by_label, Timestamp(expires.0 - 1)),
            Standing::Valid
        );
        assert_eq!(
            record.manifest_standing(&by_label, expires),
            Standing::NotAuthorized
        );
        // A status delegate publishes nothing; no delegate revokes; no
        // delegate signs a profile.
        assert_eq!(
            record.manifest_standing(&manifest_for(&record, &status, 1), NOW),
            Standing::NotAuthorized
        );
        assert_eq!(
            record.revocation_standing(&revocation_for(&record, &label)),
            Standing::NotAuthorized
        );
        let by_delegate = draft(&record, NOW).sign(&label).unwrap();
        let mut chain = record.chain().to_vec();
        chain.push(by_delegate);
        assert_eq!(record.offer(&chain), Err(ChainError::NotAuthorized(1)));

        assert_eq!(
            record.status_signers(NOW),
            vec![secret(1).public(), status.public()]
        );
        assert_eq!(record.status_signers(expires), vec![secret(1).public()]);

        // Once the delegation has run out, the artist keeps the label's
        // release by endorsing it; and withdraws a delegate by publishing a
        // profile without it.
        endorse(&mut record, &secret(1), &[by_label.hash()]);
        assert_eq!(
            record.manifest_standing(&by_label, expires),
            Standing::Valid
        );
        advance(&mut record, &secret(1), |p| p.delegated.clear());
        assert_eq!(
            record.manifest_standing(&manifest_for(&record, &label, 2), NOW),
            Standing::NotAuthorized
        );
    }

    #[test]
    fn revocations_count_unless_a_compromised_key_made_them_unendorsed() {
        let mut record = artist();
        let by_first = revocation_for(&record, &secret(1));
        assert_eq!(record.revocation_standing(&by_first), Standing::Valid);
        assert_eq!(
            record.revocation_standing(&revocation_for(&record, &secret(50))),
            Standing::NotAuthorized
        );
        // The recovery key does not revoke.
        assert_eq!(
            record.revocation_standing(&revocation_for(&record, &secret(2))),
            Standing::NotAuthorized
        );

        // Retired: what the key revoked stays revoked, endorsed or not.
        let mut retired = record.clone();
        advance(&mut retired, &secret(1), |p| {
            rotate(p, &secret(3), KeyState::Retired)
        });
        assert_eq!(retired.revocation_standing(&by_first), Standing::Valid);

        // Compromised: only what the artist endorses.
        let list = EndorsementList::build([by_first.hash()]).unwrap();
        let named = list.named();
        advance(&mut record, &secret(2), |p| {
            rotate(p, &secret(3), KeyState::Compromised);
            p.endorsed = Some(named);
        });
        let thiefs = Revocation {
            release_id: ReleaseId::from_bytes([1; 16]),
            ..*by_first.revocation()
        }
        .sign(&secret(1));
        assert_eq!(
            record.revocation_standing(&by_first),
            Standing::NeedsEndorsements(named)
        );
        record.set_endorsements(list).unwrap();
        assert_eq!(record.revocation_standing(&by_first), Standing::Valid);
        assert_eq!(record.revocation_standing(&thiefs), Standing::NotAuthorized);
    }

    /// The whole story of a theft, seen from a release record: the thief's
    /// release and the thief's revocation go, the artist's own stay.
    #[test]
    fn after_a_recovery_a_record_drops_what_the_thief_signed() {
        let mut artist = artist();
        let genuine = manifest_for(&artist, &secret(1), 1);
        let mut release = ReleaseRecord::new(genuine.key());
        release.apply_manifest(genuine.clone()).unwrap();

        // The thief, with the stolen key 1, publishes a version 2 and
        // revokes another release of the artist's.
        let forged = Manifest {
            supersedes: Some(genuine.hash()),
            ..manifest_for(&artist, &secret(1), 2).manifest().clone()
        }
        .sign(&secret(1))
        .unwrap();
        release.apply_manifest(forged.clone()).unwrap();
        let other = Manifest {
            release_id: ReleaseId::from_bytes([1; 16]),
            ..genuine.manifest().clone()
        }
        .sign(&secret(1))
        .unwrap();
        let mut revoked = ReleaseRecord::new(other.key());
        revoked.apply_manifest(other.clone()).unwrap();
        revoked
            .apply_revocation(
                Revocation {
                    artist_id: artist.artist_id(),
                    release_id: other.manifest().release_id,
                    revoked_at: NOW,
                }
                .sign(&secret(1)),
            )
            .unwrap();
        assert!(revoked.is_revoked());
        // Nothing changes while the stolen key is still the signing key.
        assert!(release.recheck(&artist, NOW).is_empty());
        assert!(revoked.recheck(&artist, NOW).is_empty());

        // The artist recovers and endorses the two genuine manifests.
        let list = EndorsementList::build([genuine.hash(), other.hash()]).unwrap();
        let named = list.named();
        advance(&mut artist, &secret(2), |p| {
            rotate(p, &secret(3), KeyState::Compromised);
            p.endorsed = Some(named);
        });
        // Until the list is here, nothing is thrown away.
        assert!(release.recheck(&artist, NOW).is_empty());
        assert!(revoked.recheck(&artist, NOW).is_empty());
        artist.set_endorsements(list).unwrap();

        let rechecked = release.recheck(&artist, NOW);
        assert_eq!(rechecked.removed, vec![forged.hash()]);
        assert_eq!(rechecked.lifted, None);
        // The record took the thief's version 2 in place of version 1 when
        // it arrived, as it would any newer version. So with the forgery
        // gone it holds nothing, and gets the genuine manifest again from
        // whoever still has it; which it then accepts.
        assert_eq!(release.latest(), None);
        assert_eq!(artist.manifest_standing(&genuine, NOW), Standing::Valid);
        release.apply_manifest(genuine.clone()).unwrap();
        assert_eq!(release.live(NOW), Some(&genuine));
        // The forgery does not come back.
        assert_eq!(
            artist.manifest_standing(&forged, NOW),
            Standing::NotAuthorized
        );

        let rechecked = revoked.recheck(&artist, NOW);
        assert!(rechecked.removed.is_empty());
        assert!(rechecked.lifted.is_some());
        assert!(!revoked.is_revoked());
        assert_eq!(revoked.live(NOW), Some(&other));
    }

    #[test]
    fn chain_messages_round_trip_and_are_checked() {
        let mut record = artist();
        assert_eq!(
            ArtistRecord::from_message(&record.to_message()),
            Ok(record.clone())
        );
        advance(&mut record, &secret(1), |p| p.origins.push("o".into()));
        advance(&mut record, &secret(2), |p| {
            rotate(p, &secret(3), KeyState::Compromised)
        });
        let message = record.to_message();
        let read = ArtistRecord::from_message(&message).unwrap();
        assert_eq!(read, record);
        assert_eq!(read.rank(), record.rank());

        let documents = |edit: fn(&mut Vec<Value>)| {
            let Value::Array(mut documents) = Value::decode(&record.to_message()).unwrap() else {
                unreachable!()
            };
            edit(&mut documents);
            ArtistRecord::from_message(&Value::Array(documents).encode())
        };
        assert_eq!(documents(|d| d.clear()), Err(ChainMessageError::Malformed));
        assert_eq!(
            documents(|d| d.push(Value::Uint(1))),
            Err(ChainMessageError::Malformed)
        );
        // Profiles in the wrong order, one left out, the genesis missing.
        assert_eq!(
            documents(|d| d.swap(1, 2)),
            Err(ChainMessageError::Chain(ChainError::WrongVersion(0)))
        );
        assert_eq!(
            documents(|d| {
                d.remove(1);
            }),
            Err(ChainMessageError::Chain(ChainError::WrongVersion(0)))
        );
        assert!(matches!(
            documents(|d| {
                d.remove(0);
            }),
            Err(ChainMessageError::Document(0, _))
        ));
        assert!(matches!(
            documents(|d| d[2] = Value::Bytes(vec![1, 2, 3])),
            Err(ChainMessageError::Document(2, _))
        ));
        assert_eq!(
            ArtistRecord::from_message(b"junk"),
            Err(ChainMessageError::Malformed)
        );
        assert_eq!(
            ArtistRecord::from_message(&vec![0; MAX_CHAIN_MESSAGE_BYTES + 1]),
            Err(ChainMessageError::TooLarge)
        );
        for len in 0..message.len() {
            assert!(ArtistRecord::from_message(&message[..len]).is_err());
        }
    }

    /// A chain is bounded in bytes, whoever grows it.
    #[test]
    fn a_chain_is_bounded_in_size() {
        // Profiles of about 4.6 KiB each: the chain passes 4 MiB long
        // before it reaches the highest version.
        let mut record = artist();
        let mut chain = Vec::new();
        let padding: Vec<String> = (0..MAX_ORIGINS)
            .map(|n| format!("{n}{}", "o".repeat(MAX_ORIGIN_BYTES - 1)))
            .collect();
        let refused = loop {
            let mut profile = draft(&record, NOW);
            profile.origins = padding.clone();
            chain.push(profile.sign(&secret(1)).unwrap());
            match record.offer(&chain) {
                Ok(ProfileOutcome::Adopted { .. }) => {}
                other => break other,
            }
        };
        let size: usize = chain.iter().map(|p| p.as_bytes().len()).sum();
        assert!(size > MAX_PROFILE_CHAIN_BYTES);
        assert!(size - chain.last().unwrap().as_bytes().len() <= MAX_PROFILE_CHAIN_BYTES);
        assert_eq!(refused, Err(ChainError::TooLong(chain.len() - 1)));
        // What was adopted still fits a chain message.
        assert!(record.to_message().len() <= MAX_CHAIN_MESSAGE_BYTES);
        assert_eq!(ArtistRecord::from_message(&record.to_message()), Ok(record));
    }

    // ---- the endorsement list ----

    #[test]
    fn endorsement_lists_have_one_form() {
        let hashes: Vec<Blake3Hash> = (0..50u8).map(|n| Blake3Hash::of(&[n])).collect();
        let list = EndorsementList::build(hashes.iter().rev().chain(&hashes).copied()).unwrap();
        assert_eq!(list.len(), 50);
        assert_eq!(list.named().size, 50 * 32);
        assert_eq!(EndorsementList::decode(list.as_bytes()), Ok(list.clone()));
        for hash in &hashes {
            assert!(list.contains(hash));
        }
        assert!(!list.contains(&Blake3Hash::of(b"absent")));
        assert!(!list.contains(&Blake3Hash::from_bytes([0; 32])));
        assert!(!list.contains(&Blake3Hash::from_bytes([0xff; 32])));

        let empty = EndorsementList::build([]).unwrap();
        assert!(empty.is_empty() && !empty.contains(&hashes[0]));
        assert_eq!(EndorsementList::decode(&[]), Ok(empty));

        let mut swapped = list.as_bytes().to_vec();
        swapped[..64].rotate_left(32);
        assert_eq!(
            EndorsementList::decode(&swapped),
            Err(EndorsementError::Unsorted)
        );
        let mut repeated = list.as_bytes()[..32].to_vec();
        repeated.extend_from_slice(&list.as_bytes()[..32]);
        assert_eq!(
            EndorsementList::decode(&repeated),
            Err(EndorsementError::Unsorted)
        );
        assert_eq!(
            EndorsementList::decode(&list.as_bytes()[..33]),
            Err(EndorsementError::BadSize)
        );
        assert_eq!(
            EndorsementList::decode(&vec![0; MAX_ENDORSEMENT_LIST_BYTES as usize + 32]),
            Err(EndorsementError::BadSize)
        );
        assert_eq!(
            EndorsementList::build(
                (0..=MAX_ENDORSEMENTS as u32).map(|n| Blake3Hash::of(&n.to_le_bytes()))
            ),
            Err(EndorsementError::BadSize)
        );
    }

    // ---- properties ----

    /// One step in growing a tree of profiles: extend an existing node
    /// (the genesis document is node 0) with the signing or the recovery
    /// key, perhaps changing keys.
    #[derive(Clone, Debug)]
    struct Step {
        parent: prop::sample::Index,
        by_recovery: bool,
        new_signing: bool,
        new_recovery: bool,
        mark: u8,
    }

    fn arb_steps() -> impl Strategy<Value = Vec<Step>> {
        proptest::collection::vec(
            (
                any::<prop::sample::Index>(),
                prop::bool::weighted(0.3),
                any::<bool>(),
                any::<bool>(),
                any::<u8>(),
            )
                .prop_map(|(parent, by_recovery, new_signing, new_recovery, mark)| {
                    Step {
                        parent,
                        by_recovery,
                        new_signing,
                        new_recovery,
                        mark,
                    }
                }),
            1..12,
        )
    }

    /// Every path from the genesis document in the tree the steps grow.
    fn grow(steps: &[Step]) -> Vec<Vec<SignedProfile>> {
        // A node: its chain, and the seeds of its signing and recovery keys.
        let mut nodes: Vec<(Vec<SignedProfile>, u8, u8)> = vec![(Vec::new(), 1, 2)];
        let mut next_seed = 10u8;
        for step in steps {
            let (chain, signing, recovery) = nodes[step.parent.index(nodes.len())].clone();
            let mut record = artist();
            record.offer(&chain).unwrap();
            let mut profile = draft(&record, NOW);
            profile.origins = vec![format!("mark-{}", step.mark)];
            let (mut new_signing, mut new_recovery) = (signing, recovery);
            if step.new_signing {
                new_signing = next_seed;
                next_seed += 1;
                rotate(&mut profile, &secret(new_signing), KeyState::Retired);
            }
            if step.by_recovery && step.new_recovery {
                new_recovery = next_seed;
                next_seed += 1;
                profile.recovery_key = secret(new_recovery).public();
            }
            let signer = if step.by_recovery { recovery } else { signing };
            let mut chain = chain;
            chain.push(profile.sign(&secret(signer)).unwrap());
            nodes.push((chain, new_signing, new_recovery));
        }
        nodes.into_iter().map(|(chain, _, _)| chain).collect()
    }

    fn arb_profile() -> impl Strategy<Value = Profile> {
        (
            (
                any::<[u8; 32]>(),
                1..=MAX_PROFILE_VERSION,
                any::<[u8; 32]>(),
                any::<u64>(),
            ),
            proptest::collection::btree_map(
                (any::<[u8; 32]>(), any::<bool>()),
                0u64..MAX_PUBLISH_DELEGATION_SECS,
                0..4,
            ),
            proptest::collection::btree_map(any::<[u8; 32]>(), any::<bool>(), 0..4),
            proptest::option::of((any::<[u8; 32]>(), 0u64..=MAX_ENDORSEMENTS as u64)),
            proptest::collection::btree_set("[a-z:/.]{1,30}", 0..4),
            proptest::collection::vec(("\\PC{1,10}", "\\PC{1,30}"), 0..4),
        )
            .prop_map(|(head, delegated, previous, endorsed, origins, links)| {
                let (artist, version, previous_hash, issued_at) = head;
                // Keys 1 and 2 of the fixtures; a random key equal to one
                // of them has probability zero.
                Profile {
                    artist_id: ArtistId::from_bytes(artist),
                    version,
                    previous: Blake3Hash::from_bytes(previous_hash),
                    issued_at: Timestamp(issued_at),
                    signing_key: secret(1).public(),
                    recovery_key: secret(2).public(),
                    delegated: delegated
                        .into_iter()
                        .map(|((key, publish), ahead)| Delegate {
                            key: PublicKey::from_bytes(key),
                            scope: if publish {
                                DelegateScope::Publish
                            } else {
                                DelegateScope::Status
                            },
                            expires_at: Timestamp(issued_at.saturating_add(ahead)),
                        })
                        .collect(),
                    endorsed: endorsed
                        .map(|(hash, entries)| Endorsed {
                            hash: Blake3Hash::from_bytes(hash),
                            size: entries * 32,
                        })
                        .or((!previous.is_empty())
                            .then(|| EndorsementList::build([]).unwrap().named())),
                    previous_keys: previous
                        .into_iter()
                        .map(|(key, compromised)| PreviousKey {
                            key: PublicKey::from_bytes(key),
                            state: if compromised {
                                KeyState::Compromised
                            } else {
                                KeyState::Retired
                            },
                        })
                        .collect(),
                    origins: origins.into_iter().collect(),
                    links: links
                        .into_iter()
                        .enumerate()
                        .map(|(n, (label, url))| ProfileLink {
                            label,
                            url,
                            kind: [LinkKind::Support, LinkKind::Social, LinkKind::Other][n % 3],
                        })
                        .collect(),
                    about: if version % 2 == 0 {
                        String::new()
                    } else {
                        format!("About\n{version}")
                    },
                    photo: (version % 3 == 0).then_some(Photo {
                        hash: Blake3Hash::from_bytes([version as u8; 32]),
                        size: version + 1,
                    }),
                    gigs: (0..version % 3)
                        .map(|n| Gig {
                            date: format!("2027-01-{:02}", n + 1),
                            venue: format!("Venue {n}"),
                            city: if n == 0 { String::new() } else { "City".into() },
                            url: if n == 1 {
                                String::new()
                            } else {
                                "https://t.example".into()
                            },
                        })
                        .collect(),
                    name: format!("Artist \u{e4} {version}"),
                    extensions: Extensions::new(),
                }
            })
    }

    proptest! {
        #[test]
        fn arbitrary_profiles_round_trip(profile in arb_profile(), seed in any::<[u8; 32]>()) {
            let signed = profile.clone().sign(&SecretKey::from_seed(seed)).unwrap();
            let decoded = SignedProfile::decode(signed.as_bytes()).unwrap();
            prop_assert_eq!(decoded.profile(), &profile);
            prop_assert_eq!(decoded.as_bytes(), signed.as_bytes());
        }

        #[test]
        fn any_byte_change_to_a_profile_is_rejected(
            profile in arb_profile(),
            position in any::<prop::sample::Index>(),
            xor in 1u8..,
        ) {
            let signed = profile.sign(&secret(1)).unwrap();
            let mut tampered = signed.as_bytes().to_vec();
            let position = position.index(tampered.len());
            tampered[position] ^= xor;
            prop_assert!(SignedProfile::decode(&tampered).is_err());
        }

        #[test]
        fn random_bytes_are_no_identity_documents(
            bytes in proptest::collection::vec(any::<u8>(), 0..512)
        ) {
            prop_assert!(SignedGenesis::decode(&bytes).is_err());
            prop_assert!(SignedProfile::decode(&bytes).is_err());
        }

        /// Whatever tree of valid profiles exists, and in whatever order a
        /// node hears of its branches, the node ends on a profile of the
        /// highest rank there is; and on the same profile as every other
        /// node, unless two profiles share that highest rank.
        #[test]
        fn fork_choice_does_not_depend_on_order(
            steps in arb_steps(),
            order in any::<u64>(),
        ) {
            let chains = grow(&steps);
            let rank_of = |chain: &[SignedProfile]| {
                let mut record = artist();
                record.offer(chain).unwrap();
                prop_assert_eq!(record.chain(), chain);
                Ok(record.rank())
            };
            let mut ranks = Vec::new();
            for chain in &chains {
                ranks.push(rank_of(chain)?);
            }
            let best = *ranks.iter().max().unwrap();
            let unique = ranks.iter().filter(|rank| **rank == best).count() == 1;

            let mut forwards = artist();
            for chain in &chains {
                forwards.offer(chain).unwrap();
            }
            // A second order: rotated and reversed by the random number.
            let mut shuffled: Vec<&Vec<SignedProfile>> = chains.iter().collect();
            let by = (order % shuffled.len() as u64) as usize;
            shuffled.rotate_left(by);
            if order % 2 == 0 {
                shuffled.reverse();
            }
            let mut other = artist();
            for chain in shuffled {
                other.offer(chain).unwrap();
            }
            prop_assert_eq!(forwards.rank(), best);
            prop_assert_eq!(other.rank(), best);
            if unique {
                prop_assert_eq!(forwards, other);
            }
        }
    }
}
