//! Real nodes on loopback: an artist's origin keeps the list of who holds
//! the artist's tracks, listeners announce and look up, the start comes
//! from the origin while the lookup runs, and when the origin is away a
//! mirror or what a listener remembers takes its place (ADR 0020).

mod common;

use common::*;
use supersonic_core::chunk::CHUNK_SIZE;
use supersonic_core::copy::DEFAULT_REVOCATION_GRACE_SECS;
use supersonic_core::holders::{self, Request};
use supersonic_core::keys::SecretKey;
use supersonic_core::playback::PREFETCH_BYTES;
use supersonic_core::types::Blake3Hash;
use supersonic_net::BlobTransport;
use supersonic_node::{Lookup, Node, NodeError, Part, SourceOutcome, Told};

const SIZE: u64 = 300_777;
const NOW: u64 = RELEASE_AT + 10;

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
async fn listeners_find_each_other_through_the_origin() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let release = long_release(&tmp.path().join("src"));
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    let c = open(&tmp.path().join("c"), &clock).await;
    let d = open(&tmp.path().join("d"), &clock).await;
    let hash = release.manifest.hash();
    let origins = [a.addr()];
    let window = SIZE * 35 / 120 + CHUNK_SIZE;

    // The first listener: the origin knows of no holder, supplies it all,
    // and is told that B now holds some of the track.
    let report = b
        .play(hash, &origins, 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.lookup, Lookup::Answered(0));
    assert_eq!(b.tell_trackers().await.announced, 1);
    assert_eq!(report.sources.len(), 1);
    a.check_announcers().await;
    assert_eq!(a.holders_listed(), 1);

    // The second listener is sent to the first. The origin supplies the
    // start while the lookup runs; the rest of the window comes from B.
    let report = c
        .play(hash, &origins, 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.lookup, Lookup::Answered(1));
    assert_eq!(report.sources.len(), 2);
    let (from_b, from_a) = (&report.sources[0], &report.sources[1]);
    assert_eq!(from_b.peer.id(), b.addr().id());
    assert_eq!(from_b.outcome, SourceOutcome::Ok);
    // (And the artwork, which is asked for once the audio is under way.)
    assert_eq!(
        from_b.bytes,
        window.div_ceil(CHUNK_SIZE) * CHUNK_SIZE - PREFETCH_BYTES
            + release.artwork_bytes.len() as u64
    );
    assert_eq!(from_a.peer.id(), a.addr().id());
    assert!(report.time_to_first_audio.is_some());
    assert_eq!(report.hash_failures, 0);
    let start = c.read_track(hash, 128_000, 0, 0..window).await.unwrap();
    assert_eq!(start, release.audio_128k[0][..window as usize]);
    assert_eq!(c.tell_trackers().await.announced, 1);
    a.check_announcers().await;
    assert_eq!(a.holders_listed(), 2);

    // What is here already asks nobody and announces nothing new.
    let again = c
        .play(hash, &origins, 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(again.lookup, Lookup::NotAsked);
    assert_eq!(c.tell_trackers().await, Told::default());

    // B listens on and has the whole track. Then the origin goes away.
    b.play(
        hash,
        &origins,
        128_000,
        0,
        playing(30_000, 30_000),
        &mut |_| {},
    )
    .await
    .unwrap();
    a.shutdown().await;

    // C seeks ahead. No origin answers, but C remembers B from its last
    // lookup, and B has it.
    let report = c
        .play(hash, &origins, 128_000, 0, playing(60_000, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.lookup, Lookup::Remembered(1));
    assert_eq!(report.sources[0].peer.id(), b.addr().id());
    assert_eq!(report.sources[0].outcome, SourceOutcome::Ok);
    assert!(matches!(
        report.sources[1].outcome,
        SourceOutcome::Failed(_)
    ));
    assert_eq!(c.tell_trackers().await.announced, 0);
    let wanted = report.wanted.clone();
    let there = c
        .read_track(hash, 128_000, 0, wanted.clone())
        .await
        .unwrap();
    assert_eq!(
        there,
        release.audio_128k[0][wanted.start as usize..wanted.end as usize]
    );

    // A listener who has never heard of the release has nowhere to start
    // while the origin is away: it remembers nobody.
    let stuck = d
        .play(hash, &origins, 128_000, 0, playing(0, 0), &mut |_| {})
        .await;
    assert!(
        matches!(stuck, Err(NodeError::NoSource { .. })),
        "{stuck:?}"
    );
    for node in [b, c, d] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mirror_in_the_profile_stands_in_for_the_origin() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let release = long_release(&tmp.path().join("src"));
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let m = open(&tmp.path().join("m"), &clock).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    let c = open(&tmp.path().join("c"), &clock).await;
    let hash = release.manifest.hash();
    let artist = artist_id(ARTIST_SEED);

    // The mirror holds the release. Until the artist's profile names it,
    // it keeps no list: it is a listener like any other.
    m.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    let lookup = Request::Lookup {
        root: release.audio_128k_root(0),
        max: 3,
    }
    .encode()
    .unwrap();
    let unanswered = b.transport().holders(&m.addr(), lookup.clone()).await;
    assert!(unanswered.is_err(), "{unanswered:?}");

    // The artist lists both in the profile; the mirror hears of it at its
    // next refresh.
    let mut record = a.artist(&artist).unwrap();
    advance(
        &mut record,
        &SecretKey::from_seed(ARTIST_SEED),
        NOW,
        |profile| {
            profile.origins = vec![a.addr().to_string(), m.addr().to_string()];
        },
    );
    a.adopt_artist(&record).await.unwrap();
    m.refresh_revocation_checks(&[a.addr()]).await.unwrap();
    assert_eq!(m.origins_of(&artist).len(), 2);
    let answered = b.transport().holders(&m.addr(), lookup).await.unwrap();
    assert_eq!(holders::decode_holders(&answered), Ok(vec![]));

    // B is given only the origin, learns the profile from it, and
    // announces to both.
    b.play(hash, &[a.addr()], 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(b.tell_trackers().await.announced, 2);
    a.check_announcers().await;
    m.check_announcers().await;
    assert_eq!((a.holders_listed(), m.holders_listed()), (1, 1));

    // The origin goes away. C is given only the origin's address by
    // whoever sent it the link, which is no use; given the mirror's, it
    // gets everything a start needs from the mirror, and is sent to B.
    a.shutdown().await;
    let report = c
        .play(hash, &[m.addr()], 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.lookup, Lookup::Answered(1));
    assert_eq!(report.sources[0].peer.id(), b.addr().id());
    assert_eq!(report.sources[0].outcome, SourceOutcome::Ok);
    // C announced to the mirror; the origin in the profile did not answer.
    assert_eq!(c.tell_trackers().await.announced, 1);
    m.check_announcers().await;
    assert_eq!(m.holders_listed(), 2);
    for node in [m, b, c] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_origin_lists_only_what_it_answers_for_and_only_who_asked() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT - 100);
    let release = long_release(&tmp.path().join("src"));
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    let c = open(&tmp.path().join("c"), &clock).await;
    let root = release.audio_128k_root(0);
    let ask = |from: &'static str, request: Request| {
        let (node, to) = (if from == "b" { &b } else { &c }, a.addr());
        async move {
            node.transport()
                .holders(&to, request.encode().unwrap())
                .await
        }
    };
    let announce = |address: String, roots: Vec<Blake3Hash>| Request::Announce { address, roots };
    let lookup = Request::Lookup { root, max: 8 };
    let count = |answer: Result<Vec<u8>, _>| holders::decode_count(&answer.unwrap()).unwrap();
    let found = |answer: Result<Vec<u8>, _>| holders::decode_holders(&answer.unwrap()).unwrap();

    // Before the release date no audio is served, so nobody can hold it:
    // nothing is listed and no lookup is answered.
    let early = ask("b", announce(b.addr().to_string(), vec![root])).await;
    assert_eq!(count(early), 0);
    assert!(ask("b", lookup.clone()).await.is_err());
    clock.set(NOW);

    // Saying so is not holding. C announces a track it has none of: the
    // origin takes the announcement, asks C for a piece of the track, and
    // lists nothing.
    let empty = ask("c", announce(c.addr().to_string(), vec![root])).await;
    assert_eq!(count(empty), 1);
    assert_eq!((a.holders_listed(), a.announcers_waiting()), (0, 1));
    assert_eq!(a.check_announcers().await, 1);
    assert_eq!((a.holders_listed(), a.announcers_waiting()), (0, 0));
    assert_eq!(found(ask("b", lookup.clone()).await), Vec::<String>::new());
    // Having failed, C is left alone for a while: announcing again at
    // once is not even taken.
    let again = ask("c", announce(c.addr().to_string(), vec![root])).await;
    assert_eq!(count(again), 0);

    // B does hold the release.
    b.fetch(release.manifest.hash(), &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();

    // A blob that is nothing to this origin is not listed, among others
    // that are.
    let mut roots = vec![
        root,
        Blake3Hash::of(b"somebody else's"),
        release.audio_128k_root(1),
    ];
    roots.sort_by_key(|root| *root.as_bytes());
    assert_eq!(
        count(ask("b", announce(b.addr().to_string(), roots)).await),
        2
    );
    a.check_announcers().await;
    assert_eq!(a.holders_listed(), 2);
    let unknown = Request::Lookup {
        root: Blake3Hash::of(b"somebody else's"),
        max: 8,
    };
    assert!(ask("c", unknown).await.is_err());
    // The artwork and the manifest are not audio: no list for them.
    let artwork = release.manifest.manifest().artwork.blake3_root;
    let other = ask("b", announce(b.addr().to_string(), vec![artwork])).await;
    assert_eq!(count(other), 0);

    // Nobody announces anybody else: C naming B's address gets no answer
    // and changes nothing. Nor does an address that is not one.
    assert!(ask("c", announce(b.addr().to_string(), vec![root]))
        .await
        .is_err());
    assert!(ask("c", announce("not an address".into(), vec![root]))
        .await
        .is_err());
    a.check_announcers().await;
    assert_eq!(a.holders_listed(), 2);

    // C is told about B. B, asking, is not told about itself.
    let told = found(ask("c", lookup.clone()).await);
    assert_eq!(told.len(), 1);
    assert!(names(&told, &b), "{told:?}");
    assert_eq!(found(ask("b", lookup.clone()).await), Vec::<String>::new());

    // Garbage gets no answer.
    assert!(c
        .transport()
        .holders(&a.addr(), vec![0xff; 40])
        .await
        .is_err());

    // Withdrawing removes B for that blob only. C cannot withdraw B.
    let gone = Request::Withdraw { roots: vec![root] };
    assert_eq!(count(ask("c", gone.clone()).await), 0);
    a.check_announcers().await;
    assert_eq!(a.holders_listed(), 2);
    assert_eq!(count(ask("b", gone).await), 0);
    a.check_announcers().await;
    assert_eq!(a.holders_listed(), 1);
    assert_eq!(found(ask("c", lookup.clone()).await), Vec::<String>::new());

    // An announcement lasts a day unless renewed.
    assert_eq!(
        count(ask("b", announce(b.addr().to_string(), vec![root])).await),
        1
    );
    a.check_announcers().await;
    clock.set(NOW + DEFAULT_REVOCATION_GRACE_SECS - 10);
    assert_eq!(found(ask("c", lookup.clone()).await).len(), 1);
    clock.set(NOW + DEFAULT_REVOCATION_GRACE_SECS + 10);
    assert_eq!(found(ask("c", lookup.clone()).await), Vec::<String>::new());
    a.check_announcers().await;
    assert_eq!(a.holders_listed(), 0);

    // A revoked release has no holders to name.
    assert_eq!(
        count(ask("b", announce(b.addr().to_string(), vec![root])).await),
        1
    );
    a.revoke(release.manifest.key()).await.unwrap();
    assert!(ask("c", lookup).await.is_err());
    assert_eq!(
        count(ask("b", announce(b.addr().to_string(), vec![root])).await),
        0
    );

    for node in [a, b, c] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_holder_that_gives_nothing_is_reported_checked_and_dropped() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let release = long_release(&tmp.path().join("src"));
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    let c = open(&tmp.path().join("c"), &clock).await;
    let d = open(&tmp.path().join("d"), &clock).await;
    let hash = release.manifest.hash();
    let origins = [a.addr()];

    let report = b
        .play(hash, &origins, 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.reported, 0);
    assert_eq!(b.tell_trackers().await.announced, 1);
    a.check_announcers().await;
    assert_eq!(a.holders_listed(), 1);

    // B goes away without a word. The origin still names it.
    let gone = b.addr().id();
    b.shutdown().await;
    let report = c
        .play(hash, &origins, 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.lookup, Lookup::Answered(1));
    assert_eq!(report.sources[0].peer.id(), gone);
    assert!(matches!(
        report.sources[0].outcome,
        SourceOutcome::Failed(_)
    ));
    // C got the track from the origin all the same, and said who failed.
    assert_eq!(report.reported, 1);
    let told = c.tell_trackers().await;
    assert_eq!((told.announced, told.reported), (1, 1));

    // The origin does not take C's word: it asks B, gets nothing, and
    // drops it. C, which does hold the track, is listed.
    assert_eq!(a.holders_listed(), 1);
    assert_eq!(a.check_announcers().await, 2);
    assert_eq!(a.holders_listed(), 1);
    let report = d
        .play(hash, &origins, 128_000, 0, playing(0, 0), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.lookup, Lookup::Answered(1));
    assert_eq!(report.sources[0].peer.id(), c.addr().id());
    assert_eq!(
        (report.sources[0].outcome.clone(), report.reported),
        (SourceOutcome::Ok, 0)
    );

    // A report about a holder that does serve drops nobody.
    let root = release.audio_128k_root(0);
    let slander = Request::Report {
        root,
        holder: c.addr().id(),
    };
    d.transport()
        .holders(&a.addr(), slander.encode().unwrap())
        .await
        .unwrap();
    a.check_announcers().await;
    let lookup = Request::Lookup { root, max: 8 };
    let answer = ask_holders(&d, &a, lookup).await;
    assert!(names(&answer, &c), "{answer:?}");

    for node in [a, c, d] {
        node.shutdown().await;
    }
}

async fn ask_holders(from: &Node, to: &Node, request: Request) -> Vec<String> {
    let answer = from
        .transport()
        .holders(&to.addr(), request.encode().unwrap())
        .await
        .unwrap();
    holders::decode_holders(&answer).unwrap()
}

/// An announcer cannot have listeners sent to somebody else's address:
/// what an origin lists is where it saw the announcer, whatever the
/// announcement says.
#[tokio::test(flavor = "multi_thread")]
async fn an_origin_lists_where_it_saw_a_holder_not_where_the_holder_said() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let release = long_release(&tmp.path().join("src"));
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let b = open(&tmp.path().join("b"), &clock).await;
    let c = open(&tmp.path().join("c"), &clock).await;
    let hash = release.manifest.hash();
    let root = release.audio_128k_root(0);
    b.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    // B does hold the track. It announces with its own key, as it must,
    // and with a third party's address and relay beside its own.
    let victim: std::net::SocketAddr = "203.0.113.7:443".parse().unwrap();
    let mut direct = b.addr().direct().to_vec();
    direct.insert(0, victim);
    let claimed = supersonic_net::PeerAddr::new(
        b.addr().id(),
        direct,
        vec!["https://victim.example/".into()],
    );
    let announce = Request::Announce {
        address: claimed.to_string(),
        roots: vec![root],
    };
    let taken = b
        .transport()
        .holders(&a.addr(), announce.encode().unwrap())
        .await
        .unwrap();
    assert_eq!(holders::decode_count(&taken), Ok(1));
    a.check_announcers().await;
    assert_eq!(a.holders_listed(), 1);
    let answer = ask_holders(&c, &a, Request::Lookup { root, max: 8 }).await;
    assert_eq!(answer.len(), 1);
    assert!(names(&answer, &b), "{answer:?}");
    let listed: supersonic_net::PeerAddr = answer[0].parse().unwrap();
    assert!(!listed.direct().contains(&victim));
    assert!(listed.relays().is_empty());
    for node in [a, b, c] {
        node.shutdown().await;
    }
}

