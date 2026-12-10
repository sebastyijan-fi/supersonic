//! The contract on a real node, against a real server on this machine:
//! a link is pasted, the server is followed, its release shows with its
//! cover, and playing it fetches it. Sound itself is the player's
//! tests' business; the audio here is not audio.
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.
#![cfg(feature = "real")]

#[path = "../../../../crates/node/tests/common/mod.rs"]
mod common;

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use common::*;
use supersonic_core::keys::SecretKey;
use supersonic_core::types::Timestamp;
use supersonic_desktop_backend::contract::{
    ArtistPage, Gig, Held, LinkKind, Node as _, NodeError, NodeEvent, Opened, Quality, SupportLink,
};
use supersonic_desktop_backend::real::RealNode;

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_server_is_followed_by_link_and_its_release_is_shown_and_fetched_by_playing() {
    let tmp = tempfile::tempdir().unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let clock = TestClock::at(now);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    // Out since yesterday.
    let release = make_release_with(&tmp.path().join("src"), ARTIST_SEED, |manifest| {
        manifest.release_at = Timestamp(now - 86_400);
    });
    let artist = artist_id(ARTIST_SEED);

    // An artist's device publishes to a server it is paired with, and
    // goes away.
    let server = runtime.block_on(async {
        let device = open(&tmp.path().join("device"), &clock).await;
        add_artist(&device, ARTIST_SEED).await;
        let mut record = device.artist(&artist).unwrap();
        advance(
            &mut record,
            &SecretKey::from_seed(ARTIST_SEED),
            now - 90_000,
            |_| {},
        );
        device.adopt_artist(&record).await.unwrap();
        device
            .publish(&release.manifest, &release.files, &release.artwork)
            .await
            .unwrap();
        let server = open(&tmp.path().join("server"), &clock).await;
        let code = server.offer_pairing();
        device.pair(&server.addr(), &code, artist).await.unwrap();
        server.process_origin_work().await.unwrap();
        device.push(release.manifest.hash()).await.unwrap();
        server.process_origin_work().await.unwrap();
        device.shutdown().await;
        server
    });
    let port = server.addr().direct()[0].port();
    let key = server.addr().id();
    let link = format!("https://127.0.0.1/s/{key}?udp={port}");

    let app_dir = tmp.path().join("app");
    let mut app = RealNode::open_with(app_dir.clone(), false).unwrap();
    assert!(app.library().servers.is_empty());

    // What is not a link, and a server that is not there.
    let bad = app.open_link("http://127.0.0.1/");
    assert!(matches!(bad, Err(NodeError::NotALink { .. })), "{bad:?}");

    // Looking at a server keeps nothing.
    let Ok(Opened::Server(seen)) = app.open_link(&link) else {
        panic!("the server's link did not open");
    };
    assert_eq!(seen.summary.name, "127.0.0.1");
    assert_eq!(seen.summary.link, link);
    assert!(!seen.summary.added);
    assert_eq!(
        (seen.summary.artist_count, seen.summary.release_count),
        (1, 1)
    );
    assert_eq!(seen.releases.len(), 1);
    assert!(app.library().servers.is_empty());
    assert!(app.library().listed_releases.is_empty());

    // Following it puts what it lists in the library.
    let added = app.add_server(&link).unwrap();
    assert!(added.summary.added);
    assert!(app.take_events().contains(&NodeEvent::LibraryChanged));
    let library = app.library();
    assert_eq!(library.servers.len(), 1);
    let [listed] = library.listed_releases.as_slice() else {
        panic!("{:?}", library.listed_releases);
    };
    assert_eq!(listed.title, release.manifest.manifest().title);
    assert_eq!(listed.artist_name, "Test Artist");
    assert_eq!(listed.held, Held::None);
    assert!(!listed.own);
    // The cover is a file the webview is pointed at.
    let cover = listed.artwork.as_ref().expect("a cover");
    assert!(cover.starts_with("asset://localhost/") || cover.starts_with("http://asset."));
    let covers: Vec<_> = std::fs::read_dir(app_dir.join("covers"))
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    assert_eq!(covers.len(), 1);
    assert_eq!(std::fs::read(&covers[0]).unwrap(), release.artwork_bytes);

    // Its page.
    let details = app.release(&listed.id).unwrap();
    assert_eq!(details.tracks.len(), 2);
    assert_eq!(details.tracks[0].title, "Song 1");
    assert!(!details.tracks[0].held);
    assert_eq!(details.credits.len(), 1);
    assert_eq!(app.artist(&listed.artist_id).unwrap().releases.len(), 1);

    // A link to the release itself leads to the same page; one to a
    // release the server does not list leads nowhere.
    let release_link = format!(
        "https://127.0.0.1/s/{key}/{artist}/{}?udp={port}",
        release.manifest.key().release_id
    );
    assert_eq!(
        app.open_link(&release_link),
        Ok(Opened::Release(listed.id.clone()))
    );
    let other = format!(
        "https://127.0.0.1/s/{key}/{artist}/{}?udp={port}",
        "0".repeat(32)
    );
    assert!(matches!(
        app.open_link(&other),
        Err(NodeError::NotFound { .. })
    ));

    // Playing fetches the track from the server. (These bytes are not
    // audio, so nothing is heard; what the player does with audio is
    // tested where the player is.)
    let id = listed.id.clone();
    // What comes back is not looked at: these bytes are fetched and
    // found not to be audio within moments, and the player may have
    // given both tracks up before it is asked what it plays.
    app.play(&id, 0).unwrap();
    until("the track is on this device", || {
        app.tick(250);
        app.release(&id).unwrap().tracks[0].held
    });
    assert_ne!(app.library().listed_releases[0].held, Held::None);
    assert!(app
        .take_events()
        .iter()
        .any(|event| matches!(event, NodeEvent::Playback(_))));

    // The front page: listed by a followed server; once the artist is
    // followed, under theirs.
    let front = app.front_page();
    assert_eq!(front.from_servers.len(), 1);
    assert!(front.from_artists.is_empty() && front.out_soon.is_empty());
    assert!(matches!(
        app.follow_artist("nobody"),
        Err(NodeError::NotFound { .. })
    ));
    assert!(app.follow_artist(&listed.artist_id).unwrap().followed);
    let front = app.front_page();
    assert_eq!(front.from_artists.len(), 1);
    assert_eq!(front.from_artists[0].id, id);
    assert!(front.from_servers.is_empty());

    // Found by searching, on this device: by title, by track, by the
    // artist's name, by the server's.
    let found = app.search("test release");
    assert_eq!(found.releases.len(), 1);
    assert_eq!(found.releases[0].id, id);
    assert_eq!(app.search("SONG 2").tracks[0].track_index, 1);
    assert_eq!(app.search("test artist").artists.len(), 1);
    assert_eq!(app.search("127.0").servers.len(), 1);
    assert_eq!(app.search("nothing like it"), Default::default());
    assert_eq!(app.search("  "), Default::default());
    // What was played is in "recently played".
    assert_eq!(app.library().recent_releases.len(), 1);

    // Kept: on the shelf, fetched whole without playing, and it
    // survives a restart (looked at below).
    assert!(app.library().kept_releases.is_empty());
    assert!(app.keep_release(&id).unwrap().kept);
    until("the kept release is whole", || {
        app.tick(250);
        app.release(&id)
            .unwrap()
            .tracks
            .iter()
            .all(|track| track.held)
    });
    assert_eq!(app.library().kept_releases.len(), 1);

    // Backing the artist up fetches the rest, without playing it.
    // (The player may already have fetched ahead.)
    let one_track = app.sharing_usage().storage_used_bytes;
    assert!(one_track > 0);
    assert!(matches!(
        app.pin_artist("not an artist"),
        Err(NodeError::NotFound { .. })
    ));
    let backed = app.pin_artist(&listed.artist_id).unwrap();
    assert!(backed.pinned);
    assert_eq!(app.library().pinned_artists.len(), 1);
    assert!(app.release(&id).unwrap().artist_pinned);
    until("the whole release is on this device", || {
        app.tick(250);
        app.release(&id)
            .unwrap()
            .tracks
            .iter()
            .all(|track| track.held)
    });
    assert_eq!(app.library().listed_releases[0].held, Held::Complete);
    let whole = app.sharing_usage().storage_used_bytes;
    assert!(whole >= one_track);
    assert_eq!(
        app.artist(&listed.artist_id).unwrap().summary.held_bytes,
        whole
    );

    // The quality chosen is remembered.
    assert_eq!(app.quality(), Quality::Standard);
    assert_eq!(app.set_quality(Quality::DataSaver), Quality::DataSaver);

    // After a restart the server is still followed, and what it lists
    // shows again once it has been asked.
    drop(app);
    let mut app = RealNode::open_with(app_dir, false).unwrap();
    assert_eq!(app.quality(), Quality::DataSaver);
    app.set_quality(Quality::Standard);
    assert_eq!(app.library().pinned_artists.len(), 1);
    assert_eq!(app.library().kept_releases.len(), 1);
    assert!(!app.unkeep_release(&id).unwrap().kept);
    assert!(app.artist(&listed.artist_id).unwrap().summary.followed);
    assert!(!app.unfollow_artist(&listed.artist_id).unwrap().followed);
    // Stopping the backup deletes nothing.
    assert!(!app.unpin_artist(&listed.artist_id).unwrap().pinned);
    assert!(app.library().pinned_artists.is_empty());
    assert_eq!(app.sharing_usage().storage_used_bytes, whole);

    // The limits on uploading are not connected, and say so; the
    // storage limit has a floor.
    let limits = app.sharing_limits();
    let mut wifi = limits.clone();
    wifi.wifi_only = !wifi.wifi_only;
    assert!(matches!(
        app.set_sharing_limits(wifi),
        Err(NodeError::Busy { .. })
    ));
    let mut tiny = limits.clone();
    tiny.storage_cap_bytes = 1;
    assert!(matches!(
        app.set_sharing_limits(tiny),
        Err(NodeError::Invalid { .. })
    ));
    let mut more = limits.clone();
    more.storage_cap_bytes = 2_000_000_000;
    assert_eq!(app.set_sharing_limits(more.clone()), Ok(more));
    assert_eq!(app.sharing_usage().storage_used_bytes, whole);

    until("the server answered after the restart", || {
        app.tick(250);
        app.servers()[0].last_answered.is_some()
    });
    // Removed from this computer on request: the audio goes, the
    // release stays listed, and playing it fetches it again.
    let removed = app.remove_release(&id).unwrap();
    assert_eq!(removed.held, Held::None);
    assert_eq!(app.sharing_usage().storage_used_bytes, 0);
    assert_eq!(app.library().listed_releases.len(), 1);
    assert!(app.library().held_releases.is_empty());
    app.play(&id, 0).unwrap();
    until("the track is on this device again", || {
        app.tick(250);
        app.release(&id).unwrap().tracks[0].held
    });
    // Backed up, a single release is not removed; the artist is, and
    // the backup ends with it.
    app.pin_artist(&listed.artist_id).unwrap();
    assert!(matches!(
        app.remove_release(&id),
        Err(NodeError::Busy { .. })
    ));
    until("the whole release is here again", || {
        app.tick(250);
        app.release(&id)
            .unwrap()
            .tracks
            .iter()
            .all(|track| track.held)
    });
    let gone = app.remove_artist(&listed.artist_id).unwrap();
    assert!(!gone.pinned);
    assert_eq!(gone.held_bytes, 0);
    assert!(app.library().pinned_artists.is_empty());
    app.play(&id, 0).unwrap();
    until("the track is here a third time", || {
        app.tick(250);
        app.release(&id).unwrap().tracks[0].held
    });
    assert_eq!(app.servers().len(), 1);
    until("the server answered again", || {
        app.tick(250);
        app.servers()[0].last_answered.is_some()
    });
    assert_eq!(app.library().listed_releases.len(), 1);
    assert_eq!(app.library().held_releases.len(), 1);

    // Unfollowed: gone from the library; what is held stays.
    let server_id = app.servers()[0].id.clone();
    app.remove_server(&server_id).unwrap();
    assert!(app.library().servers.is_empty());
    assert!(app.library().listed_releases.is_empty());
    assert_eq!(app.library().held_releases.len(), 1);
    assert!(matches!(
        app.remove_server(&server_id),
        Err(NodeError::NotFound { .. })
    ));

    drop(app);
    runtime.block_on(server.shutdown());
}

