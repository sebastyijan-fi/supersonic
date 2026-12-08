//! Changing an artist's signing key from the node that holds it: rotation
//! with the signing key, recovery with the recovery key, and the profile's
//! list of origins (ADR 0017). The rules are tested in core and in
//! `identity.rs`; this is the operation an artist runs.
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.

mod common;

use common::*;
use supersonic_core::copy::CopyState;
use supersonic_core::identity::{KeyState, ProfileRank};
use supersonic_core::keys::SecretKey;
use supersonic_node::{EndorsableKind, NodeError};

const NOW: u64 = RELEASE_AT + 10;

#[tokio::test(flavor = "multi_thread")]
async fn an_artist_rotates_the_signing_key_and_listeners_keep_playing() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let artist = artist_id(ARTIST_SEED);
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    let old = SecretKey::from_seed(ARTIST_SEED);

    // What the artist can stand by: the one manifest held.
    let held = a.endorsable(&artist);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].hash, hash);
    assert_eq!(held[0].signer, old.public());
    assert!(matches!(
        held[0].kind,
        EndorsableKind::Manifest { version: 1, .. }
    ));
    assert_eq!(a.endorsed(&artist).unwrap(), vec![]);

    // A key that is neither the signing nor the recovery key signs nothing.
    let stranger = SecretKey::from_seed([9; 32]);
    let refused = a
        .change_signing_key(
            artist,
            &stranger,
            KeyState::Retired,
            &[hash],
            Some("Test Artist"),
        )
        .await;
    assert!(
        matches!(refused, Err(NodeError::NotAuthorized)),
        "{refused:?}"
    );
    assert_eq!(a.artist(&artist).unwrap().signing_key(), old.public());

    let new = a
        .change_signing_key(
            artist,
            &old,
            KeyState::Retired,
            &[hash],
            Some("Test Artist"),
        )
        .await
        .unwrap();
    assert_ne!(new, old.public());
    let record = a.artist(&artist).unwrap();
    assert_eq!(record.signing_key(), new);
    let rank = ProfileRank {
        recovery_signed: 0,
        version: 1,
    };
    assert_eq!(record.rank(), rank);
    // The new key is on disk, beside the old one.
    let keys: Vec<_> = a
        .artist_keys()
        .unwrap()
        .iter()
        .map(SecretKey::public)
        .collect();
    assert!(keys.contains(&new) && keys.contains(&old.public()));
    assert_eq!(a.endorsed(&artist).unwrap(), vec![hash]);
    // The release stands, here and at the listener after its refresh.
    assert_eq!(a.copy_state(hash, 128_000), Some(CopyState::Playable));
    b.refresh_revocation_checks(&[a.addr()]).await.unwrap();
    assert_eq!(b.artist(&artist).unwrap().signing_key(), new);
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Playable));

    // The node is still the artist's: it revokes with the new key.
    a.revoke(release.manifest.key()).await.unwrap();
    let refreshed = b.refresh_revocation_checks(&[a.addr()]).await.unwrap();
    assert_eq!(refreshed.revoked, 1);

    // After a restart too.
    a.shutdown().await;
    let a = open(&tmp.path().join("a"), &clock).await;
    assert_eq!(a.artist(&artist).unwrap().signing_key(), new);
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_not_endorsed_at_a_rotation_stops_counting() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let artist = artist_id(ARTIST_SEED);
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let old = SecretKey::from_seed(ARTIST_SEED);
    a.change_signing_key(artist, &old, KeyState::Retired, &[], Some("Test Artist"))
        .await
        .unwrap();
    assert!(a.releases().iter().all(|info| info.manifest_hash != hash));
    assert_eq!(a.copy_state(hash, 128_000), None);
    a.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_artist_recovers_with_the_recovery_key_on_a_new_machine() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let artist = artist_id(ARTIST_SEED);
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // The artist's machine is gone, and the signing key with it. A new
    // node learns the artist and the release from a listener, like anyone.
    a.shutdown().await;
    let fresh = open(&tmp.path().join("fresh"), &clock).await;
    fresh
        .fetch(hash, &[b.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert!(fresh.artist_keys().unwrap().is_empty());

    // The recovery key signs a profile with a signing key made here.
    let recovery = recovery_key(ARTIST_SEED);
    let new = fresh
        .change_signing_key(
            artist,
            &recovery,
            KeyState::Compromised,
            &[hash],
            Some("Test Artist"),
        )
        .await
        .unwrap();
    let record = fresh.artist(&artist).unwrap();
    let rank = ProfileRank {
        recovery_signed: 1,
        version: 1,
    };
    assert_eq!((record.signing_key(), record.rank()), (new, rank));
    // The recovery key itself is not kept.
    let keys: Vec<_> = fresh
        .artist_keys()
        .unwrap()
        .iter()
        .map(SecretKey::public)
        .collect();
    assert_eq!(keys, vec![new]);
    // The node is now the artist's origin, and the listener follows.
    b.refresh_revocation_checks(&[fresh.addr()]).await.unwrap();
    assert_eq!(b.artist(&artist).unwrap().signing_key(), new);
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Playable));

    // Origins in the profile.
    let origins = vec![fresh.addr().to_string()];
    fresh.set_origins(artist, origins.clone()).await.unwrap();
    let record = fresh.artist(&artist).unwrap();
    assert_eq!(record.head().unwrap().profile().origins, origins);
    assert_eq!(record.rank().version, 2);
    assert_eq!(fresh.origins_of(&artist), vec![fresh.addr()]);
    // The endorsement list went along: the release still stands.
    assert_eq!(fresh.endorsed(&artist).unwrap(), vec![hash]);
    assert_eq!(fresh.copy_state(hash, 128_000), Some(CopyState::Playable));
    // The name came with the recovery, and can be changed.
    let name = |node: &supersonic_node::Node| {
        let record = node.artist(&artist).unwrap();
        record.head().unwrap().profile().name.clone()
    };
    assert_eq!(name(&fresh), "Test Artist");
    fresh.set_name(artist, "Another Name").await.unwrap();
    assert_eq!(name(&fresh), "Another Name");
    assert_eq!(fresh.artist(&artist).unwrap().rank().version, 3);
    b.refresh_revocation_checks(&[fresh.addr()]).await.unwrap();
    assert_eq!(name(&b), "Another Name");
    // A name that is no name is refused, and nothing is signed.
    let bad = fresh.set_name(artist, "two\nlines").await;
    assert!(matches!(bad, Err(NodeError::Identity(_))), "{bad:?}");
    assert_eq!(fresh.artist(&artist).unwrap().rank().version, 3);
    let origins = vec![fresh.addr().to_string()];

    // Setting the same list again signs nothing.
    fresh.set_origins(artist, origins).await.unwrap();
    assert_eq!(fresh.artist(&artist).unwrap().rank().version, 3);

    fresh.shutdown().await;
    b.shutdown().await;
}
