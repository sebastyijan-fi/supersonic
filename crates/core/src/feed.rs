//! Signed feeds: a list that one key signs and replaces as a whole
//! (ADR 0024). Specified in `docs/spec/feeds.md`.
//!
//! A feed has a small signed **head** and a **body**. The head names the
//! body by its BLAKE3 root and size, so the body travels and is verified
//! like any other blob, and a reader that has the head knows whether
//! anything changed without fetching the body.
//!
//! Built here: the head, and the catalogue body ("this is what I host").
//! Picks lists (kind 1) have a number and no code yet.

use crate::cbor::Value;
use crate::domain::Domain;
use crate::keys::{self, SecretKey};
use crate::types::{ArtistId, Blake3Hash, PublicKey, ReleaseId, Signature, Timestamp};

/// The largest body a feed may have.
pub const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
/// The largest encoded signed head.
pub const MAX_SIGNED_HEAD_BYTES: usize = 512;
/// The most artists in a catalogue.
pub const MAX_ARTISTS: usize = 4096;
/// The most releases of one artist in a catalogue.
pub const MAX_RELEASES_PER_ARTIST: usize = 1024;
/// The longest name or title in a catalogue, in bytes.
pub const MAX_TEXT_BYTES: usize = 256;
/// The most tags on a release.
pub const MAX_TAGS: usize = 8;
/// The longest tag, in bytes.
pub const MAX_TAG_BYTES: usize = 32;

/// What a feed is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FeedKind {
    /// What an origin hosts. Signed by the origin's network key.
    Catalogue,
    /// What somebody recommends. Signed by any key.
    Picks,
}

impl FeedKind {
    /// The number on the wire.
    pub const fn number(self) -> u64 {
        match self {
            FeedKind::Catalogue => 0,
            FeedKind::Picks => 1,
        }
    }

    /// The kind with that number.
    pub const fn from_number(number: u64) -> Option<Self> {
        match number {
            0 => Some(FeedKind::Catalogue),
            1 => Some(FeedKind::Picks),
            _ => None,
        }
    }
}

/// Why a feed is not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FeedError {
    /// Larger than a limit allows.
    #[error("the feed is larger than allowed")]
    TooLarge,
    /// Not the canonical encoding of what it should be.
    #[error("the feed is malformed")]
    Malformed,
    /// The signature is not the key's signature on the head.
    #[error("the feed's signature is not valid")]
    BadSignature,
    /// The body is not the one the head names.
    #[error("the feed's body is not the one its head names")]
    WrongBody,
}

/// The head of a feed: who, which version, and which body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedHead {
    /// What the feed is.
    pub kind: FeedKind,
    /// The key that signs it. A feed is named by its kind and key.
    pub key: PublicKey,
    /// Counts up with every change. A reader keeps the highest it has
    /// seen from a key and ignores anything lower.
    pub sequence: u64,
    /// When this version was made, by the signer's clock.
    pub issued_at: Timestamp,
    /// The BLAKE3 root of the body.
    pub body_root: Blake3Hash,
    /// The body's size in bytes.
    pub body_size: u64,
}

impl FeedHead {
    fn encode(&self) -> Vec<u8> {
        Value::Array(vec![
            Value::Uint(self.kind.number()),
            Value::Bytes(self.key.as_bytes().to_vec()),
            Value::Uint(self.sequence),
            Value::Uint(self.issued_at.0),
            Value::Bytes(self.body_root.as_bytes().to_vec()),
            Value::Uint(self.body_size),
        ])
        .encode()
    }

