//! The mock keeps the contract: the flows the UI is built on.

use serde_json::json;
use supersonic_desktop_backend::contract::*;
use supersonic_desktop_backend::dispatch::{dispatch, COMMANDS};
use supersonic_desktop_backend::mock::{Mock, Start};

fn input() -> DraftInput {
    DraftInput {
        title: "Harbour".into(),
        kind: ReleaseKind::Single,
        credits: Vec::new(),
        release_at: None,
        artwork_path: Some("/music/harbour.png".into()),
        tracks: vec![DraftTrack {
            path: "/music/harbour.wav".into(),
            title: "Harbour".into(),
        }],
        note: String::new(),
    }
}

fn run(node: &mut Mock, ms: u64) -> Vec<NodeEvent> {
    for _ in 0..ms / 250 {
        node.tick(250);
    }
    node.take_events()
}

#[test]
fn a_listener_becomes_an_artist_and_publishes() {
    let mut node = Mock::new(Start::Listener);
    assert_eq!(node.create_draft(input()), Err(NodeError::NoIdentity));

    // An identity, and nothing published until its recovery key is
    // backed up.
    assert!(node.create_identity("  ").is_err());
    let identity = node.create_identity("Lumen Drift").unwrap();
    assert!(identity.exists && !identity.backup_confirmed);
    assert_eq!(
        node.create_identity("Again"),
        Err(NodeError::IdentityExists)
    );
    assert_eq!(node.create_draft(input()), Err(NodeError::BackupRequired));

    let backup = node.export_recovery_backup().unwrap();
    assert_eq!(backup.words.len(), 12);
    let wrong = vec!["a".to_string(), "b".into(), "c".into()];
    assert_eq!(
        node.confirm_recovery_backup(&wrong),
        Err(NodeError::BackupCheckFailed)
    );
    let right: Vec<String> = backup
        .check_positions
        .iter()
        .map(|&position| backup.words[position as usize - 1].to_uppercase())
        .collect();
    assert!(
        node.confirm_recovery_backup(&right)
            .unwrap()
            .backup_confirmed
    );
    // Shown until it is backed up, and never again.
    assert!(node.export_recovery_backup().is_err());

    // No server: the draft is refused, and says why.
    let draft = node.create_draft(input()).unwrap();
    let validation = node.validate_draft(&draft.id).unwrap();
    assert!(!validation.ok);
    assert!(validation.problems.iter().any(|p| p.field == "origin"));
    assert!(matches!(
        node.publish_draft(&draft.id),
        Err(NodeError::Invalid { .. })
    ));

    assert!(node.pair_origin("nope").is_err());
    assert_eq!(
        node.pair_origin("0000-0000"),
        Err(NodeError::PairingRejected)
    );
    assert!(node.pair_origin("abcd-1234").unwrap().online);
    assert!(node.validate_draft(&draft.id).unwrap().ok);

    node.take_events();
    node.publish_draft(&draft.id).unwrap();
    assert!(matches!(
        node.update_draft(&draft.id, input()),
        Err(NodeError::Busy { .. })
    ));
    let events = run(&mut node, 9000);
    let stages: Vec<PublishStage> = events
        .iter()
        .filter_map(|event| match event {
            NodeEvent::PublishProgress(progress) => Some(progress.stage),
            _ => None,
        })
        .collect();
    let mut in_order = stages.clone();
    in_order.dedup();
    assert_eq!(
        in_order,
        [
            PublishStage::Encoding,
            PublishStage::Hashing,
            PublishStage::Signing,
            PublishStage::Pushing,
            PublishStage::Done
        ]
    );
    assert!(events.contains(&NodeEvent::LibraryChanged));
    let library = node.library();
    assert_eq!(library.own_releases.len(), 1);
    assert_eq!(library.own_releases[0].title, "Harbour");
    assert_eq!(node.origin_status().releases_served, 1);
    // The draft is gone.
    assert!(node.validate_draft(&draft.id).is_err());
}

