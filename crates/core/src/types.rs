//! Small value types shared across the protocol.

use std::fmt;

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

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self)
            }
        }
    };
}

byte_newtype!(
    /// An Ed25519 public key. Identifies an artist (and, later, a listener
    /// device).
    PublicKey,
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

/// The global name of a release: the artist's key plus the artist-chosen id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReleaseKey {
    /// The artist that owns the release.
    pub artist_pubkey: PublicKey,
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
}
