//! Release manifests: the signed description of one version of a release.
//!
//! A [`Manifest`] is the unsigned body (a draft). Signing it produces a
//! [`SignedManifest`], and the only other way to obtain a `SignedManifest`
//! is [`SignedManifest::decode`], which checks encoding, well-formedness and
//! the signature. So a `SignedManifest` in hand is always well-formed and
//! signed by the key it names as its signer.
//!
//! Whether that key may sign for the artist the manifest names is a
//! separate question, answered by the artist's profile
//! ([`ArtistRecord::manifest_standing`](crate::identity::ArtistRecord::manifest_standing)).
//! An artist is not a key (ADR 0017).
//!
//! Wire format and rules: `docs/spec/manifest.md`.

use std::collections::BTreeMap;

use crate::cbor::{CborError, Value};
use crate::domain::Domain;
use crate::extensions::{Extensions, ExtensionsError};
use crate::keys::{self, SecretKey};
use crate::schema::{take_signature, Fields, SchemaError};
use crate::types::{
    ArtistId, Blake3Hash, PublicKey, ReleaseId, ReleaseKey, Signature, Timestamp, TrackId,
};
use crate::PROTOCOL_VERSION;

/// Largest accepted signed manifest, in bytes.
pub const MAX_MANIFEST_BYTES: usize = 1 << 20;
/// Longest accepted title, credit name or credit role, in UTF-8 bytes.
pub const MAX_TEXT_BYTES: usize = 256;
/// Longest note the artist writes on a release, in bytes.
pub const MAX_NOTE_BYTES: usize = 2048;
/// Most tracks in one release.
pub const MAX_TRACKS: usize = 512;
/// Most credits in one release.
pub const MAX_CREDITS: usize = 256;
/// Most renditions of one track.
pub const MAX_RENDITIONS: usize = 8;
/// Highest rendition bitrate, in bits per second. Opus itself stops at
/// 510 kbit/s.
pub const MAX_BITRATE: u32 = 512_000;
/// Allowance for container framing and headers in a rendition, in bytes,
/// whatever its length.
pub const RENDITION_OVERHEAD_BYTES: u64 = 64 * 1024;

/// The largest size a manifest may state for a rendition of a track of
/// `duration_ms` at a nominal `bitrate`: twice what the bitrate alone would
/// give, plus [`RENDITION_OVERHEAD_BYTES`].
///
/// The size cap follows from the duration and the bitrate rather than being
/// a fixed number, so that it never contradicts the duration limit and so
/// that a manifest cannot claim a three-minute track with a ten-gigabyte
/// file. The factor of two is slack for variable bitrate: an encoder asked
/// for 64 kbit/s may average well above it on demanding material (15% over
/// was measured on a plain test tone with libopus).
pub const fn max_rendition_bytes(duration_ms: u64, bitrate: u32) -> u64 {
    // bits = ms * bit/s / 1000; bytes = bits / 8; twice that is / 4000.
    // Saturating: with both inputs at their limits this is about 11 GB,
    // far from overflow, but nothing here is allowed to wrap.
    (duration_ms.saturating_mul(bitrate as u64) / 4000).saturating_add(RENDITION_OVERHEAD_BYTES)
}

/// Largest artwork image, in bytes: 16 MiB.
pub const MAX_ARTWORK_BYTES: u64 = 16 << 20;
/// Longest track, in milliseconds: 24 hours.
pub const MAX_DURATION_MS: u64 = 24 * 60 * 60 * 1000;
/// Largest absolute gain or true peak, in hundredths of a dB (60 dB).
pub const MAX_ABS_GAIN_CENTI_DB: i32 = 6000;
/// The ceiling a player keeps the true peak under after gain, in
/// hundredths of a dBTP: -1.0 dBTP.
pub const PEAK_CEILING_CENTI_DB: i32 = -100;
/// A seek table has one entry for every this many milliseconds of audio.
pub const SEEK_INTERVAL_MS: u64 = 10_000;
/// Longest codec name, in bytes.
pub const MAX_CODEC_BYTES: usize = 32;

/// The gain a player applies, in hundredths of a dB: `gain_centi_db`,
/// lowered as far as needed for a signal with `true_peak_centi_db` to
/// peak at or below [`PEAK_CEILING_CENTI_DB`] afterwards (ADR 0018).
pub const fn playback_gain_centi_db(gain_centi_db: i32, true_peak_centi_db: i32) -> i32 {
    let headroom = PEAK_CEILING_CENTI_DB.saturating_sub(true_peak_centi_db);
    if gain_centi_db < headroom {
        gain_centi_db
    } else {
        headroom
    }
}

/// The most entries a seek table may have for a track of `duration_ms`:
/// one for each whole multiple of [`SEEK_INTERVAL_MS`] in it, zero
/// included.
pub const fn max_seek_entries(duration_ms: u64) -> u64 {
    duration_ms / SEEK_INTERVAL_MS + 1
}

// Map keys of the manifest and its nested structures.
mod key {
    pub const FORMAT: u64 = 0;
    pub const ARTIST_ID: u64 = 1;
    pub const RELEASE_ID: u64 = 2;
    pub const VERSION: u64 = 3;
    pub const KIND: u64 = 4;
    pub const TITLE: u64 = 5;
    pub const RELEASE_AT: u64 = 6;
    pub const ARTWORK: u64 = 7;
    pub const CREDITS: u64 = 8;
    pub const TRACKS: u64 = 9;
    pub const SUPERSEDES: u64 = 10;
    pub const ALBUM_GAIN: u64 = 11;
    pub const ALBUM_TRUE_PEAK: u64 = 12;
    pub const EXTENSIONS: u64 = 13;
    pub const SIGNER: u64 = 14;
    pub const SIGNATURE: u64 = 15;
    pub const NOTE: u64 = 16;

    pub const CREDIT_NAME: u64 = 0;
    pub const CREDIT_ROLE: u64 = 1;

    pub const TRACK_ID: u64 = 0;
    pub const TRACK_TITLE: u64 = 1;
    pub const TRACK_DURATION_MS: u64 = 2;
    pub const TRACK_GAIN: u64 = 3;
    pub const TRACK_RENDITIONS: u64 = 4;
    pub const TRACK_TRUE_PEAK: u64 = 5;
    pub const TRACK_EXTENSIONS: u64 = 6;

    pub const RENDITION_BITRATE: u64 = 0;
    pub const RENDITION_BLAKE3_ROOT: u64 = 1;
    pub const RENDITION_SIZE: u64 = 2;
    pub const RENDITION_CODEC: u64 = 3;
    pub const RENDITION_SEEK: u64 = 4;

    pub const ARTWORK_BLAKE3_ROOT: u64 = 0;
    pub const ARTWORK_SIZE: u64 = 1;
}

/// What kind of release this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReleaseKind {
    /// A single.
    Single,
    /// An EP.
    Ep,
    /// An album.
    Album,
}

impl ReleaseKind {
    fn code(self) -> u64 {
        match self {
            ReleaseKind::Single => 0,
            ReleaseKind::Ep => 1,
            ReleaseKind::Album => 2,
        }
    }

    fn from_code(code: u64) -> Option<Self> {
        match code {
            0 => Some(ReleaseKind::Single),
            1 => Some(ReleaseKind::Ep),
            2 => Some(ReleaseKind::Album),
            _ => None,
        }
    }
}

/// One credit line: who did what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    /// The credited person or group.
    pub name: String,
    /// Their role, as free text ("producer", "mastering", ...).
    pub role: String,
}

/// The release artwork: one image file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Artwork {
    /// BLAKE3 root hash of the image file.
    pub blake3_root: Blake3Hash,
    /// Size of the file in bytes. Stated so that a peer knows how much it
    /// is agreeing to download before it asks.
    pub size: u64,
}

/// How a rendition's audio is encoded. Only codecs this implementation
/// can play have a value here; a rendition in any other codec is kept as
/// an [`UnknownRendition`] and otherwise ignored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Codec {
    /// Opus in an Ogg container: `ogg-opus`.
    OggOpus,
}

impl Codec {
    /// The name on the wire.
    pub const fn name(self) -> &'static str {
        match self {
            Codec::OggOpus => "ogg-opus",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "ogg-opus" => Some(Codec::OggOpus),
            _ => None,
        }
    }
}

