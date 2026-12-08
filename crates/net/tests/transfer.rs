//! Real nodes on loopback: transfer, resume state, the serve gate, size
//! limits, timeouts, probing and deletion.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use std::time::{Duration, Instant};
use supersonic_core::types::Blake3Hash;

use supersonic_core::types::{ArtistId, PublicKey, ReleaseId, ReleaseKey, Timestamp};
use supersonic_net::testing::{Misbehaviour, RawPeer};
use supersonic_net::{
    BlobTransport, FetchError, IrohBlobs, IrohBlobsConfig, PeerAddr, RevocationAnswer, ServeGate,
    SizeLimit,
};

const ANY: SizeLimit = SizeLimit::AtMost(u64::MAX);

async fn node(dir: &tempfile::TempDir, seed: u8, gate: ServeGate) -> IrohBlobs {
    IrohBlobs::start(IrohBlobsConfig {
        // Short, so that tests of failure do not wait long.
        connect_timeout: Duration::from_millis(1500),
        idle_timeout: Duration::from_millis(500),
        gc_interval: collector_interval(),
        // TEST-ONLY node identity from a fixed public seed.
        ..IrohBlobsConfig::new(dir.path().join("blobs"), [seed; 32], gate)
    })
    .await
    .unwrap()
}

/// Long, unless the nightly stress run asks for the collector to run all
/// the time: see the last two tests of this file.
fn collector_interval() -> Duration {
    if std::env::var_os("SUPERSONIC_STRESS_COLLECTOR").is_some() {
        Duration::from_millis(100)
    } else {
        Duration::from_secs(120)
    }
}

fn allow_all() -> ServeGate {
    Arc::new(|_, _| true)
}

