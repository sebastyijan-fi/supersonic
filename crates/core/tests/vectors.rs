//! Test vectors for protocol version 0: one of every signed message, made
//! from fixed seeds, as hex in `docs/spec/vectors-v0.txt`.
//!
//! Another implementation checks itself against that file. This test
//! checks that the file is what this implementation produces (signing with
//! Ed25519 is deterministic), that every message in it decodes back to the
//! same bytes, and that the verdicts stated in it hold.
//!
//! All keys here are TEST-ONLY, derived from the public seeds in the file.
//! After a deliberate change of the format, rewrite the file with
//! `SUPERSONIC_WRITE_VECTORS=1 cargo test -p supersonic-core --test vectors`.

use std::collections::BTreeMap;
use std::fmt::Write;

use supersonic_core::extensions::{ExtensionValue, Extensions};
use supersonic_core::identity::{
    ArtistRecord, Delegate, DelegateScope, EndorsementList, Genesis, Gig, KeyState, LinkKind,
    Photo, PreviousKey, ProfileLink, ProfileOutcome, ProfileRank, SignedGenesis, SignedProfile,
    Standing,
};
use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::{
    Artwork, Codec, Credit, Manifest, ReleaseKind, Rendition, SignedManifest, Track,
    UnknownRendition,
};
use supersonic_core::revocation::{Revocation, SignedRevocation};
use supersonic_core::types::{Blake3Hash, ReleaseId, Timestamp, TrackId};

const FILE: &str = include_str!("../../../docs/spec/vectors-v0.txt");
const PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors-v0.txt"
);
const CREATED_AT: u64 = 1_800_000_000;
const DAY: u64 = 86_400;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        write!(text, "{byte:02x}").unwrap();
        text
    })
}

fn unhex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2), "odd hex length");
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

struct Vectors {
    genesis: SignedGenesis,
    profile_1: SignedProfile,
    profile_2: SignedProfile,
    endorsements: EndorsementList,
    manifest: SignedManifest,
    revocation: SignedRevocation,
}