/// One encoding of a track's audio, in a codec this implementation knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendition {
    /// The codec.
    pub codec: Codec,
    /// Nominal bitrate in bits per second (64000, 128000).
    pub bitrate: u32,
    /// BLAKE3 root hash of the file.
    pub blake3_root: Blake3Hash,
    /// Size of the file in bytes.
    pub size: u64,
    /// The seek table, or empty if there is none: entry `n` is the byte
    /// offset of the Ogg page in which the audio at `n` times
    /// [`SEEK_INTERVAL_MS`] falls. A hint: it lets a seek be one request,
    /// and a player must cope with an offset that is not a page boundary.
    pub seek: Vec<u64>,
}

/// A rendition in a codec this implementation does not know (`flac` is
/// reserved). It is carried so that the manifest stays what was signed,
/// and is never fetched, served or played: its size and bitrate are not
/// checked against anything, because nothing acts on them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownRendition {
    /// The codec's name.
    pub codec: String,
    /// The bitrate stated.
    pub bitrate: u32,
    /// The root stated.
    pub blake3_root: Blake3Hash,
    /// The size stated.
    pub size: u64,
    /// The seek table stated.
    pub seek: Vec<u64>,
}

/// One track of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// Identifies the track within the release, stable across versions.
    pub track_id: TrackId,
    /// Track title.
    pub title: String,
    /// Duration in milliseconds.
    pub duration_ms: u64,
    /// Playback gain from the EBU R128 measurement at ingest, in hundredths
    /// of a dB. An integer so that the encoding stays deterministic.
    pub gain_centi_db: i32,
    /// The track's true peak, in hundredths of a dBTP, measured at ingest
    /// on the decoded highest rendition. One value for the track: lossy
    /// encoding moves the peak by a few tenths of a dB, which the ceiling
    /// in [`playback_gain_centi_db`] absorbs.
    pub true_peak_centi_db: i32,
    /// The encodings this implementation can play, in strictly ascending
    /// bitrate order. At least one.
    pub renditions: Vec<Rendition>,
    /// Encodings in codecs this implementation does not know, in strictly
    /// ascending order of codec name and then bitrate. Ignored.
    pub unknown_renditions: Vec<UnknownRendition>,
    /// Extensions (`isrc`, ...). Never change what the track is.
    pub extensions: Extensions,
}

/// The unsigned body of a release manifest. An unsigned manifest is a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// The artist whose release this is.
    pub artist_id: ArtistId,
    /// The artist-chosen release id.
    pub release_id: ReleaseId,
    /// Version of this release, starting at 1. Higher replaces lower.
    pub version: u64,
    /// Single, EP or album.
    pub kind: ReleaseKind,
    /// Release title.
    pub title: String,
    /// The release date. Before it, peers may hold the release but must not
    /// play it.
    pub release_at: Timestamp,
    /// The artwork image.
    pub artwork: Artwork,
    /// Credits, in display order.
    pub credits: Vec<Credit>,
    /// Tracks, in play order.
    pub tracks: Vec<Track>,
    /// Hash of the signed manifest this version replaces. Absent on
    /// version 1, required on every later version.
    pub supersedes: Option<Blake3Hash>,
    /// Playback gain for the release as a whole, in hundredths of a dB,
    /// computed at publish over all tracks. For a single it equals the
    /// track's.
    pub album_gain_centi_db: i32,
    /// The highest true peak of any track, in hundredths of a dBTP.
    pub album_true_peak_centi_db: i32,
    /// What the artist says about the release. Empty if nothing.
    pub note: String,
    /// Extensions (`upc`, ...). Never change what the release is.
    pub extensions: Extensions,
}

/// A manifest whose fields are not well-formed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ValidationError {
    /// `version` is zero.
    #[error("version must be at least 1")]
    ZeroVersion,
    /// Version 1 names a predecessor, or a later version does not.
    #[error("`supersedes` must be absent on version 1 and present on later versions")]
    SupersedesMismatch,
    /// A title, credit name or credit role is empty or too long.
    #[error("text is empty or longer than {MAX_TEXT_BYTES} bytes")]
    BadText,
    /// The note is too long or has control characters other than line
    /// breaks.
    #[error("the note is longer than {MAX_NOTE_BYTES} bytes or not well-formed")]
    BadNote,
    /// More than [`MAX_CREDITS`] credits.
    #[error("too many credits")]
    TooManyCredits,
    /// No tracks, or more than [`MAX_TRACKS`].
    #[error("track count must be between 1 and {MAX_TRACKS}")]
    BadTrackCount,
    /// Two tracks share a `track_id`.
    #[error("duplicate track id")]
    DuplicateTrackId,
    /// A track with zero duration, or longer than [`MAX_DURATION_MS`].
    #[error("track duration must be between 1 and {MAX_DURATION_MS} ms")]
    BadDuration,
    /// Artwork that is empty or larger than [`MAX_ARTWORK_BYTES`].
    #[error("artwork size must be between 1 and {MAX_ARTWORK_BYTES} bytes")]
    BadArtworkSize,
    /// A rendition bitrate above [`MAX_BITRATE`].
    #[error("rendition bitrate above {MAX_BITRATE} bit/s")]
    BitrateTooHigh,
    /// A rendition larger than its track's duration and its bitrate allow
    /// (see [`max_rendition_bytes`]).
    #[error("rendition larger than its duration and bitrate allow")]
    RenditionTooLarge,
    /// A gain or true peak beyond ±[`MAX_ABS_GAIN_CENTI_DB`].
    #[error("gain or true peak out of range")]
    GainOutOfRange,
    /// A track with no rendition in a known codec, or more than
    /// [`MAX_RENDITIONS`] renditions in all.
    #[error("a track needs 1 to {MAX_RENDITIONS} renditions, one at least in a known codec")]
    BadRenditionCount,
    /// Renditions not in strictly ascending order of codec name and then
    /// bitrate (or duplicated).
    #[error("renditions must be in strictly ascending order of codec and bitrate")]
    UnsortedRenditions,
    /// A codec name that is empty, too long, has characters other than
    /// `a`-`z`, `0`-`9` and `-`, or names a known codec on an
    /// [`UnknownRendition`].
    #[error("codec name is not well-formed")]
    BadCodec,
    /// A seek table with more entries than the duration allows, offsets
    /// that do not strictly increase, or an offset at or beyond the size.
    #[error("seek table does not fit the rendition")]
    BadSeekTable,
    /// A rendition with zero bitrate or zero size.
    #[error("rendition bitrate and size must be positive")]
    EmptyRendition,
}