fn blob(size: usize) -> Vec<u8> {
    (0..size).map(|i| (i * 31 % 251) as u8).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn blob_moves_between_two_nodes_and_is_verified() {
    let (dir_a, dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = node(&dir_a, 1, allow_all()).await;
    let b = node(&dir_b, 2, allow_all()).await;

    let data = blob(300_000);
    let root = a.add_bytes(data.clone()).await.unwrap();
    assert_eq!(root, Blake3Hash::of(&data));
    assert!(a.local(root).await.unwrap().complete);

    let before = b.local(root).await.unwrap();
    assert!(!before.complete && before.verified.is_empty());

    // The address survives being printed and parsed.
    let addr: PeerAddr = a.addr().to_string().parse().unwrap();
    assert_eq!(addr, a.addr());

    let mut last = 0;
    let stats = b
        .fetch(&addr, root, ANY, &mut |bytes| last = bytes)
        .await
        .unwrap();
    assert_eq!(stats.bytes, data.len() as u64);
    assert_eq!(last, data.len() as u64);
    assert!(stats.time_to_first_bytes.is_some());

    let after = b.local(root).await.unwrap();
    assert!(after.complete);
    assert_eq!(after.size, Some(data.len() as u64));
    assert_eq!(after.verified, vec![0..data.len() as u64]);
    assert_eq!(b.read(root).await.unwrap(), data);

    let target = dir_b.path().join("out.bin");
    assert_eq!(b.export(root, &target).await.unwrap(), data.len() as u64);
    assert_eq!(std::fs::read(&target).unwrap(), data);

    // Fetching again needs nothing from the peer.
    let again = b.fetch(&addr, root, ANY, &mut |_| {}).await.unwrap();
    assert_eq!(again.bytes, 0);

    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn gate_decides_what_is_served() {
    let (dir_a, dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let open = Arc::new(AtomicBool::new(false));
    let gate_open = open.clone();
    let asked: Arc<Mutex<Option<PublicKey>>> = Arc::default();
    let gate_asked = asked.clone();
    let a = node(
        &dir_a,
        3,
        Arc::new(move |_, asker| {
            *gate_asked.lock().unwrap() = asker.copied();
            gate_open.load(Ordering::SeqCst)
        }),
    )
    .await;
    let b = node(&dir_b, 4, allow_all()).await;

    let data = blob(50_000);
    let root = a.add_bytes(data.clone()).await.unwrap();

    // Gate closed: refused, nothing arrives.
    let refused = b.fetch(&a.addr(), root, ANY, &mut |_| {}).await;
    assert!(
        matches!(
            refused,
            Err(FetchError::Unavailable(_) | FetchError::Unreachable(_))
        ),
        "{refused:?}"
    );
    assert!(b.local(root).await.unwrap().verified.is_empty());
    // The gate was told who asked: the key B's connection proved.
    assert_eq!(*asked.lock().unwrap(), Some(b.addr().id()));

    // Gate open: served.
    open.store(true, Ordering::SeqCst);
    b.fetch(&a.addr(), root, ANY, &mut |_| {}).await.unwrap();
    assert_eq!(b.read(root).await.unwrap(), data);

    // A blob the peer does not have at all.
    let missing = Blake3Hash::of(b"no such blob");
    let result = b.fetch(&a.addr(), missing, ANY, &mut |_| {}).await;
    assert!(
        matches!(
            result,
            Err(FetchError::Unavailable(_) | FetchError::Unreachable(_))
        ),
        "{result:?}"
    );

    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_added_by_path() {
    let dir = tempfile::tempdir().unwrap();
    let a = node(&dir, 5, allow_all()).await;
    let data = blob(70_000);
    let path = dir.path().join("in.bin");
    std::fs::write(&path, &data).unwrap();
    let (root, size) = a.add_file(&path).await.unwrap();
    assert_eq!(root, Blake3Hash::of(&data));
    assert_eq!(size, 70_000);
    assert_eq!(a.read(root).await.unwrap(), data);
    a.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blob_of_the_wrong_size_is_refused_before_any_of_it_is_stored() {
    let (dir_a, dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = node(&dir_a, 6, allow_all()).await;
    let b = node(&dir_b, 7, allow_all()).await;
    let data = blob(300_000);
    let root = a.add_bytes(data.clone()).await.unwrap();

    for limit in [
        SizeLimit::AtMost(299_999),
        SizeLimit::AtMost(16_384),
        SizeLimit::Exactly(20_000),
        SizeLimit::Exactly(300_001),
    ] {
        let mut progress = 0;
        let refused = b
            .fetch(&a.addr(), root, limit, &mut |bytes| progress = bytes)
            .await;
        assert_eq!(refused, Err(FetchError::WrongSize { actual: 300_000 }));
        assert_eq!(progress, 0, "content was transferred under {limit:?}");
        assert!(b.local(root).await.unwrap().verified.is_empty());
    }

    // The same answer when the blob is already here.
    assert_eq!(
        a.fetch(&b.addr(), root, SizeLimit::AtMost(10), &mut |_| {})
            .await,
        Err(FetchError::WrongSize { actual: 300_000 })
    );

    for limit in [SizeLimit::Exactly(300_000), SizeLimit::AtMost(300_000)] {
        b.fetch(&a.addr(), root, limit, &mut |_| {}).await.unwrap();
    }
    assert_eq!(b.read(root).await.unwrap(), data);

    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_that_goes_quiet_or_is_not_there_does_not_hang_the_fetch() {
    let dir = tempfile::tempdir().unwrap();
    let b = node(&dir, 8, allow_all()).await;
    let data = blob(100_000);
    let root = Blake3Hash::of(&data);

    // Accepts the request, then says nothing.
    let quiet = RawPeer::start(vec![data.clone()], Misbehaviour::Stall).await;
    let started = Instant::now();
    let stalled = b.fetch(&quiet.addr(), root, ANY, &mut |_| {}).await;
    assert!(
        matches!(stalled, Err(FetchError::Unreachable(_))),
        "{stalled:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );

    // Nobody listens at this address at all.
    let nobody = PeerAddr::new(
        // TEST-ONLY key from a fixed public seed.
        supersonic_core::keys::SecretKey::from_seed([99; 32]).public(),
        vec!["127.0.0.1:9".parse().unwrap()],
        vec![],
    );
    let started = Instant::now();
    let unreachable = b.fetch(&nobody, root, ANY, &mut |_| {}).await;
    assert!(
        matches!(unreachable, Err(FetchError::Unreachable(_))),
        "{unreachable:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );

    // Bytes that are not a public key at all.
    let invalid = PeerAddr::new(PublicKey::from_bytes([0xff; 32]), vec![], vec![]);
    let result = b.fetch(&invalid, root, ANY, &mut |_| {}).await;
    assert!(
        matches!(result, Err(FetchError::Unreachable(_))),
        "{result:?}"
    );

    quiet.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tampered_data_is_reported_as_tampering() {
    let dir = tempfile::tempdir().unwrap();
    let b = node(&dir, 9, allow_all()).await;
    let data = blob(100_000);
    let root = Blake3Hash::of(&data);
    let flip = Misbehaviour::FlipBit {
        root,
        offset: 40_000,
    };
    let bad = RawPeer::start(vec![data.clone()], flip).await;

    let result = b.fetch(&bad.addr(), root, ANY, &mut |_| {}).await;
    assert!(matches!(result, Err(FetchError::Tampered(_))), "{result:?}");
    // The chunks before the bad one were genuine and are kept.
    assert_eq!(b.local(root).await.unwrap().verified, vec![0..32_768]);

    // A flipped bit in the last chunk is caught while establishing the size.
    let flip = Misbehaviour::FlipBit {
        root,
        offset: 99_999,
    };
    let worse = RawPeer::start(vec![data], flip).await;
    let result = b.fetch(&worse.addr(), root, ANY, &mut |_| {}).await;
    assert!(matches!(result, Err(FetchError::Tampered(_))), "{result:?}");

    bad.shutdown().await;
    worse.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_answers_what_it_knows_about_a_revocation() {
    let (dir_a, dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let key = |id: u8| ReleaseKey {
        artist_id: ArtistId::from_bytes([1; 32]),
        release_id: ReleaseId::from_bytes([id; 16]),
    };
    let revoked = key(7);
    let known: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));
    let source = known.clone();
    let a = IrohBlobs::start(IrohBlobsConfig {
        revocations: Arc::new(move |release| {
            if *release != revoked {
                return RevocationAnswer::CannotSay;
            }
            match source.lock().unwrap().clone() {
                Some(bytes) => RevocationAnswer::Revoked(bytes),
                None => RevocationAnswer::NoneKnown(Timestamp(777)),
            }
        }),
        ..IrohBlobsConfig::new(dir_a.path().join("blobs"), [10; 32], allow_all())
    })
    .await
    .unwrap();
    let b = node(&dir_b, 11, allow_all()).await;

    assert_eq!(
        b.revocation(&a.addr(), revoked).await,
        Ok(RevocationAnswer::NoneKnown(Timestamp(777)))
    );
    // The answer is the peer's, asked for every time.
    *known.lock().unwrap() = Some(b"signed revocation bytes".to_vec());
    assert_eq!(
        b.revocation(&a.addr(), revoked).await,
        Ok(RevocationAnswer::Revoked(
            b"signed revocation bytes".to_vec()
        ))
    );
    // A peer that cannot say is not a "none": silence is not evidence.
    assert_eq!(
        b.revocation(&a.addr(), key(8)).await,
        Ok(RevocationAnswer::CannotSay)
    );
    assert_eq!(
        a.revocation(&b.addr(), revoked).await,
        Ok(RevocationAnswer::CannotSay)
    );

    // A peer that does not speak the protocol, and one that is gone, give
    // no answer; no answer is an error, never "none".
    let raw = RawPeer::start(vec![], Misbehaviour::None).await;
    assert!(b.revocation(&raw.addr(), revoked).await.is_err());
    a.shutdown().await;
    assert!(b.revocation(&a.addr(), revoked).await.is_err());

    raw.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deleted_blobs_leave_the_store_and_the_store_reopens() {
    let dir = tempfile::tempdir().unwrap();
    let a = node(&dir, 12, allow_all()).await;
    let (kept, gone) = (blob(70_000), blob(90_000));
    let kept_root = a.add_bytes(kept.clone()).await.unwrap();
    let path = dir.path().join("gone.bin");
    std::fs::write(&path, &gone).unwrap();
    let (gone_root, _) = a.add_file(&path).await.unwrap();

    a.delete(&[gone_root, Blake3Hash::of(b"never had it")])
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !a.local(gone_root).await.unwrap().verified.is_empty() {
        assert!(Instant::now() < deadline, "the blob was never reclaimed");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(a.read(gone_root).await.is_err());
    assert_eq!(a.read(kept_root).await.unwrap(), kept);

    // Shutdown closes the store, so the same directory opens again.
    a.shutdown().await;
    drop(a);
    let a = node(&dir, 12, allow_all()).await;
    assert_eq!(a.read(kept_root).await.unwrap(), kept);
    assert!(a.local(gone_root).await.unwrap().verified.is_empty());
    a.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_hands_over_what_it_holds_of_an_artist() {
    let (dir_a, dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let known = ArtistId::from_bytes([5; 32]);
    // The transport carries the message as it is; checking it is the
    // caller's business. A large one must arrive whole.
    let message: Vec<u8> = (0..300_000u32).map(|n| n as u8).collect();
    let served = message.clone();
    let a = IrohBlobs::start(IrohBlobsConfig {
        artists: Arc::new(move |artist| (*artist == known).then(|| served.clone())),
        ..IrohBlobsConfig::new(dir_a.path().join("blobs"), [10; 32], allow_all())
    })
    .await
    .unwrap();
    let b = node(&dir_b, 11, allow_all()).await;

    assert_eq!(b.artist(&a.addr(), known).await, Ok(Some(message)));
    assert_eq!(
        b.artist(&a.addr(), ArtistId::from_bytes([6; 32])).await,
        Ok(None)
    );
    // A node that was told nothing about artists knows none.
    assert_eq!(a.artist(&b.addr(), known).await, Ok(None));
    // And a peer that is not there is unreachable, within the time limit.
    let nobody = PeerAddr::new(PublicKey::from_bytes([0xff; 32]), vec![], vec![]);
    assert!(matches!(
        b.artist(&nobody, known).await,
        Err(FetchError::Unreachable(_))
    ));
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_range_is_fetched_read_and_passed_on_before_the_rest_is_here() {
    let dirs: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let a = node(&dirs[0], 20, allow_all()).await;
    let b = node(&dirs[1], 21, allow_all()).await;
    let c = node(&dirs[2], 22, allow_all()).await;
    let data = blob(1_000_000);
    let root = a.add_bytes(data.clone()).await.unwrap();

    // The start only.
    let mut seen = 0;
    let stats = b
        .fetch_range(&a.addr(), root, ANY, 0..100_000, &mut |n| seen = n)
        .await
        .unwrap();
    assert!(stats.bytes >= 100_000, "{}", stats.bytes);
    assert!(
        stats.bytes < 200_000,
        "far more than asked: {}",
        stats.bytes
    );
    assert_eq!(seen, stats.bytes);
    let held = b.local(root).await.unwrap();
    assert!(!held.complete);
    assert_eq!(held.size, Some(1_000_000));
    assert!(held
        .verified
        .iter()
        .any(|have| have.start == 0 && have.end >= 100_000));
    assert_eq!(
        b.read_range(root, 0..100_000).await.unwrap(),
        data[..100_000]
    );
    assert_eq!(
        b.read_range(root, 40_000..40_010).await.unwrap(),
        data[40_000..40_010]
    );
    // What is not here cannot be read, and the whole blob is not here.
    assert!(b.read_range(root, 500_000..500_010).await.is_err());
    assert!(b.read_range(root, 90_000..300_000).await.is_err());
    assert!(b.read(root).await.is_err());

    // Asking again for what is held asks nobody: a peer that is not there
    // would fail otherwise.
    let nobody = PeerAddr::new(PublicKey::from_bytes([0xff; 32]), vec![], vec![]);
    let again = b
        .fetch_range(&nobody, root, ANY, 10_000..90_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(again.bytes, 0);

    // A third node gets that range from the node that holds only it.
    c.fetch_range(&b.addr(), root, ANY, 0..100_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(
        c.read_range(root, 0..100_000).await.unwrap(),
        data[..100_000]
    );
    // What that node does not hold, it cannot give; the fetch fails and
    // does not hang, and nothing wrong is stored.
    let missing = c
        .fetch_range(&b.addr(), root, ANY, 600_000..700_000, &mut |_| {})
        .await;
    assert!(missing.is_err(), "{missing:?}");
    assert!(c.read_range(root, 600_000..600_010).await.is_err());
    // Nor the whole blob.
    assert!(c.fetch(&b.addr(), root, ANY, &mut |_| {}).await.is_err());

    // A range in the middle, then the rest: only what is missing moves.
    b.fetch_range(&a.addr(), root, ANY, 600_000..700_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(
        b.read_range(root, 600_000..700_000).await.unwrap(),
        data[600_000..700_000]
    );
    let rest = b.fetch(&a.addr(), root, ANY, &mut |_| {}).await.unwrap();
    assert!(rest.bytes < 900_000, "fetched again: {}", rest.bytes);
    assert_eq!(b.read(root).await.unwrap(), data);

    // A range past the end is nothing; one across the end stops there.
    c.fetch_range(&a.addr(), root, ANY, 2_000_000..3_000_000, &mut |_| {})
        .await
        .unwrap();
    c.fetch_range(&a.addr(), root, ANY, 990_000..3_000_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(
        c.read_range(root, 990_000..1_000_000).await.unwrap(),
        data[990_000..]
    );

    // The size is checked before any range is asked for.
    let d_dir = tempfile::tempdir().unwrap();
    let d = node(&d_dir, 23, allow_all()).await;
    let refused = d
        .fetch_range(
            &a.addr(),
            root,
            SizeLimit::Exactly(999_999),
            0..10,
            &mut |_| {},
        )
        .await;
    assert_eq!(refused, Err(FetchError::WrongSize { actual: 1_000_000 }));
    assert_eq!(d.local(root).await.unwrap().verified, vec![]);

    for node in [a, b, c, d] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_holders_protocol_carries_requests_and_names_who_asks() {
    let (dir_a, dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    type Asked = Vec<(PublicKey, Vec<u8>)>;
    let from: Arc<Mutex<Vec<PeerAddr>>> = Arc::default();
    let from_log = from.clone();
    let seen: Arc<Mutex<Asked>> = Arc::default();
    let log = seen.clone();
    let a = IrohBlobs::start(IrohBlobsConfig {
        holders: Arc::new(move |asker, request| {
            log.lock().unwrap().push((asker.id(), request.to_vec()));
            from_log.lock().unwrap().push(asker.clone());
            // Echo, except for one request that is not answered.
            (request != b"nothing").then(|| [b"re: ", request].concat())
        }),
        ..IrohBlobsConfig::new(dir_a.path().join("blobs"), [30; 32], allow_all())
    })
    .await
    .unwrap();
    let b = node(&dir_b, 31, allow_all()).await;

    assert_eq!(
        b.holders(&a.addr(), b"hello".to_vec()).await,
        Ok(b"re: hello".to_vec())
    );
    // The handler is told who asked: the key the connection proved.
    assert_eq!(
        *seen.lock().unwrap(),
        vec![(b.addr().id(), b"hello".to_vec())]
    );
    // And where from, as the transport saw it: the socket the asker
    // answered from, which is nothing the asker said.
    let seen_from = from.lock().unwrap()[0].clone();
    assert_eq!(seen_from.direct().len(), 1);
    assert!(b.addr().direct().contains(&seen_from.direct()[0]));
    assert!(seen_from.relays().is_empty());
    // No answer is an error, not an empty answer.
    assert!(matches!(
        b.holders(&a.addr(), b"nothing".to_vec()).await,
        Err(FetchError::Unavailable(_))
    ));
    // A request over the limit is not handed to the handler at all.
    let before = seen.lock().unwrap().len();
    let huge = vec![7; supersonic_core::holders::MAX_REQUEST_BYTES + 1];
    assert!(b.holders(&a.addr(), huge).await.is_err());
    assert_eq!(seen.lock().unwrap().len(), before);
    // A node that was given no handler answers nothing.
    assert!(a.holders(&b.addr(), b"hello".to_vec()).await.is_err());
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_probe_tells_who_holds_a_part_of_a_blob_and_keeps_nothing() {
    let dirs: Vec<_> = (0..4).map(|_| tempfile::tempdir().unwrap()).collect();
    let whole = node(&dirs[0], 40, allow_all()).await;
    let partial = node(&dirs[1], 41, allow_all()).await;
    let prober = node(&dirs[2], 42, allow_all()).await;
    let empty = node(&dirs[3], 43, allow_all()).await;
    let data = blob(1_000_000);
    let root = whole.add_bytes(data.clone()).await.unwrap();
    partial
        .fetch_range(&whole.addr(), root, ANY, 0..100_000, &mut |_| {})
        .await
        .unwrap();

    // A node that holds all of it passes anywhere.
    for offset in [0, 1023, 500_000, 999_999] {
        prober.probe(&whole.addr(), root, offset).await.unwrap();
    }
    // A node that holds the start passes there and at the end (it holds
    // the last chunk, as every partial holder does), and nowhere else.
    prober.probe(&partial.addr(), root, 0).await.unwrap();
    prober.probe(&partial.addr(), root, 99_999).await.unwrap();
    prober.probe(&partial.addr(), root, 999_999).await.unwrap();
    let missing = prober.probe(&partial.addr(), root, 500_000).await;
    assert!(missing.is_err(), "{missing:?}");
    // A node that holds none of it passes nowhere.
    // "I do not have that" is always that, however early or late in the
    // exchange the refusal arrives: a holder of a part is never taken for
    // one that is away.
    for round in 0..300 {
        let offset = 200_000 + round * 1024;
        let missing = prober.probe(&partial.addr(), root, offset).await;
        assert!(
            matches!(missing, Err(FetchError::Unavailable(_))),
            "round {round}: {missing:?}"
        );
    }
    let nothing = prober.probe(&empty.addr(), root, 0).await;
    assert!(nothing.is_err(), "{nothing:?}");
    // The prober kept nothing.
    let held = prober.local(root).await.unwrap();
    assert!(held.verified.is_empty() && held.size.is_none(), "{held:?}");

    // A peer that sends a wrong chunk does not pass.
    let flip = Misbehaviour::FlipBit {
        root,
        offset: 40_000,
    };
    let bad = RawPeer::start(vec![data], flip).await;
    let tampered = prober.probe(&bad.addr(), root, 40_000).await;
    assert!(
        matches!(tampered, Err(FetchError::Tampered(_))),
        "{tampered:?}"
    );

    bad.shutdown().await;
    for node in [whole, partial, prober, empty] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_listens_on_the_port_it_is_given_and_gives_out_the_address_it_is_told() {
    let dirs: Vec<_> = (0..2).map(|_| tempfile::tempdir().unwrap()).collect();
    // A port that is free now: bind one, note it, let it go.
    let port = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let public: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let mut config = IrohBlobsConfig::new(dirs[0].path(), [50; 32], allow_all());
    config.port = Some(port);
    config.advertise = vec![public];
    let server = IrohBlobs::start(config).await.unwrap();
    // Its address is the one it was told, and nothing else.
    assert_eq!(server.addr().direct(), &[public]);

    // And it is reachable there.
    let client = node(&dirs[1], 51, allow_all()).await;
    let data = blob(50_000);
    let root = server.add_bytes(data.clone()).await.unwrap();
    client
        .fetch(&server.addr(), root, ANY, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(client.read(root).await.unwrap(), data);

    // A second server cannot have the same port.
    let dir = tempfile::tempdir().unwrap();
    let mut config = IrohBlobsConfig::new(dir.path(), [52; 32], allow_all());
    config.port = Some(port);
    assert!(IrohBlobs::start(config).await.is_err());

    server.shutdown().await;
    client.shutdown().await;
}

/// With relays switched on and no network, a node still starts: it does
/// not wait for a relay for ever. The relay here is an address nothing
/// listens on.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_starts_without_its_relay() {
    let dir = tempfile::tempdir().unwrap();
    let started = std::time::Instant::now();
    let node = IrohBlobs::start(IrohBlobsConfig {
        reachability: supersonic_net::Reachability::PublicRelays,
        relays: vec!["http://127.0.0.1:9".into()],
        online_timeout: Duration::from_millis(300),
        ..IrohBlobsConfig::new(dir.path().join("blobs"), [60; 32], allow_all())
    })
    .await
    .unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    // And does what needs no network.
    let root = node.add_bytes(b"held".to_vec()).await.unwrap();
    assert_eq!(node.read(root).await.unwrap(), b"held");
    node.shutdown().await;
}

/// A blob that is dropped and wanted again before the store's collector
/// has run must still be held after the collector runs: the fetch has to
/// protect it again, though its bytes were still there.
///
/// The collector's interval here is long and the drop and the second
/// fetch happen well inside it. A fetch that begins *while* the collector
/// is deleting that very blob can still lose it: that race is inside
/// iroh-blobs (seen once in 93 rounds with a 100 ms interval), is not
/// covered here, and goes with the store itself (ADR 0025).
#[tokio::test(flavor = "multi_thread")]
async fn a_blob_dropped_and_fetched_again_before_collection_is_held() {
    const INTERVAL: Duration = Duration::from_secs(4);
    let dirs: Vec<_> = (0..2).map(|_| tempfile::tempdir().unwrap()).collect();
    let source = node(&dirs[0], 51, allow_all()).await;
    let b = IrohBlobs::start(IrohBlobsConfig {
        gc_interval: INTERVAL,
        // TEST-ONLY node identity from a fixed public seed.
        ..IrohBlobsConfig::new(dirs[1].path().join("blobs"), [52; 32], allow_all())
    })
    .await
    .unwrap();
    let started = Instant::now();
    let data = blob(50_000);
    let root = source.add_bytes(data.clone()).await.unwrap();
    b.fetch(&source.addr(), root, ANY, &mut |_| {})
        .await
        .unwrap();
    b.delete(&[root]).await.unwrap();
    // Dropped is gone, at once, whatever the collector has done.
    assert!(b.local(root).await.unwrap().verified.is_empty());
    assert!(b.read(root).await.is_err());
    b.fetch(&source.addr(), root, ANY, &mut |_| {})
        .await
        .unwrap();
    assert!(
        started.elapsed() < INTERVAL / 2,
        "too slow to say anything: {:?}",
        started.elapsed()
    );
    // Past the collector's first run, and its second.
    tokio::time::sleep(INTERVAL * 2 + Duration::from_millis(500)).await;
    assert_eq!(b.read(root).await.unwrap(), data);
    source.shutdown().await;
    b.shutdown().await;
}

/// **Known to fail now and then: a race inside iroh-blobs.** Not run in
/// regular CI; the nightly workflow runs it and is allowed to fail.
///
/// A blob is dropped and fetched again while the collector runs every
/// 100 ms. A fetch that begins while the collector is deleting that
/// blob's bytes can leave the blob tagged and gone (about once in a
/// hundred rounds). The library gives a caller no way to prevent it. It
/// goes when the store of ADR 0025 replaces iroh-blobs; this test then
/// moves to that store and into regular CI.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "known race inside iroh-blobs; nightly only"]
async fn stress_a_blob_dropped_and_fetched_again_while_the_collector_runs() {
    let dirs: Vec<_> = (0..2).map(|_| tempfile::tempdir().unwrap()).collect();
    let source = node(&dirs[0], 53, allow_all()).await;
    let b = IrohBlobs::start(IrohBlobsConfig {
        gc_interval: Duration::from_millis(100),
        // TEST-ONLY node identity from a fixed public seed.
        ..IrohBlobsConfig::new(dirs[1].path().join("blobs"), [54; 32], allow_all())
    })
    .await
    .unwrap();
    let data = blob(50_000);
    let root = source.add_bytes(data.clone()).await.unwrap();
    for round in 0..150u64 {
        b.fetch(&source.addr(), root, ANY, &mut |_| {})
            .await
            .unwrap_or_else(|error| panic!("round {round}: fetch: {error:?}"));
        b.delete(&[root]).await.unwrap();
        tokio::time::sleep(Duration::from_millis(60 + round * 7 % 80)).await;
        b.fetch(&source.addr(), root, ANY, &mut |_| {})
            .await
            .unwrap_or_else(|error| panic!("round {round}: fetch again: {error:?}"));
        tokio::time::sleep(Duration::from_millis(130)).await;
        let read = b.read(root).await;
        assert!(
            read.as_ref().is_ok_and(|bytes| *bytes == data),
            "round {round}: {:?}",
            read.map(|bytes| bytes.len())
        );
    }
    source.shutdown().await;
    b.shutdown().await;
}
