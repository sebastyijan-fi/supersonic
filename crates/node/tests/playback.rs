//! Real nodes on loopback: fetching a track as it is played (a window,
//! then the rest), reading what has arrived, the start of the next track,
//! and a listener who holds only part of a track passing that part on
//! (ADR 0020).

mod common;

use common::*;
use supersonic_core::chunk::CHUNK_SIZE;
use supersonic_core::copy::CopyState;
use supersonic_core::playback::PREFETCH_BYTES;
use supersonic_node::{NodeError, Part, SourceOutcome};

/// Each track: 300 777 bytes at 128k.
const SIZE: u64 = 300_777;

/// The test release with tracks said to be two minutes long, so that a
/// fetch window is less than the track.
fn long_release(dir: &std::path::Path) -> Release {
    make_release_with(dir, ARTIST_SEED, |manifest| {
        for track in &mut manifest.tracks {
            track.duration_ms = 120_000;
        }
    })
}

fn playing(playhead_ms: u64, listened_ms: u64) -> Part {
    Part::Playing {
        playhead_ms,
        listened_ms,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_track_is_fetched_as_it_plays_and_read_as_it_arrives() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT - 10);
    let release = long_release(&tmp.path().join("src"));
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    let hash = release.manifest.hash();
    let (first, second) = (release.audio_128k_root(0), release.audio_128k_root(1));
    let audio = &release.audio_128k;
    let from_a = [a.addr()];

    // Before the release date there is nothing to play, and no audio moves.
    let early = b
        .fetch_for_playback(hash, &from_a, 128_000, 0, playing(0, 0), &mut |_| {})
        .await;
    assert!(matches!(early, Err(NodeError::NotPlayable(_))), "{early:?}");
    assert_eq!(held(&b, first).await, 0);
    clock.set(RELEASE_AT + 10);

    // Pressing play: 35 of 120 seconds, and a chunk to spare.
    let report = b
        .fetch_for_playback(hash, &from_a, 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    let window = SIZE * 35 / 120 + CHUNK_SIZE;
    assert_eq!(report.wanted, 0..window);
    assert_eq!(report.state, CopyState::Unverified);
    assert!(report.time_to_first_audio.is_some());
    assert_eq!(report.sources[0].outcome, SourceOutcome::Ok);
    let here = held(&b, first).await;
    // The window in whole chunks, and the track's last chunk, which
    // proves its size.
    let last_chunk = SIZE - SIZE / CHUNK_SIZE * CHUNK_SIZE;
    assert_eq!(here, window.div_ceil(CHUNK_SIZE) * CHUNK_SIZE + last_chunk);
    assert_eq!(held(&b, second).await, 0);

    // What is here plays; what is not does not, and the release cannot be
    // exported as files yet.
    let start = b.read_track(hash, 128_000, 0, 0..window).await.unwrap();
    assert_eq!(start, audio[0][..window as usize]);
    let middle = b.read_track(hash, 128_000, 0, 5_000..5_100).await.unwrap();
    assert_eq!(middle, audio[0][5_000..5_100]);
    for missing in [200_000..200_010, window..200_000, 0..SIZE] {
        let refused = b.read_track(hash, 128_000, 0, missing).await;
        assert!(matches!(refused, Err(NodeError::NotHeld)), "{refused:?}");
    }
    let nothing = b.read_track(hash, 128_000, 0, 10..10).await;
    assert!(matches!(nothing, Err(NodeError::NotHeld)));
    let wrong = b.read_track(hash, 128_000, 7, 0..10).await;
    assert!(matches!(wrong, Err(NodeError::NoSuchTrack(7))));
    let wrong = b.read_track(hash, 64_000, 0, 0..10).await;
    assert!(matches!(wrong, Err(NodeError::NotHeld)), "{wrong:?}");
    let files = b.export(hash, 128_000, &tmp.path().join("out")).await;
    assert!(matches!(files, Err(NodeError::NotPlayable(_))));

    // Asking again for what is here asks nobody: no source is needed.
    let again = b
        .fetch_for_playback(hash, &[], 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(again.time_to_first_audio, None);

    // Ten seconds in, the window has moved on, and only audio is asked
    // for: the manifest, the artist and the revocation are settled.
    let report = b
        .fetch_for_playback(
            hash,
            &from_a,
            128_000,
            0,
            playing(10_000, 10_000),
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(report.wanted.end, SIZE * 45 / 120 + CHUNK_SIZE);
    let more = held(&b, first).await;
    assert!(more > here && more < SIZE);
    assert_eq!(report.sources[0].bytes, more - here);

    // The listener has stayed for thirty seconds: the rest, at once.
    let report = b
        .fetch_for_playback(
            hash,
            &from_a,
            128_000,
            0,
            playing(30_000, 30_000),
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(report.wanted.end, SIZE);
    assert_eq!(held(&b, first).await, SIZE);
    assert_eq!(report.state, CopyState::Unverified);
    let whole = b.read_track(hash, 128_000, 0, 0..u64::MAX).await.unwrap();
    assert_eq!(whole, audio[0]);

    // The next track in the queue: its start.
    let report = b
        .fetch_for_playback(hash, &from_a, 128_000, 1, Part::Next, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.wanted, 0..PREFETCH_BYTES);
    assert_eq!(held(&b, second).await, PREFETCH_BYTES + last_chunk);
    let start = b
        .read_track(hash, 128_000, 1, 0..PREFETCH_BYTES)
        .await
        .unwrap();
    assert_eq!(start, audio[1][..PREFETCH_BYTES as usize]);

    // A partial copy survives a restart, with what may be played of it.
    b.shutdown().await;
    let b = open(&tmp.path().join("b"), &clock).await;
    assert_eq!(b.copy_state(hash, 128_000), Some(CopyState::Unverified));
    let whole = b.read_track(hash, 128_000, 0, 0..SIZE).await.unwrap();
    assert_eq!(whole, audio[0]);

    // Playing the second track to the end completes the copy.
    let report = b
        .fetch_for_playback(hash, &from_a, 128_000, 1, playing(0, 30_000), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    let files = b
        .export(hash, 128_000, &tmp.path().join("out"))
        .await
        .unwrap();
    assert_exported(&release, &files);

    // A revoked release is not read, however much of it is here.
    a.revoke(release.manifest.key()).await.unwrap();
    let refreshed = b.refresh_revocation_checks(&from_a).await.unwrap();
    assert_eq!(refreshed.revoked, 1);
    let refused = b.read_track(hash, 128_000, 0, 0..10).await;
    assert!(refused.is_err(), "{refused:?}");
    let refused = b
        .fetch_for_playback(hash, &from_a, 128_000, 0, playing(0, 0), &mut |_| {})
        .await;
    assert!(matches!(refused, Err(NodeError::Revoked)), "{refused:?}");
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listener_who_holds_the_start_of_a_track_passes_it_on() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = long_release(&tmp.path().join("src"));
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    let c = open(&tmp.path().join("c"), &clock).await;
    let hash = release.manifest.hash();
    let first = release.audio_128k_root(0);
    let window = SIZE * 35 / 120 + CHUNK_SIZE;

    // B has just pressed play and holds the first window, no more.
    b.fetch_for_playback(hash, &[a.addr()], 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert!(held(&b, first).await < SIZE / 2);

    // C presses play and knows only B. Everything it needs to start, B
    // has: the manifest, the artist, word of no revocation, the window.
    let report = c
        .fetch_for_playback(hash, &[b.addr()], 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.sources[0].outcome, SourceOutcome::Ok);
    assert_eq!(report.hash_failures, 0);
    let start = c.read_track(hash, 128_000, 0, 0..window).await.unwrap();
    assert_eq!(start, release.audio_128k[0][..window as usize]);

    // What B does not hold it cannot give. That is a source without the
    // part, not a source that cheated.
    let further = playing(60_000, 0);
    let stuck = c
        .fetch_for_playback(hash, &[b.addr()], 128_000, 0, further, &mut |_| {})
        .await;
    assert!(
        matches!(stuck, Err(NodeError::NoSource { .. })),
        "{stuck:?}"
    );
    let refused = c.read_track(hash, 128_000, 0, 160_000..160_010).await;
    assert!(matches!(refused, Err(NodeError::NotHeld)));

    // With the origin behind B in the list, the origin supplies it.
    let report = c
        .fetch_for_playback(
            hash,
            &[b.addr(), a.addr()],
            128_000,
            0,
            further,
            &mut |_| {},
        )
        .await
        .unwrap();
    assert!(matches!(
        report.sources[0].outcome,
        SourceOutcome::Failed(_)
    ));
    assert_eq!(report.sources[1].outcome, SourceOutcome::Ok);
    assert_eq!(report.hash_failures, 0);
    let there = c
        .read_track(hash, 128_000, 0, report.wanted.clone())
        .await
        .unwrap();
    let wanted = report.wanted.start as usize..report.wanted.end as usize;
    assert_eq!(there, release.audio_128k[0][wanted]);

    // And B, later, gets from C what C got from the origin.
    let report = b
        .fetch_for_playback(hash, &[c.addr()], 128_000, 0, further, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.sources[0].outcome, SourceOutcome::Ok);
    for node in [a, b, c] {
        node.shutdown().await;
    }
}
