//! What an operator's app says to the server it runs, and what an
//! invited artist says to join it: `docs/spec/origin.md`, section 7.
//!
//! These travel on the same stream as the pairing messages
//! ([`crate::pairing`]), with tags from 16 up, so that neither can be
//! taken for the other. Nothing here is signed: who is asking is the
//! network key the transport authenticated.

use crate::cbor::Value;
use crate::feed::ServerProfile;
use crate::identity::MAX_CHAIN_MESSAGE_BYTES;
use crate::types::{ArtistId, Blake3Hash, Signature, Timestamp};

/// How long an operator code is good for: a day.
pub const OPERATOR_CODE_TTL_SECS: u64 = 24 * 60 * 60;
/// How long an invite is good for unless its operator says otherwise.
pub const INVITE_TTL_SECS: u64 = 14 * 24 * 60 * 60;
/// The longest an invite may be good for: 90 days.
pub const MAX_INVITE_TTL_SECS: u64 = 90 * 24 * 60 * 60;
/// The most invites a server keeps, open and used together.
pub const MAX_INVITES: usize = 256;
/// The most operator keys a server accepts.
pub const MAX_OPERATORS: usize = 8;
/// The most bytes in the note on an invite.
pub const MAX_NOTE_BYTES: usize = 256;
/// The most bytes in a request.
pub const MAX_REQUEST_BYTES: usize = MAX_CHAIN_MESSAGE_BYTES + 4096;
/// The most bytes in an answer.
pub const MAX_ANSWER_BYTES: usize = 64 * 1024;
/// The most artists an overview lists.
pub const MAX_OVERVIEW_ARTISTS: usize = 256;

/// An invite's secret: 256 random bits. Whoever presents it first joins.
pub type Token = [u8; 32];

/// What names an invite to its operator: the first 8 bytes of the
/// BLAKE3 hash of its token. The server keeps the hash, not the token.
pub type InviteId = [u8; 8];

/// The id of the invite with this token.
pub fn invite_id(token: &Token) -> InviteId {
    let hash = Blake3Hash::of(token);
    hash.as_bytes()[..8].try_into().expect("8 of 32 bytes")
}

/// What is said to a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// "I run you": makes the asking key an operator. The only request
    /// that needs the operator code.
    PairOperator {
        /// The code the server printed.
        code: String,
    },
    /// Operator: "say this of yourself."
    SetProfile(ServerProfile),
    /// Operator: "make an invite."
    CreateInvite {
        /// For the operator's own memory; shown to nobody else. May be
        /// empty.
        note: String,
        /// The most the invited artist may store, in bytes; 0 for no
        /// limit. Recorded now, enforced later.
        quota_bytes: u64,
        /// How long it is good for, in seconds.
        ttl_secs: u64,
    },
    /// Operator: "which invites are there?"
    Invites,
    /// Operator: "that invite is void."
    RevokeInvite {
        /// Which.
        id: InviteId,
    },
    /// Operator: "how are you, and whom do you host?"
    Overview,
    /// An artist's device: "I was invited." As pairing, with a token in
    /// place of the code.
    Redeem {
        /// The invite's secret.
        token: Token,
        /// The artist's identity: a chain message.
        chain: Vec<u8>,
        /// The pairing statement ([`crate::pairing::sign_pairing`]),
        /// signed by the artist's current signing key.
        signature: Signature,
    },
}

/// An invite, as its operator sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteInfo {
    /// What names it.
    pub id: InviteId,
    /// The operator's note.
    pub note: String,
    /// The quota it carries; 0 for none.
    pub quota_bytes: u64,
    /// Until when it can be used.
    pub expires_at: Timestamp,
    /// Who used it, once somebody has.
    pub redeemed_by: Option<ArtistId>,
}