#[test]
fn over_the_storage_limit_what_went_unplayed_longest_goes_first() {
    use supersonic_core::types::ReleaseId;

    let tmp = tempfile::tempdir().unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let clock = TestClock::at(now);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let first = make_release_with(&tmp.path().join("one"), ARTIST_SEED, |manifest| {
        manifest.release_at = Timestamp(now - 86_400);
    });
    let second = make_release_salted(&tmp.path().join("two"), ARTIST_SEED, 90, |manifest| {
        manifest.release_id = ReleaseId::from_bytes([6; 16]);
        manifest.title = "Second".into();
        manifest.release_at = Timestamp(now - 86_400);
    });
    let artist = artist_id(ARTIST_SEED);
    let server = runtime.block_on(async {
        let device = open(&tmp.path().join("device"), &clock).await;
        add_artist(&device, ARTIST_SEED).await;
        let mut record = device.artist(&artist).unwrap();
        advance(
            &mut record,
            &SecretKey::from_seed(ARTIST_SEED),
            now - 90_000,
            |_| {},
        );
        device.adopt_artist(&record).await.unwrap();
        let server = open(&tmp.path().join("server"), &clock).await;
        let code = server.offer_pairing();
        device.pair(&server.addr(), &code, artist).await.unwrap();
        server.process_origin_work().await.unwrap();
        for release in [&first, &second] {
            device
                .publish(&release.manifest, &release.files, &release.artwork)
                .await
                .unwrap();
            device.push(release.manifest.hash()).await.unwrap();
            server.process_origin_work().await.unwrap();
        }
        device.shutdown().await;
        server
    });
    let port = server.addr().direct()[0].port();
    let link = format!("https://127.0.0.1/s/{}?udp={port}", server.addr().id());
    let id = |release: &Release| format!("{artist}-{}", release.manifest.key().release_id);
    let (older, newer) = (id(&first), id(&second));

    // Both releases, whole, by backing the artist up for a while.
    // Then only the second is played.
    let app_dir = tmp.path().join("app");
    let mut app = RealNode::open_with(app_dir.clone(), false).unwrap();
    app.add_server(&link).unwrap();
    let whole = |app: &RealNode, id: &str| {
        let tracks = app.release(id).unwrap().tracks;
        tracks.iter().all(|track| track.held)
    };
    app.pin_artist(&artist.to_string()).unwrap();
    until("both releases are here", || {
        app.tick(250);
        whole(&app, &older) && whole(&app, &newer)
    });
    app.unpin_artist(&artist.to_string()).unwrap();
    let both = app.sharing_usage().storage_used_bytes;
    app.play(&newer, 0).unwrap();
    // Not backed up any more, and within the limit: nothing goes.
    for _ in 0..10 {
        app.tick(250);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(whole(&app, &older) && whole(&app, &newer));
    drop(app);

    // With room for less than both, the one never played goes.
    std::fs::write(app_dir.join("storage-limit"), (both - 1).to_string()).unwrap();
    let mut app = RealNode::open_with(app_dir, false).unwrap();
    assert_eq!(app.sharing_limits().storage_cap_bytes, both - 1);
    until("the release never played made room", || {
        app.tick(250);
        app.release(&older).unwrap().summary.held == Held::None
    });
    assert!(whole(&app, &newer));
    assert!(app.sharing_usage().storage_used_bytes < both);
    // It is still listed, and can be played again.
    assert!(app.release(&older).is_ok());

    drop(app);
    runtime.block_on(server.shutdown());
}

#[test]
fn an_app_runs_a_server_as_its_operator_and_invites_an_artist() {
    use supersonic_core::link::InviteLink;
    use supersonic_desktop_backend::contract::{NodeError, ServerProfileInput};

    let tmp = tempfile::tempdir().unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let clock = TestClock::at(now);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let artist = artist_id(ARTIST_SEED);
    let (server, device) = runtime.block_on(async {
        let device = open(&tmp.path().join("device"), &clock).await;
        add_artist(&device, ARTIST_SEED).await;
        let mut record = device.artist(&artist).unwrap();
        advance(
            &mut record,
            &SecretKey::from_seed(ARTIST_SEED),
            now - 90_000,
            |_| {},
        );
        device.adopt_artist(&record).await.unwrap();
        (open(&tmp.path().join("server"), &clock).await, device)
    });
    let port = server.addr().direct()[0].port();
    let key = server.addr().id();
    let link = format!("https://127.0.0.1/s/{key}?udp={port}");
    // As the server prints its address: the key, and where it is.
    let printed = format!("{key}@127.0.0.1:{port}");

    let app_dir = tmp.path().join("app");
    let mut app = RealNode::open_with(app_dir.clone(), false).unwrap();
    assert!(app.operated_servers().is_empty());
    assert_eq!(
        app.operator_overview(&key.to_string()),
        Err(NodeError::NotOperator)
    );

    // A wrong code, then the right one, by the printed address.
    let code = server.offer_operator();
    assert_eq!(
        app.pair_operator(&printed, "AAAA-AAAA-AAAA"),
        Err(NodeError::PairingRejected)
    );
    assert!(app.operated_servers().is_empty());
    assert!(matches!(
        app.pair_operator("not an address", &code),
        Err(NodeError::NotALink { .. })
    ));
    let paired = app.pair_operator(&printed, &code).unwrap();
    assert_eq!(paired.id, key.to_string());
    assert_eq!(paired.address, "127.0.0.1");
    assert_eq!(paired.link, link);
    assert_eq!(app.operated_servers(), vec![paired.clone()]);

    // The server as it is: no name, nobody hosted, no invites.
    let id = paired.id.clone();
    let overview = app.operator_overview(&id).unwrap();
    assert_eq!(
        (overview.name.as_str(), overview.contact.as_str()),
        ("", "")
    );
    assert!(overview.artists.is_empty() && overview.invites.is_empty());

    // What it says of itself; a contact that is none is refused here.
    let profile = |contact: &str| ServerProfileInput {
        name: "TEST Server".to_owned(),
        description: "For tests.".to_owned(),
        contact: contact.to_owned(),
    };
    assert!(matches!(
        app.set_server_profile(&id, profile("nobody")),
        Err(NodeError::Invalid { .. })
    ));
    let overview = app
        .set_server_profile(&id, profile("notices@example.org"))
        .unwrap();
    assert_eq!(overview.name, "TEST Server");
    assert_eq!(overview.contact, "notices@example.org");
    assert_eq!(
        server.server_profile().unwrap().contact,
        "mailto:notices@example.org"
    );

    // An invite, as a link the artist's device can use.
    let invite = app.create_invite(&id, "TEST friend", 14).unwrap();
    assert!(
        invite.link.starts_with(&format!("{link}#invite=")),
        "{}",
        invite.link
    );
    let overview = app.operator_overview(&id).unwrap();
    assert_eq!(overview.invites.len(), 1);
    assert_eq!(overview.invites[0].id, invite.id);
    assert_eq!(overview.invites[0].note, "TEST friend");
    assert!(!overview.invites[0].lapsed && overview.invites[0].used_by.is_none());
    let parsed: InviteLink = invite.link.parse().unwrap();
    runtime.block_on(async {
        device
            .redeem_invite(&server.addr(), &parsed.token, artist)
            .await
            .unwrap();
        server.process_origin_work().await.unwrap();
    });
    let overview = app.operator_overview(&id).unwrap();
    assert_eq!(overview.invites[0].used_by, Some(artist.to_string()));
    assert_eq!(overview.artists.len(), 1);
    assert_eq!(overview.artists[0].artist_id, artist.to_string());
    assert!(!overview.artists[0].name.is_empty());
    // A used one cannot be revoked; an open one can.
    assert_eq!(
        app.revoke_invite(&id, &invite.id),
        Err(NodeError::BadInvite)
    );
    assert_eq!(app.revoke_invite(&id, "zz"), Err(NodeError::BadInvite));
    let second = app.create_invite(&id, "", 1).unwrap();
    let overview = app.revoke_invite(&id, &second.id).unwrap();
    assert_eq!(overview.invites.len(), 1);
    // And the server's page, as any listener sees it, carries the name.
    let Ok(Opened::Server(seen)) = app.open_link(&link) else {
        panic!("the server's link did not open");
    };
    assert_eq!(seen.summary.name, "TEST Server");
    assert_eq!(seen.contact.as_deref(), Some("mailto:notices@example.org"));

    // After a restart the app still runs it, with the same key.
    drop(app);
    let app = RealNode::open_with(app_dir, false).unwrap();
    assert_eq!(app.operated_servers(), vec![paired]);
    assert_eq!(app.operator_overview(&id).unwrap().name, "TEST Server");

    // Reset on the server: the app is told so in words it can show.
    server.reset_operators().unwrap();
    assert_eq!(app.operator_overview(&id), Err(NodeError::NotOperator));

    drop(app);
    runtime.block_on(async {
        device.shutdown().await;
        server.shutdown().await;
    });
}

#[test]
fn an_artist_is_made_in_the_app_writes_down_the_words_and_joins_by_invite() {
    use supersonic_core::link::InviteLink;
    use supersonic_core::operator::{Answer, Request};
    use supersonic_core::recovery_words::RecoveryWords;
    use supersonic_desktop_backend::contract::NodeError;

    let tmp = tempfile::tempdir().unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let clock = TestClock::at(now);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    // A server, and an operator who makes invites.
    let (server, operator) = runtime.block_on(async {
        let server = open(&tmp.path().join("server"), &clock).await;
        let operator = open(&tmp.path().join("operator"), &clock).await;
        let code = server.offer_operator();
        operator.pair_operator(&server.addr(), &code).await.unwrap();
        (server, operator)
    });
    let invite = || {
        let made = runtime.block_on(operator.ask_server(
            &server.addr(),
            Request::CreateInvite {
                note: String::new(),
                quota_bytes: 0,
                ttl_secs: 3600,
            },
        ));
        let Ok(Answer::Invite { token, .. }) = made else {
            panic!("no invite: {made:?}");
        };
        let port = server.addr().direct()[0].port();
        let key = server.addr().id();
        format!(
            "https://127.0.0.1/s/{key}?udp={port}#invite={}",
            supersonic_core::types::Blake3Hash::from_bytes(token)
        )
    };
    let link = invite();
    assert!(link.parse::<InviteLink>().is_ok());

    let app_dir = tmp.path().join("app");
    let mut app = RealNode::open_with(app_dir.clone(), false).unwrap();
    assert!(!app.identity().exists);
    assert_eq!(app.export_recovery_backup(), Err(NodeError::NoIdentity));
    assert_eq!(app.join_server(&link), Err(NodeError::NoIdentity));
    assert!(matches!(
        app.create_identity("  "),
        Err(NodeError::Invalid { .. })
    ));

    // Made: there is an artist with that name, and twelve words.
    let made = app.create_identity("TEST Artist").unwrap();
    assert!(made.exists && !made.backup_confirmed);
    assert_eq!(made.name.as_deref(), Some("TEST Artist"));
    assert_eq!(
        app.create_identity("Another"),
        Err(NodeError::IdentityExists)
    );
    let backup = app.export_recovery_backup().unwrap();
    assert_eq!(backup.words.len(), 12);
    assert_eq!(backup.artist_id, made.artist_id.clone().unwrap());
    assert_eq!(backup.check_positions.len(), 3);
    // They are the recovery key: the words give the key in the genesis.
    let words = RecoveryWords::parse(&backup.words.join(" ")).unwrap();
    let recovery = SecretKey::from_seed(*words.seed()).public();
    // Kept owner-readable until confirmed, and the same when asked again.
    let pending = app_dir.join("recovery-pending");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&pending).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert_eq!(app.export_recovery_backup().unwrap(), backup);

    // Nothing goes out before the words are written down.
    assert_eq!(app.join_server(&link), Err(NodeError::BackupRequired));
    let wrong = vec!["zoo".to_owned(); 3];
    assert_eq!(
        app.confirm_recovery_backup(&wrong),
        Err(NodeError::BackupCheckFailed)
    );
    // After a restart the words are still to be confirmed.
    drop(app);
    let mut app = RealNode::open_with(app_dir.clone(), false).unwrap();
    assert!(app.identity().exists && !app.identity().backup_confirmed);
    assert_eq!(app.export_recovery_backup().unwrap(), backup);
    let asked: Vec<String> = backup
        .check_positions
        .iter()
        .map(|place| backup.words[*place as usize - 1].to_uppercase())
        .collect();
    assert!(
        app.confirm_recovery_backup(&asked)
            .unwrap()
            .backup_confirmed
    );
    // Now they are nowhere on this computer, and are not shown again.
    assert!(!pending.exists());
    assert!(matches!(
        app.export_recovery_backup(),
        Err(NodeError::Busy { .. })
    ));
    for entry in std::fs::read_dir(&app_dir).unwrap().flatten() {
        if entry.path().is_file() {
            let text = std::fs::read(entry.path()).unwrap();
            let text = String::from_utf8_lossy(&text);
            assert!(!text.contains(&backup.words[0..3].join(" ")), "{entry:?}");
        }
    }

    // Joining: not with a server's plain link, not with a used invite.
    assert!(!app.origin_status().paired);
    let plain = link.split('#').next().unwrap();
    assert!(matches!(
        app.join_server(plain),
        Err(NodeError::NotALink { .. })
    ));
    let status = app.join_server(&link).unwrap();
    assert!(status.paired && status.online, "{status:?}");
    assert_eq!(status.name.as_deref(), Some("127.0.0.1"));
    assert_eq!(app.join_server(&link), Err(NodeError::BadInvite));
    // The server knows the artist, by the right keys.
    let artist = runtime.block_on(async {
        server.process_origin_work().await.unwrap();
        let paired = server.paired_artists();
        assert_eq!(paired.len(), 1);
        server.artist(&paired[0]).unwrap()
    });
    assert_eq!(artist.artist_id().to_string(), backup.artist_id);
    assert_eq!(artist.genesis().genesis().recovery_key, recovery);
    assert_eq!(artist.head().unwrap().profile().name, "TEST Artist");
    // The artist's profile names the server, so listeners find it.
    assert_eq!(artist.head().unwrap().profile().origins.len(), 1);
    // The token is not kept: only the server's link is.
    let joined = std::fs::read_to_string(app_dir.join("joined")).unwrap();
    assert_eq!(joined.trim(), plain);
    // The artist follows their own server.
    assert!(app.library().servers.iter().any(|server| server.added));

    // After a restart: still the artist, still joined.
    drop(app);
    let app = RealNode::open_with(app_dir, false).unwrap();
    assert!(app.identity().backup_confirmed);
    assert!(app.origin_status().paired);

    drop(app);
    runtime.block_on(async {
        operator.shutdown().await;
        server.shutdown().await;
    });
}

