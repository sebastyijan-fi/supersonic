//! Real nodes on loopback: publish, fetch, re-seed, restart, the release
//! date, the grace period, and a peer that serves a tampered chunk.
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use supersonic_core::copy::{CopyState, DEFAULT_REVOCATION_GRACE_SECS};
use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::{Credit, Manifest, ReleaseKind, Rendition, SignedManifest, Track};
use supersonic_core::release::ReleaseState;
use supersonic_core::types::{Blake3Hash, ReleaseId, Timestamp, TrackId};
use supersonic_net::BlobTransport;
use supersonic_node::{FetchEvent, Node, NodeConfig, NodeError, SourceOutcome};

const RELEASE_AT: u64 = 1_800_000_000;
const ARTIST_SEED: [u8; 32] = [42; 32];

#[derive(Clone)]
struct TestClock(Arc<AtomicU64>);

impl TestClock {
    fn at(seconds: u64) -> Self {
        Self(Arc::new(AtomicU64::new(seconds)))
    }

    fn set(&self, seconds: u64) {
        self.0.store(seconds, Ordering::SeqCst);
    }
}

async fn open(dir: &Path, clock: &TestClock) -> Node {
    let clock = clock.0.clone();
    Node::open(NodeConfig {
        clock: Arc::new(move || Timestamp(clock.load(Ordering::SeqCst))),
        ..NodeConfig::new(dir)
    })
    .await
    .unwrap()
}