fn build() -> Vectors {
    let signing = SecretKey::from_seed([1; 32]);
    let recovery = SecretKey::from_seed([2; 32]);
    let second = SecretKey::from_seed([3; 32]);
    let label = SecretKey::from_seed([4; 32]);
    let status = SecretKey::from_seed([5; 32]);

    let genesis = Genesis {
        signing_key: signing.public(),
        recovery_key: recovery.public(),
        created_at: Timestamp(CREATED_AT),
        nonce: std::array::from_fn(|n| n as u8),
    }
    .sign(&signing, &recovery)
    .unwrap();
    let artist_id = genesis.artist_id();
    let mut record = ArtistRecord::new(genesis.clone());

    // Profile 1, signed by the signing key: delegates, an origin, a
    // support link and an extension.
    let mut profile = record.next_profile(Timestamp(CREATED_AT + DAY));
    let mut delegated = vec![
        Delegate {
            key: label.public(),
            scope: DelegateScope::Publish,
            expires_at: Timestamp(CREATED_AT + 31 * DAY),
        },
        Delegate {
            key: status.public(),
            scope: DelegateScope::Status,
            expires_at: Timestamp(CREATED_AT + 400 * DAY),
        },
    ];
    delegated.sort_by_key(|delegate| (delegate.key, delegate.scope));
    profile.delegated = delegated;
    profile.origins = vec!["origin.example".into()];
    profile.links = vec![
        ProfileLink {
            label: "Shop".into(),
            url: "https://shop.example/".into(),
            kind: LinkKind::Support,
        },
        ProfileLink {
            label: "Website".into(),
            url: "https://artist.example/".into(),
            kind: LinkKind::Social,
        },
    ];
    profile.about = "A fixture.\nTwo lines.".into();
    profile.photo = Some(Photo {
        hash: Blake3Hash::from_bytes([0x70; 32]),
        size: 4096,
    });
    profile.gigs = vec![
        Gig {
            date: "2027-03-14".into(),
            venue: "Test Hall".into(),
            city: "Testville".into(),
            url: "https://tickets.example/1".into(),
        },
        Gig {
            date: "2027-04-02".into(),
            venue: "A living room".into(),
            city: String::new(),
            url: String::new(),
        },
    ];
    profile.name = "Test Artist".into();
    profile.extensions.insert(
        "contact",
        ExtensionValue::Text("mailto:fixture@example.org".into()),
    );
    let profile_1 = profile.sign(&signing).unwrap();
    assert_eq!(
        record.offer(std::slice::from_ref(&profile_1)),
        Ok(ProfileOutcome::Adopted {
            replaced_branch: false
        })
    );

    // A manifest and a revocation signed by the first signing key.
    let mut extensions = Extensions::new();
    extensions.insert("isrc", ExtensionValue::Text("AA-TST-26-00001".into()));
    let track = |n: u8, title: &str, duration_ms: u64| Track {
        track_id: TrackId::from_bytes([n; 16]),
        title: title.into(),
        duration_ms,
        gain_centi_db: -712,
        true_peak_centi_db: -31,
        renditions: vec![
            Rendition {
                codec: Codec::OggOpus,
                bitrate: 64_000,
                blake3_root: Blake3Hash::from_bytes([n; 32]),
                size: duration_ms * 8,
                seek: vec![811, 80_123, 160_456],
            },
            Rendition {
                codec: Codec::OggOpus,
                bitrate: 128_000,
                blake3_root: Blake3Hash::from_bytes([n + 0x40; 32]),
                size: duration_ms * 16,
                seek: Vec::new(),
            },
        ],
        unknown_renditions: vec![UnknownRendition {
            codec: "flac".into(),
            bitrate: 900_000,
            blake3_root: Blake3Hash::from_bytes([n + 0x80; 32]),
            size: 3_000_000,
            seek: Vec::new(),
        }],
        extensions: extensions.clone(),
    };
    let manifest = Manifest {
        artist_id,
        release_id: ReleaseId::from_bytes([0xa1; 16]),
        version: 1,
        kind: ReleaseKind::Single,
        title: "Vector".into(),
        release_at: Timestamp(CREATED_AT + 2 * DAY),
        artwork: Artwork {
            blake3_root: Blake3Hash::from_bytes([0xcc; 32]),
            size: 123_456,
        },
        credits: vec![Credit {
            name: "Test Artist".into(),
            role: "artist".into(),
        }],
        tracks: vec![track(1, "One", 25_000), track(2, "Two", 30_500)],
        supersedes: None,
        album_gain_centi_db: -690,
        album_true_peak_centi_db: -31,
        note: "A fixture release.\nSecond line.".into(),
        extensions: Extensions::new(),
    }
    .sign(&signing)
    .unwrap();
    let revocation = Revocation {
        artist_id,
        release_id: ReleaseId::from_bytes([0xb2; 16]),
        revoked_at: Timestamp(CREATED_AT + 3 * DAY),
    }
    .sign(&signing);

    // Profile 2, signed by the recovery key: a new signing key, the first
    // one marked compromised, and an endorsement list with the manifest on
    // it and the revocation not.
    let endorsements = EndorsementList::build([manifest.hash()]).unwrap();
    let mut profile = record.next_profile(Timestamp(CREATED_AT + 10 * DAY));
    profile.previous_keys = vec![PreviousKey {
        key: profile.signing_key,
        state: KeyState::Compromised,
    }];
    profile.signing_key = second.public();
    profile.endorsed = Some(endorsements.named());
    profile.delegated.clear();
    let profile_2 = profile.sign(&recovery).unwrap();
    assert_eq!(
        record.offer(&[profile_1.clone(), profile_2.clone()]),
        Ok(ProfileOutcome::Adopted {
            replaced_branch: false
        })
    );

    Vectors {
        genesis,
        profile_1,
        profile_2,
        endorsements,
        manifest,
        revocation,
    }
}