/// Why a manifest could not be signed or accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    /// The signed manifest is larger than [`MAX_MANIFEST_BYTES`].
    #[error("manifest larger than {MAX_MANIFEST_BYTES} bytes")]
    TooLarge,
    /// Not canonical CBOR.
    #[error("encoding: {0}")]
    Cbor(#[from] CborError),
    /// Canonical CBOR, but not shaped like a manifest.
    #[error("schema: {0}")]
    Schema(#[from] SchemaError),
    /// A protocol version this implementation does not speak.
    #[error("unsupported protocol version {0}")]
    UnsupportedVersion(u64),
    /// The fields are not well-formed.
    #[error("invalid manifest: {0}")]
    Invalid(#[from] ValidationError),
    /// An extension map is not acceptable.
    #[error("extensions: {0}")]
    Extensions(#[from] ExtensionsError),
    /// The signature does not verify against the signer the manifest
    /// names.
    #[error("signature does not verify against the named signer")]
    BadSignature,
}

fn check_gain(centi_db: i32) -> Result<(), ValidationError> {
    if centi_db.unsigned_abs() > MAX_ABS_GAIN_CENTI_DB.unsigned_abs() {
        return Err(ValidationError::GainOutOfRange);
    }
    Ok(())
}

fn check_seek(seek: &[u64], size: u64, duration_ms: u64) -> Result<(), ValidationError> {
    if seek.len() as u64 > max_seek_entries(duration_ms)
        || seek.windows(2).any(|pair| pair[0] >= pair[1])
        || seek.last().is_some_and(|last| *last >= size)
    {
        return Err(ValidationError::BadSeekTable);
    }
    Ok(())
}

fn check_text(text: &str) -> Result<(), ValidationError> {
    if text.is_empty() || text.len() > MAX_TEXT_BYTES {
        return Err(ValidationError::BadText);
    }
    Ok(())
}

impl Manifest {
    /// The global name of the release this manifest describes.
    pub fn key(&self) -> ReleaseKey {
        ReleaseKey {
            artist_id: self.artist_id,
            release_id: self.release_id,
        }
    }

    /// The gain a player applies to track `index`, in hundredths of a dB:
    /// the album's when the release is played in its own order, the
    /// track's otherwise, and either way no more than keeps the peak
    /// under the ceiling (ADR 0018). With track gain only, a quiet
    /// interlude would be raised above the loudest track of its album.
    pub fn playback_gain_centi_db(&self, index: usize, in_album_order: bool) -> Option<i32> {
        let track = self.tracks.get(index)?;
        Some(if in_album_order {
            playback_gain_centi_db(self.album_gain_centi_db, self.album_true_peak_centi_db)
        } else {
            playback_gain_centi_db(track.gain_centi_db, track.true_peak_centi_db)
        })
    }

    /// Checks that the fields are well-formed.
    ///
    /// The extension maps are checked by [`Manifest::sign`] and by
    /// decoding, not here: no extension changes whether a manifest is
    /// valid.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.version == 0 {
            return Err(ValidationError::ZeroVersion);
        }
        if !crate::identity::is_prose(&self.note, MAX_NOTE_BYTES) {
            return Err(ValidationError::BadNote);
        }
        check_gain(self.album_gain_centi_db)?;
        check_gain(self.album_true_peak_centi_db)?;
        if (self.version == 1) != self.supersedes.is_none() {
            return Err(ValidationError::SupersedesMismatch);
        }
        check_text(&self.title)?;
        if self.artwork.size == 0 || self.artwork.size > MAX_ARTWORK_BYTES {
            return Err(ValidationError::BadArtworkSize);
        }
        if self.credits.len() > MAX_CREDITS {
            return Err(ValidationError::TooManyCredits);
        }
        for credit in &self.credits {
            check_text(&credit.name)?;
            check_text(&credit.role)?;
        }
        if self.tracks.is_empty() || self.tracks.len() > MAX_TRACKS {
            return Err(ValidationError::BadTrackCount);
        }
        let mut track_ids: Vec<&TrackId> = self.tracks.iter().map(|t| &t.track_id).collect();
        track_ids.sort_unstable();
        if track_ids.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(ValidationError::DuplicateTrackId);
        }
        for track in &self.tracks {
            check_text(&track.title)?;
            if track.duration_ms == 0 || track.duration_ms > MAX_DURATION_MS {
                return Err(ValidationError::BadDuration);
            }
            check_gain(track.gain_centi_db)?;
            check_gain(track.true_peak_centi_db)?;
            if track.renditions.is_empty()
                || track.renditions.len() + track.unknown_renditions.len() > MAX_RENDITIONS
            {
                return Err(ValidationError::BadRenditionCount);
            }
            // Of the renditions that will be ignored only the form is
            // checked: enough for the manifest to have one encoding.
            for unknown in &track.unknown_renditions {
                let name = unknown.codec.as_bytes();
                if name.is_empty()
                    || name.len() > MAX_CODEC_BYTES
                    || !name
                        .iter()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
                    || Codec::from_name(&unknown.codec).is_some()
                {
                    return Err(ValidationError::BadCodec);
                }
                check_seek(&unknown.seek, unknown.size, track.duration_ms)?;
            }
            if track.unknown_renditions.windows(2).any(|pair| {
                (pair[0].codec.as_str(), pair[0].bitrate)
                    >= (pair[1].codec.as_str(), pair[1].bitrate)
            }) {
                return Err(ValidationError::UnsortedRenditions);
            }
            if track
                .renditions
                .windows(2)
                .any(|pair| pair[0].bitrate >= pair[1].bitrate)
            {
                return Err(ValidationError::UnsortedRenditions);
            }
            if track
                .renditions
                .iter()
                .any(|r| r.bitrate == 0 || r.size == 0)
            {
                return Err(ValidationError::EmptyRendition);
            }
            if track.renditions.iter().any(|r| r.bitrate > MAX_BITRATE) {
                return Err(ValidationError::BitrateTooHigh);
            }
            if track
                .renditions
                .iter()
                .any(|r| r.size > max_rendition_bytes(track.duration_ms, r.bitrate))
            {
                return Err(ValidationError::RenditionTooLarge);
            }
            for rendition in &track.renditions {
                check_seek(&rendition.seek, rendition.size, track.duration_ms)?;
            }
        }
        Ok(())
    }

    /// Signs the manifest. The signed manifest names `key` as its signer;
    /// whether that key may sign for the artist is decided by the artist's
    /// profile, not here.
    ///
    /// Fails if the manifest is not well-formed.
    pub fn sign(self, key: &SecretKey) -> Result<SignedManifest, ManifestError> {
        self.validate()?;
        self.extensions.validate()?;
        for track in &self.tracks {
            track.extensions.validate()?;
        }
        let signer = key.public();
        let mut fields = self.to_fields();
        fields.insert(key::SIGNER, Value::Bytes(signer.as_bytes().to_vec()));
        let signature = key.sign(Domain::Manifest, &Value::Map(fields.clone()).encode());
        fields.insert(key::SIGNATURE, Value::Bytes(signature.as_bytes().to_vec()));
        let bytes = Value::Map(fields).encode();
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge);
        }
        Ok(SignedManifest {
            hash: Blake3Hash::of(&bytes),
            manifest: self,
            signer,
            signature,
            bytes,
        })
    }

    fn to_fields(&self) -> BTreeMap<u64, Value> {
        let bytes = |b: &[u8]| Value::Bytes(b.to_vec());
        let credits = self
            .credits
            .iter()
            .map(|credit| {
                Value::Map(BTreeMap::from([
                    (key::CREDIT_NAME, Value::Text(credit.name.clone())),
                    (key::CREDIT_ROLE, Value::Text(credit.role.clone())),
                ]))
            })
            .collect();
        let tracks = self
            .tracks
            .iter()
            .map(|track| {
                // One list on the wire, known and unknown codecs together,
                // in order of codec name and then bitrate.
                let mut renditions: Vec<(&str, u32, &Blake3Hash, u64, &[u64])> = track
                    .renditions
                    .iter()
                    .map(|r| {
                        (
                            r.codec.name(),
                            r.bitrate,
                            &r.blake3_root,
                            r.size,
                            &r.seek[..],
                        )
                    })
                    .chain(track.unknown_renditions.iter().map(|r| {
                        (
                            r.codec.as_str(),
                            r.bitrate,
                            &r.blake3_root,
                            r.size,
                            &r.seek[..],
                        )
                    }))
                    .collect();
                renditions.sort_by_key(|(codec, bitrate, ..)| (*codec, *bitrate));
                let renditions = renditions
                    .into_iter()
                    .map(|(codec, bitrate, root, size, seek)| {
                        let mut fields = BTreeMap::from([
                            (key::RENDITION_BITRATE, Value::Uint(bitrate.into())),
                            (key::RENDITION_BLAKE3_ROOT, bytes(root.as_bytes())),
                            (key::RENDITION_SIZE, Value::Uint(size)),
                            (key::RENDITION_CODEC, Value::Text(codec.to_owned())),
                        ]);
                        if !seek.is_empty() {
                            fields.insert(
                                key::RENDITION_SEEK,
                                Value::Array(seek.iter().copied().map(Value::Uint).collect()),
                            );
                        }
                        Value::Map(fields)
                    })
                    .collect();
                let mut fields = BTreeMap::from([
                    (key::TRACK_ID, bytes(track.track_id.as_bytes())),
                    (key::TRACK_TITLE, Value::Text(track.title.clone())),
                    (key::TRACK_DURATION_MS, Value::Uint(track.duration_ms)),
                    (key::TRACK_GAIN, Value::from_i64(track.gain_centi_db.into())),
                    (key::TRACK_RENDITIONS, Value::Array(renditions)),
                    (
                        key::TRACK_TRUE_PEAK,
                        Value::from_i64(track.true_peak_centi_db.into()),
                    ),
                ]);
                if let Some(extensions) = track.extensions.to_value() {
                    fields.insert(key::TRACK_EXTENSIONS, extensions);
                }
                Value::Map(fields)
            })
            .collect();
        let mut fields = BTreeMap::from([
            (key::FORMAT, Value::Uint(PROTOCOL_VERSION)),
            (key::ARTIST_ID, bytes(self.artist_id.as_bytes())),
            (key::RELEASE_ID, bytes(self.release_id.as_bytes())),
            (key::VERSION, Value::Uint(self.version)),
            (key::KIND, Value::Uint(self.kind.code())),
            (key::TITLE, Value::Text(self.title.clone())),
            (key::RELEASE_AT, Value::Uint(self.release_at.0)),
            (
                key::ARTWORK,
                Value::Map(BTreeMap::from([
                    (
                        key::ARTWORK_BLAKE3_ROOT,
                        bytes(self.artwork.blake3_root.as_bytes()),
                    ),
                    (key::ARTWORK_SIZE, Value::Uint(self.artwork.size)),
                ])),
            ),
            (key::CREDITS, Value::Array(credits)),
            (key::TRACKS, Value::Array(tracks)),
            (
                key::ALBUM_GAIN,
                Value::from_i64(self.album_gain_centi_db.into()),
            ),
            (
                key::ALBUM_TRUE_PEAK,
                Value::from_i64(self.album_true_peak_centi_db.into()),
            ),
        ]);
        if let Some(supersedes) = &self.supersedes {
            fields.insert(key::SUPERSEDES, bytes(supersedes.as_bytes()));
        }
        if !self.note.is_empty() {
            fields.insert(key::NOTE, Value::Text(self.note.clone()));
        }
        if let Some(extensions) = self.extensions.to_value() {
            fields.insert(key::EXTENSIONS, extensions);
        }
        fields
    }

    /// Reads the body from a decoded map that no longer holds the signer
    /// and the signature.
    fn from_fields(mut fields: Fields) -> Result<Self, ManifestError> {
        let format = fields.uint(key::FORMAT)?;
        if format != PROTOCOL_VERSION {
            return Err(ManifestError::UnsupportedVersion(format));
        }
        let artist_id = ArtistId::from_bytes(fields.bytes(key::ARTIST_ID)?);
        let release_id = ReleaseId::from_bytes(fields.bytes(key::RELEASE_ID)?);
        let version = fields.uint(key::VERSION)?;
        let kind = ReleaseKind::from_code(fields.uint(key::KIND)?)
            .ok_or(SchemaError::OutOfRange(key::KIND))?;
        let title = fields.text(key::TITLE)?;
        let release_at = Timestamp(fields.uint(key::RELEASE_AT)?);
        let artwork = artwork_from_value(fields.required(key::ARTWORK)?)?;
        let credits = fields
            .array(key::CREDITS)?
            .into_iter()
            .map(credit_from_value)
            .collect::<Result<_, _>>()?;
        let tracks = fields
            .array(key::TRACKS)?
            .into_iter()
            .map(track_from_value)
            .collect::<Result<_, _>>()?;
        let supersedes = fields
            .optional_bytes(key::SUPERSEDES)?
            .map(Blake3Hash::from_bytes);
        let album_gain_centi_db = centi_db(&mut fields, key::ALBUM_GAIN)?;
        let album_true_peak_centi_db = centi_db(&mut fields, key::ALBUM_TRUE_PEAK)?;
        let extensions = Extensions::from_value(fields.optional(key::EXTENSIONS))?;
        // Left out when empty: present and empty is not a way to write it.
        let note = match fields.optional(key::NOTE) {
            None => String::new(),
            Some(Value::Text(text)) if !text.is_empty() => text,
            Some(Value::Text(_)) => return Err(SchemaError::OutOfRange(key::NOTE).into()),
            Some(_) => return Err(SchemaError::WrongType(key::NOTE).into()),
        };
        fields.finish()?;
        Ok(Manifest {
            artist_id,
            release_id,
            version,
            kind,
            title,
            release_at,
            artwork,
            credits,
            tracks,
            supersedes,
            album_gain_centi_db,
            album_true_peak_centi_db,
            note,
            extensions,
        })
    }
}