    fn decode(bytes: &[u8]) -> Result<Self, FeedError> {
        let Ok(Value::Array(items)) = Value::decode(bytes) else {
            return Err(FeedError::Malformed);
        };
        let [Value::Uint(kind), Value::Bytes(key), Value::Uint(sequence), Value::Uint(issued_at), Value::Bytes(body_root), Value::Uint(body_size)] =
            items.as_slice()
        else {
            return Err(FeedError::Malformed);
        };
        let head = FeedHead {
            kind: FeedKind::from_number(*kind).ok_or(FeedError::Malformed)?,
            key: PublicKey::from_bytes(
                key.as_slice()
                    .try_into()
                    .map_err(|_| FeedError::Malformed)?,
            ),
            sequence: *sequence,
            issued_at: Timestamp(*issued_at),
            body_root: Blake3Hash::from_bytes(
                body_root
                    .as_slice()
                    .try_into()
                    .map_err(|_| FeedError::Malformed)?,
            ),
            body_size: *body_size,
        };
        if head.body_size > MAX_BODY_BYTES {
            return Err(FeedError::TooLarge);
        }
        Ok(head)
    }
}

/// A head with its signature, as it travels. Only made by signing or by
/// verifying: holding one means the signature was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedFeedHead {
    head: FeedHead,
    head_bytes: Vec<u8>,
    signature: Signature,
}

impl SignedFeedHead {
    /// Signs a head for `body` with `key`, which becomes the feed's key.
    pub fn sign(
        key: &SecretKey,
        kind: FeedKind,
        sequence: u64,
        issued_at: Timestamp,
        body: &[u8],
    ) -> Result<Self, FeedError> {
        if body.len() as u64 > MAX_BODY_BYTES {
            return Err(FeedError::TooLarge);
        }
        let head = FeedHead {
            kind,
            key: key.public(),
            sequence,
            issued_at,
            body_root: Blake3Hash::of(body),
            body_size: body.len() as u64,
        };
        let head_bytes = head.encode();
        let signature = key.sign(Domain::Feed, &head_bytes);
        Ok(Self {
            head,
            head_bytes,
            signature,
        })
    }

    /// The head.
    pub fn head(&self) -> &FeedHead {
        &self.head
    }

    /// As it travels: `[head (bytes), signature (64 bytes)]`.
    pub fn encode(&self) -> Vec<u8> {
        Value::Array(vec![
            Value::Bytes(self.head_bytes.clone()),
            Value::Bytes(self.signature.as_bytes().to_vec()),
        ])
        .encode()
    }

    /// Reads a signed head and checks its signature. Whether the key is
    /// the one expected is for the caller: compare [`FeedHead::key`].
    pub fn decode(bytes: &[u8]) -> Result<Self, FeedError> {
        if bytes.len() > MAX_SIGNED_HEAD_BYTES {
            return Err(FeedError::TooLarge);
        }
        let Ok(Value::Array(items)) = Value::decode(bytes) else {
            return Err(FeedError::Malformed);
        };
        let [Value::Bytes(head_bytes), Value::Bytes(signature)] = items.as_slice() else {
            return Err(FeedError::Malformed);
        };
        let head = FeedHead::decode(head_bytes)?;
        let signature = Signature::from_bytes(
            signature
                .as_slice()
                .try_into()
                .map_err(|_| FeedError::Malformed)?,
        );
        keys::verify(&head.key, Domain::Feed, head_bytes, &signature)
            .map_err(|_| FeedError::BadSignature)?;
        Ok(Self {
            head,
            head_bytes: head_bytes.clone(),
            signature,
        })
    }

    /// Whether `body` is the body this head names.
    pub fn check_body(&self, body: &[u8]) -> Result<(), FeedError> {
        if body.len() as u64 == self.head.body_size && Blake3Hash::of(body) == self.head.body_root {
            Ok(())
        } else {
            Err(FeedError::WrongBody)
        }
    }
}

/// One release in a catalogue. A hint: the truth is the artist's signed
/// manifest, which this names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogueRelease {
    /// The release's id within the artist's namespace.
    pub release: ReleaseId,
    /// The hash of the signed manifest the origin holds.
    pub manifest_hash: Blake3Hash,
    /// The manifest's version.
    pub version: u64,
    /// When the release is out. May be in the future: the release is
    /// listed, its audio is not served before then.
    pub release_at: Timestamp,
    /// The title, to be searched and shown as unverified until the
    /// manifest is here.
    pub title: String,
    /// Up to [`MAX_TAGS`] tags.
    pub tags: Vec<String>,
}

