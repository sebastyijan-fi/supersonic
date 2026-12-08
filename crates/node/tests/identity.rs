//! Artist identity on a node (ADR 0017): learning an artist from a source,
//! rotation, a stolen signing key and recovery, across restarts.
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.

mod common;

use common::*;
use supersonic_core::copy::CopyState;
use supersonic_core::identity::{
    EndorsementList, KeyState, PreviousKey, Profile, ProfileOutcome, ProfileRank,
};
use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::Manifest;
use supersonic_core::types::ReleaseId;
use supersonic_node::NodeError;

const NOW: u64 = RELEASE_AT + 10;
/// The artist's second signing key.
const SECOND_SEED: [u8; 32] = [43; 32];

/// Makes `new` the signing key of `profile`, marks the key it replaces,
/// and names `list` as the endorsement list.
fn rotate(profile: &mut Profile, new: &SecretKey, state: KeyState, list: &EndorsementList) {
    profile.previous_keys.push(PreviousKey {
        key: profile.signing_key,
        state,
    });
    profile.previous_keys.sort_by_key(|previous| previous.key);
    profile.signing_key = new.public();
    profile.endorsed = Some(list.named());
}

/// A second release of the test artist: other audio, another release id.
fn second_release(
    dir: &std::path::Path,
    seed: [u8; 32],
    edit: impl FnOnce(&mut Manifest),
) -> Release {
    make_release_salted(dir, seed, 90, |manifest| {
        manifest.release_id = ReleaseId::from_bytes([6; 16]);
        manifest.title = "Second".into();
        edit(manifest);
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listener_learns_the_artist_from_the_source_and_checks_the_signer() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let artist = artist_id(ARTIST_SEED);
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    assert!(b.artist(&artist).is_none());

    let report = b
        .fetch(release.manifest.hash(), &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    assert_eq!(b.artist(&artist), a.artist(&artist));

    // A manifest that names this artist, signed by a key that is nothing
    // to the artist. Core verifies the signature against the signer the
    // manifest states; the profile says that signer is nobody.
    let forged = make_release_salted(&tmp.path().join("forged"), [77; 32], 30, |manifest| {
        manifest.artist_id = artist;
        manifest.release_id = ReleaseId::from_bytes([9; 16]);
    });
    assert_eq!(forged.manifest.key().artist_id, artist);
    // No node takes it, not even one that is told to publish it.
    let evil = open(&tmp.path().join("evil"), &clock).await;
    evil.add_artist_key([77; 32]).unwrap();
    evil.add_artist(genesis(ARTIST_SEED)).await.unwrap();
    let refused = evil
        .publish(&forged.manifest, &forged.files, &forged.artwork)
        .await;
    assert!(
        matches!(refused, Err(NodeError::NotAuthorized)),
        "{refused:?}"
    );
    assert!(evil.releases().is_empty());
    // Nor a listener that gets its bytes from a peer that serves anything.
    let raw = RawPeer::start(blobs_of(&forged), Misbehaviour::None).await;
    for sources in [vec![raw.addr()], vec![raw.addr(), a.addr()]] {
        let refused = b
            .fetch(forged.manifest.hash(), &sources, 128_000, &mut |_| {})
            .await;
        assert!(
            matches!(refused, Err(NodeError::NotAuthorized)),
            "{refused:?}"
        );
    }
    assert_eq!(b.releases().len(), 1);
    wait_until_gone(&b, forged.manifest.hash()).await;
    assert_eq!(held(&b, forged.audio_128k_root(0)).await, 0);

    // What the listener learned survives a restart.
    b.shutdown().await;
    let b = open(&tmp.path().join("b"), &clock).await;
    assert_eq!(b.artist(&artist), a.artist(&artist));
    assert_eq!(
        b.copy_state(release.manifest.hash(), 128_000),
        Some(CopyState::Playable)
    );

    raw.shutdown().await;
    for node in [a, b, evil] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rotation_reaches_listeners_and_earlier_releases_need_the_endorsement_list() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let first = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = first.manifest.hash();
    let artist = artist_id(ARTIST_SEED);
    let a = origin(&tmp.path().join("a"), &clock, &first).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // The artist rotates the signing key in the ordinary way and stands
    // by the release made with the first one.
    let old = SecretKey::from_seed(ARTIST_SEED);
    let new = SecretKey::from_seed(SECOND_SEED);
    let list = EndorsementList::build([hash]).unwrap();
    let mut record = a.artist(&artist).unwrap();
    advance(&mut record, &old, NOW, |profile| {
        rotate(profile, &new, KeyState::Retired, &list)
    });
    a.add_artist_key(SECOND_SEED).unwrap();
    assert_eq!(
        a.adopt_artist(&record).await.unwrap(),
        ProfileOutcome::Adopted {
            replaced_branch: false
        }
    );
    // Between the profile and its list, the earlier release is held but
    // neither played nor served: nothing says yet that the artist stands
    // by it.
    assert_eq!(a.copy_state(hash, 128_000), Some(CopyState::Verified));
    let c = open(&tmp.path().join("c"), &clock).await;
    let refused = c.fetch(hash, &[a.addr()], 128_000, &mut |_| {}).await;
    assert!(
        matches!(refused, Err(NodeError::NeedsEndorsements)),
        "{refused:?}"
    );
    assert!(c.releases().is_empty());
    // A list other than the one named is not taken.
    let other = EndorsementList::build([]).unwrap();
    let refused = a.set_endorsements(artist, other).await;
    assert!(
        matches!(refused, Err(NodeError::Endorsements(_))),
        "{refused:?}"
    );
    a.set_endorsements(artist, list.clone()).await.unwrap();
    assert_eq!(a.copy_state(hash, 128_000), Some(CopyState::Playable));

    // A release under the new key.
    let second = second_release(&tmp.path().join("src2"), SECOND_SEED, |manifest| {
        manifest.artist_id = artist;
    });
    a.publish(&second.manifest, &second.files, &second.artwork)
        .await
        .unwrap();
    // The old key signs nothing new any more.
    let late = second_release(&tmp.path().join("src3"), ARTIST_SEED, |manifest| {
        manifest.release_id = ReleaseId::from_bytes([7; 16]);
    });
    let refused = a.publish(&late.manifest, &late.files, &late.artwork).await;
    assert!(
        matches!(refused, Err(NodeError::NotAuthorized)),
        "{refused:?}"
    );

    // The listener that already holds the first release hears of the
    // rotation at its next refresh, fetches the list, and keeps playing.
    b.refresh_revocation_checks(&[a.addr()]).await.unwrap();
    let rank = ProfileRank {
        recovery_signed: 0,
        version: 1,
    };
    assert_eq!(b.artist(&artist).unwrap().rank(), rank);
    assert_eq!(b.artist(&artist).unwrap().endorsements(), Some(&list));
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Playable));
    // A new listener gets both releases, from the origin or from b.
    let report = c
        .fetch(hash, &[b.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    let report = c
        .fetch(second.manifest.hash(), &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);

    // All of it survives a restart: the chain from its file, the list from
    // the store.
    b.shutdown().await;
    let b = open(&tmp.path().join("b"), &clock).await;
    assert!(b.quarantined().is_empty());
    assert_eq!(b.artist(&artist).unwrap().rank(), rank);
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Playable));
    a.shutdown().await;
    let a = open(&tmp.path().join("a"), &clock).await;
    assert!(a.quarantined().is_empty());
    assert_eq!(a.copy_state(hash, 128_000), Some(CopyState::Playable));
    assert_eq!(
        a.copy_state(second.manifest.hash(), 128_000),
        Some(CopyState::Playable)
    );
    // And the origin still revokes, now with the new key.
    a.revoke(second.manifest.key()).await.unwrap();

    for node in [a, b, c] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stolen_signing_key_is_cut_off_by_the_recovery_key() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let genuine = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = genuine.manifest.hash();
    let artist = artist_id(ARTIST_SEED);
    let a = origin(&tmp.path().join("a"), &clock, &genuine).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // A thief has the signing key. To everyone, the thief is the artist:
    // a release of the thief's is accepted, and so is the thief's
    // revocation of a genuine release.
    let thief = open(&tmp.path().join("thief"), &clock).await;
    add_artist(&thief, ARTIST_SEED).await;
    let fake = second_release(&tmp.path().join("fake"), ARTIST_SEED, |_| {});
    let fake_hash = fake.manifest.hash();
    thief
        .publish(&fake.manifest, &fake.files, &fake.artwork)
        .await
        .unwrap();
    let report = b
        .fetch(fake_hash, &[thief.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    thief
        .fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    let takedown = thief.revoke(genuine.manifest.key()).await.unwrap();
    assert!(b.apply_revocation(&takedown).await.unwrap());
    assert_eq!(b.copy_state(hash, 128_000), None);
    wait_until_gone(&b, genuine.audio_128k_root(0)).await;
    // The thief also grows the profile chain, three profiles ahead.
    let stolen = SecretKey::from_seed(ARTIST_SEED);
    let mut thiefs = thief.artist(&artist).unwrap();
    for n in 0..3 {
        advance(&mut thiefs, &stolen, NOW, |profile| {
            profile.origins = vec![format!("thief-{n}")]
        });
    }
    thief.adopt_artist(&thiefs).await.unwrap();
    b.refresh_revocation_checks(&[thief.addr()]).await.unwrap();
    assert_eq!(b.artist(&artist).unwrap().rank().version, 3);

    // The artist takes the recovery key out of the drawer: one profile on
    // top of the artist's own last one, with a new signing key, the stolen
    // one marked compromised, and a list of what the artist stands by. The
    // thief's release and the thief's revocation are not on it.
    let new = SecretKey::from_seed(SECOND_SEED);
    let list = EndorsementList::build([hash]).unwrap();
    let mut record = a.artist(&artist).unwrap();
    advance(&mut record, &recovery_key(ARTIST_SEED), NOW, |profile| {
        rotate(profile, &new, KeyState::Compromised, &list)
    });
    a.add_artist_key(SECOND_SEED).unwrap();
    a.adopt_artist(&record).await.unwrap();
    a.set_endorsements(artist, list.clone()).await.unwrap();
    assert_eq!(a.copy_state(hash, 128_000), Some(CopyState::Playable));

    // The listener asks the origin at its next refresh. One recovery-signed
    // profile outranks the thief's three.
    b.refresh_revocation_checks(&[a.addr()]).await.unwrap();
    let recovered = ProfileRank {
        recovery_signed: 1,
        version: 1,
    };
    assert_eq!(b.artist(&artist).unwrap().rank(), recovered);
    // The thief's release is gone: manifest, copy and audio.
    assert!(b
        .releases()
        .iter()
        .all(|info| info.manifest_hash != fake_hash));
    assert_eq!(b.copy_state(fake_hash, 128_000), None);
    wait_until_gone(&b, fake.audio_128k_root(0)).await;
    wait_until_gone(&b, fake_hash).await;
    // The thief's revocation counts for nothing: the release can be
    // fetched again like any other.
    let report = b
        .fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    // The thief's revocation and manifest are refused from now on.
    let refused = b.apply_revocation(&takedown).await;
    assert!(
        matches!(refused, Err(NodeError::NotAuthorized)),
        "{refused:?}"
    );
    let refused = b
        .fetch(fake_hash, &[thief.addr()], 128_000, &mut |_| {})
        .await;
    assert!(
        matches!(refused, Err(NodeError::NotAuthorized)),
        "{refused:?}"
    );
    // And the thief's longer chain does not come back, whoever offers it.
    assert_eq!(
        b.adopt_artist(&thiefs).await.unwrap(),
        ProfileOutcome::Outranked
    );
    b.refresh_revocation_checks(&[thief.addr()]).await.unwrap();
    assert_eq!(b.artist(&artist).unwrap().rank(), recovered);

    // After a restart: still the recovered branch, the genuine release
    // playable, nothing of the thief's.
    b.shutdown().await;
    let b = open(&tmp.path().join("b"), &clock).await;
    assert!(b.quarantined().is_empty());
    assert_eq!(b.artist(&artist).unwrap().rank(), recovered);
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Playable));
    assert_eq!(b.releases().len(), 1);

    // The thief's own node, once it hears, drops its release too.
    thief.refresh_revocation_checks(&[a.addr()]).await.unwrap();
    assert_eq!(thief.artist(&artist).unwrap().rank(), recovered);
    assert_eq!(thief.copy_state(fake_hash, 128_000), None);
    // It still holds the stolen key, which no longer makes it an authority.
    let refused = thief.revoke(genuine.manifest.key()).await;
    assert!(
        matches!(refused, Err(NodeError::NoArtistKey(_))),
        "{refused:?}"
    );

    for node in [a, b, thief] {
        node.shutdown().await;
    }
}

/// An artist who rotates before publishing anything stands by nothing:
/// the endorsement list is empty, and nobody has to fetch it.
#[tokio::test(flavor = "multi_thread")]
async fn a_rotation_with_nothing_to_endorse_needs_no_list() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let artist = artist_id(ARTIST_SEED);
    let a = open(&tmp.path().join("a"), &clock).await;
    add_artist(&a, ARTIST_SEED).await;
    let new = SecretKey::from_seed(SECOND_SEED);
    let empty = EndorsementList::build([]).unwrap();
    let mut record = a.artist(&artist).unwrap();
    advance(
        &mut record,
        &SecretKey::from_seed(ARTIST_SEED),
        NOW,
        |profile| rotate(profile, &new, KeyState::Retired, &empty),
    );
    a.add_artist_key(SECOND_SEED).unwrap();
    a.adopt_artist(&record).await.unwrap();
    // The origin restarts before anything else happens: the empty list
    // does not have to be handed over or found in the store.
    a.shutdown().await;
    let a = open(&tmp.path().join("a"), &clock).await;
    assert_eq!(a.artist(&artist).unwrap().endorsements(), Some(&empty));

    let release = second_release(&tmp.path().join("src"), SECOND_SEED, |manifest| {
        manifest.artist_id = artist;
    });
    a.publish(&release.manifest, &release.files, &release.artwork)
        .await
        .unwrap();
    let b = open(&tmp.path().join("b"), &clock).await;
    let report = b
        .fetch(release.manifest.hash(), &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    assert_eq!(b.artist(&artist).unwrap().endorsements(), Some(&empty));
    // Something the old key signs afterwards is on no list.
    let late = make_release(&tmp.path().join("late"), RELEASE_AT);
    let raw = RawPeer::start(blobs_of(&late), Misbehaviour::None).await;
    let refused = b
        .fetch(late.manifest.hash(), &[raw.addr()], 128_000, &mut |_| {})
        .await;
    assert!(
        matches!(refused, Err(NodeError::NotAuthorized)),
        "{refused:?}"
    );

    a.shutdown().await;
    b.shutdown().await;
    for name in ["a", "b"] {
        let node = open(&tmp.path().join(name), &clock).await;
        assert!(node.quarantined().is_empty());
        assert_eq!(node.artist(&artist).unwrap().endorsements(), Some(&empty));
        assert_eq!(
            node.copy_state(release.manifest.hash(), 128_000),
            Some(CopyState::Playable)
        );
        node.shutdown().await;
    }
    raw.shutdown().await;
}