/// The whole pipeline on one machine: an operator's server, an artist
/// made in the app who joins by invite and publishes a folder, and a
/// listener who finds the release on the server. Needs ffmpeg.
#[test]
fn an_album_is_published_from_a_folder_and_a_listener_finds_it_on_the_server() {
    use std::process::Command;
    use supersonic_core::operator::{Answer, Request};
    use supersonic_desktop_backend::contract::{
        DraftInput, NodeError, NodeEvent, PublishStage, ReleaseKind, ReleaseState,
    };

    let tmp = tempfile::tempdir().unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let clock = TestClock::at(now);
    let runtime = tokio::runtime::Runtime::new().unwrap();

    // A folder of masters, tagged, with a cover beside them.
    let folder = tmp.path().join("TEST Harbour EP");
    std::fs::create_dir_all(&folder).unwrap();
    let ffmpeg = |args: &[&str]| {
        let status = Command::new("ffmpeg")
            .args(["-y", "-v", "error"])
            .args(args)
            .status()
            .expect("ffmpeg runs");
        assert!(status.success(), "{args:?}");
    };
    let at = |name: &str| folder.join(name).to_string_lossy().into_owned();
    for (file, title, track, hz) in [
        ("b.flac", "TEST First", "1", "330"),
        ("a.flac", "TEST Second", "2", "440"),
    ] {
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency={hz}:duration=2"),
            "-ac",
            "2",
            "-ar",
            "48000",
            "-metadata",
            &format!("title={title}"),
            "-metadata",
            &format!("track={track}"),
            "-metadata",
            "album=TEST Harbour",
            &at(file),
        ]);
    }
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=red:s=64x64",
        "-frames:v",
        "1",
        &at("cover.png"),
    ]);

    // The server, run by an operator's node, which makes one invite.
    let server = runtime.block_on(open(&tmp.path().join("server"), &clock));
    let port = server.addr().direct()[0].port();
    let key = server.addr().id();
    let link = format!("https://127.0.0.1/s/{key}?udp={port}");
    let invite = runtime.block_on(async {
        let operator = open(&tmp.path().join("operator"), &clock).await;
        let code = server.offer_operator();
        operator.pair_operator(&server.addr(), &code).await.unwrap();
        let made = operator
            .ask_server(
                &server.addr(),
                Request::CreateInvite {
                    note: String::new(),
                    quota_bytes: 0,
                    ttl_secs: 3600,
                },
            )
            .await;
        let Ok(Answer::Invite { token, .. }) = made else {
            panic!("no invite: {made:?}");
        };
        operator.shutdown().await;
        format!(
            "{link}#invite={}",
            supersonic_core::types::Blake3Hash::from_bytes(token)
        )
    });
    // The server does its work as a service does: all the time.
    let serving = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let server = std::sync::Arc::new(server);
    let worker = {
        let (server, serving) = (server.clone(), serving.clone());
        runtime.spawn(async move {
            while serving.load(std::sync::atomic::Ordering::Relaxed) {
                server.process_origin_work().await.ok();
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
    };

    // The artist's app.
    let app_dir = tmp.path().join("artist");
    let mut app = RealNode::open_with(app_dir.clone(), false).unwrap();
    let read = app.read_folder(&folder.to_string_lossy()).unwrap();
    // Before there is an artist a folder can be looked at, not drafted.
    assert_eq!(
        app.create_draft(read.input.clone()),
        Err(NodeError::NoIdentity)
    );
    app.create_identity("TEST Artist").unwrap();
    let backup = app.export_recovery_backup().unwrap();
    let asked: Vec<String> = backup
        .check_positions
        .iter()
        .map(|place| backup.words[*place as usize - 1].clone())
        .collect();
    app.confirm_recovery_backup(&asked).unwrap();

    // The folder as a draft: album tag, tag order, the cover file.
    assert_eq!(read.input.title, "TEST Harbour");
    assert_eq!(read.input.kind, ReleaseKind::Single);
    let titles: Vec<&str> = read.input.tracks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["TEST First", "TEST Second"]);
    assert_eq!(
        read.input.artwork_path.as_deref(),
        Some(at("cover.png").as_str())
    );
    assert!(read.lossy.is_empty());
    assert!(matches!(
        app.read_folder("/no/such/folder"),
        Err(NodeError::NotFound { .. })
    ));

    // Not joined yet: the draft says so and does not go out.
    let input = DraftInput {
        kind: ReleaseKind::Ep,
        note: "  TEST: recorded in a week.\r\nThank you.  ".into(),
        ..read.input
    };
    let draft = app.create_draft(input.clone()).unwrap();
    let validation = app.validate_draft(&draft.id).unwrap();
    assert!(!validation.ok);
    assert!(validation.problems.iter().any(|p| p.field == "origin"));
    assert!(matches!(
        app.publish_draft(&draft.id),
        Err(NodeError::Invalid { .. })
    ));
    // The draft is still there after a restart.
    drop(app);
    let mut app = RealNode::open_with(app_dir.clone(), false).unwrap();
    assert!(app.validate_draft(&draft.id).is_ok());

    assert!(app.join_server(&invite).unwrap().online);
    let validation = app.validate_draft(&draft.id).unwrap();
    assert!(validation.ok, "{:?}", validation.problems);

    // The artist says who they are: all of it optional, none of it
    // there to begin with. What cannot be signed is said, per field.
    assert_eq!(app.artist_page().unwrap(), ArtistPage::default());
    let a_link = |label: &str, url: &str, kind| SupportLink {
        label: label.into(),
        url: url.into(),
        kind,
    };
    let gig = |date: &str, venue: &str, city: &str, url: &str| Gig {
        date: date.into(),
        venue: venue.into(),
        city: city.into(),
        url: url.into(),
    };
    let Err(NodeError::Invalid { problems }) = app.set_artist_page(ArtistPage {
        about: String::new(),
        links: vec![a_link("Shop", "http://shop.example/", LinkKind::Support)],
        gigs: vec![gig("14.3.2099", "", "", "")],
    }) else {
        panic!("a page that cannot be signed was taken");
    };
    let fields: Vec<&str> = problems.iter().map(|p| p.field.as_str()).collect();
    assert_eq!(fields, ["links.0.url", "gigs.0.date", "gigs.0.venue"]);
    assert_eq!(app.artist_page().unwrap(), ArtistPage::default());
    let page = ArtistPage {
        about: "TEST: from the north.\nPlays what the weather suggests.".into(),
        links: vec![
            a_link("Shop", "https://shop.example/test", LinkKind::Support),
            a_link(
                "Newsletter",
                "https://letter.example/test",
                LinkKind::Social,
            ),
        ],
        gigs: vec![
            gig(
                "2099-04-02",
                "TEST Hall",
                "Testville",
                "https://tickets.example/1",
            ),
            gig("2001-01-01", "Long ago", "", ""),
            gig("2099-03-14", "A living room", "", ""),
        ],
    };
    assert_eq!(app.set_artist_page(page.clone()).unwrap(), page);

    // Published: through the stages, in order, to done.
    app.publish_draft(&draft.id).unwrap();
    assert!(matches!(
        app.update_draft(&draft.id, input.clone()),
        Err(NodeError::Busy { .. })
    ));
    let mut stages = Vec::new();
    let mut release = None;
    let started = Instant::now();
    while release.is_none() {
        assert!(started.elapsed() < Duration::from_secs(120), "{stages:?}");
        std::thread::sleep(Duration::from_millis(50));
        app.tick(50);
        for event in app.take_events() {
            match event {
                NodeEvent::PublishProgress(progress) => {
                    if stages.last() != Some(&progress.stage) {
                        stages.push(progress.stage);
                    }
                    release = release.or(progress.release_id);
                }
                NodeEvent::PublishFailed(failed) => panic!("{failed:?}"),
                _ => {}
            }
        }
    }
    assert_eq!(
        stages,
        [
            PublishStage::Encoding,
            PublishStage::Hashing,
            PublishStage::Signing,
            PublishStage::Pushing,
            PublishStage::Done
        ]
    );
    let release = release.unwrap();
    // The draft became a release of the artist's own, out now.
    assert!(matches!(
        app.validate_draft(&draft.id),
        Err(NodeError::NotFound { .. })
    ));
    let own = app.library().own_releases;
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].id, release);
    assert_eq!(own[0].title, "TEST Harbour");
    assert_eq!(own[0].state, ReleaseState::Live);
    assert_eq!(app.origin_status().releases_served, 1);
    let details = app.release(&release).unwrap();
    let tracks: Vec<&str> = details.tracks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(tracks, ["TEST First", "TEST Second"]);
    // The page is still what was saved, after a restart too: it is in
    // the signed profile, not beside it.
    assert_eq!(app.artist_page().unwrap(), page);

    // The artist goes away. A listener who has only the server's link
    // finds the release there, and the audio comes from the server.
    // (The test server's clock stands still at the start of the test,
    // and the release is dated when it was signed, after that: moved
    // on, as a real clock would have.)
    clock.set(now + 3600);
    drop(app);
    let mut listener = RealNode::open_with(tmp.path().join("listener"), false).unwrap();
    let seen = listener.add_server(&link).unwrap();
    assert_eq!(seen.releases.len(), 1);
    assert_eq!(seen.releases[0].title, "TEST Harbour");
    assert_eq!(seen.releases[0].artist_name, "TEST Artist");
    assert!(!seen.releases[0].own);
    let front = listener.front_page();
    assert!(
        front.from_servers.iter().any(|r| r.id == release),
        "{front:?}"
    );
    // The artist's voice came with it: the note on the release, and on
    // the artist's page the text, the links by kind, and the gigs still
    // to come, soonest first.
    let details = listener.release(&release).unwrap();
    assert_eq!(
        details.liner_notes.as_deref(),
        Some("TEST: recorded in a week.\nThank you.")
    );
    assert_eq!(details.support_links, page.links);
    let artist = listener.artist(&details.summary.artist_id).unwrap();
    assert_eq!(artist.bio.as_deref(), Some(page.about.as_str()));
    assert_eq!(artist.support_links, page.links);
    let venues: Vec<&str> = artist.gigs.iter().map(|g| g.venue.as_str()).collect();
    assert_eq!(venues, ["A living room", "TEST Hall"]);
    listener.play(&release, 0).unwrap();
    until("the listener has the first track from the server", || {
        listener.tick(50);
        listener
            .release(&release)
            .is_ok_and(|details| details.tracks[0].held)
    });

    drop(listener);
    serving.store(false, std::sync::atomic::Ordering::Relaxed);
    runtime.block_on(async {
        worker.await.ok();
        server.shutdown().await;
    });
}
