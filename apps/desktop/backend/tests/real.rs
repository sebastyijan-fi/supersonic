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
    Held, Node as _, NodeError, NodeEvent, Opened, Quality,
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
