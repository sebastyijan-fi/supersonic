//! Real nodes on loopback: a server says what it hosts in a signed
//! catalogue, and a listener who knows nothing but the server's address
//! finds a release in it and plays it (ADR 0024).
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.

mod common;

use common::*;
use supersonic_core::feed::{self, FeedKind, SignedFeedHead};
use supersonic_core::keys::SecretKey;
use supersonic_net::BlobTransport;
use supersonic_node::{NodeError, Part};

const START: Part = Part::Playing {
    playhead_ms: 0,
    listened_ms: 0,
};

#[tokio::test(flavor = "multi_thread")]
async fn a_listener_finds_a_release_in_a_servers_catalogue_and_plays_it() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let artist = artist_id(ARTIST_SEED);
    let device = origin(&tmp.path().join("device"), &clock, &release).await;
    let server = open(&tmp.path().join("server"), &clock).await;
    let listener = open(&tmp.path().join("listener"), &clock).await;

    // A node that hosts for nobody has no catalogue.
    let none = listener.catalogue_of(&server.addr()).await;
    assert!(matches!(none, Err(NodeError::NoCatalogue)), "{none:?}");

    // The artist has a profile, and so a name.
    let mut record = device.artist(&artist).unwrap();
    advance(
        &mut record,
        &SecretKey::from_seed(ARTIST_SEED),
        RELEASE_AT,
        |_| {},
    );
    device.adopt_artist(&record).await.unwrap();

    // Paired, with nothing pushed: the artist is listed, by the name in
    // the profile, with no releases.
    let code = server.offer_pairing();
    device.pair(&server.addr(), &code, artist).await.unwrap();
    server.process_origin_work().await.unwrap();
    let (head, catalogue) = listener.catalogue_of(&server.addr()).await.unwrap();
    assert_eq!(head.key, server.addr().id());
    assert_eq!(head.sequence, 1);
    assert_eq!(catalogue.artists.len(), 1);
    assert_eq!(catalogue.artists[0].artist, artist);
    let name = device
        .artist(&artist)
        .unwrap()
        .head()
        .unwrap()
        .profile()
        .name
        .clone();
    assert_eq!(catalogue.artists[0].name, name);
    assert!(catalogue.artists[0].releases.is_empty());

    // Pushed and held whole: listed.
    device.push(hash).await.unwrap();
    server.process_origin_work().await.unwrap();
    let (head, catalogue) = listener.catalogue_of(&server.addr()).await.unwrap();
    assert_eq!(head.sequence, 2);
    let listed = catalogue
        .find(&artist, &release.manifest.key().release_id)
        .expect("the release is listed");
    assert_eq!(listed.manifest_hash, hash);
    assert_eq!(listed.title, release.manifest.manifest().title);
    assert_eq!(listed.release_at, release.manifest.release_at());
    // The body is not left in the listener's store.
    assert_eq!(held(&listener, head.body_root).await, 0);

    // What the release is can be had without any of its audio: the
    // manifest, verified, and the cover.
    let manifest = listener
        .fetch_metadata(listed.manifest_hash, &[server.addr()])
        .await
        .unwrap();
    assert_eq!(manifest, release.manifest);
    assert_eq!(
        listener.artwork(hash).await.unwrap(),
        std::fs::read(&release.artwork).unwrap()
    );
    assert!(!listener.track_held(hash, 128_000, 0));
    assert_eq!(held(&listener, release.audio_128k_root(0)).await, 0);

    // With the artist's machine off, the listener plays what the
    // catalogue named, from the server alone.
    device.shutdown().await;
    listener
        .play(
            listed.manifest_hash,
            &[server.addr()],
            128_000,
            0,
            START,
            &mut |_| {},
        )
        .await
        .unwrap();
    let size = release.audio_128k[0].len() as u64;
    let whole = listener
        .read_track(hash, 128_000, 0, 0..size)
        .await
        .unwrap();
    assert_eq!(whole, release.audio_128k[0]);

    // Revoked: gone from the list, under a higher sequence.
    let device = open(&tmp.path().join("device"), &clock).await;
    device.revoke(release.manifest.key()).await.unwrap();
    server.process_origin_work().await.unwrap();
    let (head, catalogue) = listener.catalogue_of(&server.addr()).await.unwrap();
    assert_eq!(head.sequence, 3);
    assert!(catalogue.artists[0].releases.is_empty());
    device.shutdown().await;

    // The server restarts: the same list under the same sequence, served
    // again.
    server.shutdown().await;
    let server = open(&tmp.path().join("server"), &clock).await;
    let (again, same) = listener.catalogue_of(&server.addr()).await.unwrap();
    assert_eq!(again, head);
    assert_eq!(same, catalogue);

    // Asking a server for somebody else's catalogue gets nothing, and an
    // answer signed by another key than the server's is refused: the
    // server answers for itself only.
    let request = feed::encode_request(FeedKind::Catalogue, &listener.addr().id());
    let other = listener.transport().feed(&server.addr(), request).await;
    assert!(other.is_err(), "{other:?}");
    let own = feed::encode_request(FeedKind::Catalogue, &server.addr().id());
    let answer = listener
        .transport()
        .feed(&server.addr(), own)
        .await
        .unwrap();
    assert_eq!(
        SignedFeedHead::decode(&answer).unwrap().head().key,
        server.addr().id()
    );

    // The server says what it is and where notices go: a new
    // catalogue, with that in it, also after a restart.
    assert_eq!(catalogue.profile, None);
    let profile = feed::ServerProfile {
        name: "TEST Server".to_owned(),
        description: "For tests.".to_owned(),
        contact: "mailto:notices@example.org".to_owned(),
    };
    let mut bad = profile.clone();
    bad.contact = "nobody".to_owned();
    assert!(server.set_server_profile(bad).await.is_err());
    server.set_server_profile(profile.clone()).await.unwrap();
    let (after, with) = listener.catalogue_of(&server.addr()).await.unwrap();
    assert_eq!(after.sequence, head.sequence + 1);
    assert_eq!(with.profile, Some(profile.clone()));
    assert_eq!(with.artists, catalogue.artists);
    // Set again to the same: nothing new is signed.
    server.set_server_profile(profile.clone()).await.unwrap();
    let (again, _) = listener.catalogue_of(&server.addr()).await.unwrap();
    assert_eq!(again.sequence, after.sequence);
    assert_eq!(server.server_profile(), Some(profile));

    server.shutdown().await;
    listener.shutdown().await;
}