#[test]
fn a_draft_says_what_is_wrong_with_it() {
    let mut node = Mock::new(Start::Artist);
    let bad = DraftInput {
        title: " ".into(),
        artwork_path: Some("/a/cover.gif".into()),
        release_at: Some(0),
        tracks: vec![
            DraftTrack {
                path: "/a/one.mp3".into(),
                title: "One".into(),
            },
            DraftTrack {
                path: "/a/two.flac".into(),
                title: String::new(),
            },
            DraftTrack {
                path: "/a/two.flac".into(),
                title: "Two".into(),
            },
        ],
        ..input()
    };
    let draft = node.create_draft(bad).unwrap();
    let validation = node.validate_draft(&draft.id).unwrap();
    assert!(!validation.ok);
    let fields: Vec<&str> = validation
        .problems
        .iter()
        .map(|p| p.field.as_str())
        .collect();
    assert_eq!(
        fields,
        [
            "title",
            "artwork",
            "tracks.0",
            "tracks.1",
            "tracks.2",
            "releaseAt"
        ]
    );
    node.update_draft(&draft.id, input()).unwrap();
    assert_eq!(node.validate_draft(&draft.id).unwrap().problems, []);
    node.discard_draft(&draft.id).unwrap();
    assert!(node.discard_draft(&draft.id).is_err());
}

#[test]
fn a_publish_fails_when_the_server_goes_away() {
    let mut node = Mock::new(Start::Artist);
    // The fake server is silent from 50 s to 60 s.
    run(&mut node, 44_000);
    let draft = node.create_draft(input()).unwrap();
    node.publish_draft(&draft.id).unwrap();
    let events = run(&mut node, 10_000);
    assert!(events.iter().any(|event| matches!(
        event,
        NodeEvent::PublishFailed(PublishFailed {
            stage: PublishStage::Pushing,
            error: NodeError::OriginOffline,
            ..
        })
    )));
    assert!(events
        .iter()
        .any(|event| matches!(event, NodeEvent::Origin(status) if !status.online)));
    // The draft is kept, and warns while the server is away.
    let validation = node.validate_draft(&draft.id).unwrap();
    assert!(validation.ok);
    assert_eq!(validation.problems[0].severity, Severity::Warning);
    // Back again, and it goes through.
    run(&mut node, 10_000);
    assert!(node.origin_status().online);
    node.publish_draft(&draft.id).unwrap();
    let events = run(&mut node, 9000);
    assert!(events.iter().any(|event| matches!(
        event,
        NodeEvent::PublishProgress(PublishProgress {
            stage: PublishStage::Done,
            ..
        })
    )));
}

#[test]
fn playing_fetches_what_is_missing_and_says_from_where() {
    let mut node = Mock::new(Start::Listener);
    // Held already: plays at once, from the device.
    let state = node.play("aava-tidelines", 0).unwrap();
    assert_eq!(state.status, PlaybackStatus::Playing);
    assert_eq!(state.source, Some(Source::Device));
    assert!(state.has_next && !state.has_previous);
    let events = run(&mut node, 2000);
    assert!(events
        .iter()
        .any(|event| matches!(event, NodeEvent::Playback(state) if state.position_ms == 2000)));
    assert_eq!(node.pause().status, PlaybackStatus::Paused);
    run(&mut node, 2000);
    assert_eq!(node.playback().position_ms, 2000);
    assert_eq!(node.resume().status, PlaybackStatus::Playing);
    assert_eq!(node.seek(u64::MAX).position_ms, 214_000);
    // The end of a track is the start of the next.
    run(&mut node, 250);
    assert_eq!(node.playback().track.unwrap().track_index, 1);
    assert_eq!(node.next().track.unwrap().track_index, 2);
    assert_eq!(node.previous().track.unwrap().track_index, 1);
    assert_eq!(node.set_volume(250).volume, 100);

    // Not held: from the artist's server, loading first.
    node.take_events();
    let state = node.play("static-shortwave", 1).unwrap();
    assert_eq!(state.status, PlaybackStatus::Loading);
    assert_eq!(state.source, Some(Source::Origin));
    let events = run(&mut node, 6000);
    let fetches: Vec<&FetchProgress> = events
        .iter()
        .filter_map(|event| match event {
            NodeEvent::Fetch(fetch) => Some(fetch),
            _ => None,
        })
        .collect();
    assert!(fetches.iter().all(|fetch| fetch.source == Source::Origin));
    let last = fetches.last().unwrap();
    assert_eq!(last.bytes_done, last.bytes_total);
    assert!(node.release("static-shortwave").unwrap().tracks[1].held);
    let state = node.playback();
    assert_eq!(state.status, PlaybackStatus::Playing);
    assert_eq!(state.source, Some(Source::Device));

    assert!(node.play("nothing", 0).is_err());
    assert!(node.play("aava-tidelines", 99).is_err());
}

