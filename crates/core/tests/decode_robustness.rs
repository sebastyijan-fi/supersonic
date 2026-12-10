//! The decoders are the first thing every untrusted byte hits. Whatever
//! they are given, they return; they never panic. And what they accept is
//! exactly the canonical encoding of what they return.
//!
//! This runs on the stable toolchain in CI. The coverage-guided versions
//! are the cargo-fuzz targets in `fuzz/`.

use proptest::prelude::*;
use supersonic_core::copy::LocalCopy;
use supersonic_core::extensions::{ExtensionValue, Extensions};
use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::{
    Artwork, Codec, Credit, Manifest, ReleaseKind, Rendition, SignedManifest, Track,
    UnknownRendition,
};
use supersonic_core::revocation::{Revocation, SignedRevocation};
use supersonic_core::types::{ArtistId, Blake3Hash, ReleaseId, Timestamp, TrackId};

/// A valid signed manifest and revocation to start mutating from.
/// TEST-ONLY key from a fixed public seed.
fn seeds() -> (Vec<u8>, Vec<u8>) {
    let key = SecretKey::from_seed([3; 32]);
    let artist_id = ArtistId::from_bytes([7; 32]);
    let mut extensions = Extensions::new();
    extensions.insert("isrc", ExtensionValue::Text("FIXXX2600001".into()));
    let manifest = Manifest {
        artist_id,
        release_id: ReleaseId::from_bytes([1; 16]),
        version: 2,
        kind: ReleaseKind::Ep,
        title: "Robust".into(),
        release_at: Timestamp(1_800_000_000),
        artwork: Artwork {
            blake3_root: Blake3Hash::of(b"art"),
            size: 40_000,
        },
        credits: vec![Credit {
            name: "A".into(),
            role: "b".into(),
        }],
        tracks: (0..3u8)
            .map(|n| Track {
                track_id: TrackId::from_bytes([n; 16]),
                title: format!("Track {n}"),
                duration_ms: 200_000,
                gain_centi_db: -350,
                true_peak_centi_db: -80,
                renditions: vec![
                    Rendition {
                        codec: Codec::OggOpus,
                        bitrate: 64_000,
                        blake3_root: Blake3Hash::of(&[n, 0]),
                        size: 1_600_000,
                        seek: Vec::new(),
                    },
                    Rendition {
                        codec: Codec::OggOpus,
                        bitrate: 128_000,
                        blake3_root: Blake3Hash::of(&[n, 1]),
                        size: 3_200_000,
                        seek: (0..21).map(|n| 4_000 + n * 150_000).collect(),
                    },
                ],
                unknown_renditions: vec![UnknownRendition {
                    codec: "flac".into(),
                    bitrate: 900_000,
                    blake3_root: Blake3Hash::of(&[n, 2]),
                    size: 22_000_000,
                    seek: Vec::new(),
                }],
                extensions: extensions.clone(),
            })
            .collect(),
        supersedes: Some(Blake3Hash::of(b"previous")),
        album_gain_centi_db: -410,
        album_true_peak_centi_db: -80,
        note: String::new(),
        extensions: Extensions::new(),
    }
    .sign(&key)
    .unwrap();
    let revocation = Revocation {
        artist_id,
        release_id: ReleaseId::from_bytes([1; 16]),
        revoked_at: Timestamp(1_800_000_500),
    }
    .sign(&key);
    (manifest.as_bytes().to_vec(), revocation.as_bytes().to_vec())
}

fn check(data: &[u8]) {
    if let Ok(manifest) = SignedManifest::decode(data) {
        assert_eq!(manifest.as_bytes(), data);
        assert_eq!(manifest.manifest().validate(), Ok(()));
        for rendition in &manifest.manifest().tracks[0].renditions {
            let _ = LocalCopy::new(&manifest, rendition.bitrate);
        }
    }
    if let Ok(revocation) = SignedRevocation::decode(data) {
        assert_eq!(revocation.as_bytes(), data);
    }
}

/// One edit to a byte string.
#[derive(Clone, Debug)]
enum Edit {
    Set(prop::sample::Index, u8),
    Flip(prop::sample::Index, u8),
    Insert(prop::sample::Index, Vec<u8>),
    Remove(prop::sample::Index, u8),
    Truncate(prop::sample::Index),
    /// Overwrite eight bytes with a big-endian integer: this is how a
    /// length or size becomes absurd.
    Huge(prop::sample::Index, u64),
}

fn edit() -> impl Strategy<Value = Edit> {
    prop_oneof![
        (any::<prop::sample::Index>(), any::<u8>()).prop_map(|(i, b)| Edit::Set(i, b)),
        (any::<prop::sample::Index>(), 0u8..8).prop_map(|(i, b)| Edit::Flip(i, b)),
        (
            any::<prop::sample::Index>(),
            prop::collection::vec(any::<u8>(), 1..12)
        )
            .prop_map(|(i, v)| Edit::Insert(i, v)),
        (any::<prop::sample::Index>(), 1u8..12).prop_map(|(i, n)| Edit::Remove(i, n)),
        any::<prop::sample::Index>().prop_map(Edit::Truncate),
        (
            any::<prop::sample::Index>(),
            prop_oneof![Just(u64::MAX), Just(1 << 62), Just(1 << 32), any::<u64>()]
        )
            .prop_map(|(i, n)| Edit::Huge(i, n)),
    ]
}

fn apply(data: &mut Vec<u8>, edit: &Edit) {
    if data.is_empty() {
        return;
    }
    match edit {
        Edit::Set(at, byte) => {
            let at = at.index(data.len());
            data[at] = *byte;
        }
        Edit::Flip(at, bit) => {
            let at = at.index(data.len());
            data[at] ^= 1 << bit;
        }
        Edit::Insert(at, bytes) => {
            let at = at.index(data.len());
            data.splice(at..at, bytes.iter().copied());
        }
        Edit::Remove(at, count) => {
            let at = at.index(data.len());
            let end = data.len().min(at + usize::from(*count));
            data.drain(at..end);
        }
        Edit::Truncate(at) => data.truncate(at.index(data.len())),
        Edit::Huge(at, value) => {
            let at = at.index(data.len());
            for (byte, new) in data[at..].iter_mut().zip(value.to_be_bytes()) {
                *byte = new;
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn arbitrary_bytes_never_panic(data in prop::collection::vec(any::<u8>(), 0..512)) {
        check(&data);
    }

    #[test]
    fn mutated_messages_never_panic(
        which in any::<bool>(),
        edits in prop::collection::vec(edit(), 1..6),
    ) {
        let (manifest, revocation) = seeds();
        let mut data = if which { manifest } else { revocation };
        for edit in &edits {
            apply(&mut data, edit);
        }
        check(&data);
    }
}

#[test]
fn the_unmutated_messages_are_accepted() {
    let (manifest, revocation) = seeds();
    assert!(SignedManifest::decode(&manifest).is_ok());
    assert!(SignedRevocation::decode(&revocation).is_ok());
}
