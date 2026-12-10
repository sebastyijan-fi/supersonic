//! Pairing an artist's device with the artist's origin, and what the
//! device then tells the origin to do (ADR 0022, proposed).
//!
//! An origin is a server the artist runs. It holds none of the artist's
//! keys. It serves what the artist's device hands it, and it is the
//! artist's device that signs. Pairing is how the origin learns which
//! device that is:
//!
//! 1. The origin shows a **one-time code** to whoever started it.
//! 2. The artist's device connects to the origin (by its key, so the
//!    connection cannot be to anyone else) and sends the code, the
//!    artist's identity, and a statement signed by the artist's current
//!    signing key: "this device speaks for this artist to this origin".
//! 3. From then on the origin does what that device says about that
//!    artist: fetch a release, take a revocation, take a new profile.
//!
//! The code shows that the device's owner is the server's owner. The
//! signature shows that the device's owner is the artist. Without the
//! second, whoever saw the code could make the server an origin for any
//! artist and have it answer for that artist's revocations.
//!
//! No I/O here; the clock and the randomness are passed in.

use crate::cbor::Value;
use crate::domain::Domain;
use crate::identity::MAX_CHAIN_MESSAGE_BYTES;

/// Largest endorsement list in a request, in bytes.
const MAX_ENDORSEMENT_LIST_BYTES: usize = crate::identity::MAX_ENDORSEMENT_LIST_BYTES as usize;
use crate::keys::{self, SecretKey};
use crate::revocation::MAX_REVOCATION_BYTES;
use crate::types::{ArtistId, Blake3Hash, PublicKey, Signature, Timestamp};

/// Characters in a pairing code: 60 bits.
pub const CODE_CHARS: usize = 12;
/// How long a code can be used, in seconds.
pub const CODE_TTL_SECS: u64 = 15 * 60;
/// How many wrong codes an offer takes before it is void.
pub const CODE_MAX_ATTEMPTS: u32 = 5;
/// Largest request, in bytes: a chain message and some.
pub const MAX_REQUEST_BYTES: usize = MAX_CHAIN_MESSAGE_BYTES + 4096;
/// Largest answer, in bytes.
pub const MAX_ANSWER_BYTES: usize = 1024;
/// Longest address text in a request, in bytes.
pub const MAX_ADDRESS_BYTES: usize = 2048;
/// Longest explanation in an answer, in bytes.
pub const MAX_DETAIL_BYTES: usize = 256;
/// Longest version text in a health answer, in bytes.
pub const MAX_VERSION_BYTES: usize = 64;

/// Crockford's base 32: no I, L, O or U.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A code from 32 random bytes (the first 60 bits are used).
pub fn code_from_random(random: &[u8; 32]) -> String {
    let bits = u64::from_be_bytes(random[..8].try_into().expect("eight bytes"));
    (0..CODE_CHARS)
        .map(|n| ALPHABET[((bits >> (59 - 5 * n)) & 31) as usize] as char)
        .collect()
}