#[test]
fn pinning_and_limits() {
    let mut node = Mock::new(Start::Listener);
    assert_eq!(node.library().pinned_artists.len(), 2);
    assert!(!node.unpin_artist("artist-kivi").unwrap().pinned);
    assert_eq!(node.library().pinned_artists.len(), 1);
    assert!(node.pin_artist("artist-static").unwrap().pinned);
    assert!(node.release("static-shortwave").unwrap().artist_pinned);
    assert!(node.pin_artist("nobody").is_err());

    let mut limits = node.sharing_limits();
    limits.storage_cap_bytes = 5;
    limits.quiet_hours = Some(QuietHours {
        start_minute: 60,
        end_minute: 60,
    });
    let Err(NodeError::Invalid { problems }) = node.set_sharing_limits(limits.clone()) else {
        panic!("accepted");
    };
    assert_eq!(problems.len(), 2);
    // The mock's clock starts at noon: quiet hours around it pause
    // sharing.
    limits.storage_cap_bytes = 10_000_000_000;
    limits.quiet_hours = Some(QuietHours {
        start_minute: 11 * 60,
        end_minute: 13 * 60,
    });
    node.set_sharing_limits(limits.clone()).unwrap();
    let usage = node.sharing_usage();
    assert_eq!(usage.paused, Some(SharingPause::QuietHours));
    assert_eq!(usage.peers_connected, 0);
    // Across midnight, and not now.
    limits.quiet_hours = Some(QuietHours {
        start_minute: 23 * 60,
        end_minute: 7 * 60,
    });
    node.set_sharing_limits(limits.clone()).unwrap();
    assert_eq!(node.sharing_usage().paused, None);
    limits.monthly_upload_cap_bytes = 1;
    node.set_sharing_limits(limits).unwrap();
    assert_eq!(
        node.sharing_usage().paused,
        Some(SharingPause::UploadCapReached)
    );
}

/// A link to the mock's first server, `music.example`, and to something
/// on it. The keys and ids are the made-up ones the mock answers to.
fn music_example(path: &str) -> String {
    format!("https://music.example/s/{}{path}", "a".repeat(64))
}

#[test]
fn a_link_opens_a_release_or_a_server() {
    let mut node = Mock::new(Start::Listener);
    let aava = "a0".repeat(32);
    let tidelines = "e0".repeat(16);

    // A release link gives the release, whose page `release` shows.
    let link = music_example(&format!("/{aava}/{tidelines}"));
    assert_eq!(
        node.open_link(&link),
        Ok(Opened::Release("aava-tidelines".into()))
    );
    // As a person pastes it: spaces around, capitals, a trailing slash.
    let pasted = format!(
        "  HTTPS://Music.Example/s/{}/{}/{}/ ",
        "A".repeat(64),
        aava.to_uppercase(),
        tidelines.to_uppercase()
    );
    assert_eq!(
        node.open_link(&pasted),
        Ok(Opened::Release("aava-tidelines".into()))
    );

    // A server's link gives the server and what it lists, newest first,
    // and keeps nothing.
    let Ok(Opened::Server(server)) = node.open_link(&music_example("")) else {
        panic!("not a server");
    };
    assert_eq!(server.summary.name, "music.example");
    assert_eq!(server.summary.link, music_example(""));
    assert!(!server.summary.added);
    assert_eq!(
        (server.summary.artist_count, server.summary.release_count),
        (2, 3)
    );
    assert!(server.summary.last_answered.is_some());
    let titles: Vec<&str> = server.releases.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["First Frost", "Granite Sessions", "Tidelines"]);
    assert!(node.servers().is_empty());
    assert!(node.take_events().is_empty());

    // Not a link at all: the reason is the link parser's own.
    assert_eq!(
        node.open_link("music.example"),
        Err(NodeError::NotALink {
            message: "a link begins with https://".into()
        })
    );
    assert!(matches!(
        node.open_link("https://music.example/about"),
        Err(NodeError::NotALink { .. })
    ));
    // A server nobody knows, and the right key at the wrong host, do
    // not answer.
    let unknown = format!("https://music.example/s/{}", "c".repeat(64));
    assert_eq!(node.open_link(&unknown), Err(NodeError::OriginOffline));
    let elsewhere = format!("https://other.example/s/{}", "a".repeat(64));
    assert_eq!(node.open_link(&elsewhere), Err(NodeError::OriginOffline));
    // A release this server does not list: Shortwave is on the other.
    let shortwave = format!("/{}/{}", "a2".repeat(32), "e3".repeat(16));
    assert!(matches!(
        node.open_link(&music_example(&shortwave)),
        Err(NodeError::NotFound { .. })
    ));
    let radio = format!("https://radio.example/s/{}{shortwave}", "b".repeat(64));
    assert_eq!(
        node.open_link(&radio),
        Ok(Opened::Release("static-shortwave".into()))
    );
}