/// An artist a server hosts, as its operator sees them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedArtist {
    /// Who.
    pub artist: ArtistId,
    /// Their name, or empty if the server holds no profile of theirs.
    pub name: String,
    /// How many releases of theirs the server knows that stand.
    pub releases: u64,
    /// How many of those it holds whole.
    pub complete: u64,
    /// The bytes of audio and artwork those whole ones come to.
    pub bytes: u64,
}

/// How a server is doing, for its operator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overview {
    /// The software's version: 1 to 64 bytes.
    pub version: String,
    /// Its clock.
    pub now: Timestamp,
    /// When it last started.
    pub started_at: Timestamp,
    /// What it says of itself, if anything.
    pub profile: Option<ServerProfile>,
    /// Whom it hosts, ascending by artist id.
    pub artists: Vec<HostedArtist>,
}

/// Why a server refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The asking key is not an operator's.
    NotOperator,
    /// The operator code is wrong, used up or out of time.
    BadCode,
    /// What was sent does not check out.
    Invalid,
    /// The server has too much of this already, or too much to do.
    Busy,
    /// The invite is unknown, used, revoked or out of time.
    BadInvite,
}

/// What a server answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Done.
    Ok,
    /// Refused.
    Refused(Refusal),
    /// The invite made. The token is told once and kept nowhere on the
    /// server.
    Invite {
        /// Its secret.
        token: Token,
        /// Until when it can be used.
        expires_at: Timestamp,
    },
    /// The invites there are.
    Invites(Vec<InviteInfo>),
    /// How the server is doing.
    Overview(Overview),
}

/// Why bytes are not one of these messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OperatorError {
    /// Longer than the limit for its kind.
    #[error("the message is too large")]
    TooLarge,
    /// Not the canonical encoding of a message this version knows, or a
    /// field in it is over its limit.
    #[error("the message is malformed")]
    Malformed,
}

fn note_ok(note: &str) -> bool {
    note.len() <= MAX_NOTE_BYTES && !note.chars().any(char::is_control)
}

fn profile_value(profile: &ServerProfile) -> Vec<Value> {
    vec![
        Value::Text(profile.name.clone()),
        Value::Text(profile.description.clone()),
        Value::Text(profile.contact.clone()),
    ]
}

fn profile_from(fields: &[Value]) -> Result<ServerProfile, OperatorError> {
    let [Value::Text(name), Value::Text(description), Value::Text(contact)] = fields else {
        return Err(OperatorError::Malformed);
    };
    let profile = ServerProfile {
        name: name.clone(),
        description: description.clone(),
        contact: contact.clone(),
    };
    if profile.valid() {
        Ok(profile)
    } else {
        Err(OperatorError::Malformed)
    }
}

fn fixed<const N: usize>(bytes: &[u8]) -> Result<[u8; N], OperatorError> {
    bytes.try_into().map_err(|_| OperatorError::Malformed)
}