/// A code as it is shown: `XXXX-XXXX-XXXX`.
pub fn display_code(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    chars
        .chunks(4)
        .map(|group| group.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

/// A code as a person typed it, made comparable: case, spaces and dashes
/// do not matter, and the letters Crockford's alphabet leaves out are
/// read as the digits they look like. `None` if it is not a code.
pub fn normalize_code(text: &str) -> Option<String> {
    let mut code = String::with_capacity(CODE_CHARS);
    for ch in text.chars() {
        let ch = match ch.to_ascii_uppercase() {
            '-' | ' ' => continue,
            'O' => '0',
            'I' | 'L' => '1',
            ch => ch,
        };
        if !ch.is_ascii() || !ALPHABET.contains(&(ch as u8)) || code.len() == CODE_CHARS {
            return None;
        }
        code.push(ch);
    }
    (code.len() == CODE_CHARS).then_some(code)
}

/// Compares two normalized codes in time that does not depend on where
/// they differ.
fn codes_equal(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// An origin's standing offer to pair: one code, for a while, for a few
/// attempts, for one use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingOffer {
    code: String,
    until: Timestamp,
    attempts_left: u32,
}

impl PairingOffer {
    /// A new offer from 32 random bytes, open until `now` +
    /// [`CODE_TTL_SECS`].
    pub fn new(random: &[u8; 32], now: Timestamp) -> Self {
        Self {
            code: code_from_random(random),
            until: Timestamp(now.0.saturating_add(CODE_TTL_SECS)),
            attempts_left: CODE_MAX_ATTEMPTS,
        }
    }

    /// As [`PairingOffer::new`], open for `ttl_secs`.
    pub fn lasting(random: &[u8; 32], now: Timestamp, ttl_secs: u64) -> Self {
        Self {
            until: Timestamp(now.0.saturating_add(ttl_secs)),
            ..Self::new(random, now)
        }
    }

    /// The code, to show to whoever started the origin.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Whether the offer can still be taken up at `now`.
    pub fn is_open(&self, now: Timestamp) -> bool {
        self.attempts_left > 0 && now < self.until
    }

    /// Whether `text` is the code. A wrong code uses up an attempt; so
    /// does anything that is not a code at all. Checking does not close
    /// the offer: the caller does that with [`PairingOffer::close`] once
    /// everything else about the request has been checked, so that a
    /// request with the right code and a bad signature does not lock the
    /// artist out, and still cannot be repeated without limit.
    pub fn check(&mut self, text: &str, now: Timestamp) -> bool {
        if !self.is_open(now) {
            return false;
        }
        self.attempts_left -= 1;
        normalize_code(text).is_some_and(|given| codes_equal(&given, &self.code))
    }

    /// Ends the offer: the code has been used.
    pub fn close(&mut self) {
        self.attempts_left = 0;
    }
}

/// The bytes a pairing statement signs over: which origin, which device,
/// which artist. All three, so that a statement made for one origin or
/// one device is no use to another.
fn statement(origin: &PublicKey, device: &PublicKey, artist: &ArtistId) -> Vec<u8> {
    Value::Array(vec![
        Value::Bytes(origin.as_bytes().to_vec()),
        Value::Bytes(device.as_bytes().to_vec()),
        Value::Bytes(artist.as_bytes().to_vec()),
    ])
    .encode()
}

/// Signs "the device with key `device` speaks for `artist` to the origin
/// with key `origin`" with the artist's signing key.
pub fn sign_pairing(
    key: &SecretKey,
    origin: &PublicKey,
    device: &PublicKey,
    artist: &ArtistId,
) -> Signature {
    key.sign(Domain::Pairing, &statement(origin, device, artist))
}

/// Whether `signature` is `signer`'s signature on that statement. Whether
/// `signer` is the artist's current signing key is for the caller to
/// establish from the artist's profile chain.
pub fn pairing_is_signed(
    signer: &PublicKey,
    origin: &PublicKey,
    device: &PublicKey,
    artist: &ArtistId,
    signature: &Signature,
) -> bool {
    let body = statement(origin, device, artist);
    keys::verify(signer, Domain::Pairing, &body, signature).is_ok()
}

/// What an artist's device sends to an origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// "Pair with me." The first request, and the only one an unpaired
    /// device may make.
    Pair {
        /// The code the origin showed.
        code: String,
        /// The artist's identity: a chain message
        /// (`ArtistRecord::to_message`).
        chain: Vec<u8>,
        /// The pairing statement, signed by the artist's current signing
        /// key.
        signature: Signature,
    },
    /// "Fetch this release from me and serve it." Also ahead of its
    /// release date.
    Push {
        /// Hash of the signed manifest.
        manifest: Blake3Hash,
        /// Where to fetch it: the device's own address.
        address: String,
    },
    /// "How far are you with that release?"
    Status {
        /// Hash of the signed manifest.
        manifest: Blake3Hash,
    },
    /// "This release is revoked."
    Revocation {
        /// The signed revocation.
        signed: Vec<u8>,
    },
    /// "The artist's profile has changed."
    Profile {
        /// A chain message.
        chain: Vec<u8>,
    },
    /// "How are you doing?"
    Health,
    /// "This is the endorsement list the artist's profile names." Sent
    /// after a profile that names one: without it the origin cannot tell
    /// which of the things signed by earlier keys still count.
    Endorsements {
        /// The artist.
        artist: ArtistId,
        /// The list, as in the identity spec. May be empty.
        list: Vec<u8>,
    },
}

/// How far an origin is with a release it was told to fetch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushState {
    /// It was never told to, or has forgotten.
    Unknown,
    /// It has been told and is not done.
    Fetching,
    /// It holds every rendition, complete and verified.
    Held,
    /// It gave up, and says why.
    Failed(String),
}

