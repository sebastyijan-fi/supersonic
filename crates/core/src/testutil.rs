//! Shared fixtures and proptest strategies for the unit tests.
//!
//! TEST ONLY. This module is compiled only under `cfg(test)`. The keys here
//! are derived from fixed, public seeds: they are not secret and must never
//! sign anything real.

use proptest::prelude::*;

use crate::keys::SecretKey;
use crate::manifest::{
    max_rendition_bytes, Artwork, Credit, Manifest, ReleaseKind, Rendition, Track, MAX_BITRATE,
    MAX_DURATION_MS,
};
use crate::types::{Blake3Hash, ReleaseId, Timestamp, TrackId};

/// A fixed TEST-ONLY key from a public seed (`[n; 32]`). Not a secret.
pub(crate) fn secret(n: u8) -> SecretKey {
    SecretKey::from_seed([n; 32])
}

/// The release date used by [`sample_manifest`].
pub(crate) const SAMPLE_RELEASE_AT: Timestamp = Timestamp(1_800_000_000);

/// A small, valid two-track manifest for `key` at `version`.
pub(crate) fn sample_manifest(key: &SecretKey, version: u64) -> Manifest {
    let track = |n: u8, size: u64| Track {
        track_id: TrackId::from_bytes([n; 16]),
        title: format!("Track {n}"),
        duration_ms: 180_000,
        gain_centi_db: -350,
        renditions: vec![
            Rendition {
                bitrate: 64_000,
                blake3_root: Blake3Hash::from_bytes([n; 32]),
                size,
            },
            Rendition {
                bitrate: 128_000,
                blake3_root: Blake3Hash::from_bytes([n + 100; 32]),
                size: size * 2,
            },
        ],
    };
    Manifest {
        artist_pubkey: key.public(),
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
        -6000i32..=6000,
        proptest::collection::btree_map(
            1u32..=MAX_BITRATE,
            (any::<[u8; 32]>(), any::<u64>()),
            1..=3,
        ),
    )
        .prop_map(
            move |(id_tail, title, duration_ms, gain_centi_db, renditions)| {
                // The first byte is the index, so track ids are always unique.
                let mut track_id = [index as u8; 16];
                track_id[1..].copy_from_slice(&id_tail);
                Track {
                    track_id: TrackId::from_bytes(track_id),
                    title,
                    duration_ms,
                    gain_centi_db,
                    renditions: renditions
                        .into_iter()
                        .map(|(bitrate, (root, size))| Rendition {
                            bitrate,
                            blake3_root: Blake3Hash::from_bytes(root),
                            // Anywhere from 1 to the most this duration and
                            // bitrate allow.
                            size: 1 + size % max_rendition_bytes(duration_ms, bitrate),
                        })
                        .collect(),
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
        any::<[u8; 32]>(),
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
                supersedes,
            )| {
                let manifest = Manifest {
                    artist_pubkey: SecretKey::from_seed(seed).public(),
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