fn centi_db(fields: &mut Fields, key: u64) -> Result<i32, SchemaError> {
    i32::try_from(fields.int(key)?).map_err(|_| SchemaError::OutOfRange(key))
}

fn artwork_from_value(value: Value) -> Result<Artwork, SchemaError> {
    let mut fields = Fields::new(value)?;
    let artwork = Artwork {
        blake3_root: Blake3Hash::from_bytes(fields.bytes(key::ARTWORK_BLAKE3_ROOT)?),
        size: fields.uint(key::ARTWORK_SIZE)?,
    };
    fields.finish()?;
    Ok(artwork)
}

fn credit_from_value(value: Value) -> Result<Credit, SchemaError> {
    let mut fields = Fields::new(value)?;
    let credit = Credit {
        name: fields.text(key::CREDIT_NAME)?,
        role: fields.text(key::CREDIT_ROLE)?,
    };
    fields.finish()?;
    Ok(credit)
}

fn track_from_value(value: Value) -> Result<Track, ManifestError> {
    let mut fields = Fields::new(value)?;
    let track_id = TrackId::from_bytes(fields.bytes(key::TRACK_ID)?);
    let title = fields.text(key::TRACK_TITLE)?;
    let duration_ms = fields.uint(key::TRACK_DURATION_MS)?;
    let gain_centi_db = centi_db(&mut fields, key::TRACK_GAIN)?;
    let true_peak_centi_db = centi_db(&mut fields, key::TRACK_TRUE_PEAK)?;
    let (mut renditions, mut unknown_renditions) = (Vec::new(), Vec::new());
    // The wire order is checked here, on the one list as it arrived: the
    // two lists it is split into are then each in order too.
    let mut previous: Option<(String, u32)> = None;
    for value in fields.array(key::TRACK_RENDITIONS)? {
        let unknown = rendition_from_value(value)?;
        let place = (unknown.codec.clone(), unknown.bitrate);
        if previous.as_ref().is_some_and(|previous| place <= *previous) {
            return Err(ValidationError::UnsortedRenditions.into());
        }
        previous = Some(place);
        match Codec::from_name(&unknown.codec) {
            Some(codec) => renditions.push(Rendition {
                codec,
                bitrate: unknown.bitrate,
                blake3_root: unknown.blake3_root,
                size: unknown.size,
                seek: unknown.seek,
            }),
            None => unknown_renditions.push(unknown),
        }
    }
    let extensions = Extensions::from_value(fields.optional(key::TRACK_EXTENSIONS))?;
    fields.finish()?;
    Ok(Track {
        track_id,
        title,
        duration_ms,
        gain_centi_db,
        true_peak_centi_db,
        renditions,
        unknown_renditions,
        extensions,
    })
}

fn rendition_from_value(value: Value) -> Result<UnknownRendition, SchemaError> {
    let mut fields = Fields::new(value)?;
    let rendition = UnknownRendition {
        bitrate: u32::try_from(fields.uint(key::RENDITION_BITRATE)?)
            .map_err(|_| SchemaError::OutOfRange(key::RENDITION_BITRATE))?,
        blake3_root: Blake3Hash::from_bytes(fields.bytes(key::RENDITION_BLAKE3_ROOT)?),
        size: fields.uint(key::RENDITION_SIZE)?,
        codec: fields.text(key::RENDITION_CODEC)?,
        seek: fields
            .optional_array(key::RENDITION_SEEK)?
            .map(|offsets| {
                // An empty table has one encoding: the field left out.
                if offsets.is_empty() {
                    return Err(SchemaError::OutOfRange(key::RENDITION_SEEK));
                }
                offsets
                    .into_iter()
                    .map(|offset| match offset {
                        Value::Uint(offset) => Ok(offset),
                        _ => Err(SchemaError::WrongType(key::RENDITION_SEEK)),
                    })
                    .collect()
            })
            .transpose()?
            .unwrap_or_default(),
    };
    fields.finish()?;
    Ok(rendition)
}

/// A manifest together with a verified signature.
///
/// Can only be built by [`Manifest::sign`] or [`SignedManifest::decode`], so
/// holding one is proof that it is canonical, well-formed and signed by the
/// key it names as its signer. It is not proof that the signer may sign
/// for the artist: see the module documentation.
#[derive(Clone, Debug)]
pub struct SignedManifest {
    manifest: Manifest,
    signer: PublicKey,
    signature: Signature,
    bytes: Vec<u8>,
    hash: Blake3Hash,
}