/// What an origin answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Done, or accepted to be done.
    Ok,
    /// Refused.
    Refused(Refusal),
    /// The answer to [`Request::Status`].
    Status(PushState),
    /// The answer to [`Request::Health`].
    Health(Health),
}

/// How an origin is doing, as it tells a device paired with it: what an
/// app shows the artist under "your server".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Health {
    /// The version of the software the origin runs: 1 to 64 bytes.
    pub version: String,
    /// The origin's clock. A clock that is far off serves a release at
    /// the wrong time.
    pub now: Timestamp,
    /// When the origin last started.
    pub started_at: Timestamp,
    /// How many releases it holds of the artists the device speaks for.
    pub releases: u64,
    /// How many of those it holds every rendition of, complete.
    pub complete: u64,
    /// How many holders it lists, over all blobs.
    pub holders: u64,
    /// How many announcements wait to be checked.
    pub checks_waiting: u64,
}

/// Why an origin refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The device is not paired for the artist concerned.
    NotPaired,
    /// The code is wrong, used, or out of time, or no pairing is on offer.
    BadCode,
    /// What was sent does not check out (identity, signature, message).
    Invalid,
    /// The origin has too much to do; try again later.
    Busy,
}

/// Why bytes are not a request or an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PairingError {
    /// Longer than the limit for its kind.
    #[error("the message is too large")]
    TooLarge,
    /// Not the canonical encoding of a message this version knows, or a
    /// field in it is over its limit.
    #[error("the message is malformed")]
    Malformed,
}

fn text_ok(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}

fn hash_of(value: &Value) -> Result<Blake3Hash, PairingError> {
    match value {
        Value::Bytes(bytes) => <[u8; 32]>::try_from(bytes.as_slice())
            .map(Blake3Hash::from_bytes)
            .map_err(|_| PairingError::Malformed),
        _ => Err(PairingError::Malformed),
    }
}