/// One artist in a catalogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogueArtist {
    /// The artist.
    pub artist: ArtistId,
    /// The name the origin lists them under. The artist's signed profile
    /// is what counts once it is here.
    pub name: String,
    /// Their releases at this origin, ascending by release id.
    pub releases: Vec<CatalogueRelease>,
}

/// What an origin hosts.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Catalogue {
    /// Ascending by artist id.
    pub artists: Vec<CatalogueArtist>,
    /// What the server says of itself. `None` from a server that gave
    /// no contact for notices: an index does not list such a server.
    pub profile: Option<ServerProfile>,
}

/// The most bytes in a server's description.
pub const MAX_DESCRIPTION_BYTES: usize = 1024;
/// The most bytes in a contact for notices.
pub const MAX_CONTACT_BYTES: usize = 256;

/// What a server says of itself, signed with the rest of its catalogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerProfile {
    /// What the server is called: a line of 1 to 256 bytes.
    pub name: String,
    /// What it is, in its operator's words: at most 1,024 bytes, no
    /// control characters but line breaks. May be empty.
    pub description: String,
    /// Where its operator receives notices: `mailto:` and one address,
    /// or an `https://` URL. Public.
    pub contact: String,
}

/// Whether `text` is a contact for notices: `mailto:` followed by one
/// address with no `?` part, or an `https://` URL; 3 to 256 bytes, no
/// control characters, no whitespace.
pub fn is_contact(text: &str) -> bool {
    let plain = text.len() <= MAX_CONTACT_BYTES
        && !text.chars().any(|c| c.is_control() || c.is_whitespace());
    let mail = text.strip_prefix("mailto:").is_some_and(|address| {
        let mut parts = address.split('@');
        let (Some(user), Some(host), None) = (parts.next(), parts.next(), parts.next()) else {
            return false;
        };
        !user.is_empty() && host.contains('.') && !address.contains('?')
    });
    let web = text
        .strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'));
    plain && (mail || web)
}

/// A contact as a person types it: a bare address becomes `mailto:`.
/// `None` if it is no contact either way.
pub fn contact_from(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let contact = if typed.contains("://") || typed.starts_with("mailto:") {
        typed.to_owned()
    } else {
        format!("mailto:{typed}")
    };
    is_contact(&contact).then_some(contact)
}

impl ServerProfile {
    /// Whether every field is within its limits.
    pub fn valid(&self) -> bool {
        is_line(&self.name, MAX_TEXT_BYTES)
            && self.description.len() <= MAX_DESCRIPTION_BYTES
            && !self
                .description
                .chars()
                .any(|c| c.is_control() && c != '\n')
            && is_contact(&self.contact)
    }
}

fn is_line(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}

impl Catalogue {
    /// Whether the catalogue is within the limits and in canonical order.
    fn valid(&self) -> bool {
        self.artists.len() <= MAX_ARTISTS
            && self
                .artists
                .windows(2)
                .all(|pair| pair[0].artist < pair[1].artist)
            && self.profile.as_ref().is_none_or(ServerProfile::valid)
            && self.artists.iter().all(|artist| {
                is_line(&artist.name, MAX_TEXT_BYTES)
                    && artist.releases.len() <= MAX_RELEASES_PER_ARTIST
                    && artist
                        .releases
                        .windows(2)
                        .all(|pair| pair[0].release < pair[1].release)
                    && artist.releases.iter().all(|release| {
                        is_line(&release.title, MAX_TEXT_BYTES)
                            && release.tags.len() <= MAX_TAGS
                            && release.tags.iter().all(|tag| is_line(tag, MAX_TAG_BYTES))
                    })
            })
    }

