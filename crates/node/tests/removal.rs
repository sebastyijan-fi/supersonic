//! Removing a release's audio from a listener's node on request: the
//! audio goes, what the release is stays, and it can be fetched again.
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.

mod common;

use common::*;
use supersonic_node::NodeError;

#[tokio::test(flavor = "multi_thread")]
async fn a_listener_removes_a_release_and_fetches_it_again() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(2_000_000);
    let release = make_release(&tmp.path().join("src"), 1_000_000);
    let hash = release.manifest.hash();
    let key = release.manifest.key();
    let source = origin(&tmp.path().join("origin"), &clock, &release).await;
    let listener = open(&tmp.path().join("listener"), &clock).await;

    // Nothing is known yet, so there is nothing to remove.
    let unknown = listener.remove_audio(key).await;
    assert!(
        matches!(unknown, Err(NodeError::UnknownRelease)),
        "{unknown:?}"
    );

    listener
        .fetch(hash, &[source.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    let audio = [release.audio_128k_root(0), release.audio_128k_root(1)];
    let artwork = release.manifest.manifest().artwork.blake3_root;
    assert!(listener.track_held(hash, 128_000, 0));
    assert!(held(&listener, audio[0]).await > 0);

    // Removed: the audio is gone from the store, the release is still
    // known, with its cover.
    assert!(listener.remove_audio(key).await.unwrap());
    assert!(!listener.track_held(hash, 128_000, 0));
    assert!(!listener.track_held(hash, 128_000, 1));
    for root in audio {
        wait_until_gone(&listener, root).await;
    }
    assert!(held(&listener, artwork).await > 0);
    assert_eq!(listener.latest_manifest(&key).unwrap().hash(), hash);
    assert!(listener.releases()[0].copies.is_empty());
    // A second time there is nothing left to remove.
    assert!(!listener.remove_audio(key).await.unwrap());

    // It stays removed across a restart.
    listener.shutdown().await;
    let listener = open(&tmp.path().join("listener"), &clock).await;
    assert!(!listener.track_held(hash, 128_000, 0));
    assert!(listener.latest_manifest(&key).is_some());

    // And it is fetched again like anything else.
    listener
        .fetch(hash, &[source.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert!(listener.track_held(hash, 128_000, 0));
    assert!(listener.track_held(hash, 128_000, 1));
    assert_eq!(
        held(&listener, audio[1]).await,
        release.audio_128k[1].len() as u64
    );

    // The node the release comes from does not remove it.
    let kept = source.remove_audio(key).await;
    assert!(matches!(kept, Err(NodeError::KeptAsSource)), "{kept:?}");
    assert!(source.track_held(hash, 128_000, 0));

    listener.shutdown().await;
    source.shutdown().await;
}
