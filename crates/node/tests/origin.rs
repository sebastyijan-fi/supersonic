//! Real nodes on loopback: an artist's device pairs with an origin that
//! holds none of the artist's keys, pushes a release to it ahead of the
//! release date, and the origin serves it from the date on with the
//! artist's device switched off (ADR 0022, proposed).
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.

mod common;

use common::*;
use supersonic_core::copy::CopyState;
use supersonic_core::keys::SecretKey;
use supersonic_core::pairing::{self, Answer, PushState, Refusal, Request};
use supersonic_core::types::{Blake3Hash, Signature, Timestamp};
use supersonic_net::BlobTransport;
use supersonic_node::{Lookup, Node, NodeError, Part};

const START: Part = Part::Playing {
    playhead_ms: 0,
    listened_ms: 0,
};

async fn ask(from: &Node, origin: &Node, request: Request) -> Answer {
    let answer = from
        .transport()
        .origin_request(&origin.addr(), request.encode().unwrap())
        .await
        .unwrap();
    Answer::decode(&answer).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_artist_pairs_and_pushes_a_release_ahead_of_its_date() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT - 1000);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let artist = artist_id(ARTIST_SEED);
    // The artist's own machine: it holds the signing key and the release.
    let device = origin(&tmp.path().join("device"), &clock, &release).await;
    // The server: a plain node. It holds no artist key, now or ever.
    let server = open(&tmp.path().join("server"), &clock).await;
    let listener = open(&tmp.path().join("listener"), &clock).await;
    let root = release.audio_128k_root(0);
    let size = release.audio_128k[0].len() as u64;

    // Before pairing the device has nowhere to push.
    let nowhere = device.push(hash).await;
    assert!(
        matches!(nowhere, Err(NodeError::NoOrigin(_))),
        "{nowhere:?}"
    );

    // The server shows a code; the artist types it in.
    let code = server.offer_pairing();
    assert_eq!(code.len(), 14, "{code}");
    device.pair(&server.addr(), &code, artist).await.unwrap();
    assert_eq!(device.paired_origins(&artist), vec![server.addr()]);
    assert_eq!(server.paired_artists(), vec![artist]);
    // The pairing is on the server's disk before the device hears that it
    // was made, whatever the server gets round to afterwards.
    let stored = std::fs::read_dir(tmp.path().join("server").join("paired-devices"))
        .map(|dir| dir.count())
        .unwrap_or(0);
    assert_eq!(stored, 1);
    assert_eq!(server.process_origin_work().await.unwrap(), 1);
    assert_eq!(server.artist(&artist), device.artist(&artist));
    assert!(server.artist_keys().unwrap().is_empty());

    // The device can ask its server how it is doing.
    let health = device.origin_health(&artist).await;
    let (_, Some(health)) = &health[0] else {
        panic!("no answer: {health:?}");
    };
    assert_eq!((health.releases, health.complete), (0, 0));
    assert_eq!(health.now.0, RELEASE_AT - 1000);
    assert!(!health.version.is_empty());

    // The release goes to the server a quarter of an hour before its date.
    let pushed = device.push(hash).await.unwrap();
    assert_eq!(pushed, vec![(server.addr(), Ok(()))]);
    let status = device.push_status(hash).await.unwrap();
    assert_eq!(status, vec![(server.addr(), Some(PushState::Fetching))]);
    assert!(server.process_origin_work().await.unwrap() >= 1);
    let status = device.push_status(hash).await.unwrap();
    assert_eq!(status, vec![(server.addr(), Some(PushState::Held))]);
    assert_eq!(held(&server, root).await, size);
    for bitrate in [64_000, 128_000] {
        assert_eq!(server.copy_state(hash, bitrate), Some(CopyState::Verified));
    }
    let health = device.origin_health(&artist).await;
    let health = health[0].1.clone().unwrap();
    assert_eq!((health.releases, health.complete), (1, 1));
    // A stranger is told nothing.
    let answer = ask(&listener, &server, Request::Health).await;
    assert_eq!(answer, Answer::Refused(Refusal::NotPaired));

    // Nobody else gets a byte of audio before the date: not from the
    // device, which sends early to its own origin only, and not from the
    // origin, which holds it and waits.
    for holder in [&device, &server] {
        let early = listener
            .transport()
            .fetch(&holder.addr(), root, ANY, &mut |_| {})
            .await;
        assert!(early.is_err(), "{early:?}");
    }
    let report = listener
        .fetch(hash, &[server.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_ne!(report.state, CopyState::Playable);
    assert_eq!(held(&listener, root).await, 0);

    // The date comes. The artist's machine is off. The server is the
    // origin: it serves the release and keeps the list of holders.
    device.shutdown().await;
    clock.set(RELEASE_AT + 10);
    let report = listener
        .play(hash, &[server.addr()], 128_000, 0, START, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.lookup, Lookup::Answered(0));
    assert_eq!(listener.tell_trackers().await.announced, 1);
    server.check_announcers().await;
    assert_eq!(server.holders_listed(), 1);
    let whole = listener
        .read_track(hash, 128_000, 0, 0..size)
        .await
        .unwrap();
    assert_eq!(whole, release.audio_128k[0]);

    for bitrate in [64_000, 128_000] {
        assert_eq!(server.copy_state(hash, bitrate), Some(CopyState::Playable));
    }

    // The artist's machine comes back, still paired, and revokes. The
    // server is told at once and passes the takedown on to whoever asks.
    let device = open(&tmp.path().join("device"), &clock).await;
    assert_eq!(device.paired_origins(&artist), vec![server.addr()]);
    device.revoke(release.manifest.key()).await.unwrap();
    server.process_origin_work().await.unwrap();
    device.shutdown().await;
    let refreshed = listener
        .refresh_revocation_checks(&[server.addr()])
        .await
        .unwrap();
    assert_eq!(refreshed.revoked, 1);
    let gone = listener.read_track(hash, 128_000, 0, 0..10).await;
    assert!(gone.is_err(), "{gone:?}");

    // The pairing survives a restart of the server, and so does the
    // server's identity, however old: it is what the device paired with.
    let server_id = server.addr().id();
    server.shutdown().await;
    clock.set(RELEASE_AT + 60 * 24 * 60 * 60);
    let server = open(&tmp.path().join("server"), &clock).await;
    assert_eq!(server.paired_artists(), vec![artist]);
    assert_eq!(server.addr().id(), server_id);
    server.shutdown().await;
    listener.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_mirror_is_sent_a_release_early_like_the_origin() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT - 1000);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let artist = artist_id(ARTIST_SEED);
    let device = origin(&tmp.path().join("device"), &clock, &release).await;
    let first = open(&tmp.path().join("first"), &clock).await;
    let mirror = open(&tmp.path().join("mirror"), &clock).await;
    let stranger = open(&tmp.path().join("stranger"), &clock).await;
    let root = release.audio_128k_root(0);
    let size = release.audio_128k[0].len() as u64;

    for server in [&first, &mirror] {
        let code = server.offer_pairing();
        device.pair(&server.addr(), &code, artist).await.unwrap();
        server.process_origin_work().await.unwrap();
    }
    assert_eq!(device.paired_origins(&artist).len(), 2);

    // One push reaches both, ahead of the date.
    let pushed = device.push(hash).await.unwrap();
    assert!(
        pushed.iter().all(|(_, result)| result.is_ok()),
        "{pushed:?}"
    );
    for server in [&first, &mirror] {
        server.process_origin_work().await.unwrap();
        assert_eq!(held(server, root).await, size);
    }

    // A server that showed a code but was never paired with gets nothing
    // early.
    stranger.offer_pairing();
    let early = stranger
        .transport()
        .fetch(&device.addr(), root, ANY, &mut |_| {})
        .await;
    assert!(early.is_err(), "{early:?}");
    // Nor does a mirror hand it on before the date.
    let early = stranger
        .transport()
        .fetch(&mirror.addr(), root, ANY, &mut |_| {})
        .await;
    assert!(early.is_err(), "{early:?}");

    // From the date on, with the device and the first origin both off,
    // the mirror serves.
    device.shutdown().await;
    first.shutdown().await;
    clock.set(RELEASE_AT + 10);
    let report = stranger
        .fetch(hash, &[mirror.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    mirror.shutdown().await;
    stranger.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_takes_the_code_and_the_artists_own_signature() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let artist = artist_id(ARTIST_SEED);
    let device = origin(&tmp.path().join("device"), &clock, &release).await;
    let server = open(&tmp.path().join("server"), &clock).await;
    // Somebody else, with an identity and a release of their own.
    const OTHER: [u8; 32] = [77; 32];
    let theirs = make_release_salted(&tmp.path().join("src2"), OTHER, 40, |manifest| {
        manifest.title = "Theirs".into();
    });
    let other = open(&tmp.path().join("other"), &clock).await;
    let other_artist = add_artist(&other, OTHER).await;
    other
        .publish(&theirs.manifest, &theirs.files, &theirs.artwork)
        .await
        .unwrap();

    // No offer, no pairing.
    let refused = device.pair(&server.addr(), "0000-0000-0000", artist).await;
    assert!(
        matches!(refused, Err(NodeError::OriginRefused(_))),
        "{refused:?}"
    );

    // An unpaired device is told nothing and can ask for nothing.
    let hash = release.manifest.hash();
    for request in [
        Request::Push {
            manifest: hash,
            address: device.addr().to_string(),
        },
        Request::Status { manifest: hash },
        Request::Profile {
            chain: device.artist(&artist).unwrap().to_message(),
        },
    ] {
        let answer = ask(&device, &server, request).await;
        assert_eq!(answer, Answer::Refused(Refusal::NotPaired));
    }
    assert_eq!(server.process_origin_work().await.unwrap(), 0);

    // The right code with a signature that is not the artist's: refused,
    // whoever signed. The other artist's key signing for this artist; and
    // this artist's statement, made for this device, sent by another.
    let code = server.offer_pairing();
    let chain = device.artist(&artist).unwrap().to_message();
    let forged = pairing::sign_pairing(
        &SecretKey::from_seed(OTHER),
        &server.addr().id(),
        &other.addr().id(),
        &artist,
    );
    let stolen = pairing::sign_pairing(
        &SecretKey::from_seed(ARTIST_SEED),
        &server.addr().id(),
        &device.addr().id(),
        &artist,
    );
    for signature in [forged, stolen, Signature::from_bytes([0; 64])] {
        let request = Request::Pair {
            code: code.clone(),
            chain: chain.clone(),
            signature,
        };
        let answer = ask(&other, &server, request).await;
        assert_eq!(answer, Answer::Refused(Refusal::Invalid));
    }
    assert!(server.paired_artists().is_empty());

    // Those were three of the five tries the code allows. Two wrong codes
    // more and it is void, also for the artist who has it right.
    for _ in 0..2 {
        let wrong = device.pair(&server.addr(), "1111-1111-1111", artist).await;
        assert!(wrong.is_err());
    }
    let late = device.pair(&server.addr(), &code, artist).await;
    assert!(matches!(late, Err(NodeError::OriginRefused(_))), "{late:?}");

    // A new code. It pairs one device and is used up.
    let code = server.offer_pairing();
    device.pair(&server.addr(), &code, artist).await.unwrap();
    let again = other.pair(&server.addr(), &code, other_artist).await;
    assert!(
        matches!(again, Err(NodeError::OriginRefused(_))),
        "{again:?}"
    );
    server.process_origin_work().await.unwrap();
    assert_eq!(server.paired_artists(), vec![artist]);

    // The paired device may push its own artist's releases, not another's.
    // It holds the other artist's release as any listener might.
    device
        .fetch(
            theirs.manifest.hash(),
            &[other.addr()],
            128_000,
            &mut |_| {},
        )
        .await
        .unwrap();
    let push = Request::Push {
        manifest: theirs.manifest.hash(),
        address: device.addr().to_string(),
    };
    assert_eq!(ask(&device, &server, push).await, Answer::Ok);
    server.process_origin_work().await.unwrap();
    let status = Request::Status {
        manifest: theirs.manifest.hash(),
    };
    let Answer::Status(PushState::Failed(why)) = ask(&device, &server, status).await else {
        panic!("the push should have failed");
    };
    assert!(why.contains("speaks for"), "{why}");
    assert!(server.releases().is_empty());

    // Nor may it have the origin fetch from somebody else's address.
    let push = Request::Push {
        manifest: hash,
        address: other.addr().to_string(),
    };
    let answer = ask(&device, &server, push).await;
    assert_eq!(answer, Answer::Refused(Refusal::Invalid));

    // Nor revoke for an artist it does not speak for: the other artist's
    // revocation, validly signed, sent by this device.
    let revocation = other.revoke(theirs.manifest.key()).await.unwrap();
    let request = Request::Revocation {
        signed: revocation.as_bytes().to_vec(),
    };
    let answer = ask(&device, &server, request).await;
    assert_eq!(answer, Answer::Refused(Refusal::NotPaired));

    for node in [device, server, other] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_origin_keeps_serving_after_the_artist_rotates_the_key() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let artist = artist_id(ARTIST_SEED);
    let device = origin(&tmp.path().join("device"), &clock, &release).await;
    let server = open(&tmp.path().join("server"), &clock).await;
    let listener = open(&tmp.path().join("listener"), &clock).await;
    let code = server.offer_pairing();
    device.pair(&server.addr(), &code, artist).await.unwrap();
    device.push(hash).await.unwrap();
    server.process_origin_work().await.unwrap();

    // The artist rotates. The release was signed by the old key, so it
    // counts only by the endorsement list, which the server must be given:
    // with the device off there is nobody it could ask.
    let old = SecretKey::from_seed(ARTIST_SEED);
    let new = device
        .change_signing_key(
            artist,
            &old,
            supersonic_core::identity::KeyState::Retired,
            &[hash],
            Some("Test Artist"),
        )
        .await
        .unwrap();
    server.process_origin_work().await.unwrap();
    device.shutdown().await;
    assert_eq!(server.artist(&artist).unwrap().signing_key(), new);
    assert!(server.artist(&artist).unwrap().endorsements().is_some());
    let report = listener
        .fetch(hash, &[server.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(report.state, CopyState::Playable);
    assert_eq!(listener.artist(&artist).unwrap().signing_key(), new);

    // A list for an artist the device does not speak for is refused.
    let other = Request::Endorsements {
        artist: artist_id([77; 32]),
        list: Vec::new(),
    };
    let stranger = ask(&listener, &server, other).await;
    assert_eq!(stranger, Answer::Refused(Refusal::NotPaired));
    server.shutdown().await;
    listener.shutdown().await;
}

const OTHER_SEED: [u8; 32] = [43; 32];

async fn status(device: &Node, server: &Node, manifest: Blake3Hash) -> Answer {
    ask(device, server, Request::Status { manifest }).await
}

/// One server, two artists (a label's, a collective's, a friend's): what
/// one artist's device pushes is nothing the other's can read, change or
/// crowd out.
#[tokio::test(flavor = "multi_thread")]
async fn artists_on_one_server_cannot_see_or_disturb_each_others_pushes() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let one = make_release(&tmp.path().join("src1"), RELEASE_AT);
    let two = make_release_salted(&tmp.path().join("src2"), OTHER_SEED, 1, |manifest| {
        manifest.release_at = Timestamp(RELEASE_AT)
    });
    let (hash_one, hash_two) = (one.manifest.hash(), two.manifest.hash());
    let first = origin(&tmp.path().join("first"), &clock, &one).await;
    let second = open(&tmp.path().join("second"), &clock).await;
    add_artist(&second, OTHER_SEED).await;
    second
        .publish(&two.manifest, &two.files, &two.artwork)
        .await
        .unwrap();
    let server = open(&tmp.path().join("server"), &clock).await;
    for (device, seed) in [(&first, ARTIST_SEED), (&second, OTHER_SEED)] {
        let code = server.offer_pairing();
        device
            .pair(&server.addr(), &code, artist_id(seed))
            .await
            .unwrap();
    }
    server.process_origin_work().await.unwrap();
    assert_eq!(server.paired_artists().len(), 2);

    first.push(hash_one).await.unwrap();
    server.process_origin_work().await.unwrap();
    let held = Answer::Status(PushState::Held);
    assert_eq!(status(&first, &server, hash_one).await, held);

    // The other artist's device is paired with the server, and that is
    // all: of the first artist's release it is told nothing.
    let unknown = Answer::Status(PushState::Unknown);
    assert_eq!(status(&second, &server, hash_one).await, unknown);
    // It pushes the first artist's release. The first artist's device
    // sees no change, while that push waits and after it has failed.
    let push = |manifest| Request::Push {
        manifest,
        address: second.addr().to_string(),
    };
    assert_eq!(ask(&second, &server, push(hash_one)).await, Answer::Ok);
    assert_eq!(status(&first, &server, hash_one).await, held);
    server.process_origin_work().await.unwrap();
    assert_eq!(status(&first, &server, hash_one).await, held);
    let failed = status(&second, &server, hash_one).await;
    assert!(
        matches!(failed, Answer::Status(PushState::Failed(_))),
        "{failed:?}"
    );
    for bitrate in [64_000, 128_000] {
        assert_eq!(
            server.copy_state(hash_one, bitrate),
            Some(CopyState::Playable)
        );
    }
    // Nor can it say it is someone else: the address must be its own.
    let posing = Request::Push {
        manifest: hash_two,
        address: first.addr().to_string(),
    };
    assert_eq!(
        ask(&second, &server, posing).await,
        Answer::Refused(Refusal::Invalid)
    );

    // It pushes as much as one device may have under way (16), none of
    // it anything. The next is refused, to this device only.
    let junk = |n: u8| Blake3Hash::of(&[n]);
    for n in 0..16 {
        assert_eq!(ask(&second, &server, push(junk(n))).await, Answer::Ok);
    }
    assert_eq!(
        ask(&second, &server, push(junk(16))).await,
        Answer::Refused(Refusal::Busy)
    );
    // Asking again for what is under way is not one more.
    assert_eq!(ask(&second, &server, push(junk(3))).await, Answer::Ok);
    // The first artist's device is not held to the other's count: its
    // push is taken meanwhile.
    assert_eq!(first.push(hash_one).await.unwrap()[0].1, Ok(()));
    server.process_origin_work().await.unwrap();
    assert_eq!(status(&first, &server, hash_one).await, held);
    // What failed is over: the second device can push again, and its own
    // release arrives.
    second.push(hash_two).await.unwrap();
    server.process_origin_work().await.unwrap();
    assert_eq!(status(&second, &server, hash_two).await, held);
    assert_eq!(status(&first, &server, hash_two).await, unknown);

    for node in [first, second, server] {
        node.shutdown().await;
    }
}

/// A release in which no bitrate is had by every track cannot be held
/// whole in any. The push fails and says so; it is not reported as held.
#[tokio::test(flavor = "multi_thread")]
async fn a_push_with_no_bitrate_common_to_all_tracks_fails() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release_with(&tmp.path().join("src"), ARTIST_SEED, |manifest| {
        manifest.release_at = Timestamp(RELEASE_AT);
        manifest.tracks[0].renditions.truncate(1);
        manifest.tracks[1].renditions.remove(0);
    });
    let hash = release.manifest.hash();
    let device = origin(&tmp.path().join("device"), &clock, &release).await;
    let server = open(&tmp.path().join("server"), &clock).await;
    let code = server.offer_pairing();
    device
        .pair(&server.addr(), &code, artist_id(ARTIST_SEED))
        .await
        .unwrap();
    device.push(hash).await.unwrap();
    server.process_origin_work().await.unwrap();
    let answer = status(&device, &server, hash).await;
    let Answer::Status(PushState::Failed(why)) = &answer else {
        panic!("{answer:?}");
    };
    assert!(why.contains("no bitrate"), "{why}");
    for node in [device, server] {
        node.shutdown().await;
    }
}