impl SignedManifest {
    /// Decodes and fully verifies a signed manifest. Fail-closed: anything
    /// that is not the canonical encoding of a well-formed manifest with a
    /// valid signature is rejected.
    pub fn decode(bytes: &[u8]) -> Result<Self, ManifestError> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge);
        }
        let Value::Map(mut fields) = Value::decode(bytes)? else {
            return Err(SchemaError::NotAMap.into());
        };
        let signature = take_signature(&mut fields, key::SIGNATURE)?;
        // The input was canonical, so re-encoding the map without the
        // signature yields exactly the bytes that were signed. The signer
        // is part of them.
        let body_bytes = Value::Map(fields.clone()).encode();
        let mut fields = Fields::new(Value::Map(fields))?;
        let signer = PublicKey::from_bytes(fields.bytes(key::SIGNER)?);
        let manifest = Manifest::from_fields(fields)?;
        manifest.validate()?;
        keys::verify(&signer, Domain::Manifest, &body_bytes, &signature)
            .map_err(|_| ManifestError::BadSignature)?;
        Ok(SignedManifest {
            manifest,
            signer,
            signature,
            hash: Blake3Hash::of(bytes),
            bytes: bytes.to_vec(),
        })
    }

    /// The manifest body.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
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

    /// BLAKE3 hash of the wire encoding. Names this exact signed manifest;
    /// it is what a later version's `supersedes` refers to.
    pub fn hash(&self) -> Blake3Hash {
        self.hash
    }

    /// The global name of the release.
    pub fn key(&self) -> ReleaseKey {
        self.manifest.key()
    }

    /// The release version.
    pub fn version(&self) -> u64 {
        self.manifest.version
    }

    /// The release date.
    pub fn release_at(&self) -> Timestamp {
        self.manifest.release_at
    }
}

impl PartialEq for SignedManifest {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for SignedManifest {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::revocation::Revocation;
    use crate::testutil::{arb_manifest, sample_manifest, secret};
    use proptest::prelude::*;

    /// Re-signs an arbitrary field map with `key`, bypassing validation, to
    /// build manifests that are correctly signed but malformed.
    fn sign_fields(key: &SecretKey, mut fields: BTreeMap<u64, Value>) -> Vec<u8> {
        fields.remove(&key::SIGNATURE);
        fields.insert(key::SIGNER, Value::Bytes(key.public().as_bytes().to_vec()));
        let signature = key.sign(Domain::Manifest, &Value::Map(fields.clone()).encode());
        fields.insert(key::SIGNATURE, Value::Bytes(signature.as_bytes().to_vec()));
        Value::Map(fields).encode()
    }

    #[test]
    fn sign_then_decode_round_trips() {
        let key = secret(1);
        let signed = sample_manifest(&key, 1).sign(&key).unwrap();
        let decoded = SignedManifest::decode(signed.as_bytes()).unwrap();
        assert_eq!(decoded, signed);
        assert_eq!(decoded.manifest(), signed.manifest());
        assert_eq!(decoded.hash(), signed.hash());
        assert_eq!(decoded.as_bytes(), signed.as_bytes());
    }

    #[test]
    fn signing_is_deterministic() {
        let key = secret(1);
        let a = sample_manifest(&key, 1).sign(&key).unwrap();
        let b = sample_manifest(&key, 1).sign(&key).unwrap();
        assert_eq!(a.as_bytes(), b.as_bytes());
    }

    #[test]
    fn every_single_byte_change_is_rejected() {
        let key = secret(1);
        let signed = sample_manifest(&key, 2).sign(&key).unwrap();
        let original = signed.as_bytes();
        for position in 0..original.len() {
            for xor in [0x01, 0x80, 0xff] {
                let mut tampered = original.to_vec();
                tampered[position] ^= xor;
                assert!(
                    SignedManifest::decode(&tampered).is_err(),
                    "accepted a manifest with byte {position} xor {xor:#04x}"
                );
            }
        }
    }

    #[test]
    fn truncation_and_extension_are_rejected() {
        let key = secret(1);
        let signed = sample_manifest(&key, 1).sign(&key).unwrap();
        let bytes = signed.as_bytes();
        for len in 0..bytes.len() {
            assert!(SignedManifest::decode(&bytes[..len]).is_err());
        }
        let mut extended = bytes.to_vec();
        extended.push(0);
        assert_eq!(
            SignedManifest::decode(&extended),
            Err(ManifestError::Cbor(CborError::TrailingBytes))
        );
    }

    #[test]
    fn wrong_key_is_rejected() {
        let artist = secret(1);
        let attacker = secret(2);
        let with_signer = |signer: &SecretKey, signature: &Signature| {
            let mut fields = sample_manifest(&artist, 1).to_fields();
            fields.insert(
                key::SIGNER,
                Value::Bytes(signer.public().as_bytes().to_vec()),
            );
            fields.insert(key::SIGNATURE, Value::Bytes(signature.as_bytes().to_vec()));
            Value::Map(fields).encode()
        };

        // Anyone can sign a manifest that names any artist. It decodes,
        // and says who signed it: the artist's profile then says no.
        let by_attacker = sample_manifest(&artist, 1).sign(&attacker).unwrap();
        assert_eq!(by_attacker.signer(), attacker.public());
        assert_eq!(
            SignedManifest::decode(by_attacker.as_bytes())
                .unwrap()
                .signer(),
            attacker.public()
        );

        // What cannot be done is to name a signer who did not sign: the
        // attacker's signature under the artist's name as signer...
        assert_eq!(
            SignedManifest::decode(&with_signer(&artist, by_attacker.signature())),
            Err(ManifestError::BadSignature)
        );
        // ... or the artist's genuine signature moved under another signer.
        let genuine = sample_manifest(&artist, 1).sign(&artist).unwrap();
        assert_eq!(
            SignedManifest::decode(&with_signer(&attacker, genuine.signature())),
            Err(ManifestError::BadSignature)
        );
        // A manifest without a signer is not a manifest.
        let mut fields = sample_manifest(&artist, 1).to_fields();
        fields.insert(
            key::SIGNATURE,
            Value::Bytes(genuine.signature().as_bytes().to_vec()),
        );
        assert_eq!(
            SignedManifest::decode(&Value::Map(fields).encode()),
            Err(ManifestError::Schema(SchemaError::MissingField(
                key::SIGNER
            )))
        );
    }

    #[test]
    fn revocation_signature_replayed_as_manifest_is_rejected() {
        let key = secret(1);
        let manifest = sample_manifest(&key, 1);
        let signed_fields = || {
            let mut fields = manifest.to_fields();
            fields.insert(key::SIGNER, Value::Bytes(key.public().as_bytes().to_vec()));
            fields
        };
        let body = Value::Map(signed_fields()).encode();

        // The strongest form of the attack: the artist key signs the exact
        // manifest body, but in the revocation domain.
        let cross_domain = key.sign(Domain::Revocation, &body);
        let mut fields = signed_fields();
        fields.insert(
            key::SIGNATURE,
            Value::Bytes(cross_domain.as_bytes().to_vec()),
        );
        assert_eq!(
            SignedManifest::decode(&Value::Map(fields).encode()),
            Err(ManifestError::BadSignature)
        );

        // And a real revocation's signature pasted onto the manifest.
        let revocation = Revocation {
            artist_id: manifest.artist_id,
            release_id: manifest.release_id,
            revoked_at: Timestamp(1),
        }
        .sign(&key);
        let mut fields = signed_fields();
        fields.insert(
            key::SIGNATURE,
            Value::Bytes(revocation.signature().as_bytes().to_vec()),
        );
        assert_eq!(
            SignedManifest::decode(&Value::Map(fields).encode()),
            Err(ManifestError::BadSignature)
        );

        // A whole signed revocation is not a manifest either.
        assert!(SignedManifest::decode(revocation.as_bytes()).is_err());
    }

