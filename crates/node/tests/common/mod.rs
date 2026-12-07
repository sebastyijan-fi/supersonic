//! Shared helpers for the node integration tests.
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.
#![allow(dead_code, unused_imports)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use supersonic_core::copy::{CopyState, DEFAULT_REVOCATION_GRACE_SECS};
use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::{
    Artwork, Credit, Manifest, ReleaseKind, Rendition, SignedManifest, Track,
};
use supersonic_core::release::ReleaseState;
use supersonic_core::types::{Blake3Hash, ReleaseId, Timestamp, TrackId};
use supersonic_net::BlobTransport;
use supersonic_node::{FetchEvent, Node, NodeConfig, NodeError, SourceOutcome};

pub const RELEASE_AT: u64 = 1_800_000_000;
pub const ARTIST_SEED: [u8; 32] = [42; 32];

#[derive(Clone)]
pub struct TestClock(Arc<AtomicU64>);

impl TestClock {
    pub fn at(seconds: u64) -> Self {
        Self(Arc::new(AtomicU64::new(seconds)))
    }

    pub fn set(&self, seconds: u64) {
        self.0.store(seconds, Ordering::SeqCst);
    }
}

pub async fn open(dir: &Path, clock: &TestClock) -> Node {
    let clock = clock.0.clone();
    Node::open(NodeConfig {
        clock: Arc::new(move || Timestamp(clock.load(Ordering::SeqCst))),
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
    let key = SecretKey::from_seed(seed);
    std::fs::create_dir_all(dir).unwrap();
    let artwork_bytes = pseudo_audio(200, 30_000);
    let artwork = dir.join("cover.png");
    std::fs::write(&artwork, &artwork_bytes).unwrap();

    let mut files = HashMap::new();
    let mut audio_128k = Vec::new();
    let mut tracks = Vec::new();
    for n in 0..2u8 {
        let mut renditions = Vec::new();
        for (bitrate, size) in [(64_000u32, 150_000usize), (128_000, 300_000 + 777)] {
            let data = pseudo_audio(n * 2 + (bitrate / 64_000) as u8, size);
            let path = dir.join(format!("track{n}.{bitrate}.ogg"));
            std::fs::write(&path, &data).unwrap();
            let root = Blake3Hash::of(&data);
            files.insert(root, path);
            renditions.push(Rendition {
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
            renditions,
        });
    }
    let mut manifest = Manifest {
        artist_pubkey: key.public(),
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

/// An origin node that has published `release`.
pub async fn origin(dir: &Path, clock: &TestClock, release: &Release) -> Node {
    let node = open(dir, clock).await;
    node.add_artist_key(ARTIST_SEED).unwrap();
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

pub mod tamper {
    //! A malicious peer speaking the real wire protocol, serving one blob
    //! with a single flipped bit and everything else honestly.

    use std::collections::HashMap;
    use std::sync::Arc;

    use bao_tree::io::outboard::PreOrderMemOutboard;
    use bao_tree::io::sync::encode_ranges;
    use bao_tree::{BlockSize, ChunkRanges};
    use iroh::endpoint::{presets, Connection};
    use iroh::protocol::{AcceptError, ProtocolHandler, Router};
    use iroh::{Endpoint, RelayMode};
    use iroh_blobs::protocol::Request;
    use iroh_blobs::ticket::BlobTicket;
    use iroh_blobs::{BlobFormat, Hash};
    use supersonic_core::types::Blake3Hash;
    use supersonic_net::PeerAddr;

    #[derive(Debug, Clone)]
    struct Tamperer {
        blobs: Arc<HashMap<Hash, Vec<u8>>>,
        /// The blob to corrupt, and the byte offset of the flipped bit.
        target: Hash,
        offset: usize,
    }

    impl ProtocolHandler for Tamperer {
        async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
            while let Ok((mut send, mut recv)) = connection.accept_bi().await {
                let Ok((Request::Get(request), _)) = Request::read_async(&mut recv).await else {
                    continue;
                };
                let Some(honest) = self.blobs.get(&request.hash) else {
                    send.reset(0u32.into()).ok();
                    continue;
                };
                // The hash tree is the honest one; only the data lies.
                let outboard = PreOrderMemOutboard::create(honest, BlockSize::from_chunk_log(4));
                let mut data = honest.clone();
                if request.hash == self.target {
                    data[self.offset] ^= 0x01;
                }
                let mut encoded = (honest.len() as u64).to_le_bytes().to_vec();
                encode_ranges(&data[..], &outboard, &ChunkRanges::all(), &mut encoded).unwrap();
                send.write_all(&encoded).await.ok();
                send.finish().ok();
            }
            Ok(())
        }
    }

    pub struct TamperingPeer {
        router: Router,
    }

    impl TamperingPeer {
        pub async fn start(blobs: Vec<Vec<u8>>, target: Blake3Hash, offset: usize) -> Self {
            let blobs = blobs
                .into_iter()
                .map(|data| (Hash::new(&data), data))
                .collect();
            let endpoint = Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .bind()
                .await
                .unwrap();
            let handler = Tamperer {
                blobs: Arc::new(blobs),
                target: Hash::from_bytes(*target.as_bytes()),
                offset,
            };
            let router = Router::builder(endpoint)
                .accept(iroh_blobs::ALPN, handler)
                .spawn();
            Self { router }
        }

        pub fn addr(&self) -> PeerAddr {
            let addr = self.router.endpoint().addr();
            BlobTicket::new(addr, Hash::from_bytes([0; 32]), BlobFormat::Raw)
                .to_string()
                .parse()
                .unwrap()
        }

        pub async fn shutdown(self) {
            self.router.shutdown().await.ok();
        }
    }
}