    /// Puts artists and releases in canonical order, dropping a second
    /// entry for the same artist or release.
    pub fn sort(&mut self) {
        self.artists.sort_by_key(|artist| artist.artist);
        self.artists.dedup_by_key(|artist| artist.artist);
        for artist in &mut self.artists {
            artist.releases.sort_by_key(|release| release.release);
            artist.releases.dedup_by_key(|release| release.release);
        }
    }

    /// The body of a catalogue feed. `Err` if it is over a limit, has a
    /// text that is not a line, or is not in canonical order (see
    /// [`Catalogue::sort`]).
    pub fn encode(&self) -> Result<Vec<u8>, FeedError> {
        if !self.valid() {
            return Err(FeedError::Malformed);
        }
        let artists = self
            .artists
            .iter()
            .map(|artist| {
                let releases = artist
                    .releases
                    .iter()
                    .map(|release| {
                        Value::Array(vec![
                            Value::Bytes(release.release.as_bytes().to_vec()),
                            Value::Bytes(release.manifest_hash.as_bytes().to_vec()),
                            Value::Uint(release.version),
                            Value::Uint(release.release_at.0),
                            Value::Text(release.title.clone()),
                            Value::Array(release.tags.iter().cloned().map(Value::Text).collect()),
                        ])
                    })
                    .collect();
                Value::Array(vec![
                    Value::Bytes(artist.artist.as_bytes().to_vec()),
                    Value::Text(artist.name.clone()),
                    Value::Array(releases),
                ])
            })
            .collect();
        let mut top = vec![Value::Array(artists)];
        if let Some(profile) = &self.profile {
            top.push(Value::Array(vec![
                Value::Text(profile.name.clone()),
                Value::Text(profile.description.clone()),
                Value::Text(profile.contact.clone()),
            ]));
        }
        let body = Value::Array(top).encode();
        if body.len() as u64 > MAX_BODY_BYTES {
            return Err(FeedError::TooLarge);
        }
        Ok(body)
    }

    /// Reads a catalogue body. Strict: anything over a limit, out of
    /// order, or not exactly in this shape is refused.
    pub fn decode(bytes: &[u8]) -> Result<Self, FeedError> {
        if bytes.len() as u64 > MAX_BODY_BYTES {
            return Err(FeedError::TooLarge);
        }
        let bad = FeedError::Malformed;
        let Ok(Value::Array(top)) = Value::decode(bytes) else {
            return Err(bad);
        };
        // One element from a server that says nothing of itself; two
        // from one that does.
        let (artists, profile) = match top.as_slice() {
            [Value::Array(artists)] => (artists, None),
            [Value::Array(artists), Value::Array(profile)] => {
                let [Value::Text(name), Value::Text(description), Value::Text(contact)] =
                    profile.as_slice()
                else {
                    return Err(bad);
                };
                let profile = ServerProfile {
                    name: name.clone(),
                    description: description.clone(),
                    contact: contact.clone(),
                };
                (artists, Some(profile))
            }
            _ => return Err(bad),
        };
        let artists = artists
            .iter()
            .map(|artist| {
                let Value::Array(fields) = artist else {
                    return Err(bad);
                };
                let [Value::Bytes(id), Value::Text(name), Value::Array(releases)] =
                    fields.as_slice()
                else {
                    return Err(bad);
                };
                let releases = releases
                    .iter()
                    .map(|release| {
                        let Value::Array(fields) = release else {
                            return Err(bad);
                        };
                        let [Value::Bytes(id), Value::Bytes(manifest), Value::Uint(version), Value::Uint(release_at), Value::Text(title), Value::Array(tags)] =
                            fields.as_slice()
                        else {
                            return Err(bad);
                        };
                        let tags = tags
                            .iter()
                            .map(|tag| match tag {
                                Value::Text(tag) => Ok(tag.clone()),
                                _ => Err(bad),
                            })
                            .collect::<Result<_, _>>()?;
                        Ok(CatalogueRelease {
                            release: ReleaseId::from_bytes(
                                id.as_slice().try_into().map_err(|_| bad)?,
                            ),
                            manifest_hash: Blake3Hash::from_bytes(
                                manifest.as_slice().try_into().map_err(|_| bad)?,
                            ),
                            version: *version,
                            release_at: Timestamp(*release_at),
                            title: title.clone(),
                            tags,
                        })
                    })
                    .collect::<Result<_, _>>()?;
                Ok(CatalogueArtist {
                    artist: ArtistId::from_bytes(id.as_slice().try_into().map_err(|_| bad)?),
                    name: name.clone(),
                    releases,
                })
            })
            .collect::<Result<_, _>>()?;
        let catalogue = Catalogue { artists, profile };
        if catalogue.valid() {
            Ok(catalogue)
        } else {
            Err(bad)
        }
    }

