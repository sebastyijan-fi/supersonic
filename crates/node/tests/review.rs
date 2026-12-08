//! Regression tests for the findings of the external M2 review.

mod common;

use common::*;
use supersonic_core::copy::{CopyState, DEFAULT_REVOCATION_GRACE_SECS};
use supersonic_core::types::{Blake3Hash, ReleaseId, Timestamp};
use supersonic_net::BlobTransport;

const ATTACKER_SEED: [u8; 32] = [66; 32];

/// An attacker signs a release, already out, that names someone else's
/// unreleased track as its own. A node holding both must not serve the
/// track on the strength of the attacker's manifest, whichever role the
/// attacker gives it.
async fn laundering(as_artwork: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT - 100);
    let victim = make_release(&tmp.path().join("src"), RELEASE_AT);
    let secret_track = victim.manifest.manifest().tracks[0].renditions[1].blake3_root;
    let a = origin(&tmp.path().join("a"), &clock, &victim).await;

    let mut evil_release = make_release_with(&tmp.path().join("evil"), ATTACKER_SEED, |m| {
        m.release_at = Timestamp(RELEASE_AT - 1000);
        m.release_id = ReleaseId::from_bytes([9; 16]);
        if as_artwork {
            // Only as artwork: the attacker's own tracks are something else
            // (here: just the 64k renditions).
            m.artwork.blake3_root = secret_track;
            m.artwork.size = 300_777;
            m.tracks.iter_mut().for_each(|t| t.renditions.truncate(1));
        }
        // Otherwise the generated release already has the same audio as the
        // victim's, so the secret track is one of the attacker's tracks.
    });
    if as_artwork {
        evil_release.artwork = victim.files[&secret_track].clone();
    }
    let bitrate = if as_artwork { 64_000 } else { 128_000 };
    let evil = open(&tmp.path().join("e"), &clock).await;
    add_artist(&evil, ATTACKER_SEED).await;
    evil.publish(
        &evil_release.manifest,
        &evil_release.files,
        &evil_release.artwork,
    )
    .await
    .unwrap();

    // The victim's own node comes to hold the attacker's release, and has
    // every byte of it already: they are its own unreleased audio.
    let report = a
        .fetch(
            evil_release.manifest.hash(),
            &[evil.addr()],
            bitrate,
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);

    let b = open(&tmp.path().join("b"), &clock).await;
    let leaked = b
        .transport()
        .fetch(&a.addr(), secret_track, ANY, &mut |_| {})
        .await;
    assert!(leaked.is_err(), "unreleased audio was served");
    assert_eq!(held(&b, secret_track).await, 0);
    // The attacker's manifest itself is nothing secret and still travels.
    b.transport()
        .fetch(&a.addr(), evil_release.manifest.hash(), ANY, &mut |_| {})
        .await
        .unwrap();

    // Once the victim's release date arrives, the track is served.
    clock.set(RELEASE_AT);
    b.transport()
        .fetch(&a.addr(), secret_track, ANY, &mut |_| {})
        .await
        .unwrap();

    for node in [a, b, evil] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn unreleased_audio_is_not_served_as_another_releases_artwork() {
    laundering(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unreleased_audio_is_not_served_as_another_artists_track() {
    laundering(false).await;
}

/// Re-reading what is already on disk is not a revocation check.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_that_reaches_nobody_does_not_refresh_the_revocation_check() {
    let tmp = tempfile::tempdir().unwrap();
    let origin_clock = TestClock::at(RELEASE_AT + 10);
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let a = origin(&tmp.path().join("a"), &origin_clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    let gone = a.addr();
    a.shutdown().await;

    // Past the grace period, B "fetches" again. Everything is local and the
    // only source is gone, so B has spoken to nobody.
    clock.set(RELEASE_AT + 10 + DEFAULT_REVOCATION_GRACE_SECS + 1);
    let _ = b.fetch(hash, &[gone], 128_000, &mut |_| {}).await;

    let c = open(&tmp.path().join("c"), &clock).await;
    let served = c.fetch(hash, &[b.addr()], 128_000, &mut |_| {}).await;
    assert!(served.is_err(), "B served on a self-certified check");

    b.shutdown().await;
    c.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_holding_only_artwork_survives_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT - 100);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Unverified));

    b.shutdown().await;
    drop(b);
    let b = open(&tmp.path().join("b"), &clock).await;
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Unverified));

    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_publish_leaves_nothing_in_the_store() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let stray = tmp.path().join("stray.bin");
    let stray_bytes = pseudo_audio(9, 40_000);
    std::fs::write(&stray, &stray_bytes).unwrap();
    let node = open(&tmp.path().join("n"), &clock).await;

    // Wrong artwork.
    assert!(node
        .publish(&release.manifest, &release.files, &stray)
        .await
        .is_err());
    // Right artwork, one wrong rendition (the last one checked).
    let mut wrong = release.files.clone();
    let last = release.manifest.manifest().tracks[1].renditions[1].blake3_root;
    wrong.insert(last, stray.clone());
    assert!(node
        .publish(&release.manifest, &wrong, &release.artwork)
        .await
        .is_err());

    let mut roots = vec![
        Blake3Hash::of(&stray_bytes),
        release.manifest.manifest().artwork.blake3_root,
        release.manifest.hash(),
    ];
    roots.extend(release.files.keys());
    for root in roots {
        let held = node.transport().local(root).await.unwrap();
        assert!(
            held.verified.is_empty(),
            "{root} was stored by a failed publish"
        );
    }
    node.shutdown().await;
}

