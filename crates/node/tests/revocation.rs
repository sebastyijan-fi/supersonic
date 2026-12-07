//! Revocation, end to end on real nodes: made, applied, persisted, and the
//! blobs deleted. (Spreading it between peers by gossip is M4.)

mod common;

use common::*;
use supersonic_core::copy::CopyState;
use supersonic_core::keys::SecretKey;
use supersonic_core::release::ReleaseState;
use supersonic_core::revocation::Revocation;
use supersonic_core::types::{ReleaseId, ReleaseKey, Timestamp};
use supersonic_node::NodeError;

#[tokio::test(flavor = "multi_thread")]
async fn revoking_stops_serving_deletes_the_blobs_and_sticks() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let key = release.manifest.key();
    let body = release.manifest.manifest();
    let audio = body.tracks[0].renditions[1].blake3_root;
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // The artist revokes on the origin.
    let revocation = a.revoke(key).await.unwrap();
    assert_eq!(
        revocation.revocation().revoked_at,
        Timestamp(RELEASE_AT + 10)
    );
    assert_eq!(a.releases()[0].state, ReleaseState::Revoked);
    assert!(a.releases()[0].copies.is_empty());
    assert_eq!(a.copy_state(hash, 128_000), None);
    assert!(a
        .export(hash, 128_000, &tmp.path().join("no"))
        .await
        .is_err());
    // Every blob of the release leaves the origin's store: all renditions,
    // the artwork and the manifest.
    for root in release
        .files
        .keys()
        .copied()
        .chain([body.artwork.blake3_root, hash])
    {
        wait_until_gone(&a, root).await;
    }

    // The origin serves none of it any more, manifest included.
    let c = open(&tmp.path().join("c"), &clock).await;
    let refused = c.fetch(hash, &[a.addr()], 128_000, &mut |_| {}).await;
    assert!(
        matches!(refused, Err(NodeError::NoSource { .. })),
        "{refused:?}"
    );

    // A listener that asks the origin gets no confirmation: its check is
    // not refreshed, and the grace period runs out on its own.
    let report = b
        .fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert!(!report.revocation_checked);

    // When the revocation reaches the listener, it does the same.
    assert!(b.apply_revocation(&revocation).await.unwrap());
    assert!(!b.apply_revocation(&revocation).await.unwrap());
    assert_eq!(b.copy_state(hash, 128_000), None);
    assert_eq!(b.releases()[0].state, ReleaseState::Revoked);
    wait_until_gone(&b, audio).await;
    wait_until_gone(&b, hash).await;
    let refused = c.fetch(hash, &[b.addr()], 128_000, &mut |_| {}).await;
    assert!(
        matches!(refused, Err(NodeError::NoSource { .. })),
        "{refused:?}"
    );

    // It survives a restart, and the manifest is refused if offered again.
    b.shutdown().await;
    drop(b);
    let b = open(&tmp.path().join("b"), &clock).await;
    assert_eq!(b.releases()[0].state, ReleaseState::Revoked);
    assert_eq!(b.copy_state(hash, 128_000), None);
    let peer = RawPeer::start(blobs_of(&release), Misbehaviour::None).await;
    let again = b.fetch(hash, &[peer.addr()], 128_000, &mut |_| {}).await;
    assert!(matches!(again, Err(NodeError::Revoked)), "{again:?}");
    wait_until_gone(&b, hash).await;
    // Nor can the origin publish it again.
    let republished = a
        .publish(&release.manifest, &release.files, &release.artwork)
        .await;
    assert!(
        matches!(republished, Err(NodeError::Revoked)),
        "{republished:?}"
    );
    assert_eq!(held(&a, audio).await, 0);

    peer.shutdown().await;
    for node in [a, b, c] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn blobs_shared_with_a_standing_release_are_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    // A single and an album by the same artist, with the same audio and
    // artwork.
    let single = make_release(&tmp.path().join("src1"), RELEASE_AT);
    let album = make_release_with(&tmp.path().join("src2"), ARTIST_SEED, |m| {
        m.release_id = ReleaseId::from_bytes([6; 16]);
        m.title = "The Album".into();
    });
    let a = origin(&tmp.path().join("a"), &clock, &single).await;
    a.publish(&album.manifest, &album.files, &album.artwork)
        .await
        .unwrap();

    a.revoke(single.manifest.key()).await.unwrap();
    wait_until_gone(&a, single.manifest.hash()).await;

    // The album is untouched and still served, with every byte.
    let b = open(&tmp.path().join("b"), &clock).await;
    let report = b
        .fetch(album.manifest.hash(), &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    let files = b
        .export(album.manifest.hash(), 128_000, &tmp.path().join("out"))
        .await
        .unwrap();
    assert_exported(&album, &files);

    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_artists_own_key_revokes() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let key = release.manifest.key();
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // A listener holds no key and cannot revoke.
    let refused = b.revoke(key).await;
    assert!(
        matches!(refused, Err(NodeError::NoArtistKey(_))),
        "{refused:?}"
    );
    // Nor can the origin revoke what it has never heard of.
    let unknown = ReleaseKey {
        release_id: ReleaseId::from_bytes([0xee; 16]),
        ..key
    };
    let refused = a.revoke(unknown).await;
    assert!(
        matches!(refused, Err(NodeError::UnknownRelease)),
        "{refused:?}"
    );

    // Someone else's key can only revoke in its own namespace: a revocation
    // of "the same" release id under another key is about another release.
    // TEST-ONLY key from a fixed public seed.
    let stranger = SecretKey::from_seed([77; 32]);
    let foreign = Revocation {
        artist_pubkey: stranger.public(),
        release_id: key.release_id,
        revoked_at: Timestamp(RELEASE_AT),
    }
    .sign(&stranger)
    .unwrap();
    assert!(b.apply_revocation(&foreign).await.unwrap());
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Playable));
    assert_eq!(
        held(&b, hash).await,
        release.manifest.as_bytes().len() as u64
    );

    a.shutdown().await;
    b.shutdown().await;
}