#[test]
fn a_server_is_added_and_removed() {
    let mut node = Mock::new(Start::Listener);
    let library = node.library();
    assert!(library.servers.is_empty() && library.listed_releases.is_empty());
    assert!(matches!(
        node.add_server("nope"),
        Err(NodeError::NotALink { .. })
    ));

    let added = node.add_server(&music_example("")).unwrap();
    assert!(added.summary.added);
    assert_eq!(node.take_events(), [NodeEvent::LibraryChanged]);
    // Adding one twice is adding it once.
    assert_eq!(node.add_server(&music_example("")), Ok(added.clone()));
    assert!(node.take_events().is_empty());

    let library = node.library();
    assert_eq!(library.servers, std::slice::from_ref(&added.summary));
    assert_eq!(library.listed_releases, added.releases);
    assert_eq!(node.servers(), library.servers);
    assert_eq!(node.server(&added.summary.id), Ok(added.clone()));
    // Opening its link again says that it is followed.
    assert_eq!(
        node.open_link(&music_example("")),
        Ok(Opened::Server(added.clone()))
    );

    // A second server: what both list, newest first.
    let radio = format!("https://radio.example/s/{}", "b".repeat(64));
    node.add_server(&radio).unwrap();
    let library = node.library();
    assert_eq!(library.servers.len(), 2);
    assert_eq!(library.listed_releases.len(), 4);
    assert_eq!(library.listed_releases[0].title, "Shortwave");
    node.take_events();

    // Removing one takes what it lists out of the library, and nothing
    // off this device.
    let held = library.held_releases;
    node.remove_server(&added.summary.id).unwrap();
    assert_eq!(node.take_events(), [NodeEvent::LibraryChanged]);
    let library = node.library();
    assert_eq!(library.servers.len(), 1);
    assert_eq!(library.listed_releases.len(), 1);
    assert_eq!(library.held_releases, held);
    assert!(matches!(
        node.server(&added.summary.id),
        Err(NodeError::NotFound { .. })
    ));
    assert!(matches!(
        node.remove_server(&added.summary.id),
        Err(NodeError::NotFound { .. })
    ));
}

#[test]
fn every_command_can_be_called_by_name() {
    let mut node = Mock::new(Start::Artist);
    for command in COMMANDS {
        let result = dispatch(&mut node, command, &json!({}));
        // Without arguments a command either works or says which
        // argument is wrong: it is never unknown.
        assert!(
            !matches!(&result, Err(NodeError::NotFound { what }) if what.starts_with("command")),
            "{command}"
        );
    }
    assert!(dispatch(&mut node, "no_such", &json!({})).is_err());
    let state = dispatch(
        &mut node,
        "play",
        &json!({"releaseId": "aava-tidelines", "trackIndex": 2}),
    )
    .unwrap();
    assert_eq!(state["track"]["title"], "Tidelines");
    assert_eq!(state["status"], "playing");

    let link = json!({"link": music_example("")});
    let opened = dispatch(&mut node, "open_link", &link).unwrap();
    assert_eq!(opened["type"], "server");
    assert_eq!(opened["data"]["summary"]["name"], "music.example");
    let added = dispatch(&mut node, "add_server", &link).unwrap();
    let id = json!({"id": added["summary"]["id"]});
    assert_eq!(
        dispatch(&mut node, "get_servers", &json!({})).unwrap()[0],
        added["summary"]
    );
    assert_eq!(dispatch(&mut node, "get_server", &id).unwrap(), added);
    dispatch(&mut node, "remove_server", &id).unwrap();
    assert_eq!(
        dispatch(&mut node, "get_servers", &json!({})).unwrap(),
        json!([])
    );
    assert_eq!(
        dispatch(&mut node, "open_link", &json!({"link": "nope"})).unwrap_err(),
        NodeError::NotALink {
            message: "a link begins with https://".into()
        }
    );
}