    /// The entry for a release, if the catalogue lists it.
    pub fn find(&self, artist: &ArtistId, release: &ReleaseId) -> Option<&CatalogueRelease> {
        let at = self
            .artists
            .binary_search_by_key(artist, |entry| entry.artist)
            .ok()?;
        let releases = &self.artists[at].releases;
        let at = releases
            .binary_search_by_key(release, |entry| entry.release)
            .ok()?;
        Some(&releases[at])
    }
}

/// The request for a feed's head, on ALPN `supersonic/feed/0`:
/// `[kind, key (32 bytes)]`.
pub fn encode_request(kind: FeedKind, key: &PublicKey) -> Vec<u8> {
    Value::Array(vec![
        Value::Uint(kind.number()),
        Value::Bytes(key.as_bytes().to_vec()),
    ])
    .encode()
}

/// The largest encoded request.
pub const MAX_REQUEST_BYTES: usize = 64;

/// Reads a request for a feed's head.
pub fn decode_request(bytes: &[u8]) -> Result<(FeedKind, PublicKey), FeedError> {
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err(FeedError::TooLarge);
    }
    let Ok(Value::Array(items)) = Value::decode(bytes) else {
        return Err(FeedError::Malformed);
    };
    let [Value::Uint(kind), Value::Bytes(key)] = items.as_slice() else {
        return Err(FeedError::Malformed);
    };
    Ok((
        FeedKind::from_number(*kind).ok_or(FeedError::Malformed)?,
        PublicKey::from_bytes(
            key.as_slice()
                .try_into()
                .map_err(|_| FeedError::Malformed)?,
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // TEST-ONLY key from a fixed public seed.
    fn key() -> SecretKey {
        SecretKey::from_seed([0x51; 32])
    }

    fn release(id: u8, title: &str) -> CatalogueRelease {
        CatalogueRelease {
            release: ReleaseId::from_bytes([id; 16]),
            manifest_hash: Blake3Hash::of(&[id]),
            version: 1,
            release_at: Timestamp(1_700_000_000 + u64::from(id)),
            title: title.to_owned(),
            tags: vec!["ambient".to_owned()],
        }
    }

    fn catalogue() -> Catalogue {
        Catalogue {
            artists: vec![
                CatalogueArtist {
                    artist: ArtistId::from_bytes([1; 32]),
                    name: "TEST One".to_owned(),
                    releases: vec![release(1, "First"), release(2, "Second")],
                },
                CatalogueArtist {
                    artist: ArtistId::from_bytes([2; 32]),
                    name: "TEST Two".to_owned(),
                    releases: vec![],
                },
            ],
            profile: None,
        }
    }

    #[test]
    fn a_server_says_what_it_is_and_where_notices_go() {
        let profile = ServerProfile {
            name: "TEST Server".to_owned(),
            description: "A test.\nTwo lines.".to_owned(),
            contact: "mailto:notices@example.org".to_owned(),
        };
        let mut with = catalogue();
        with.profile = Some(profile.clone());
        let body = with.encode().unwrap();
        assert_eq!(Catalogue::decode(&body).unwrap(), with);
        // Without one, the body is as it was before profiles existed.
        let without = catalogue().encode().unwrap();
        assert_eq!(Catalogue::decode(&without).unwrap().profile, None);
        assert_ne!(body, without);

        let refused = |edit: &dyn Fn(&mut ServerProfile)| {
            let mut changed = catalogue();
            let mut bad = profile.clone();
            edit(&mut bad);
            changed.profile = Some(bad);
            changed.encode().is_err()
        };
        assert!(refused(&|p| p.name = String::new()));
        assert!(refused(&|p| p.name = "two\nlines".to_owned()));
        assert!(refused(
            &|p| p.description = "x".repeat(MAX_DESCRIPTION_BYTES + 1)
        ));
        assert!(refused(&|p| p.description = "a\u{7}bell".to_owned()));
        assert!(refused(&|p| p.contact = String::new()));
        assert!(!refused(&|p| p.description = String::new()));
    }

    #[test]
    fn a_contact_is_one_address_or_one_https_url() {
        for good in [
            "mailto:a@b.example",
            "https://example.org/notices",
            "https://example.org",
        ] {
            assert!(is_contact(good), "{good}");
        }
        for bad in [
            "",
            "a@b.example",
            "mailto:",
            "mailto:nobody",
            "mailto:a@b",
            "mailto:a@b.example?subject=x",
            "mailto:a@b.example, c@d.example",
            "mailto:a@b@c.example",
            "http://example.org",
            "https://",
            "https:///path",
            "https://example.org/a b",
            "javascript:alert(1)",
        ] {
            assert!(!is_contact(bad), "{bad}");
        }
        assert!(!is_contact(&format!(
            "https://example.org/{}",
            "x".repeat(256)
        )));
        // As typed: a bare address is mail.
        assert_eq!(
            contact_from(" notices@example.org ").as_deref(),
            Some("mailto:notices@example.org")
        );
        assert_eq!(
            contact_from("https://example.org/n").as_deref(),
            Some("https://example.org/n")
        );
        assert_eq!(contact_from("http://example.org"), None);
        assert_eq!(contact_from("nobody"), None);
    }

    #[test]
    fn a_catalogue_is_signed_carried_and_read() {
        let catalogue = catalogue();
        let body = catalogue.encode().unwrap();
        let signed = SignedFeedHead::sign(
            &key(),
            FeedKind::Catalogue,
            7,
            Timestamp(1_800_000_000),
            &body,
        )
        .unwrap();
        let read = SignedFeedHead::decode(&signed.encode()).unwrap();
        assert_eq!(read, signed);
        assert_eq!(read.head().key, key().public());
        assert_eq!(read.head().sequence, 7);
        assert_eq!(read.head().kind, FeedKind::Catalogue);
        read.check_body(&body).unwrap();
        assert_eq!(Catalogue::decode(&body).unwrap(), catalogue);
        let found = catalogue
            .find(
                &ArtistId::from_bytes([1; 32]),
                &ReleaseId::from_bytes([2; 16]),
            )
            .unwrap();
        assert_eq!(found.title, "Second");
        assert!(catalogue
            .find(
                &ArtistId::from_bytes([2; 32]),
                &ReleaseId::from_bytes([2; 16])
            )
            .is_none());
        // An empty catalogue is one too.
        let empty = Catalogue::default().encode().unwrap();
        assert_eq!(Catalogue::decode(&empty).unwrap(), Catalogue::default());
    }

    #[test]
    fn a_head_that_was_touched_or_names_another_body_is_refused() {
        let body = catalogue().encode().unwrap();
        let signed =
            SignedFeedHead::sign(&key(), FeedKind::Catalogue, 1, Timestamp(5), &body).unwrap();
        let bytes = signed.encode();
        // Every single-bit change is refused, one way or another.
        for at in 0..bytes.len() {
            let mut changed = bytes.clone();
            changed[at] ^= 1;
            assert!(SignedFeedHead::decode(&changed).is_err(), "byte {at}");
        }
        // Signed by another key under this key's name: the head says who
        // signs, so that is a different feed, and it verifies as that.
        let other = SecretKey::from_seed([0x52; 32]);
        let theirs =
            SignedFeedHead::sign(&other, FeedKind::Catalogue, 1, Timestamp(5), &body).unwrap();
        assert_ne!(theirs.head().key, key().public());
        // Another body.
        let mut more = catalogue();
        more.artists[1].releases.push(release(9, "Sneaked in"));
        assert_eq!(
            signed.check_body(&more.encode().unwrap()),
            Err(FeedError::WrongBody)
        );
        assert_eq!(
            signed.check_body(&body[..body.len() - 1]),
            Err(FeedError::WrongBody)
        );
        // Too large to be a head at all.
        assert_eq!(
            SignedFeedHead::decode(&vec![0; MAX_SIGNED_HEAD_BYTES + 1]),
            Err(FeedError::TooLarge)
        );
    }

    #[test]
    fn a_catalogue_out_of_order_or_over_a_limit_is_refused_both_ways() {
        type Change = Box<dyn Fn(&mut Catalogue)>;
        let cases: Vec<(&str, Change)> = vec![
            ("artists out of order", Box::new(|c| c.artists.swap(0, 1))),
            (
                "an artist twice",
                Box::new(|c| {
                    let again = c.artists[0].clone();
                    c.artists.insert(1, again);
                }),
            ),
            (
                "releases out of order",
                Box::new(|c| c.artists[0].releases.swap(0, 1)),
            ),
            ("an empty name", Box::new(|c| c.artists[0].name.clear())),
            (
                "a name with a line break",
                Box::new(|c| c.artists[0].name = "a\nb".to_owned()),
            ),
            (
                "a title too long",
                Box::new(|c| c.artists[0].releases[0].title = "a".repeat(MAX_TEXT_BYTES + 1)),
            ),
            (
                "too many tags",
                Box::new(|c| c.artists[0].releases[0].tags = vec!["t".to_owned(); MAX_TAGS + 1]),
            ),
            (
                "a tag too long",
                Box::new(|c| c.artists[0].releases[0].tags = vec!["t".repeat(MAX_TAG_BYTES + 1)]),
            ),
        ];
        for (what, change) in cases {
            let mut changed = catalogue();
            change(&mut changed);
            assert_eq!(changed.encode(), Err(FeedError::Malformed), "{what}");
        }
        // Sorting makes a catalogue put together in any order canonical.
        let mut shuffled = catalogue();
        shuffled.artists.swap(0, 1);
        shuffled.artists[1].releases.swap(0, 1);
        shuffled.sort();
        assert_eq!(shuffled, catalogue());
        // Not a catalogue.
        for bytes in [&b""[..], &[0x80], &[0x81, 0x01], &[0xff; 40]] {
            assert!(Catalogue::decode(bytes).is_err());
        }
        // Trailing bytes.
        let mut body = catalogue().encode().unwrap();
        body.push(0);
        assert!(Catalogue::decode(&body).is_err());
    }

    #[test]
    fn requests_round_trip() {
        let request = encode_request(FeedKind::Catalogue, &key().public());
        assert!(request.len() <= MAX_REQUEST_BYTES);
        assert_eq!(
            decode_request(&request),
            Ok((FeedKind::Catalogue, key().public()))
        );
        assert!(decode_request(&[0x82, 0x09, 0x40]).is_err());
        assert!(decode_request(&[0; MAX_REQUEST_BYTES + 1]).is_err());
    }

    proptest! {
        /// Hostile bytes never panic a reader, and what reads writes back
        /// as the same bytes.
        #[test]
        fn readers_take_anything(bytes in proptest::collection::vec(any::<u8>(), 0..600)) {
            let _ = SignedFeedHead::decode(&bytes);
            let _ = decode_request(&bytes);
            if let Ok(catalogue) = Catalogue::decode(&bytes) {
                prop_assert_eq!(catalogue.encode().unwrap(), bytes);
            }
        }
    }
}
