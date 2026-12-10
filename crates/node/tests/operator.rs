//! Real nodes on loopback: an app becomes a server's operator with a
//! one-time code, invites an artist, and the artist joins with the
//! invite and publishes (`docs/spec/origin.md`, section 7).
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.

mod common;

use common::*;
use supersonic_core::feed::ServerProfile;
use supersonic_core::keys::SecretKey;
use supersonic_core::operator::{self, Answer, Request};
use supersonic_node::NodeError;

fn refused(result: Result<Answer, NodeError>, with: &str) {
    match result {
        Err(error @ NodeError::ServerRefused(_)) => {
            assert!(error.to_string().contains(with), "{error}");
        }
        other => panic!("expected a refusal with {with:?}, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_operator_pairs_invites_an_artist_and_the_artist_joins() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT + 10);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let artist = artist_id(ARTIST_SEED);
    let device = origin(&tmp.path().join("device"), &clock, &release).await;
    // The artist has a profile, and so a name to be listed under.
    let mut record = device.artist(&artist).unwrap();
    advance(
        &mut record,
        &SecretKey::from_seed(ARTIST_SEED),
        RELEASE_AT,
        |_| {},
    );
    device.adopt_artist(&record).await.unwrap();
    let server = open(&tmp.path().join("server"), &clock).await;
    let app = open(&tmp.path().join("app"), &clock).await;
    let stranger = open(&tmp.path().join("stranger"), &clock).await;
    let at = server.addr();

    // Nobody runs the server until somebody has its code.
    refused(app.ask_server(&at, Request::Overview).await, "does not run");
    refused(app.ask_server(&at, Request::Invites).await, "does not run");
    assert!(app.pair_operator(&at, "AAAA-AAAA-AAAA").await.is_err());
    let code = server.offer_operator();
    assert!(stranger.pair_operator(&at, "AAAA-AAAA-AAAA").await.is_err());
    app.pair_operator(&at, &code).await.unwrap();
    assert_eq!(server.operators(), vec![app.addr().id()]);
    assert_eq!(app.operated_servers().len(), 1);
    // The code is used up.
    assert!(stranger.pair_operator(&at, &code).await.is_err());
    assert!(stranger.operated_servers().is_empty());
    refused(
        stranger.ask_server(&at, Request::Overview).await,
        "does not run",
    );

    // The operator says what the server is.
    let profile = ServerProfile {
        name: "TEST Server".to_owned(),
        description: "For tests.".to_owned(),
        contact: "mailto:notices@example.org".to_owned(),
    };
    let set = Request::SetProfile(profile.clone());
    refused(stranger.ask_server(&at, set.clone()).await, "does not run");
    assert_eq!(app.ask_server(&at, set).await.unwrap(), Answer::Ok);
    assert_eq!(server.server_profile(), Some(profile.clone()));

    // An invite: the token is told once; the list names it by id.
    let create = Request::CreateInvite {
        note: "TEST for a friend".to_owned(),
        quota_bytes: 0,
        ttl_secs: operator::INVITE_TTL_SECS,
    };
    refused(
        stranger.ask_server(&at, create.clone()).await,
        "does not run",
    );
    let Answer::Invite { token, expires_at } = app.ask_server(&at, create.clone()).await.unwrap()
    else {
        panic!("no invite");
    };
    assert_eq!(expires_at.0, RELEASE_AT + 10 + operator::INVITE_TTL_SECS);
    let Answer::Invites(invites) = app.ask_server(&at, Request::Invites).await.unwrap() else {
        panic!("no list");
    };
    assert_eq!(invites.len(), 1);
    assert_eq!(invites[0].id, operator::invite_id(&token));
    assert_eq!(invites[0].note, "TEST for a friend");
    assert_eq!(invites[0].redeemed_by, None);

    // A second one is revoked, and is then no use.
    let Answer::Invite { token: void, .. } = app.ask_server(&at, create.clone()).await.unwrap()
    else {
        panic!("no invite");
    };
    let revoke = Request::RevokeInvite {
        id: operator::invite_id(&void),
    };
    assert_eq!(
        app.ask_server(&at, revoke.clone()).await.unwrap(),
        Answer::Ok
    );
    refused(app.ask_server(&at, revoke).await, "invite");
    let joined = device.redeem_invite(&at, &void, artist).await;
    assert!(joined.is_err(), "{joined:?}");
    // A third lapses.
    let short = Request::CreateInvite {
        note: String::new(),
        quota_bytes: 0,
        ttl_secs: 60,
    };
    let Answer::Invite { token: late, .. } = app.ask_server(&at, short).await.unwrap() else {
        panic!("no invite");
    };
    clock.set(RELEASE_AT + 10 + 60);
    assert!(device.redeem_invite(&at, &late, artist).await.is_err());
    assert!(server.paired_artists().is_empty());

    // The artist joins with the good one, and is then paired as by a
    // pairing code: a push is taken.
    device.redeem_invite(&at, &token, artist).await.unwrap();
    assert_eq!(server.paired_artists(), vec![artist]);
    assert_eq!(device.paired_origins(&artist).len(), 1);
    // Used once: not again, by anybody.
    assert!(device.redeem_invite(&at, &token, artist).await.is_err());
    device.push(release.manifest.hash()).await.unwrap();
    server.process_origin_work().await.unwrap();

    let Answer::Invites(invites) = app.ask_server(&at, Request::Invites).await.unwrap() else {
        panic!("no list");
    };
    let used: Vec<_> = invites.iter().filter_map(|i| i.redeemed_by).collect();
    assert_eq!(used, vec![artist]);
    // One that was used cannot be revoked: its artist is a member.
    let revoke = Request::RevokeInvite {
        id: operator::invite_id(&token),
    };
    refused(app.ask_server(&at, revoke).await, "invite");

    // The overview: the profile, the artist, the release held whole.
    let Answer::Overview(overview) = app.ask_server(&at, Request::Overview).await.unwrap() else {
        panic!("no overview");
    };
    assert_eq!(overview.profile, Some(profile.clone()));
    assert_eq!(overview.artists.len(), 1);
    assert_eq!(overview.artists[0].artist, artist);
    assert_eq!(
        (overview.artists[0].releases, overview.artists[0].complete),
        (1, 1)
    );
    assert!(overview.artists[0].bytes > 0);
    assert!(!overview.artists[0].name.is_empty());
    // And the catalogue says the same to anybody.
    let (_, catalogue) = stranger.catalogue_of(&at).await.unwrap();
    assert_eq!(catalogue.profile, Some(profile.clone()));
    assert_eq!(catalogue.artists.len(), 1);

    // All of it is on disk: after a restart the operator still is one,
    // the invite is still used, and what was done is in the log.
    let dir = tmp.path().join("server");
    let log = std::fs::read_to_string(dir.join("admin.log")).unwrap();
    for line in [
        "became an operator",
        "set the server's profile",
        "made invite",
        "revoked invite",
        "was used by artist",
        "a wrong operator code",
    ] {
        assert!(log.contains(line), "{line}: {log}");
    }
    assert!(!std::fs::read(dir.join("invites"))
        .unwrap()
        .windows(32)
        .any(|w| w == token));
    server.shutdown().await;
    let server = open(&dir, &clock).await;
    let at = server.addr();
    assert_eq!(server.operators(), vec![app.addr().id()]);
    let Answer::Invites(after) = app.ask_server(&at, Request::Invites).await.unwrap() else {
        panic!("no list");
    };
    assert_eq!(after, invites);
    assert!(device.redeem_invite(&at, &token, artist).await.is_err());

    // Reset on the server: the app runs it no more; a new code does.
    let code = server.reset_operators().unwrap();
    assert!(server.operators().is_empty());
    refused(app.ask_server(&at, Request::Overview).await, "does not run");
    stranger.pair_operator(&at, &code).await.unwrap();
    assert!(stranger.ask_server(&at, Request::Overview).await.is_ok());

    for node in [server, app, stranger, device] {
        node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn five_wrong_codes_from_anybody_burn_the_operator_code() {
    let tmp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(RELEASE_AT);
    let server = open(&tmp.path().join("server"), &clock).await;
    let one = open(&tmp.path().join("one"), &clock).await;
    let two = open(&tmp.path().join("two"), &clock).await;
    let at = server.addr();
    let code = server.offer_operator();
    for attempt in 0..5 {
        let who = if attempt % 2 == 0 { &one } else { &two };
        assert!(who.pair_operator(&at, "AAAA-AAAA-AAAA").await.is_err());
    }
    // The right code is no good any more, and more tries add nothing
    // to the log.
    assert!(one.pair_operator(&at, &code).await.is_err());
    assert!(server.operators().is_empty());
    let log = std::fs::read_to_string(tmp.path().join("server/admin.log")).unwrap();
    assert_eq!(log.lines().count(), 5, "{log}");
    // A new one, printed on the server, works; a day later it would not.
    let code = server.offer_operator();
    clock.set(RELEASE_AT + operator::OPERATOR_CODE_TTL_SECS);
    assert!(one.pair_operator(&at, &code).await.is_err());
    let code = server.offer_operator();
    one.pair_operator(&at, &code).await.unwrap();
    assert_eq!(server.operators(), vec![one.addr().id()]);
    for node in [server, one, two] {
        node.shutdown().await;
    }
}