/// A manifest that an already-known higher version dominates is refused:
/// not stored, nothing fetched for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stale_manifest_is_not_stored_or_fetched() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let v1 = make_release(&tmp.path().join("src1"), RELEASE_AT);
    let v1_hash = v1.manifest.hash();
    let v2 = make_release_with(&tmp.path().join("src2"), ARTIST_SEED, |m| {
        m.version = 2;
        m.supersedes = Some(v1_hash);
        m.title = "Test Release (remaster)".into();
    });
    let old = origin(&tmp.path().join("old"), &clock, &v1).await;
    let new = origin(&tmp.path().join("new"), &clock, &v2).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(v2.manifest.hash(), &[new.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    let stale = b.fetch(v1_hash, &[old.addr()], 128_000, &mut |_| {}).await;
    assert!(stale.is_err(), "a stale manifest was accepted");
    assert_eq!(b.releases().len(), 1);
    assert_eq!(b.copy_state(v1_hash, 128_000), None);

    for node in [old, new, b] {
        node.shutdown().await;
    }
}

/// The manifest says a rendition is 20 000 bytes; the blob with that root
/// is fifteen times larger. The fetch must stop at the stated size, not
/// notice afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn a_blob_larger_than_the_manifest_says_is_not_downloaded() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let lying = make_release_with(&tmp.path().join("src"), ARTIST_SEED, |m| {
        m.tracks[0].renditions[1].size = 20_000;
    });
    let root = lying.manifest.manifest().tracks[0].renditions[1].blake3_root;
    // A peer that serves the lie faithfully.
    let bad = RawPeer::start(blobs_of(&lying), Misbehaviour::None).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    // The raw peer serves blobs only; the artist is known beforehand.
    b.add_artist(genesis(ARTIST_SEED)).await.unwrap();

    let result = b
        .fetch(lying.manifest.hash(), &[bad.addr()], 128_000, &mut |_| {})
        .await;
    assert!(result.is_err());
    let held: u64 = b
        .transport()
        .local(root)
        .await
        .unwrap()
        .verified
        .iter()
        .map(|range| range.end - range.start)
        .sum();
    assert!(
        held <= 20_000 + 16_384,
        "downloaded {held} bytes of a 20 000 byte rendition"
    );

    bad.shutdown().await;
    b.shutdown().await;
}