fn render(vectors: &Vectors) -> String {
    let mut record = ArtistRecord::new(vectors.genesis.clone());
    record
        .offer(&[vectors.profile_1.clone(), vectors.profile_2.clone()])
        .unwrap();
    let mut text = String::from(
        "# Supersonic protocol version 0: test vectors.\n\
         #\n\
         # Made by crates/core/tests/vectors.rs, which also checks this file. Every\n\
         # value is lowercase hex. The keys are TEST-ONLY: Ed25519 keys from the\n\
         # 32-byte seeds below, which are public. They must never sign anything\n\
         # real.\n\
         #\n\
         # See docs/spec/identity.md and docs/spec/manifest.md for what the\n\
         # messages mean. In short: an artist is created (genesis), publishes a\n\
         # profile, a manifest and a revocation with the first signing key, and\n\
         # then recovers with the recovery key (profile 2), marking the first\n\
         # signing key compromised and endorsing the manifest but not the\n\
         # revocation.\n\n",
    );
    let mut line = |name: &str, value: String| writeln!(text, "{name} = {value}").unwrap();
    for (name, seed) in [
        ("seed.signing", 1u8),
        ("seed.recovery", 2),
        ("seed.second_signing", 3),
        ("seed.publish_delegate", 4),
        ("seed.status_delegate", 5),
    ] {
        line(name, hex(&[seed; 32]));
        let public = SecretKey::from_seed([seed; 32]).public();
        line(&name.replace("seed.", "public."), hex(public.as_bytes()));
    }
    line("genesis", hex(vectors.genesis.as_bytes()));
    line("genesis.hash", vectors.genesis.hash().to_string());
    line("artist_id", vectors.genesis.artist_id().to_string());
    line("profile_1", hex(vectors.profile_1.as_bytes()));
    line("profile_1.hash", vectors.profile_1.hash().to_string());
    line("manifest", hex(vectors.manifest.as_bytes()));
    line("manifest.hash", vectors.manifest.hash().to_string());
    line("revocation", hex(vectors.revocation.as_bytes()));
    line("revocation.hash", vectors.revocation.hash().to_string());
    line("endorsement_list", hex(vectors.endorsements.as_bytes()));
    line(
        "endorsement_list.hash",
        vectors.endorsements.named().hash.to_string(),
    );
    line("profile_2", hex(vectors.profile_2.as_bytes()));
    line("profile_2.hash", vectors.profile_2.hash().to_string());
    line("chain_message", hex(&record.to_message()));
    // The recovery key as twelve words (identity.md, section 8). The
    // words are BIP-39's own vectors; the seeds are this protocol's.
    for (n, byte) in [0x00u8, 0xff, 0x7f].into_iter().enumerate() {
        let words = supersonic_core::recovery_words::RecoveryWords::from_entropy([byte; 16]);
        line(&format!("recovery_words.{n}.entropy"), hex(&[byte; 16]));
        line(
            &format!("recovery_words.{n}.words"),
            words.words().to_string(),
        );
        line(
            &format!("recovery_words.{n}.seed"),
            hex(words.seed().as_slice()),
        );
    }
    text
}

fn parse(file: &str) -> BTreeMap<&str, &str> {
    file.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.split_once(" = ").expect("name = value"))
        .collect()
}

#[test]
fn the_vector_file_is_what_this_implementation_produces() {
    let rendered = render(&build());
    if std::env::var_os("SUPERSONIC_WRITE_VECTORS").is_some() {
        std::fs::write(PATH, &rendered).unwrap();
        return;
    }
    assert!(
        rendered == FILE,
        "docs/spec/vectors-v0.txt is not what this code produces. If the format \
         was changed on purpose, rewrite it (see the top of this test) and say so \
         in the spec."
    );
}