impl Request {
    /// The canonical encoding. `None` if a field is over its limit.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let hash = |hash: &Blake3Hash| Value::Bytes(hash.as_bytes().to_vec());
        let value = match self {
            Request::Pair {
                code,
                chain,
                signature,
            } => Value::Array(vec![
                Value::Uint(0),
                Value::Text(code.clone()),
                Value::Bytes(chain.clone()),
                Value::Bytes(signature.as_bytes().to_vec()),
            ]),
            Request::Push { manifest, address } => Value::Array(vec![
                Value::Uint(1),
                hash(manifest),
                Value::Text(address.clone()),
            ]),
            Request::Status { manifest } => Value::Array(vec![Value::Uint(2), hash(manifest)]),
            Request::Revocation { signed } => {
                Value::Array(vec![Value::Uint(3), Value::Bytes(signed.clone())])
            }
            Request::Profile { chain } => {
                Value::Array(vec![Value::Uint(4), Value::Bytes(chain.clone())])
            }
            Request::Health => Value::Array(vec![Value::Uint(5)]),
            Request::Endorsements { artist, list } => Value::Array(vec![
                Value::Uint(6),
                Value::Bytes(artist.as_bytes().to_vec()),
                Value::Bytes(list.clone()),
            ]),
        };
        let bytes = value.encode();
        (Request::decode(&bytes).as_ref() == Ok(self)).then_some(bytes)
    }

    /// Reads a request, checking every limit. What the request carries
    /// (a chain, a revocation) is not checked here.
    pub fn decode(bytes: &[u8]) -> Result<Self, PairingError> {
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(PairingError::TooLarge);
        }
        let Ok(Value::Array(items)) = Value::decode(bytes) else {
            return Err(PairingError::Malformed);
        };
        let chain_ok = |chain: &[u8]| !chain.is_empty() && chain.len() <= MAX_CHAIN_MESSAGE_BYTES;
        match items.as_slice() {
            [Value::Uint(0), Value::Text(code), Value::Bytes(chain), Value::Bytes(signature)]
                if text_ok(code, 64) && chain_ok(chain) =>
            {
                let signature = <[u8; 64]>::try_from(signature.as_slice())
                    .map_err(|_| PairingError::Malformed)?;
                Ok(Request::Pair {
                    code: code.clone(),
                    chain: chain.clone(),
                    signature: Signature::from_bytes(signature),
                })
            }
            [Value::Uint(1), manifest, Value::Text(address)]
                if text_ok(address, MAX_ADDRESS_BYTES) =>
            {
                Ok(Request::Push {
                    manifest: hash_of(manifest)?,
                    address: address.clone(),
                })
            }
            [Value::Uint(2), manifest] => Ok(Request::Status {
                manifest: hash_of(manifest)?,
            }),
            [Value::Uint(3), Value::Bytes(signed)]
                if !signed.is_empty() && signed.len() <= MAX_REVOCATION_BYTES =>
            {
                Ok(Request::Revocation {
                    signed: signed.clone(),
                })
            }
            [Value::Uint(4), Value::Bytes(chain)] if chain_ok(chain) => Ok(Request::Profile {
                chain: chain.clone(),
            }),
            [Value::Uint(5)] => Ok(Request::Health),
            [Value::Uint(6), Value::Bytes(artist), Value::Bytes(list)]
                if list.len() <= MAX_ENDORSEMENT_LIST_BYTES =>
            {
                let artist =
                    <[u8; 32]>::try_from(artist.as_slice()).map_err(|_| PairingError::Malformed)?;
                Ok(Request::Endorsements {
                    artist: ArtistId::from_bytes(artist),
                    list: list.clone(),
                })
            }
            _ => Err(PairingError::Malformed),
        }
    }
}

impl Answer {
    /// The canonical encoding. An explanation longer than
    /// [`MAX_DETAIL_BYTES`], or with control characters, is cut or
    /// cleaned to fit.
    pub fn encode(&self) -> Vec<u8> {
        let items = match self {
            Answer::Ok => vec![Value::Uint(0)],
            Answer::Refused(why) => vec![
                Value::Uint(1),
                Value::Uint(match why {
                    Refusal::NotPaired => 0,
                    Refusal::BadCode => 1,
                    Refusal::Invalid => 2,
                    Refusal::Busy => 3,
                }),
            ],
            Answer::Status(state) => {
                let (code, detail) = match state {
                    PushState::Unknown => (0, String::new()),
                    PushState::Fetching => (1, String::new()),
                    PushState::Held => (2, String::new()),
                    PushState::Failed(why) => {
                        let mut clean: String = why.chars().filter(|ch| !ch.is_control()).collect();
                        while clean.len() > MAX_DETAIL_BYTES {
                            clean.pop();
                        }
                        (3, clean)
                    }
                };
                vec![Value::Uint(2), Value::Uint(code), Value::Text(detail)]
            }
            Answer::Health(health) => {
                let mut version: String = health
                    .version
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .collect();
                while version.len() > MAX_VERSION_BYTES {
                    version.pop();
                }
                if version.is_empty() {
                    version.push('?');
                }
                vec![
                    Value::Uint(3),
                    Value::Text(version),
                    Value::Uint(health.now.0),
                    Value::Uint(health.started_at.0),
                    Value::Uint(health.releases),
                    Value::Uint(health.complete),
                    Value::Uint(health.holders),
                    Value::Uint(health.checks_waiting),
                ]
            }
        };
        Value::Array(items).encode()
    }