    #[test]
    fn correctly_signed_but_malformed_is_rejected() {
        let key = secret(1);
        let base = sample_manifest(&key, 1).to_fields();

        let mut unknown_field = base.clone();
        unknown_field.insert(99, Value::Uint(1));
        assert_eq!(
            SignedManifest::decode(&sign_fields(&key, unknown_field)),
            Err(ManifestError::Schema(SchemaError::UnknownField(99)))
        );

        let mut missing_title = base.clone();
        missing_title.remove(&key::TITLE);
        assert_eq!(
            SignedManifest::decode(&sign_fields(&key, missing_title)),
            Err(ManifestError::Schema(SchemaError::MissingField(key::TITLE)))
        );

        let mut future_format = base.clone();
        future_format.insert(key::FORMAT, Value::Uint(1));
        assert_eq!(
            SignedManifest::decode(&sign_fields(&key, future_format)),
            Err(ManifestError::UnsupportedVersion(1))
        );

        let mut bad_kind = base.clone();
        bad_kind.insert(key::KIND, Value::Uint(3));
        assert_eq!(
            SignedManifest::decode(&sign_fields(&key, bad_kind)),
            Err(ManifestError::Schema(SchemaError::OutOfRange(key::KIND)))
        );

        let mut short_key = base.clone();
        short_key.insert(key::RELEASE_ID, Value::Bytes(vec![0; 15]));
        assert_eq!(
            SignedManifest::decode(&sign_fields(&key, short_key)),
            Err(ManifestError::Schema(SchemaError::WrongType(
                key::RELEASE_ID
            )))
        );

        let mut zero_version = base.clone();
        zero_version.insert(key::VERSION, Value::Uint(0));
        assert_eq!(
            SignedManifest::decode(&sign_fields(&key, zero_version)),
            Err(ManifestError::Invalid(ValidationError::ZeroVersion))
        );

        let mut no_tracks = base.clone();
        no_tracks.insert(key::TRACKS, Value::Array(vec![]));
        assert_eq!(
            SignedManifest::decode(&sign_fields(&key, no_tracks)),
            Err(ManifestError::Invalid(ValidationError::BadTrackCount))
        );
    }

    #[test]
    fn validation_rules() {
        let key = secret(1);
        let check = |edit: fn(&mut Manifest), expected: ValidationError| {
            let mut manifest = sample_manifest(&secret(1), 1);
            edit(&mut manifest);
            assert_eq!(manifest.validate(), Err(expected));
            assert_eq!(
                manifest.sign(&secret(1)),
                Err(ManifestError::Invalid(expected))
            );
        };
        assert_eq!(sample_manifest(&key, 1).validate(), Ok(()));
        assert_eq!(sample_manifest(&key, 5).validate(), Ok(()));

        check(|m| m.version = 0, ValidationError::ZeroVersion);
        check(
            |m| m.supersedes = Some(Blake3Hash::from_bytes([0; 32])),
            ValidationError::SupersedesMismatch,
        );
        check(|m| m.version = 2, ValidationError::SupersedesMismatch);
        check(|m| m.title.clear(), ValidationError::BadText);
        check(
            |m| m.note = "x".repeat(MAX_NOTE_BYTES + 1),
            ValidationError::BadNote,
        );
        check(|m| m.note = "bell\u{7}".into(), ValidationError::BadNote);
        check(
            |m| m.title = "x".repeat(MAX_TEXT_BYTES + 1),
            ValidationError::BadText,
        );
        check(|m| m.credits[0].role.clear(), ValidationError::BadText);
        check(|m| m.tracks.clear(), ValidationError::BadTrackCount);
        check(
            |m| m.tracks[1].track_id = m.tracks[0].track_id,
            ValidationError::DuplicateTrackId,
        );
        check(
            |m| m.tracks[0].duration_ms = 0,
            ValidationError::BadDuration,
        );
        check(
            |m| m.tracks[0].duration_ms = MAX_DURATION_MS + 1,
            ValidationError::BadDuration,
        );
        check(|m| m.artwork.size = 0, ValidationError::BadArtworkSize);
        check(
            |m| m.artwork.size = MAX_ARTWORK_BYTES + 1,
            ValidationError::BadArtworkSize,
        );
        check(
            |m| m.tracks[0].gain_centi_db = MAX_ABS_GAIN_CENTI_DB + 1,
            ValidationError::GainOutOfRange,
        );
        check(
            |m| m.tracks[0].gain_centi_db = i32::MIN,
            ValidationError::GainOutOfRange,
        );
        check(
            |m| m.tracks[0].renditions.clear(),
            ValidationError::BadRenditionCount,
        );
        check(
            |m| m.tracks[0].renditions.reverse(),
            ValidationError::UnsortedRenditions,
        );
        check(
            |m| m.tracks[0].renditions[1].bitrate = m.tracks[0].renditions[0].bitrate,
            ValidationError::UnsortedRenditions,
        );
        check(
            |m| m.tracks[0].renditions[0].size = 0,
            ValidationError::EmptyRendition,
        );
        check(
            |m| m.tracks[0].renditions[1].bitrate = MAX_BITRATE + 1,
            ValidationError::BitrateTooHigh,
        );
        check(
            |m| {
                let track = &mut m.tracks[0];
                track.renditions[0].size =
                    max_rendition_bytes(track.duration_ms, track.renditions[0].bitrate) + 1
            },
            ValidationError::RenditionTooLarge,
        );
    }

    /// Anyone can sign a manifest. One that claims an absurd size must be
    /// refused at the door, both when signing and when decoding, so that no
    /// later code ever sizes an allocation or a download from it.
    #[test]
    fn hostile_sizes_never_reach_a_signed_manifest() {
        let key = secret(1);
        for size in [10 << 30, u64::from(u32::MAX) + 1, u64::MAX] {
            let mut manifest = sample_manifest(&key, 1);
            manifest.tracks[0].renditions[0].size = size;
            assert_eq!(
                manifest.clone().sign(&key).unwrap_err(),
                ManifestError::Invalid(ValidationError::RenditionTooLarge)
            );
            // A hostile signer skips validate(): build the wire form by hand.
            assert_eq!(
                SignedManifest::decode(&sign_fields(&key, manifest.to_fields())).unwrap_err(),
                ManifestError::Invalid(ValidationError::RenditionTooLarge)
            );
        }
        // The largest rendition any manifest can state: the longest track
        // at the highest bitrate. A copy of it is tracked with a bitmap of
        // well under a megabyte.
        let largest = max_rendition_bytes(MAX_DURATION_MS, MAX_BITRATE);
        assert_eq!(largest, 11_059_265_536);
        let mut manifest = sample_manifest(&key, 1);
        for track in &mut manifest.tracks {
            track.duration_ms = MAX_DURATION_MS;
            track.renditions.truncate(1);
            track.renditions[0].bitrate = MAX_BITRATE;
            track.renditions[0].size = largest;
        }
        let signed = manifest.sign(&key).unwrap();
        let copy = crate::copy::LocalCopy::new(&signed, MAX_BITRATE).unwrap();
        assert_eq!(copy.chunk_count(0), Some(largest.div_ceil(16_384)));
    }

    /// The size limit follows from duration and bitrate, so the limits
    /// cannot contradict each other, at either end.
    #[test]
    fn rendition_size_limit_follows_duration_and_bitrate() {
        let key = secret(1);
        let with = |duration_ms: u64, bitrate: u32, size: u64| {
            let mut manifest = sample_manifest(&key, 1);
            let track = &mut manifest.tracks[0];
            track.duration_ms = duration_ms;
            track.renditions.truncate(1);
            track.renditions[0].bitrate = bitrate;
            track.renditions[0].size = size;
            manifest.validate()
        };
        let too_large = Err(ValidationError::RenditionTooLarge);

        // The long edge: a 24-hour track at 128 kbit/s is 1.38 GB, which a
        // fixed 1 GiB cap used to forbid although the duration was allowed.
        let day = MAX_DURATION_MS;
        let nominal = day / 1000 * 128_000 / 8;
        assert_eq!(nominal, 1_382_400_000);
        assert_eq!(with(day, 128_000, nominal), Ok(()));
        assert_eq!(
            with(day, 128_000, 2 * nominal + RENDITION_OVERHEAD_BYTES),
            Ok(())
        );
        assert_eq!(
            with(day, 128_000, 2 * nominal + RENDITION_OVERHEAD_BYTES + 1),
            too_large
        );
        // Max Richter's "Sleep", eight hours, at both of our bitrates.
        let sleep = 8 * 60 * 60 * 1000;
        assert_eq!(with(sleep, 64_000, 230_400_000), Ok(()));
        assert_eq!(with(sleep, 128_000, 460_800_000), Ok(()));

        // The short edge: a three-minute track cannot claim a huge file.
        let three_minutes = 180_000;
        assert_eq!(with(three_minutes, 128_000, 2_880_000), Ok(()));
        assert_eq!(
            with(three_minutes, 128_000, 5_760_000 + RENDITION_OVERHEAD_BYTES),
            Ok(())
        );
        assert_eq!(with(three_minutes, 128_000, 6_000_000), too_large);
        assert_eq!(with(three_minutes, 128_000, 1 << 30), too_large);
        // A one-millisecond track still has room for its container.
        assert_eq!(with(1, 64_000, RENDITION_OVERHEAD_BYTES), Ok(()));
        assert_eq!(with(1, 64_000, RENDITION_OVERHEAD_BYTES + 17), too_large);

        // Variable bitrate above nominal, as measured from libopus: fine.
        assert_eq!(with(45_000, 64_000, 415_330), Ok(()));
        // The arithmetic cannot wrap, whatever is passed in.
        assert_eq!(
            max_rendition_bytes(u64::MAX, u32::MAX),
            u64::MAX / 4000 + RENDITION_OVERHEAD_BYTES
        );
        assert_eq!(max_rendition_bytes(0, 0), RENDITION_OVERHEAD_BYTES);
    }

