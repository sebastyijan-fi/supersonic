//! Two real nodes on loopback: transfer, resume state, and the serve gate.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use supersonic_core::types::Blake3Hash;
use supersonic_net::{
    BlobTransport, FetchError, IrohBlobs, IrohBlobsConfig, PeerAddr, Reachability, ServeGate,
};

async fn node(dir: &tempfile::TempDir, seed: u8, gate: ServeGate) -> IrohBlobs {
    IrohBlobs::start(IrohBlobsConfig {
        store_dir: dir.path().join("blobs"),
        // TEST-ONLY node identity from a fixed public seed.
        node_key_seed: [seed; 32],
        reachability: Reachability::Direct,
        gate,
    })
    .await
    .unwrap()
}

fn allow_all() -> ServeGate {
    Arc::new(|_| true)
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
        .fetch(&addr, root, &mut |bytes| last = bytes)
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
    let again = b.fetch(&addr, root, &mut |_| {}).await.unwrap();
    assert_eq!(again.bytes, 0);

    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn gate_decides_what_is_served() {
    let (dir_a, dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let open = Arc::new(AtomicBool::new(false));
    let gate_open = open.clone();
    let a = node(
        &dir_a,
        3,
        Arc::new(move |_| gate_open.load(Ordering::SeqCst)),
    )
    .await;
    let b = node(&dir_b, 4, allow_all()).await;

    let data = blob(50_000);
    let root = a.add_bytes(data.clone()).await.unwrap();

    // Gate closed: refused, nothing arrives.
    let refused = b.fetch(&a.addr(), root, &mut |_| {}).await;
    assert!(
        matches!(
            refused,
            Err(FetchError::Unavailable(_) | FetchError::Unreachable(_))
        ),
        "{refused:?}"
    );
    assert!(b.local(root).await.unwrap().verified.is_empty());

    // Gate open: served.
    open.store(true, Ordering::SeqCst);
    b.fetch(&a.addr(), root, &mut |_| {}).await.unwrap();
    assert_eq!(b.read(root).await.unwrap(), data);

    // A blob the peer does not have at all.
    let missing = Blake3Hash::of(b"no such blob");
    let result = b.fetch(&a.addr(), missing, &mut |_| {}).await;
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
