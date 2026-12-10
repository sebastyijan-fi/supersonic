//! Shared fixtures and proptest strategies for the unit tests.
//!
//! TEST ONLY. This module is compiled only under `cfg(test)`. The keys here
//! are derived from fixed, public seeds: they are not secret and must never
//! sign anything real.

use proptest::prelude::*;

use crate::extensions::Extensions;
use crate::keys::SecretKey;
use crate::manifest::{
    max_rendition_bytes, Artwork, Codec, Credit, Manifest, ReleaseKind, Rendition, Track,
    MAX_BITRATE, MAX_DURATION_MS,
};
use crate::types::{ArtistId, Blake3Hash, ReleaseId, Timestamp, TrackId};

/// A fixed TEST-ONLY key from a public seed (`[n; 32]`). Not a secret.
pub(crate) fn secret(n: u8) -> SecretKey {
    SecretKey::from_seed([n; 32])
}

/// A made-up artist id for `key`, for tests that are not about identity:
/// the key's own bytes. No genesis document hashes to it.
pub(crate) fn artist_of(key: &SecretKey) -> ArtistId {
    ArtistId::from_bytes(*key.public().as_bytes())
}

/// The release date used by [`sample_manifest`].
pub(crate) const SAMPLE_RELEASE_AT: Timestamp = Timestamp(1_800_000_000);

/// A small, valid two-track manifest for the made-up artist of `key`
/// ([`artist_of`]) at `version`.
pub(crate) fn sample_manifest(key: &SecretKey, version: u64) -> Manifest {
    let track = |n: u8, size: u64| Track {
        track_id: TrackId::from_bytes([n; 16]),
        title: format!("Track {n}"),
        duration_ms: 180_000,
        gain_centi_db: -350,
        true_peak_centi_db: -120,
        renditions: vec![
            Rendition {
                codec: Codec::OggOpus,
                bitrate: 64_000,
                blake3_root: Blake3Hash::from_bytes([n; 32]),
                size,
                seek: Vec::new(),
            },
            Rendition {
                codec: Codec::OggOpus,
                bitrate: 128_000,
                blake3_root: Blake3Hash::from_bytes([n + 100; 32]),
                size: size * 2,
                seek: Vec::new(),
            },
        ],
        unknown_renditions: Vec::new(),
        extensions: Extensions::new(),
    };
    Manifest {
        artist_id: artist_of(key),
        release_id: ReleaseId::from_bytes([9; 16]),
        version,
        kind: ReleaseKind::Single,
        title: "Sample".into(),
        release_at: SAMPLE_RELEASE_AT,
        artwork: Artwork {
            blake3_root: Blake3Hash::from_bytes([0xaa; 32]),
            size: 123_456,
        },
        credits: vec![Credit {
            name: "Someone".into(),
            role: "producer".into(),
        }],
        // 40 000 bytes is three chunks, 20 000 is two.
        tracks: vec![track(1, 40_000), track(2, 20_000)],
        supersedes: (version > 1).then(|| Blake3Hash::from_bytes([version as u8; 32])),
        album_gain_centi_db: -400,
        album_true_peak_centi_db: -120,
        note: String::new(),
        extensions: Extensions::new(),
    }
}

fn arb_text() -> impl Strategy<Value = String> {
    // Any Unicode, 1..=40 chars: at most 160 bytes, within the limit.
    "\\PC{1,40}"
}

fn arb_track(index: usize) -> impl Strategy<Value = Track> {
    (
        any::<[u8; 15]>(),
        arb_text(),
        1u64..=MAX_DURATION_MS,
        (-6000i32..=6000, -6000i32..=6000),
        proptest::collection::btree_map(
            1u32..=MAX_BITRATE,
            (any::<[u8; 32]>(), any::<u64>(), any::<bool>()),
            1..=3,
        ),
    )
        .prop_map(
            move |(
                id_tail,
                title,
                duration_ms,
                (gain_centi_db, true_peak_centi_db),
                renditions,
            )| {
                // The first byte is the index, so track ids are always unique.
                let mut track_id = [index as u8; 16];
                track_id[1..].copy_from_slice(&id_tail);
                Track {
                    track_id: TrackId::from_bytes(track_id),
                    title,
                    duration_ms,
                    gain_centi_db,
                    true_peak_centi_db,
                    renditions: renditions
                        .into_iter()
                        .map(|(bitrate, (root, size, seek))| {
                            // Anywhere from 1 to the most this duration and
                            // bitrate allow.
                            let size = 1 + size % max_rendition_bytes(duration_ms, bitrate);
                            Rendition {
                                codec: Codec::OggOpus,
                                bitrate,
                                blake3_root: Blake3Hash::from_bytes(root),
                                size,
                                // One entry, or two where there is room.
                                seek: match (seek, size > 1 && duration_ms >= 10_000) {
                                    (false, _) => Vec::new(),
                                    (true, false) => vec![0],
                                    (true, true) => vec![0, size - 1],
                                },
                            }
                        })
                        .collect(),
                    unknown_renditions: Vec::new(),
                    extensions: Extensions::new(),
                }
            },
        )
}

/// An arbitrary valid manifest, with the seed of the key that owns it.
pub(crate) fn arb_manifest() -> impl Strategy<Value = ([u8; 32], Manifest)> {
    let tracks = (1usize..=4).prop_flat_map(|count| (0..count).map(arb_track).collect::<Vec<_>>());
    (
        any::<[u8; 32]>(),
        any::<[u8; 16]>(),
        1u64..=u64::MAX,
        prop_oneof![
            Just(ReleaseKind::Single),
            Just(ReleaseKind::Ep),
            Just(ReleaseKind::Album)
        ],
        arb_text(),
        any::<u64>(),
        (any::<[u8; 32]>(), 1u64..=crate::manifest::MAX_ARTWORK_BYTES),
        proptest::collection::vec((arb_text(), arb_text()), 0..4),
        tracks,
        (any::<[u8; 32]>(), -6000i32..=6000, -6000i32..=6000),
    )
        .prop_map(
            |(
                seed,
                release_id,
                version,
                kind,
                title,
                release_at,
                artwork,
                credits,
                tracks,
                (supersedes, album_gain_centi_db, album_true_peak_centi_db),
            )| {
                let manifest = Manifest {
                    artist_id: artist_of(&SecretKey::from_seed(seed)),
                    release_id: ReleaseId::from_bytes(release_id),
                    version,
                    kind,
                    title,
                    release_at: Timestamp(release_at),
                    artwork: Artwork {
                        blake3_root: Blake3Hash::from_bytes(artwork.0),
                        size: artwork.1,
                    },
                    credits: credits
                        .into_iter()
                        .map(|(name, role)| Credit { name, role })
                        .collect(),
                    tracks,
                    supersedes: (version > 1).then(|| Blake3Hash::from_bytes(supersedes)),
                    album_gain_centi_db,
                    album_true_peak_centi_db,
                    note: String::new(),
                    extensions: Extensions::new(),
                };
                (seed, manifest)
            },
        )
}

/// [`sample_manifest`] with a chosen release date, signed.
pub(crate) fn signed_sample(
    key: &SecretKey,
    version: u64,
    release_at: Timestamp,
) -> crate::manifest::SignedManifest {
    let mut manifest = sample_manifest(key, version);
    manifest.release_at = release_at;
    manifest.sign(key).unwrap()
}