/// The origin is away and a mirror is there. A listener that has
/// nothing yet plays from the mirror after a moment's wait for the
/// origin, not after a connection timeout for each thing it would have
/// asked the origin; and telling the origins afterwards is nothing it
/// waits for.
#[tokio::test(flavor = "multi_thread")]
async fn an_origin_that_is_away_costs_a_moment_not_a_timeout() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(NOW);
    let release = long_release(&tmp.path().join("src"));
    let a = origin(&tmp.path().join("a"), &clock, &release).await;
    let m = open(&tmp.path().join("m"), &clock).await;
    // The listener waits ten seconds for a connection, as a real one does.
    let b = open_patient(&tmp.path().join("b"), &clock).await;
    let hash = release.manifest.hash();
    let artist = artist_id(ARTIST_SEED);
    m.fetch(hash, &[a.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    let mut record = a.artist(&artist).unwrap();
    advance(
        &mut record,
        &SecretKey::from_seed(ARTIST_SEED),
        NOW,
        |profile| {
            profile.origins = vec![a.addr().to_string(), m.addr().to_string()];
        },
    );
    a.adopt_artist(&record).await.unwrap();
    m.refresh_revocation_checks(&[a.addr()]).await.unwrap();
    let gone = a.addr();
    a.shutdown().await;

    let started = std::time::Instant::now();
    let report = b
        .play(
            hash,
            &[gone.clone(), m.addr()],
            128_000,
            0,
            playing(0, 0),
            &mut |_| {},
        )
        .await
        .unwrap();
    let took = started.elapsed();
    // Before: the manifest, the profile, the revocation check, the
    // lookup, the audio and the announcement each waited ten seconds
    // for the origin.
    assert!(took < std::time::Duration::from_secs(4), "{took:?}");
    assert_eq!(report.lookup, Lookup::Answered(0));
    assert_eq!(report.sources[1].peer.id(), m.addr().id());
    assert_eq!(report.sources[1].outcome, SourceOutcome::Ok);
    assert_eq!(report.sources[0].bytes, 0);
    let window = report.wanted.clone();
    let audio = b
        .read_track(hash, 128_000, 0, window.clone())
        .await
        .unwrap();
    assert_eq!(
        audio,
        release.audio_128k[0][window.start as usize..window.end as usize]
    );
    // The next part of the track does not wait for the origin again.
    let started = std::time::Instant::now();
    b.play(
        hash,
        &[gone, m.addr()],
        128_000,
        0,
        playing(0, 31_000),
        &mut |_| {},
    )
    .await
    .unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(4));
    // Telling the origins is what waits for the one that is away; the
    // mirror takes the announcement.
    assert_eq!(b.tell_trackers().await.announced, 1);
    m.check_announcers().await;
    assert_eq!(m.holders_listed(), 1);
    for node in [m, b] {
        node.shutdown().await;
    }
}

/// Whether a lookup's answer names `node`, at an address that is one of
/// its own: the origin lists where it saw a holder, not all the holder
/// says about itself.
fn names(answer: &[String], node: &Node) -> bool {
    let own = node.addr();
    answer.iter().any(|address| {
        let listed: supersonic_net::PeerAddr = address.parse().unwrap();
        listed.id() == own.id()
            && !listed.direct().is_empty()
            && listed
                .direct()
                .iter()
                .all(|addr| own.direct().contains(addr))
    })
}
