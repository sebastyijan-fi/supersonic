//! Shared helpers for the node integration tests.
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.
#![allow(dead_code, unused_imports)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use supersonic_core::copy::{CopyState, DEFAULT_REVOCATION_GRACE_SECS};
use supersonic_core::extensions::Extensions;
use supersonic_core::identity::{ArtistRecord, Genesis, SignedGenesis, SignedProfile};
use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::{
    Artwork, Codec, Credit, Manifest, ReleaseKind, Rendition, SignedManifest, Track,
};
use supersonic_core::release::ReleaseState;
use supersonic_core::types::{ArtistId, Blake3Hash, ReleaseId, Timestamp, TrackId};
pub use supersonic_net::testing::{Misbehaviour, RawPeer};
use supersonic_net::{BlobTransport, SizeLimit};
use supersonic_node::{FetchEvent, Node, NodeConfig, NodeError, SourceOutcome};

pub const RELEASE_AT: u64 = 1_800_000_000;
pub const ARTIST_SEED: [u8; 32] = [42; 32];

/// The recovery key that goes with the signing key from `seed`.
/// How often a test node's store collects what was dropped.
///
/// Long by default. A node no longer needs the collector to consider a
/// dropped blob gone, and iroh-blobs has a race between its collector and
/// a fetch of a blob it is deleting (worklog, 2026-12-08), which a
/// collector running all the time turned into tests that failed at random.
/// `SUPERSONIC_STRESS_COLLECTOR=1` gives the 100 ms these tests used to
/// run with; the nightly workflow sets it.
#[allow(dead_code)]
pub fn collector_interval() -> Duration {
    if std::env::var_os("SUPERSONIC_STRESS_COLLECTOR").is_some() {
        Duration::from_millis(100)
    } else {
        Duration::from_secs(120)
    }
}

pub fn recovery_key(seed: [u8; 32]) -> SecretKey {
    SecretKey::from_seed(seed.map(|byte| !byte))
}

/// The genesis document of the test artist whose first signing key comes
/// from `seed`. The same for every caller, so that a manifest made in one
/// place names the artist a node was told about in another.
pub fn genesis(seed: [u8; 32]) -> SignedGenesis {
    let signing = SecretKey::from_seed(seed);
    let recovery = recovery_key(seed);
    Genesis {
        signing_key: signing.public(),
        recovery_key: recovery.public(),
        created_at: Timestamp(RELEASE_AT - 1_000_000),
        nonce: [seed[0]; 16],
    }
    .sign(&signing, &recovery)
    .unwrap()
}

pub fn artist_id(seed: [u8; 32]) -> ArtistId {
    genesis(seed).artist_id()
}

/// Makes `node` the home of the test artist from `seed`: it knows the
/// artist and holds the signing key.
pub async fn add_artist(node: &Node, seed: [u8; 32]) -> ArtistId {
    node.add_artist_key(seed).unwrap();
    node.add_artist(genesis(seed)).await.unwrap()
}

/// Signs the next profile of `record` with `signer` after `edit`, and
/// adds it to the record.
pub fn advance(
    record: &mut ArtistRecord,
    signer: &SecretKey,
    now: u64,
    edit: impl FnOnce(&mut supersonic_core::identity::Profile),
) -> SignedProfile {
    let mut profile = record.next_profile(Timestamp(now));
    if profile.name.is_empty() {
        profile.name = "Test Artist".into();
    }
    edit(&mut profile);
    let signed = profile.sign(signer).unwrap();
    let mut chain = record.chain().to_vec();
    chain.push(signed.clone());
    record.offer(&chain).unwrap();
    signed
}

#[derive(Clone)]
pub struct TestClock(Arc<AtomicU64>);

impl TestClock {
    pub fn at(seconds: u64) -> Self {
        Self(Arc::new(AtomicU64::new(seconds)))
    }

    /// The clock as a node's configuration takes it.
    #[allow(dead_code)]
    pub fn as_clock(&self) -> supersonic_node::Clock {
        let clock = self.0.clone();
        Arc::new(move || Timestamp(clock.load(Ordering::SeqCst)))
    }

    pub fn set(&self, seconds: u64) {
        self.0.store(seconds, Ordering::SeqCst);
    }
}

pub async fn open(dir: &Path, clock: &TestClock) -> Node {
    open_rotating(dir, clock, supersonic_node::DEFAULT_KEY_ROTATION_SECS).await
}

/// A node with the connection timeout a real one has: for tests that
/// show something does not wait for it.
#[allow(dead_code)]
pub async fn open_patient(dir: &Path, clock: &TestClock) -> Node {
    let clock = clock.0.clone();
    Node::open(NodeConfig {
        clock: Arc::new(move || Timestamp(clock.load(Ordering::SeqCst))),
        gc_interval: collector_interval(),
        ..NodeConfig::new(dir)
    })
    .await
    .unwrap()
}

#[allow(dead_code)]
pub async fn open_rotating(dir: &Path, clock: &TestClock, key_rotation_secs: u64) -> Node {
    let clock = clock.0.clone();
    Node::open(NodeConfig {
        key_rotation_secs,
        clock: Arc::new(move || Timestamp(clock.load(Ordering::SeqCst))),
        // Short, so that tests of failure do not wait long.
        connect_timeout: Duration::from_millis(1500),
        idle_timeout: Duration::from_millis(500),
        gc_interval: collector_interval(),
        ..NodeConfig::new(dir)
    })
    .await
    .unwrap()
}

pub fn pseudo_audio(seed: u8, size: usize) -> Vec<u8> {
    let mut data = vec![0u8; size];
    let mut state = u32::from(seed) + 1;
    for byte in &mut data {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *byte = (state >> 24) as u8;
    }
    data
}