    fn unknown(codec: &str, bitrate: u32) -> UnknownRendition {
        UnknownRendition {
            codec: codec.into(),
            bitrate,
            blake3_root: Blake3Hash::from_bytes([0x44; 32]),
            // Far beyond anything a known codec could state for this
            // track: nothing acts on it.
            size: u64::MAX,
            seek: Vec::new(),
        }
    }

    /// ADR 0018: a rendition in a codec the reader does not know is
    /// ignored, and the manifest is not rejected for it.
    #[test]
    fn unknown_codecs_are_carried_and_ignored() {
        let key = secret(1);
        let mut manifest = sample_manifest(&key, 1);
        manifest.tracks[0].unknown_renditions = vec![
            unknown("flac", 900_000),
            unknown("flac", 1_400_000),
            unknown("zz9", 1),
        ];
        let signed = manifest.clone().sign(&key).unwrap();
        let decoded = SignedManifest::decode(signed.as_bytes()).unwrap();
        assert_eq!(decoded.manifest(), &manifest);
        // The known renditions are exactly the ones this reader can play.
        assert_eq!(decoded.manifest().tracks[0].renditions.len(), 2);
        assert!(crate::copy::LocalCopy::new(&decoded, 900_000).is_err());
        assert!(crate::copy::LocalCopy::new(&decoded, 128_000).is_ok());

        let check = |edit: fn(&mut Track), expected: ValidationError| {
            let mut manifest = sample_manifest(&secret(1), 1);
            edit(&mut manifest.tracks[0]);
            assert_eq!(manifest.validate(), Err(expected), "{expected:?}");
        };
        // A track with nothing this reader knows is no use to it.
        check(
            |t| {
                t.renditions.clear();
                t.unknown_renditions = vec![unknown("flac", 1)];
            },
            ValidationError::BadRenditionCount,
        );
        check(
            |t| t.unknown_renditions = (0..7).map(|n| unknown("flac", n)).collect(),
            ValidationError::BadRenditionCount,
        );
        check(
            |t| t.unknown_renditions = vec![unknown("flac", 2), unknown("flac", 1)],
            ValidationError::UnsortedRenditions,
        );
        check(
            |t| t.unknown_renditions = vec![unknown("flac", 1), unknown("flac", 1)],
            ValidationError::UnsortedRenditions,
        );
        check(
            |t| t.unknown_renditions = vec![unknown("wav", 1), unknown("flac", 1)],
            ValidationError::UnsortedRenditions,
        );
        for name in [
            "",
            "FLAC",
            "fl ac",
            "ogg-opus",
            &"x".repeat(MAX_CODEC_BYTES + 1),
        ] {
            let mut manifest = sample_manifest(&key, 1);
            manifest.tracks[0].unknown_renditions = vec![unknown(name, 1)];
            assert_eq!(
                manifest.validate(),
                Err(ValidationError::BadCodec),
                "{name:?}"
            );
        }

        // On the wire there is one list, in one order.
        let base = sample_manifest(&key, 1).to_fields();
        let with_renditions = |edit: fn(&mut Vec<Value>)| {
            let mut fields = base.clone();
            let Some(Value::Array(tracks)) = fields.get_mut(&key::TRACKS) else {
                unreachable!()
            };
            let Value::Map(track) = &mut tracks[0] else {
                unreachable!()
            };
            let Some(Value::Array(renditions)) = track.get_mut(&key::TRACK_RENDITIONS) else {
                unreachable!()
            };
            edit(renditions);
            SignedManifest::decode(&sign_fields(&secret(1), fields))
        };
        assert!(with_renditions(|_| {}).is_ok());
        assert_eq!(
            with_renditions(|r| r.swap(0, 1)),
            Err(ManifestError::Invalid(ValidationError::UnsortedRenditions))
        );
        assert_eq!(
            with_renditions(|r| r.push(r[0].clone())),
            Err(ManifestError::Invalid(ValidationError::UnsortedRenditions))
        );
        let without_codec = with_renditions(|r| {
            let Value::Map(rendition) = &mut r[0] else {
                unreachable!()
            };
            rendition.remove(&key::RENDITION_CODEC);
        });
        assert_eq!(
            without_codec,
            Err(ManifestError::Schema(SchemaError::MissingField(
                key::RENDITION_CODEC
            )))
        );
        let empty_seek = with_renditions(|r| {
            let Value::Map(rendition) = &mut r[0] else {
                unreachable!()
            };
            rendition.insert(key::RENDITION_SEEK, Value::Array(vec![]));
        });
        assert_eq!(
            empty_seek,
            Err(ManifestError::Schema(SchemaError::OutOfRange(
                key::RENDITION_SEEK
            )))
        );
    }

    #[test]
    fn seek_tables_fit_their_rendition() {
        let key = secret(1);
        let with = |seek: Vec<u64>| {
            let mut manifest = sample_manifest(&key, 1);
            // 180 s, 40 000 bytes.
            manifest.tracks[0].renditions[0].seek = seek;
            manifest.validate()
        };
        let bad = Err(ValidationError::BadSeekTable);
        assert_eq!(max_seek_entries(180_000), 19);
        assert_eq!(max_seek_entries(9_999), 1);
        assert_eq!(max_seek_entries(10_000), 2);
        assert_eq!(with(vec![]), Ok(()));
        assert_eq!(with(vec![0]), Ok(()));
        assert_eq!(with((0..19).map(|n| n * 2_000).collect()), Ok(()));
        assert_eq!(with((0..20).map(|n| n * 2_000).collect()), bad);
        assert_eq!(with(vec![100, 100]), bad);
        assert_eq!(with(vec![200, 100]), bad);
        assert_eq!(with(vec![0, 39_999]), Ok(()));
        assert_eq!(with(vec![0, 40_000]), bad);
        assert_eq!(with(vec![u64::MAX]), bad);

        let mut manifest = sample_manifest(&key, 1);
        manifest.tracks[1].renditions[1].seek = vec![4_000, 9_000, 30_000];
        let signed = manifest.clone().sign(&key).unwrap();
        assert_eq!(
            SignedManifest::decode(signed.as_bytes())
                .unwrap()
                .manifest(),
            &manifest
        );
        // An unknown rendition's table is held to the same form.
        let mut manifest = sample_manifest(&key, 1);
        manifest.tracks[0].unknown_renditions = vec![UnknownRendition {
            seek: vec![5, 4],
            ..unknown("flac", 1)
        }];
        assert_eq!(manifest.validate(), bad);
    }