/// Reads the file as another implementation would: bytes in, verdicts out.
#[test]
fn the_vectors_decode_and_the_stated_verdicts_hold() {
    if std::env::var_os("SUPERSONIC_WRITE_VECTORS").is_some() {
        return;
    }
    let file = parse(FILE);
    let bytes = |name: &str| unhex(file[name]);

    for name in ["signing", "recovery", "second_signing"] {
        let seed: [u8; 32] = bytes(&format!("seed.{name}")).try_into().unwrap();
        assert_eq!(
            hex(SecretKey::from_seed(seed).public().as_bytes()),
            file[format!("public.{name}").as_str()]
        );
    }

    let genesis = SignedGenesis::decode(&bytes("genesis")).unwrap();
    assert_eq!(genesis.as_bytes(), bytes("genesis"));
    assert_eq!(genesis.hash().to_string(), file["genesis.hash"]);
    assert_eq!(genesis.artist_id().to_string(), file["artist_id"]);
    // The artist id is the tagged hash of the signed genesis document.
    let mut tagged = b"supersonic/artist/v0".to_vec();
    tagged.extend(bytes("genesis"));
    assert_eq!(Blake3Hash::of(&tagged).to_string(), file["artist_id"]);
    assert_eq!(
        Blake3Hash::of(&bytes("genesis")).to_string(),
        file["genesis.hash"]
    );

    let profile_1 = SignedProfile::decode(&bytes("profile_1")).unwrap();
    let profile_2 = SignedProfile::decode(&bytes("profile_2")).unwrap();
    assert_eq!(profile_1.hash().to_string(), file["profile_1.hash"]);
    assert_eq!(profile_2.hash().to_string(), file["profile_2.hash"]);
    assert_eq!(hex(profile_1.signer().as_bytes()), file["public.signing"]);
    assert_eq!(hex(profile_2.signer().as_bytes()), file["public.recovery"]);
    let manifest = SignedManifest::decode(&bytes("manifest")).unwrap();
    assert_eq!(manifest.as_bytes(), bytes("manifest"));
    assert_eq!(manifest.hash().to_string(), file["manifest.hash"]);
    assert_eq!(manifest.manifest().tracks[0].unknown_renditions.len(), 1);
    let revocation = SignedRevocation::decode(&bytes("revocation")).unwrap();
    assert_eq!(revocation.hash().to_string(), file["revocation.hash"]);
    let list = EndorsementList::decode(&bytes("endorsement_list")).unwrap();
    assert_eq!(list.named().hash.to_string(), file["endorsement_list.hash"]);
    assert_eq!(bytes("endorsement_list"), unhex(file["manifest.hash"]));

    let now = Timestamp(CREATED_AT + 5 * DAY);
    // After profile 1: both count, on the signing key's signature.
    let mut record = ArtistRecord::new(genesis.clone());
    record.offer(std::slice::from_ref(&profile_1)).unwrap();
    assert_eq!(record.manifest_standing(&manifest, now), Standing::Valid);
    assert_eq!(record.revocation_standing(&revocation), Standing::Valid);
    assert_eq!(
        record.rank(),
        ProfileRank {
            recovery_signed: 0,
            version: 1
        }
    );
    assert_eq!(
        hex(record.status_signers(now)[1].as_bytes()),
        file["public.status_delegate"]
    );

    // After profile 2, before its list: only the list can say.
    record
        .offer(&[profile_1.clone(), profile_2.clone()])
        .unwrap();
    assert_eq!(
        record.rank(),
        ProfileRank {
            recovery_signed: 1,
            version: 2
        }
    );
    assert_eq!(
        hex(record.signing_key().as_bytes()),
        file["public.second_signing"]
    );
    assert_eq!(
        record.manifest_standing(&manifest, now),
        Standing::NeedsEndorsements(list.named())
    );
    // With the list: the manifest is endorsed, the revocation is not.
    record.set_endorsements(list).unwrap();
    assert_eq!(record.manifest_standing(&manifest, now), Standing::Valid);
    assert_eq!(
        record.revocation_standing(&revocation),
        Standing::NotAuthorized
    );

    // The chain message is the genesis document and both profiles.
    let read = ArtistRecord::from_message(&bytes("chain_message")).unwrap();
    assert_eq!(read.artist_id(), genesis.artist_id());
    assert_eq!(read.head_hash().to_string(), file["profile_2.hash"]);
    assert_eq!(read.to_message(), bytes("chain_message"));
}