/// A two-track release with 64k and 128k "renditions" (arbitrary bytes: the
/// node does not look inside audio), written to `dir`.
pub struct Release {
    pub manifest: SignedManifest,
    pub files: HashMap<Blake3Hash, PathBuf>,
    pub artwork: PathBuf,
    /// The bytes of each track's 128k rendition.
    pub audio_128k: Vec<Vec<u8>>,
    pub artwork_bytes: Vec<u8>,
}

pub fn make_release(dir: &Path, release_at: u64) -> Release {
    make_release_with(dir, ARTIST_SEED, |manifest| {
        manifest.release_at = Timestamp(release_at)
    })
}

/// Like [`make_release`], signed by the key from `seed`, with `edit` applied
/// to the manifest just before signing (so a test can make it lie).
pub fn make_release_with(dir: &Path, seed: [u8; 32], edit: impl FnOnce(&mut Manifest)) -> Release {
    make_release_salted(dir, seed, 0, edit)
}

/// Like [`make_release_with`], with different audio and artwork bytes for
/// every `salt`.
pub fn make_release_salted(
    dir: &Path,
    seed: [u8; 32],
    salt: u8,
    edit: impl FnOnce(&mut Manifest),
) -> Release {
    let key = SecretKey::from_seed(seed);
    std::fs::create_dir_all(dir).unwrap();
    let artwork_bytes = pseudo_audio(salt.wrapping_add(200), 30_000);
    let artwork = dir.join("cover.png");
    std::fs::write(&artwork, &artwork_bytes).unwrap();

    let mut files = HashMap::new();
    let mut audio_128k = Vec::new();
    let mut tracks = Vec::new();
    for n in 0..2u8 {
        let mut renditions = Vec::new();
        for (bitrate, size) in [(64_000u32, 150_000usize), (128_000, 300_000 + 777)] {
            let data = pseudo_audio(salt.wrapping_add(n * 2 + (bitrate / 64_000) as u8), size);
            let path = dir.join(format!("track{n}.{bitrate}.ogg"));
            std::fs::write(&path, &data).unwrap();
            let root = Blake3Hash::of(&data);
            files.insert(root, path);
            renditions.push(Rendition {
                codec: Codec::OggOpus,
                seek: Vec::new(),
                bitrate,
                blake3_root: root,
                size: size as u64,
            });
            if bitrate == 128_000 {
                audio_128k.push(data);
            }
        }
        tracks.push(Track {
            track_id: TrackId::from_bytes([n + 1; 16]),
            title: format!("Song {}", n + 1),
            duration_ms: 20_000,
            gain_centi_db: -700,
            true_peak_centi_db: -100,
            renditions,
            unknown_renditions: Vec::new(),
            extensions: Extensions::new(),
        });
    }
    let mut manifest = Manifest {
        artist_id: artist_id(seed),
        release_id: ReleaseId::from_bytes([5; 16]),
        version: 1,
        kind: ReleaseKind::Single,
        title: "Test Release".into(),
        release_at: Timestamp(RELEASE_AT),
        artwork: Artwork {
            blake3_root: Blake3Hash::of(&artwork_bytes),
            size: artwork_bytes.len() as u64,
        },
        credits: vec![Credit {
            name: "Tester".into(),
            role: "everything".into(),
        }],
        tracks,
        supersedes: None,
        album_gain_centi_db: -700,
        album_true_peak_centi_db: -100,
        note: String::new(),
        extensions: Extensions::new(),
    };
    edit(&mut manifest);
    let manifest = manifest.sign(&key).unwrap();
    Release {
        manifest,
        files,
        artwork,
        audio_128k,
        artwork_bytes,
    }
}

impl Release {
    /// The root of a track's 128k rendition.
    pub fn audio_128k_root(&self, track: usize) -> Blake3Hash {
        self.manifest.manifest().tracks[track].renditions[1].blake3_root
    }
}

/// An origin node that has published `release`.
pub async fn origin(dir: &Path, clock: &TestClock, release: &Release) -> Node {
    let node = open(dir, clock).await;
    add_artist(&node, ARTIST_SEED).await;
    node.publish(&release.manifest, &release.files, &release.artwork)
        .await
        .unwrap();
    node
}

pub fn assert_exported(release: &Release, files: &[PathBuf]) {
    assert_eq!(files.len(), 3);
    assert!(files[0].ends_with("01 Song 1.ogg"));
    assert!(files[1].ends_with("02 Song 2.ogg"));
    assert_eq!(std::fs::read(&files[0]).unwrap(), release.audio_128k[0]);
    assert_eq!(std::fs::read(&files[1]).unwrap(), release.audio_128k[1]);
    assert_eq!(std::fs::read(&files[2]).unwrap(), release.artwork_bytes);
}

/// No limit: for tests that go to the transport directly.
pub const ANY: SizeLimit = SizeLimit::AtMost(u64::MAX);

/// Everything a peer needs in order to serve `release` at 128k.
pub fn blobs_of(release: &Release) -> Vec<Vec<u8>> {
    let mut blobs = release.audio_128k.clone();
    blobs.push(release.manifest.as_bytes().to_vec());
    blobs.push(release.artwork_bytes.clone());
    blobs
}

/// How many verified bytes of a blob the node's store holds.
pub async fn held(node: &Node, root: Blake3Hash) -> u64 {
    let local = node.transport().local(root).await.unwrap();
    local
        .verified
        .iter()
        .map(|range| range.end - range.start)
        .sum()
}

/// Waits until the store has reclaimed the blob.
pub async fn wait_until_gone(node: &Node, root: Blake3Hash) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while held(node, root).await > 0 {
        assert!(Instant::now() < deadline, "{root} was never deleted");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