    /// Reads an answer.
    pub fn decode(bytes: &[u8]) -> Result<Self, PairingError> {
        if bytes.len() > MAX_ANSWER_BYTES {
            return Err(PairingError::TooLarge);
        }
        let Ok(Value::Array(items)) = Value::decode(bytes) else {
            return Err(PairingError::Malformed);
        };
        match items.as_slice() {
            [Value::Uint(0)] => Ok(Answer::Ok),
            [Value::Uint(1), Value::Uint(why)] => Ok(Answer::Refused(match why {
                0 => Refusal::NotPaired,
                1 => Refusal::BadCode,
                2 => Refusal::Invalid,
                3 => Refusal::Busy,
                _ => return Err(PairingError::Malformed),
            })),
            [Value::Uint(2), Value::Uint(state), Value::Text(detail)] => {
                let plain =
                    detail.len() <= MAX_DETAIL_BYTES && !detail.chars().any(char::is_control);
                Ok(Answer::Status(match (state, detail.is_empty()) {
                    (0, true) => PushState::Unknown,
                    (1, true) => PushState::Fetching,
                    (2, true) => PushState::Held,
                    (3, _) if plain => PushState::Failed(detail.clone()),
                    _ => return Err(PairingError::Malformed),
                }))
            }
            [Value::Uint(3), Value::Text(version), Value::Uint(now), Value::Uint(started_at), Value::Uint(releases), Value::Uint(complete), Value::Uint(holders), Value::Uint(checks_waiting)]
                if text_ok(version, MAX_VERSION_BYTES) =>
            {
                Ok(Answer::Health(Health {
                    version: version.clone(),
                    now: Timestamp(*now),
                    started_at: Timestamp(*started_at),
                    releases: *releases,
                    complete: *complete,
                    holders: *holders,
                    checks_waiting: *checks_waiting,
                }))
            }
            _ => Err(PairingError::Malformed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // TEST-ONLY keys, from fixed public seeds.
    fn key(n: u8) -> SecretKey {
        SecretKey::from_seed([n; 32])
    }

    const T0: Timestamp = Timestamp(1_800_000_000);

    #[test]
    fn a_code_is_twelve_unambiguous_characters() {
        let code = code_from_random(&[0xff; 32]);
        assert_eq!(code, "ZZZZZZZZZZZZ");
        assert_eq!(code_from_random(&[0; 32]), "000000000000");
        let mut random = [0u8; 32];
        random[..8].copy_from_slice(&0x0123_4567_89ab_cdefu64.to_be_bytes());
        let code = code_from_random(&random);
        assert_eq!(code.len(), CODE_CHARS);
        assert!(code.bytes().all(|ch| ALPHABET.contains(&ch)));
        // Only the first 60 bits count.
        random[7] ^= 0x0f;
        assert_eq!(code_from_random(&random), code);
        random[7] ^= 0x10;
        assert_ne!(code_from_random(&random), code);

        assert_eq!(display_code("0123456789AB"), "0123-4567-89AB");
        // However it is typed.
        for typed in [
            "0123-4567-89AB",
            "0123456789ab",
            " o123 4567 89ab ",
            "0L23-4567-89AB",
            "OI23-4567-89AB",
        ] {
            assert_eq!(
                normalize_code(typed).as_deref(),
                Some("0123456789AB"),
                "{typed}"
            );
        }
        for not_a_code in [
            "",
            "0123-4567-89A",
            "0123-4567-89ABC",
            "0123-4567-89AU",
            "0123-4567-89Aé",
        ] {
            assert_eq!(normalize_code(not_a_code), None, "{not_a_code}");
        }
    }

    #[test]
    fn an_offer_is_for_a_while_and_a_few_attempts() {
        let mut offer = PairingOffer::new(&[7; 32], T0);
        let code = offer.code().to_owned();
        assert!(offer.is_open(T0));
        assert!(!offer.check("0000-0000-0000", T0));
        assert!(!offer.check("not a code", T0));
        assert!(offer.check(&display_code(&code).to_lowercase(), T0));
        // The caller decides when it is used up.
        assert!(offer.check(&code, T0));
        offer.close();
        assert!(!offer.is_open(T0));
        assert!(!offer.check(&code, T0));

        // Five attempts, right or wrong, and it is void.
        let mut offer = PairingOffer::new(&[7; 32], T0);
        for _ in 0..CODE_MAX_ATTEMPTS {
            assert!(!offer.check("1111-1111-1111", T0));
        }
        assert!(!offer.check(&code, T0));

        // Out of time.
        let mut offer = PairingOffer::new(&[7; 32], T0);
        let late = Timestamp(T0.0 + CODE_TTL_SECS);
        assert!(offer.is_open(Timestamp(late.0 - 1)));
        assert!(!offer.is_open(late));
        assert!(!offer.check(&code, late));
    }

    #[test]
    fn a_pairing_statement_is_for_one_origin_one_device_one_artist() {
        let artist_key = key(1);
        let (origin, device) = (key(2).public(), key(3).public());
        let artist = ArtistId::from_bytes([9; 32]);
        let signature = sign_pairing(&artist_key, &origin, &device, &artist);
        let signer = artist_key.public();
        assert!(pairing_is_signed(
            &signer, &origin, &device, &artist, &signature
        ));

        let other = key(4).public();
        let other_artist = ArtistId::from_bytes([8; 32]);
        assert!(!pairing_is_signed(
            &signer, &other, &device, &artist, &signature
        ));
        assert!(!pairing_is_signed(
            &signer, &origin, &other, &artist, &signature
        ));
        assert!(!pairing_is_signed(
            &signer, &device, &origin, &artist, &signature
        ));
        assert!(!pairing_is_signed(
            &signer,
            &origin,
            &device,
            &other_artist,
            &signature
        ));
        assert!(!pairing_is_signed(
            &other, &origin, &device, &artist, &signature
        ));
    }

    #[test]
    fn requests_and_answers_have_one_encoding() {
        let hash = Blake3Hash::of(b"a manifest");
        let requests = [
            Request::Pair {
                code: "0123-4567-89AB".into(),
                chain: vec![1, 2, 3],
                signature: Signature::from_bytes([5; 64]),
            },
            Request::Push {
                manifest: hash,
                address: "aa@192.0.2.7:4433".into(),
            },
            Request::Status { manifest: hash },
            Request::Revocation {
                signed: vec![9; MAX_REVOCATION_BYTES],
            },
            Request::Profile {
                chain: vec![4; 100],
            },
        ];
        for request in requests {
            let bytes = request.encode().unwrap();
            assert_eq!(Request::decode(&bytes), Ok(request));
        }
        let unsendable = [
            Request::Pair {
                code: String::new(),
                chain: vec![1],
                signature: Signature::from_bytes([5; 64]),
            },
            Request::Pair {
                code: "x".into(),
                chain: vec![],
                signature: Signature::from_bytes([5; 64]),
            },
            Request::Push {
                manifest: hash,
                address: "a\nb".into(),
            },
            Request::Push {
                manifest: hash,
                address: "a".repeat(MAX_ADDRESS_BYTES + 1),
            },
            Request::Revocation {
                signed: vec![9; MAX_REVOCATION_BYTES + 1],
            },
            Request::Revocation { signed: vec![] },
            Request::Profile { chain: vec![] },
        ];
        for request in unsendable {
            assert_eq!(request.encode(), None, "{request:?}");
        }
        assert_eq!(
            Request::decode(&vec![0; MAX_REQUEST_BYTES + 1]),
            Err(PairingError::TooLarge)
        );
        // The largest chain there can be fits a request.
        let largest = Request::Profile {
            chain: vec![0; MAX_CHAIN_MESSAGE_BYTES],
        };
        assert!(largest.encode().unwrap().len() <= MAX_REQUEST_BYTES);

        let answers = [
            Answer::Ok,
            Answer::Refused(Refusal::NotPaired),
            Answer::Refused(Refusal::BadCode),
            Answer::Refused(Refusal::Invalid),
            Answer::Refused(Refusal::Busy),
            Answer::Status(PushState::Unknown),
            Answer::Status(PushState::Fetching),
            Answer::Status(PushState::Held),
            Answer::Status(PushState::Failed("no source".into())),
            Answer::Status(PushState::Failed(String::new())),
            Answer::Health(Health {
                version: "0.1.0".into(),
                now: Timestamp(u64::MAX),
                started_at: Timestamp(0),
                releases: 3,
                complete: 2,
                holders: 40,
                checks_waiting: 1,
            }),
        ];
        assert_eq!(
            Request::decode(&Request::Health.encode().unwrap()),
            Ok(Request::Health)
        );
        for list in [vec![], vec![7; 64]] {
            let request = Request::Endorsements {
                artist: ArtistId::from_bytes([3; 32]),
                list,
            };
            let bytes = request.encode().unwrap();
            assert_eq!(Request::decode(&bytes), Ok(request));
        }
        let too_long = Request::Endorsements {
            artist: ArtistId::from_bytes([3; 32]),
            list: vec![0; MAX_ENDORSEMENT_LIST_BYTES + 1],
        };
        assert_eq!(too_long.encode(), None);
        for answer in answers {
            let bytes = answer.encode();
            assert!(bytes.len() <= MAX_ANSWER_BYTES);
            assert_eq!(Answer::decode(&bytes), Ok(answer));
        }
        // A long or odd explanation is made to fit.
        let long = Answer::Status(PushState::Failed(format!("line\n{}", "é".repeat(400))));
        let Ok(Answer::Status(PushState::Failed(shown))) = Answer::decode(&long.encode()) else {
            panic!("did not decode");
        };
        assert!(shown.starts_with("lineé") && shown.len() <= MAX_DETAIL_BYTES);
        // A state with an explanation it should not have.
        let odd = Value::Array(vec![
            Value::Uint(2),
            Value::Uint(2),
            Value::Text("x".into()),
        ]);
        assert_eq!(Answer::decode(&odd.encode()), Err(PairingError::Malformed));
    }

    proptest! {
        /// No input makes the decoders panic, and whatever decodes
        /// encodes back to the same bytes.
        #[test]
        fn decoding_is_total_and_canonical(bytes in proptest::collection::vec(any::<u8>(), 0..400)) {
            if let Ok(request) = Request::decode(&bytes) {
                prop_assert_eq!(request.encode(), Some(bytes.clone()));
            }
            if let Ok(answer) = Answer::decode(&bytes) {
                prop_assert_eq!(answer.encode(), bytes);
            }
        }

        /// Every code survives being shown and typed back, and no other
        /// code is taken for it.
        #[test]
        fn codes_round_trip(random in any::<[u8; 32]>(), other in any::<[u8; 32]>()) {
            let code = code_from_random(&random);
            prop_assert_eq!(normalize_code(&display_code(&code)), Some(code.clone()));
            let mut offer = PairingOffer::new(&random, T0);
            let another = code_from_random(&other);
            prop_assert_eq!(offer.check(&another, T0), another == code);
        }
    }
}
