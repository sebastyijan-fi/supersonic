//! Small value types shared across the protocol.

use std::fmt;

/// A string that is not the hex encoding of a value of the expected length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a hex string of the expected length")]
pub struct ParseHexError;

macro_rules! byte_newtype {
    ($(#[$meta:meta])* $name:ident, $len:expr) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name([u8; $len]);

        impl $name {
            /// Length in bytes.
            pub const LEN: usize = $len;

            /// Wraps raw bytes.
            pub const fn from_bytes(bytes: [u8; $len]) -> Self {
                Self(bytes)
            }

            /// The raw bytes.
            pub const fn as_bytes(&self) -> &[u8; $len] {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                for byte in &self.0 {
                    write!(f, "{byte:02x}")?;
                }
                Ok(())
            }
        }

        impl std::str::FromStr for $name {
            type Err = ParseHexError;

            /// Parses the lowercase or uppercase hex form printed by
            /// `Display`.
            fn from_str(s: &str) -> Result<Self, ParseHexError> {
                let s = s.as_bytes();
                if s.len() != 2 * $len {
                    return Err(ParseHexError);
                }
                let mut bytes = [0u8; $len];
                for (byte, pair) in bytes.iter_mut().zip(s.chunks_exact(2)) {
                    let digit = |c: u8| (c as char).to_digit(16).ok_or(ParseHexError);
                    *byte = (digit(pair[0])? * 16 + digit(pair[1])?) as u8;
                }
                Ok(Self(bytes))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self)
            }
        }
    };
}

byte_newtype!(
    /// An Ed25519 public key: of a key that signs for an artist, or of a
    /// device. An artist is not a key but an [`ArtistId`].
    PublicKey,
    32
);
byte_newtype!(
    /// Identifies an artist, for good: the tagged hash of the artist's
    /// signed genesis document (ADR 0017). Keys come and go; this does not
    /// change.
    ArtistId,
    32
);
byte_newtype!(
    /// An Ed25519 signature.
    Signature,
    64
);
byte_newtype!(
    /// A BLAKE3 hash: a blob root, or the hash of a signed message.
    Blake3Hash,
    32
);
byte_newtype!(
    /// Identifies a release within one artist's namespace. Opaque bytes
    /// chosen by the artist; globally a release is named by a [`ReleaseKey`].
    ReleaseId,
    16
);
byte_newtype!(
    /// Identifies a track within a release. Stable across versions of the
    /// release, so plays can be attributed to the same track.
    TrackId,
    16
);

impl Blake3Hash {
    /// BLAKE3 hash of `data`.
    pub fn of(data: &[u8]) -> Self {
        Self(*blake3::hash(data).as_bytes())
    }
}

/// The global name of a release: the artist plus the artist-chosen id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReleaseKey {
    /// The artist that owns the release.
    pub artist_id: ArtistId,
    /// The artist-chosen release id.
    pub release_id: ReleaseId,
}

/// A point in time: whole seconds since the Unix epoch, UTC.
///
/// Core never reads a clock. Every time-dependent function takes the current
/// time as an argument (ADR 0004).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Timestamp(pub u64);

impl Timestamp {
    /// Seconds elapsed from `earlier` to `self`, or zero if `earlier` is not
    /// actually earlier.
    pub const fn saturating_since(self, earlier: Timestamp) -> u64 {
        self.0.saturating_sub(earlier.0)
    }

    /// Seconds elapsed from `earlier` to `self`, or `None` if `earlier` is
    /// in fact later: the clock went backwards, and no age can be stated.
    pub const fn checked_since(self, earlier: Timestamp) -> Option<u64> {
        self.0.checked_sub(earlier.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let id = ReleaseId::from_bytes([0xab; 16]);
        assert_eq!(id.to_string(), "ab".repeat(16));
        assert_eq!(id.to_string().parse(), Ok(id));
        assert_eq!("AB".repeat(16).parse(), Ok(id));
        assert_eq!("ab".repeat(15).parse::<ReleaseId>(), Err(ParseHexError));
        assert_eq!("zz".repeat(16).parse::<ReleaseId>(), Err(ParseHexError));
        assert_eq!("+1".repeat(16).parse::<ReleaseId>(), Err(ParseHexError));
    }
}