    #[test]
    fn loudness_fields_and_the_player_rule() {
        // Gain is applied as measured while it leaves the peak under the
        // ceiling of -1.0 dBTP, and reduced to exactly that otherwise.
        assert_eq!(playback_gain_centi_db(-350, -120), -350);
        assert_eq!(playback_gain_centi_db(600, -900), 600);
        assert_eq!(playback_gain_centi_db(600, -300), 200);
        assert_eq!(playback_gain_centi_db(0, 0), -100);
        assert_eq!(playback_gain_centi_db(-100, 0), -100);
        assert_eq!(playback_gain_centi_db(500, 50), -150);
        // Over the whole range a manifest can state, the peak after gain
        // is at or under the ceiling and the gain is never raised.
        let limit = MAX_ABS_GAIN_CENTI_DB;
        for gain in [-limit, -1, 0, 1, limit] {
            for peak in [-limit, -101, -100, -99, 0, limit] {
                let applied = playback_gain_centi_db(gain, peak);
                assert!(applied <= gain);
                assert!(applied + peak <= PEAK_CEILING_CENTI_DB);
            }
        }
        // Outside it nothing wraps.
        for (gain, peak) in [(i32::MAX, i32::MIN), (i32::MIN, i32::MAX)] {
            assert!(playback_gain_centi_db(gain, peak) <= gain);
        }

        // A quiet interlude on a loud album: on its own it is raised, in
        // album order it gets the album's gain like every other track.
        let key = secret(1);
        let mut manifest = sample_manifest(&key, 1);
        manifest.album_gain_centi_db = -700;
        manifest.album_true_peak_centi_db = -20;
        manifest.tracks[0].gain_centi_db = 900;
        manifest.tracks[0].true_peak_centi_db = -1500;
        manifest.tracks[1].gain_centi_db = -750;
        manifest.tracks[1].true_peak_centi_db = -20;
        assert_eq!(manifest.playback_gain_centi_db(0, false), Some(900));
        assert_eq!(manifest.playback_gain_centi_db(0, true), Some(-700));
        assert_eq!(manifest.playback_gain_centi_db(1, false), Some(-750));
        assert_eq!(manifest.playback_gain_centi_db(1, true), Some(-700));
        assert_eq!(manifest.playback_gain_centi_db(2, true), None);
        let signed = manifest.clone().sign(&key).unwrap();
        assert_eq!(
            SignedManifest::decode(signed.as_bytes())
                .unwrap()
                .manifest(),
            &manifest
        );

        for edit in [
            (|m| m.album_gain_centi_db = MAX_ABS_GAIN_CENTI_DB + 1) as fn(&mut Manifest),
            |m| m.album_true_peak_centi_db = -MAX_ABS_GAIN_CENTI_DB - 1,
            |m| m.tracks[1].true_peak_centi_db = i32::MIN,
        ] {
            let mut manifest = sample_manifest(&key, 1);
            edit(&mut manifest);
            assert_eq!(manifest.validate(), Err(ValidationError::GainOutOfRange));
        }
    }

    /// The artist's note is signed and carried; without one the bytes
    /// are what they were before there were notes.
    #[test]
    fn a_note_is_signed_and_carried() {
        let key = secret(1);
        let plain = sample_manifest(&key, 1);
        let mut noted = plain.clone();
        noted.note = "Recorded in a week.\nThank you for listening.".into();
        let signed = noted.clone().sign(&key).unwrap();
        let decoded = SignedManifest::decode(signed.as_bytes()).unwrap();
        assert_eq!(decoded.manifest().note, noted.note);
        assert_ne!(signed.hash(), plain.sign(&key).unwrap().hash());
    }

    /// ADR 0018: extensions are signed, carried, and change nothing.
    #[test]
    fn extensions_are_signed_and_change_nothing() {
        use crate::extensions::ExtensionValue;
        let key = secret(1);
        let plain = sample_manifest(&key, 1).sign(&key).unwrap();
        let mut manifest = sample_manifest(&key, 1);
        manifest
            .extensions
            .insert("upc", ExtensionValue::Text("0123456789012".into()));
        manifest.tracks[0]
            .extensions
            .insert("isrc", ExtensionValue::Text("FIXXX2600001".into()));
        manifest.tracks[0]
            .extensions
            .insert("org.example.unheard-of", ExtensionValue::Uint(7));
        let signed = manifest.clone().sign(&key).unwrap();
        let decoded = SignedManifest::decode(signed.as_bytes()).unwrap();
        assert_eq!(decoded.manifest(), &manifest);
        assert_eq!(
            decoded.manifest().tracks[0].extensions.text("isrc"),
            Some("FIXXX2600001")
        );
        // Signed: a different hash. The same release, the same audio.
        assert_ne!(signed.hash(), plain.hash());
        assert_eq!(signed.key(), plain.key());
        assert_eq!(
            crate::copy::LocalCopy::new(&signed, 128_000)
                .unwrap()
                .chunk_count(0),
            crate::copy::LocalCopy::new(&plain, 128_000)
                .unwrap()
                .chunk_count(0)
        );
        // Changing one after signing breaks the signature like any field.
        let mut fields = manifest.to_fields();
        fields.insert(key::SIGNER, Value::Bytes(key.public().as_bytes().to_vec()));
        fields.insert(
            key::SIGNATURE,
            Value::Bytes(signed.signature().as_bytes().to_vec()),
        );
        assert_eq!(
            SignedManifest::decode(&Value::Map(fields.clone()).encode()),
            Ok(signed)
        );
        fields.remove(&key::EXTENSIONS);
        assert_eq!(
            SignedManifest::decode(&Value::Map(fields).encode()),
            Err(ManifestError::BadSignature)
        );
        // The limits hold when signing and when decoding.
        let mut manifest = sample_manifest(&key, 1);
        manifest
            .extensions
            .insert("Not A Key", ExtensionValue::Uint(1));
        assert_eq!(
            manifest.clone().sign(&key),
            Err(ManifestError::Extensions(ExtensionsError::BadKey))
        );
        assert_eq!(
            SignedManifest::decode(&sign_fields(&key, manifest.to_fields())),
            Err(ManifestError::Extensions(ExtensionsError::BadKey))
        );
    }

    #[test]
    fn oversized_manifest_is_rejected() {
        assert_eq!(
            SignedManifest::decode(&vec![0; MAX_MANIFEST_BYTES + 1]),
            Err(ManifestError::TooLarge)
        );
    }

    /// The 1 MiB limit against the largest things an artist would really
    /// sign: the numbers quoted in ADR 0018 and `docs/spec/manifest.md`.
    #[test]
    fn real_manifests_at_the_track_limit_fit_with_seek_tables() {
        let key = secret(1);
        let build = |tracks: u64, duration_ms: u64| {
            let mut manifest = sample_manifest(&key, 1);
            let template = manifest.tracks[0].clone();
            manifest.tracks = (0..tracks)
                .map(|n| {
                    let mut track = template.clone();
                    let mut id = [0u8; 16];
                    id[..8].copy_from_slice(&n.to_be_bytes());
                    track.track_id = TrackId::from_bytes(id);
                    track.title = format!("A title of ordinary length {n:03}");
                    track.duration_ms = duration_ms;
                    track.extensions.insert(
                        "isrc",
                        crate::extensions::ExtensionValue::Text("FIXXX2600001".into()),
                    );
                    for rendition in &mut track.renditions {
                        rendition.size = duration_ms * u64::from(rendition.bitrate) / 8000;
                        let step = rendition.size / max_seek_entries(duration_ms);
                        rendition.seek = (0..max_seek_entries(duration_ms))
                            .map(|entry| entry * step + 900)
                            .collect();
                    }
                    track
                })
                .collect();
            manifest.sign(&key).map(|signed| signed.as_bytes().len())
        };
        // 512 six-minute tracks, two renditions each, full seek tables.
        let six_minutes = build(512, 360_000).unwrap();
        assert!((250_000..350_000).contains(&six_minutes), "{six_minutes}");
        // 512 twenty-minute tracks still fit.
        let twenty_minutes = build(512, 1_200_000).unwrap();
        assert!(twenty_minutes < MAX_MANIFEST_BYTES, "{twenty_minutes}");
        // 512 one-hour tracks with full tables do not: such a release
        // signs shorter tables or none, which is always allowed.
        assert_eq!(build(512, 3_600_000), Err(ManifestError::TooLarge));
    }

    proptest! {
        #[test]
        fn arbitrary_manifests_round_trip((seed, manifest) in arb_manifest()) {
            let key = SecretKey::from_seed(seed);
            let signed = manifest.clone().sign(&key).unwrap();
            let decoded = SignedManifest::decode(signed.as_bytes()).unwrap();
            prop_assert_eq!(decoded.manifest(), &manifest);
            prop_assert_eq!(decoded.as_bytes(), signed.as_bytes());

            // Decode, re-encode through the generic CBOR layer: identical.
            let value = Value::decode(signed.as_bytes()).unwrap();
            prop_assert_eq!(value.encode(), signed.as_bytes());
        }

        #[test]
        fn any_byte_change_is_rejected(
            (seed, manifest) in arb_manifest(),
            position in any::<proptest::sample::Index>(),
            xor in 1u8..,
        ) {
            let signed = manifest.sign(&SecretKey::from_seed(seed)).unwrap();
            let mut tampered = signed.as_bytes().to_vec();
            let position = position.index(tampered.len());
            tampered[position] ^= xor;
            prop_assert!(SignedManifest::decode(&tampered).is_err());
        }

        #[test]
        fn random_bytes_never_decode(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
            prop_assert!(SignedManifest::decode(&bytes).is_err());
        }
    }
}