/// With everything on disk, a fetch still asks a source to confirm the
/// release, and that confirmation is what refreshes the check.
#[tokio::test(flavor = "multi_thread")]
async fn a_source_that_confirms_the_release_refreshes_the_check() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    let c = open(&tmp.path().join("c"), &clock).await;
    let first = b
        .fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert!(first.revocation_checked);

    clock.set(RELEASE_AT + 10 + DEFAULT_REVOCATION_GRACE_SECS + 1);
    assert!(c
        .fetch(hash, &[b.addr()], 128_000, &mut |_| {})
        .await
        .is_err());

    let again = b
        .fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert!(again.revocation_checked);
    assert_eq!(again.sources[0].bytes, 0);
    c.fetch(hash, &[b.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // A check for one release says nothing about another.
    let other = make_release_salted(&tmp.path().join("src2"), ARTIST_SEED, 50, |m| {
        m.release_id = ReleaseId::from_bytes([6; 16]);
    });
    a.publish(&other.manifest, &other.files, &other.artwork)
        .await
        .unwrap();
    b.fetch(other.manifest.hash(), &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    clock.set(RELEASE_AT + 10 + 3 * DEFAULT_REVOCATION_GRACE_SECS);
    b.fetch(other.manifest.hash(), &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    let d = open(&tmp.path().join("d"), &clock).await;
    assert!(d
        .fetch(hash, &[b.addr()], 128_000, &mut |_| {})
        .await
        .is_err());

    for node in [a, b, c, d] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn artwork_larger_than_the_manifest_says_is_not_downloaded() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let lying = make_release_with(&tmp.path().join("src"), ARTIST_SEED, |m| {
        m.artwork.size = 1_000;
    });
    let artwork = lying.manifest.manifest().artwork.blake3_root;
    let bad = RawPeer::start(blobs_of(&lying), Misbehaviour::None).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    // The raw peer serves blobs only; the artist is known beforehand.
    b.add_artist(genesis(ARTIST_SEED)).await.unwrap();

    let result = b
        .fetch(lying.manifest.hash(), &[bad.addr()], 128_000, &mut |_| {})
        .await;
    assert!(
        matches!(
            result,
            Err(supersonic_node::NodeError::SizeMismatch {
                expected: 1_000,
                actual: 30_000,
                ..
            })
        ),
        "{result:?}"
    );
    assert_eq!(held(&b, artwork).await, 0);
    assert_eq!(held(&b, lying.audio_128k_root(0)).await, 0);

    bad.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_source_that_stalls_is_given_up_on() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let honest = origin(&tmp.path().join("a"), &clock, &release).await;
    let quiet = RawPeer::start(blobs_of(&release), Misbehaviour::Stall).await;
    let b = open(&tmp.path().join("b"), &clock).await;

    let started = std::time::Instant::now();
    let report = b
        .fetch(hash, &[quiet.addr(), honest.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(15));
    assert_eq!(report.state, CopyState::Playable);
    assert_eq!(report.hash_failures, 0);
    assert!(matches!(
        report.sources[0].outcome,
        supersonic_node::SourceOutcome::Failed(_)
    ));
    assert_eq!(report.sources[0].bytes, 0);

    quiet.shutdown().await;
    honest.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_manifests_claiming_one_version_are_kept_and_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let one = make_release(&tmp.path().join("src1"), RELEASE_AT);
    let other = make_release_with(&tmp.path().join("src2"), ARTIST_SEED, |m| {
        m.title = "Test Release (other pressing)".into();
    });
    let a1 = origin(&tmp.path().join("a1"), &clock, &one).await;
    let a2 = origin(&tmp.path().join("a2"), &clock, &other).await;
    let b = open(&tmp.path().join("b"), &clock).await;

    // Core ranks the smaller hash higher, and with equal release dates the
    // loser can never be on air: it is stale. Whichever arrives first, the
    // node ends up holding the winner alone, and has noted the conflict.
    let first = b
        .fetch(one.manifest.hash(), &[a1.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert!(first.anomalies.is_empty());
    assert!(b.anomalies().is_empty());
    let second = b
        .fetch(other.manifest.hash(), &[a2.addr()], 128_000, &mut |_| {})
        .await;
    let winner = one.manifest.hash().min(other.manifest.hash());
    match &second {
        Ok(report) => assert_eq!(report.anomalies.len(), 1),
        Err(error) => assert!(matches!(error, supersonic_node::NodeError::Stale)),
    }
    assert_eq!(second.is_ok(), winner == other.manifest.hash());
    assert_eq!(b.anomalies().len(), 1);
    let held: Vec<_> = b.releases().iter().map(|r| r.manifest_hash).collect();
    assert_eq!(held, vec![winner]);

    for node in [a1, a2, b] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_files_are_quarantined_and_the_node_still_starts() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let dir = tmp.path().join("a");
    let a = origin(&dir, &clock, &release).await;
    assert!(a.quarantined().is_empty());
    a.shutdown().await;
    drop(a);

    // A truncated manifest, garbage where a manifest and a revocation
    // should be, a damaged artist key and a damaged node identity.
    let good = dir.join(format!("manifests/{hash}.manifest"));
    let bytes = std::fs::read(&good).unwrap();
    std::fs::write(
        dir.join("manifests/truncated.manifest"),
        &bytes[..bytes.len() / 2],
    )
    .unwrap();
    std::fs::write(dir.join("manifests/garbage.manifest"), b"\xff\xff\xff").unwrap();
    std::fs::create_dir_all(dir.join("revocations")).unwrap();
    std::fs::write(dir.join("revocations/garbage.revocation"), b"nope").unwrap();
    std::fs::write(dir.join("artist-keys/garbage.key"), b"nope").unwrap();
    std::fs::write(dir.join("node.key"), b"nope").unwrap();

    let a = open(&dir, &clock).await;
    assert_eq!(a.quarantined().len(), 5, "{:?}", a.quarantined());
    assert!(a.quarantined().iter().all(|path| path.exists()));
    assert_eq!(std::fs::read_dir(dir.join("manifests")).unwrap().count(), 1);
    // The release, its copies and the artist key are all still there.
    assert_eq!(a.copy_state(hash, 128_000), Some(CopyState::Playable));
    assert_eq!(a.artist_keys().unwrap().len(), 1);
    let b = open(&tmp.path().join("b"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    a.shutdown().await;
    b.shutdown().await;
}

/// The same audio under two different artist keys is the clearest sign of a
/// stolen upload. A listener's node refuses nothing because of it (or anyone
/// could block a released track by signing a copy of it), but it notes the
/// fact, once per blob, for reporting.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_audio_under_two_artist_keys_is_noted_and_still_served() {
    use supersonic_core::release::Anomaly;

    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let original = make_release(&tmp.path().join("src"), RELEASE_AT);
    let copycat = make_release_with(&tmp.path().join("copy"), ATTACKER_SEED, |m| {
        m.release_at = Timestamp(RELEASE_AT);
        m.title = "Definitely My Own Work".into();
    });
    // Same artist, same audio (a single also on an album): not an anomaly.
    let album = make_release_with(&tmp.path().join("album"), ARTIST_SEED, |m| {
        m.release_id = ReleaseId::from_bytes([6; 16]);
    });
    let a = origin(&tmp.path().join("a"), &clock, &original).await;
    a.publish(&album.manifest, &album.files, &album.artwork)
        .await
        .unwrap();
    let thief = open(&tmp.path().join("t"), &clock).await;
    add_artist(&thief, ATTACKER_SEED).await;
    thief
        .publish(&copycat.manifest, &copycat.files, &copycat.artwork)
        .await
        .unwrap();
    assert!(a.anomalies().is_empty());

    let b = open(&tmp.path().join("b"), &clock).await;
    for release in [&original, &album] {
        let report = b
            .fetch(release.manifest.hash(), &[a.addr()], 128_000, &mut |_| {})
            .await
            .unwrap();
        assert!(report.anomalies.is_empty());
    }
    let report = b
        .fetch(
            copycat.manifest.hash(),
            &[thief.addr()],
            128_000,
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);

    // One anomaly per shared audio blob, naming both keys in the order
    // their releases became known.
    let artists = [artist_id(ARTIST_SEED), artist_id(ATTACKER_SEED)];
    let mut shared: Vec<Blake3Hash> = original.files.keys().copied().collect();
    shared.sort();
    let mut noted: Vec<Blake3Hash> = report
        .anomalies
        .iter()
        .map(|anomaly| match anomaly {
            Anomaly::DuplicateAudio {
                blake3_root,
                artists: both,
            } => {
                assert_eq!(*both, artists);
                *blake3_root
            }
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    noted.sort();
    assert_eq!(noted, shared);
    assert_eq!(b.anomalies(), report.anomalies);

    // Both releases stay playable and are served from this node.
    let c = open(&tmp.path().join("c"), &clock).await;
    for release in [&original, &copycat] {
        let report = c
            .fetch(release.manifest.hash(), &[b.addr()], 128_000, &mut |_| {})
            .await
            .unwrap();
        assert_eq!(report.state, CopyState::Playable);
    }
    // Seeing the same thing again is not a new anomaly.
    assert_eq!(c.anomalies().len(), shared.len());

    for node in [a, thief, b, c] {
        node.shutdown().await;
    }
}

/// "None known" is only as fresh as the origin's word behind it. A peer
/// passes on the time its answer is good as of, so peers asking each other
/// cannot keep a release fresh, and a peer whose answer has gone stale
/// cannot say anything.
#[tokio::test(flavor = "multi_thread")]
async fn peers_cannot_renew_each_others_revocation_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let start = RELEASE_AT + 10;
    let clock = TestClock::at(start);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    let c = open(&tmp.path().join("c"), &clock).await;
    let d = open(&tmp.path().join("d"), &clock).await;
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // An hour before b's answer runs out, c gets it from b, and b asks c
    // back. Both have "checked" just now, but only with each other.
    clock.set(start + DEFAULT_REVOCATION_GRACE_SECS - 3600);
    let report = c
        .fetch(hash, &[b.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert!(report.revocation_checked);
    assert_eq!(report.state, CopyState::Playable);
    b.fetch(hash, &[c.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // Two hours on, the origin's word is over a grace period old. Neither
    // serves, and neither can say: they may still play what they hold.
    clock.set(start + DEFAULT_REVOCATION_GRACE_SECS + 3600);
    for stale in [&b, &c] {
        assert!(d
            .fetch(hash, &[stale.addr()], 128_000, &mut |_| {})
            .await
            .is_err());
    }
    let report = c
        .fetch(hash, &[b.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert!(!report.revocation_checked);
    assert_eq!(report.state, CopyState::Playable);

    // Asking each other on a schedule does not help either.
    let report = c.refresh_revocation_checks(&[b.addr()]).await.unwrap();
    assert_eq!((report.refreshed, report.unanswered), (0, 1));

    // The origin can always say. Once c's scheduled refresh has asked it,
    // without fetching anything, c serves again and passes the answer on.
    let report = c
        .refresh_revocation_checks(&[b.addr(), a.addr()])
        .await
        .unwrap();
    assert_eq!((report.refreshed, report.unanswered), (1, 0));
    let report = d
        .fetch(hash, &[c.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert!(report.revocation_checked);
    assert_eq!(report.state, CopyState::Playable);
    d.shutdown().await;

    for node in [a, b, c] {
        node.shutdown().await;
    }
}