fn pseudo_audio(seed: u8, size: usize) -> Vec<u8> {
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
struct Release {
    manifest: SignedManifest,
    files: HashMap<Blake3Hash, PathBuf>,
    artwork: PathBuf,
    /// The bytes of each track's 128k rendition.
    audio_128k: Vec<Vec<u8>>,
    artwork_bytes: Vec<u8>,
}

fn make_release(dir: &Path, release_at: u64) -> Release {
    let key = SecretKey::from_seed(ARTIST_SEED);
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
    let manifest = Manifest {
        artist_pubkey: key.public(),
        release_id: ReleaseId::from_bytes([5; 16]),
        version: 1,
        kind: ReleaseKind::Single,
        title: "Test Release".into(),
        release_at: Timestamp(release_at),
        artwork: Blake3Hash::of(&artwork_bytes),
        credits: vec![Credit {
            name: "Tester".into(),
            role: "everything".into(),
        }],
        tracks,
        supersedes: None,
    }
    .sign(&key)
    .unwrap();
    Release {
        manifest,
        files,
        artwork,
        audio_128k,
        artwork_bytes,
    }
}

/// An origin node that has published `release`.
async fn origin(dir: &Path, clock: &TestClock, release: &Release) -> Node {
    let node = open(dir, clock).await;
    node.add_artist_key(ARTIST_SEED).unwrap();
    node.publish(&release.manifest, &release.files, &release.artwork)
        .await
        .unwrap();
    node
}

fn assert_exported(release: &Release, files: &[PathBuf]) {
    assert_eq!(files.len(), 3);
    assert!(files[0].ends_with("01 Song 1.ogg"));
    assert!(files[1].ends_with("02 Song 2.ogg"));
    assert_eq!(std::fs::read(&files[0]).unwrap(), release.audio_128k[0]);
    assert_eq!(std::fs::read(&files[1]).unwrap(), release.audio_128k[1]);
    assert_eq!(std::fs::read(&files[2]).unwrap(), release.artwork_bytes);
}

#[tokio::test(flavor = "multi_thread")]
async fn publish_fetch_and_export() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    let hash = release.manifest.hash();

    let info = a.releases();
    assert_eq!(info.len(), 1);
    assert_eq!(info[0].state, ReleaseState::Published);
    assert_eq!(
        info[0].copies,
        vec![
            (64_000, CopyState::Playable),
            (128_000, CopyState::Playable)
        ]
    );

    let mut events = Vec::new();
    let report = b
        .fetch(hash, &[a.addr()], 128_000, &mut |event| events.push(event))
        .await
        .unwrap();
    assert_eq!(report.manifest, release.manifest);
    assert_eq!(report.state, CopyState::Playable);
    assert_eq!(report.hash_failures, 0);
    assert_eq!(report.sources[0].outcome, SourceOutcome::Ok);
    let expected_bytes = release.manifest.as_bytes().len()
        + release.artwork_bytes.len()
        + release.audio_128k.iter().map(Vec::len).sum::<usize>();
    assert_eq!(report.sources[0].bytes, expected_bytes as u64);
    let first_audio = report.time_to_first_audio.unwrap();
    assert!(report.time_to_manifest <= first_audio && first_audio <= report.elapsed);
    assert!(events.contains(&FetchEvent::Manifest {
        title: "Test Release".into(),
        tracks: 2
    }));
    assert!(events.contains(&FetchEvent::FirstAudio));

    let files = b
        .export(hash, 128_000, &tmp.path().join("out"))
        .await
        .unwrap();
    assert_exported(&release, &files);

    // Only the fetched bitrate is held; the other cannot be exported.
    assert_eq!(b.copy_state(hash, 64_000), None);
    assert!(matches!(
        b.export(hash, 64_000, &tmp.path().join("out64")).await,
        Err(NodeError::NoSuchBitrate(64_000))
    ));
    // A bitrate the release does not have.
    assert!(matches!(
        b.fetch(hash, &[a.addr()], 96_000, &mut |_| {}).await,
        Err(NodeError::NoSuchBitrate(96_000))
    ));

    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn listener_reseeds_and_survives_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // The origin goes away. The listener restarts from disk and serves.
    a.shutdown().await;
    b.shutdown().await;
    drop(b);
    let b = open(&tmp.path().join("b"), &clock).await;
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Playable));

    // A freshly restarted listener has not checked for revocations since it
    // started, so it plays but does not serve.
    let c = open(&tmp.path().join("c"), &clock).await;
    let refused = c.fetch(hash, &[b.addr()], 128_000, &mut |_| {}).await;
    assert!(
        matches!(refused, Err(NodeError::NoSource { .. })),
        "{refused:?}"
    );
    c.shutdown().await;
    b.shutdown().await;
    drop((b, c));

    // With the origin back, the listener syncs and serves again.
    let a = open(&tmp.path().join("a"), &clock).await;
    assert_eq!(a.copy_state(hash, 128_000), Some(CopyState::Playable));
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    a.shutdown().await;

    let c = open(&tmp.path().join("c"), &clock).await;
    let report = c
        .fetch(hash, &[b.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    let files = c
        .export(hash, 128_000, &tmp.path().join("out"))
        .await
        .unwrap();
    assert_exported(&release, &files);

    b.shutdown().await;
    c.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_past_the_grace_period_plays_but_does_not_serve() {
    let tmp = tempfile::tempdir().unwrap();
    let origin_clock = TestClock::at(RELEASE_AT + 10);
    let listener_clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let a = origin(&tmp.path().join("a"), &origin_clock, &release).await;
    let b = open(&tmp.path().join("b"), &listener_clock).await;
    let c = open(&tmp.path().join("c"), &origin_clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // One second past the grace period since B last reached anyone.
    listener_clock.set(RELEASE_AT + 10 + DEFAULT_REVOCATION_GRACE_SECS + 1);
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Playable));
    b.export(hash, 128_000, &tmp.path().join("out"))
        .await
        .unwrap();
    let refused = c.fetch(hash, &[b.addr()], 128_000, &mut |_| {}).await;
    assert!(
        matches!(refused, Err(NodeError::NoSource { .. })),
        "{refused:?}"
    );

    // The artist's own node is the authority and keeps serving.
    origin_clock.set(RELEASE_AT + 10 + 10 * DEFAULT_REVOCATION_GRACE_SECS);
    c.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    for node in [a, b, c] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn no_audio_is_served_or_played_before_the_release_date() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT - 1);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;

    // Even the origin's own complete copy is not playable yet.
    assert_eq!(a.releases()[0].state, ReleaseState::Scheduled);
    assert_eq!(a.copy_state(hash, 128_000), Some(CopyState::Verified));
    assert!(matches!(
        a.export(hash, 128_000, &tmp.path().join("early")).await,
        Err(NodeError::NotPlayable(CopyState::Verified))
    ));

    // The manifest and artwork travel; the audio does not.
    let mut events = Vec::new();
    let report = b
        .fetch(hash, &[a.addr()], 128_000, &mut |event| events.push(event))
        .await
        .unwrap();
    assert!(events.contains(&FetchEvent::NotYetReleased));
    assert_eq!(report.state, CopyState::Unverified);
    assert_eq!(report.time_to_first_audio, None);
    assert_eq!(
        report.sources[0].bytes,
        (release.manifest.as_bytes().len() + release.artwork_bytes.len()) as u64
    );
    assert_eq!(b.releases()[0].title, "Test Release");

    // Asking the origin for the audio directly is refused.
    let audio_root = release.manifest.manifest().tracks[0].renditions[1].blake3_root;
    assert!(b
        .transport()
        .fetch(&a.addr(), audio_root, &mut |_| {})
        .await
        .is_err());
    assert!(b
        .transport()
        .local(audio_root)
        .await
        .unwrap()
        .verified
        .is_empty());

    // On the release date it all opens up.
    clock.set(RELEASE_AT);
    let report = b
        .fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    let files = b
        .export(hash, 128_000, &tmp.path().join("out"))
        .await
        .unwrap();
    assert_exported(&release, &files);

    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_and_bad_requests_fail_closed() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;

    // A blob that is in the origin's store but belongs to no release (here:
    // a stray file added directly) is not served.
    let stray = tmp.path().join("stray.bin");
    std::fs::write(&stray, pseudo_audio(9, 40_000)).unwrap();
    let (stray_root, _) = a.transport().add_file(&stray).await.unwrap();
    assert!(b
        .transport()
        .fetch(&a.addr(), stray_root, &mut |_| {})
        .await
        .is_err());

    // A hash that names a blob which is not a manifest.
    let artwork_root = release.manifest.manifest().artwork;
    let not_a_manifest = b
        .fetch(artwork_root, &[a.addr()], 128_000, &mut |_| {})
        .await;
    assert!(
        matches!(not_a_manifest, Err(NodeError::Manifest(_))),
        "{not_a_manifest:?}"
    );
    assert!(b.releases().is_empty());

    // No sources at all.
    let nothing = b
        .fetch(release.manifest.hash(), &[], 128_000, &mut |_| {})
        .await;
    assert!(matches!(nothing, Err(NodeError::NoSource { .. })));

    // Publishing with a file that is not what the manifest says.
    let mut wrong = release.files.clone();
    let root = release.manifest.manifest().tracks[0].renditions[0].blake3_root;
    wrong.insert(root, stray.clone());
    let c = open(&tmp.path().join("c"), &clock).await;
    assert!(matches!(
        c.publish(&release.manifest, &wrong, &release.artwork).await,
        Err(NodeError::FileMismatch { .. })
    ));
    assert!(matches!(
        c.publish(&release.manifest, &release.files, &stray).await,
        Err(NodeError::FileMismatch { .. })
    ));
    assert!(c.releases().is_empty());

    for node in [a, b, c] {
        node.shutdown().await;
    }
}