impl Request {
    /// The canonical encoding. `None` if a field is over its limit.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let value = match self {
            Request::PairOperator { code } => {
                if code.is_empty() || code.len() > 64 {
                    return None;
                }
                vec![Value::Uint(16), Value::Text(code.clone())]
            }
            Request::SetProfile(profile) => {
                if !profile.valid() {
                    return None;
                }
                let mut fields = vec![Value::Uint(17)];
                fields.extend(profile_value(profile));
                fields
            }
            Request::CreateInvite {
                note,
                quota_bytes,
                ttl_secs,
            } => {
                if !note_ok(note) || *ttl_secs == 0 || *ttl_secs > MAX_INVITE_TTL_SECS {
                    return None;
                }
                vec![
                    Value::Uint(18),
                    Value::Text(note.clone()),
                    Value::Uint(*quota_bytes),
                    Value::Uint(*ttl_secs),
                ]
            }
            Request::Invites => vec![Value::Uint(19)],
            Request::RevokeInvite { id } => vec![Value::Uint(20), Value::Bytes(id.to_vec())],
            Request::Overview => vec![Value::Uint(21)],
            Request::Redeem {
                token,
                chain,
                signature,
            } => {
                if chain.len() > MAX_CHAIN_MESSAGE_BYTES {
                    return None;
                }
                vec![
                    Value::Uint(22),
                    Value::Bytes(token.to_vec()),
                    Value::Bytes(chain.clone()),
                    Value::Bytes(signature.as_bytes().to_vec()),
                ]
            }
        };
        Some(Value::Array(value).encode())
    }

    /// Reads a request. Strict: over a limit or not exactly one of
    /// these is refused.
    pub fn decode(bytes: &[u8]) -> Result<Self, OperatorError> {
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(OperatorError::TooLarge);
        }
        let bad = OperatorError::Malformed;
        let Ok(Value::Array(fields)) = Value::decode(bytes) else {
            return Err(bad);
        };
        let request = match fields.as_slice() {
            [Value::Uint(16), Value::Text(code)] if !code.is_empty() && code.len() <= 64 => {
                Request::PairOperator { code: code.clone() }
            }
            [Value::Uint(17), profile @ ..] => Request::SetProfile(profile_from(profile)?),
            [Value::Uint(18), Value::Text(note), Value::Uint(quota), Value::Uint(ttl)]
                if note_ok(note) && *ttl > 0 && *ttl <= MAX_INVITE_TTL_SECS =>
            {
                Request::CreateInvite {
                    note: note.clone(),
                    quota_bytes: *quota,
                    ttl_secs: *ttl,
                }
            }
            [Value::Uint(19)] => Request::Invites,
            [Value::Uint(20), Value::Bytes(id)] => Request::RevokeInvite { id: fixed(id)? },
            [Value::Uint(21)] => Request::Overview,
            [Value::Uint(22), Value::Bytes(token), Value::Bytes(chain), Value::Bytes(signature)]
                if chain.len() <= MAX_CHAIN_MESSAGE_BYTES =>
            {
                Request::Redeem {
                    token: fixed(token)?,
                    chain: chain.clone(),
                    signature: Signature::from_bytes(fixed(signature)?),
                }
            }
            _ => return Err(bad),
        };
        Ok(request)
    }
}

impl Answer {
    /// The canonical encoding. An overview or a list that is over a
    /// limit is cut to it first.
    pub fn encode(&self) -> Vec<u8> {
        let value = match self {
            Answer::Ok => vec![Value::Uint(0)],
            Answer::Refused(why) => vec![
                Value::Uint(1),
                Value::Uint(match why {
                    Refusal::NotOperator => 0,
                    Refusal::BadCode => 1,
                    Refusal::Invalid => 2,
                    Refusal::Busy => 3,
                    Refusal::BadInvite => 4,
                }),
            ],
            Answer::Invite { token, expires_at } => vec![
                Value::Uint(16),
                Value::Bytes(token.to_vec()),
                Value::Uint(expires_at.0),
            ],
            Answer::Invites(invites) => {
                let invites = invites
                    .iter()
                    .take(MAX_INVITES)
                    .map(|invite| {
                        Value::Array(vec![
                            Value::Bytes(invite.id.to_vec()),
                            Value::Text(invite.note.clone()),
                            Value::Uint(invite.quota_bytes),
                            Value::Uint(invite.expires_at.0),
                            // Empty until somebody used it.
                            Value::Bytes(
                                invite
                                    .redeemed_by
                                    .map(|artist| artist.as_bytes().to_vec())
                                    .unwrap_or_default(),
                            ),
                        ])
                    })
                    .collect();
                vec![Value::Uint(17), Value::Array(invites)]
            }
            Answer::Overview(overview) => {
                let artists = overview
                    .artists
                    .iter()
                    .take(MAX_OVERVIEW_ARTISTS)
                    .map(|artist| {
                        Value::Array(vec![
                            Value::Bytes(artist.artist.as_bytes().to_vec()),
                            Value::Text(artist.name.clone()),
                            Value::Uint(artist.releases),
                            Value::Uint(artist.complete),
                            Value::Uint(artist.bytes),
                        ])
                    })
                    .collect();
                vec![
                    Value::Uint(18),
                    Value::Text(overview.version.clone()),
                    Value::Uint(overview.now.0),
                    Value::Uint(overview.started_at.0),
                    // Empty if the server says nothing of itself.
                    Value::Array(
                        overview
                            .profile
                            .as_ref()
                            .map(profile_value)
                            .unwrap_or_default(),
                    ),
                    Value::Array(artists),
                ]
            }
        };
        Value::Array(value).encode()
    }