mod tamper {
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

#[tokio::test(flavor = "multi_thread")]
async fn tampering_peer_is_rejected_and_the_fetch_completes_from_another_source() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let honest = origin(&tmp.path().join("a"), &clock, &release).await;
    let listener = open(&tmp.path().join("b"), &clock).await;

    // The bad peer holds the whole release and serves it faithfully, except
    // for one flipped bit in the sixth chunk of track 1.
    let target = release.manifest.manifest().tracks[0].renditions[1].blake3_root;
    let bad_offset = 5 * 16_384 + 100;
    let mut blobs = release.audio_128k.clone();
    blobs.push(release.manifest.as_bytes().to_vec());
    blobs.push(release.artwork_bytes.clone());
    let bad = tamper::TamperingPeer::start(blobs, target, bad_offset).await;

    // The bad peer is asked first.
    let mut events = Vec::new();
    let report = listener
        .fetch(hash, &[bad.addr(), honest.addr()], 128_000, &mut |event| {
            events.push(event)
        })
        .await
        .unwrap();

    // Detected: exactly one hash failure, and the peer is rejected.
    assert_eq!(report.hash_failures, 1);
    assert!(
        matches!(report.sources[0].outcome, SourceOutcome::Rejected(_)),
        "{:?}",
        report.sources[0]
    );
    assert!(events.iter().any(|event| matches!(
        event,
        FetchEvent::SourceRejected { what, .. } if what.contains("track 1")
    )));

    // The bad peer's honest bytes were kept (manifest, artwork and the
    // chunks before the bad one); nothing at or after the bad chunk was.
    let before_bad_chunk =
        (release.manifest.as_bytes().len() + release.artwork_bytes.len() + 5 * 16_384) as u64;
    assert_eq!(report.sources[0].bytes, before_bad_chunk);

    // Completed from the honest source: the rest of track 1 and all of
    // track 2, since the rejected peer is not asked again.
    assert_eq!(report.sources[1].outcome, SourceOutcome::Ok);
    let total_audio: usize = release.audio_128k.iter().map(Vec::len).sum();
    assert_eq!(report.sources[1].bytes, (total_audio - 5 * 16_384) as u64);
    assert_eq!(report.state, CopyState::Playable);

    // What comes out is bit-for-bit the original: the flipped bit is gone.
    let files = listener
        .export(hash, 128_000, &tmp.path().join("out"))
        .await
        .unwrap();
    assert_exported(&release, &files);

    // With only the bad peer available, the fetch fails and nothing
    // unverified is ever playable.
    let alone = open(&tmp.path().join("c"), &clock).await;
    let failed = alone.fetch(hash, &[bad.addr()], 128_000, &mut |_| {}).await;
    assert!(
        matches!(failed, Err(NodeError::NoSource { .. })),
        "{failed:?}"
    );
    assert_eq!(alone.copy_state(hash, 128_000), Some(CopyState::Unverified));
    assert!(matches!(
        alone
            .export(hash, 128_000, &tmp.path().join("bad-out"))
            .await,
        Err(NodeError::NotPlayable(CopyState::Unverified))
    ));
    let held = alone.transport().local(target).await.unwrap();
    assert_eq!(held.verified, vec![0..5 * 16_384]);

    bad.shutdown().await;
    for node in [honest, listener, alone] {
        node.shutdown().await;
    }
}