    /// Reads an answer.
    pub fn decode(bytes: &[u8]) -> Result<Self, OperatorError> {
        if bytes.len() > MAX_ANSWER_BYTES {
            return Err(OperatorError::TooLarge);
        }
        let bad = OperatorError::Malformed;
        let Ok(Value::Array(fields)) = Value::decode(bytes) else {
            return Err(bad);
        };
        let answer = match fields.as_slice() {
            [Value::Uint(0)] => Answer::Ok,
            [Value::Uint(1), Value::Uint(why)] => Answer::Refused(match why {
                0 => Refusal::NotOperator,
                1 => Refusal::BadCode,
                2 => Refusal::Invalid,
                3 => Refusal::Busy,
                4 => Refusal::BadInvite,
                _ => return Err(bad),
            }),
            [Value::Uint(16), Value::Bytes(token), Value::Uint(expires)] => Answer::Invite {
                token: fixed(token)?,
                expires_at: Timestamp(*expires),
            },
            [Value::Uint(17), Value::Array(invites)] if invites.len() <= MAX_INVITES => {
                let invites = invites
                    .iter()
                    .map(|invite| {
                        let Value::Array(fields) = invite else {
                            return Err(bad);
                        };
                        let [Value::Bytes(id), Value::Text(note), Value::Uint(quota), Value::Uint(expires), Value::Bytes(artist)] =
                            fields.as_slice()
                        else {
                            return Err(bad);
                        };
                        if !note_ok(note) {
                            return Err(bad);
                        }
                        Ok(InviteInfo {
                            id: fixed(id)?,
                            note: note.clone(),
                            quota_bytes: *quota,
                            expires_at: Timestamp(*expires),
                            redeemed_by: if artist.is_empty() {
                                None
                            } else {
                                Some(ArtistId::from_bytes(fixed(artist)?))
                            },
                        })
                    })
                    .collect::<Result<_, _>>()?;
                Answer::Invites(invites)
            }
            [Value::Uint(18), Value::Text(version), Value::Uint(now), Value::Uint(started), Value::Array(profile), Value::Array(artists)]
                if !version.is_empty()
                    && version.len() <= 64
                    && artists.len() <= MAX_OVERVIEW_ARTISTS =>
            {
                let artists = artists
                    .iter()
                    .map(|artist| {
                        let Value::Array(fields) = artist else {
                            return Err(bad);
                        };
                        let [Value::Bytes(id), Value::Text(name), Value::Uint(releases), Value::Uint(complete), Value::Uint(bytes)] =
                            fields.as_slice()
                        else {
                            return Err(bad);
                        };
                        if name.len() > 256 || name.chars().any(char::is_control) {
                            return Err(bad);
                        }
                        Ok(HostedArtist {
                            artist: ArtistId::from_bytes(fixed(id)?),
                            name: name.clone(),
                            releases: *releases,
                            complete: *complete,
                            bytes: *bytes,
                        })
                    })
                    .collect::<Result<_, _>>()?;
                Answer::Overview(Overview {
                    version: version.clone(),
                    now: Timestamp(*now),
                    started_at: Timestamp(*started),
                    profile: if profile.is_empty() {
                        None
                    } else {
                        Some(profile_from(profile)?)
                    },
                    artists,
                })
            }
            _ => return Err(bad),
        };
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> ServerProfile {
        ServerProfile {
            name: "TEST Server".to_owned(),
            description: String::new(),
            contact: "mailto:notices@example.org".to_owned(),
        }
    }

    #[test]
    fn every_request_survives_the_wire() {
        let requests = [
            Request::PairOperator {
                code: "ABCD-EFGH-JKMN".to_owned(),
            },
            Request::SetProfile(profile()),
            Request::CreateInvite {
                note: "for a friend".to_owned(),
                quota_bytes: 5_000_000_000,
                ttl_secs: INVITE_TTL_SECS,
            },
            Request::Invites,
            Request::RevokeInvite { id: [7; 8] },
            Request::Overview,
            Request::Redeem {
                token: [9; 32],
                chain: vec![1, 2, 3],
                signature: Signature::from_bytes([4; 64]),
            },
        ];
        for request in requests {
            let bytes = request.encode().unwrap();
            assert_eq!(Request::decode(&bytes).unwrap(), request);
            // Not a pairing message, and the other way about.
            assert!(crate::pairing::Request::decode(&bytes).is_err());
        }
        let pairing = crate::pairing::Request::Health.encode().unwrap();
        assert!(Request::decode(&pairing).is_err());
    }

    #[test]
    fn every_answer_survives_the_wire() {
        let answers = [
            Answer::Ok,
            Answer::Refused(Refusal::NotOperator),
            Answer::Refused(Refusal::BadInvite),
            Answer::Invite {
                token: [3; 32],
                expires_at: Timestamp(1_800_000_000),
            },
            Answer::Invites(vec![
                InviteInfo {
                    id: [1; 8],
                    note: String::new(),
                    quota_bytes: 0,
                    expires_at: Timestamp(5),
                    redeemed_by: None,
                },
                InviteInfo {
                    id: [2; 8],
                    note: "TEST".to_owned(),
                    quota_bytes: 9,
                    expires_at: Timestamp(6),
                    redeemed_by: Some(ArtistId::from_bytes([8; 32])),
                },
            ]),
            Answer::Overview(Overview {
                version: "0.0.0".to_owned(),
                now: Timestamp(10),
                started_at: Timestamp(1),
                profile: Some(profile()),
                artists: vec![HostedArtist {
                    artist: ArtistId::from_bytes([8; 32]),
                    name: "TEST Artist".to_owned(),
                    releases: 2,
                    complete: 1,
                    bytes: 1234,
                }],
            }),
            Answer::Overview(Overview {
                version: "0.0.0".to_owned(),
                now: Timestamp(10),
                started_at: Timestamp(1),
                profile: None,
                artists: Vec::new(),
            }),
        ];
        for answer in answers {
            assert_eq!(Answer::decode(&answer.encode()).unwrap(), answer);
        }
    }

    #[test]
    fn what_is_over_a_limit_is_not_sent_and_not_read() {
        let long = Request::CreateInvite {
            note: "x".repeat(MAX_NOTE_BYTES + 1),
            quota_bytes: 0,
            ttl_secs: 60,
        };
        assert_eq!(long.encode(), None);
        for ttl in [0, MAX_INVITE_TTL_SECS + 1] {
            let request = Request::CreateInvite {
                note: String::new(),
                quota_bytes: 0,
                ttl_secs: ttl,
            };
            assert_eq!(request.encode(), None);
        }
        let mut bad = profile();
        bad.contact = "nobody".to_owned();
        assert_eq!(Request::SetProfile(bad).encode(), None);
        // A token or an id of the wrong length.
        let short = Value::Array(vec![Value::Uint(20), Value::Bytes(vec![1; 7])]).encode();
        assert_eq!(Request::decode(&short), Err(OperatorError::Malformed));
        assert_eq!(
            Request::decode(&vec![0; MAX_REQUEST_BYTES + 1]),
            Err(OperatorError::TooLarge)
        );
        assert_eq!(invite_id(&[0; 32]).len(), 8);
        assert_ne!(invite_id(&[0; 32]), invite_id(&[1; 32]));
    }
}
