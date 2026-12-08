//! A listener's node replaces its network identity when it is a week old
//! (ADR 0021); an origin's stays.
//!
//! All keys here are TEST-ONLY, derived from fixed public seeds.

mod common;

use common::*;
use supersonic_node::{Node, NodeConfig, Role, DEFAULT_KEY_ROTATION_SECS};

const DAY: u64 = 24 * 60 * 60;

#[tokio::test(flavor = "multi_thread")]
async fn a_listeners_identity_lasts_a_week_and_an_origins_stays() {
    assert_eq!(DEFAULT_KEY_ROTATION_SECS, 7 * DAY);
    let tmp = tempfile::tempdir().unwrap();
    let start = RELEASE_AT + 10;
    let clock = TestClock::at(start);
    let release = make_release(&tmp.path().join("src"), RELEASE_AT);
    let hash = release.manifest.hash();
    let artist_node = origin(&tmp.path().join("origin"), &clock, &release).await;
    let origin_id = artist_node.addr().id();

    let listener = open(&tmp.path().join("listener"), &clock).await;
    let first = listener.addr().id();
    listener
        .fetch(hash, &[artist_node.addr()], 128_000, &mut |_| {})
        .await
        .unwrap();
    listener.shutdown().await;

    // Six days on: the same identity.
    clock.set(start + 7 * DAY - 1);
    let listener = open(&tmp.path().join("listener"), &clock).await;
    assert_eq!(listener.addr().id(), first);
    listener.shutdown().await;

    // A week on: a new one. What the node holds is untouched.
    clock.set(start + 7 * DAY);
    let listener = open(&tmp.path().join("listener"), &clock).await;
    let second = listener.addr().id();
    assert_ne!(second, first);
    assert!(listener.copy_state(hash, 128_000).is_some());
    listener.shutdown().await;

    // The week counts from the new identity, not the first.
    clock.set(start + 13 * DAY);
    let listener = open(&tmp.path().join("listener"), &clock).await;
    assert_eq!(listener.addr().id(), second);
    listener.shutdown().await;

    // A clock that went backwards does not make an identity due.
    clock.set(start);
    let listener = open(&tmp.path().join("listener"), &clock).await;
    assert_eq!(listener.addr().id(), second);
    listener.shutdown().await;

    // The node that holds the artist's key is an origin: its address is in
    // the artist's profile, and it keeps its identity.
    artist_node.shutdown().await;
    clock.set(start + 400 * DAY);
    let artist_node = open(&tmp.path().join("origin"), &clock).await;
    assert_eq!(artist_node.addr().id(), origin_id);
    artist_node.shutdown().await;

    // A server keeps its key from its first start, before anyone has
    // paired with it or listed it: a mirror that a friend runs would
    // otherwise be gone from every profile that names it after a week.
    // The data directory remembers what it was made, so a later start
    // that says nothing keeps the key too.
    for role in [Role::Origin, Role::Mirror] {
        clock.set(start);
        let dir = tmp.path().join(role.name());
        let server = open_as(&dir, &clock, Some(role)).await;
        let id = server.addr().id();
        assert_eq!(server.role(), role);
        server.shutdown().await;
        clock.set(start + 8 * DAY);
        let server = open_as(&dir, &clock, None).await;
        assert_eq!((server.role(), server.addr().id()), (role, id));
        server.shutdown().await;
        clock.set(start + 400 * DAY);
        let server = open_as(&dir, &clock, None).await;
        assert_eq!(server.addr().id(), id);
        server.shutdown().await;
    }
    // A role file that names no role stops the node from starting: as a
    // listener it would replace the key.
    let dir = tmp.path().join("origin");
    std::fs::write(dir.join("role"), "orign\n").unwrap();
    assert!(Node::open(NodeConfig::new(&dir)).await.is_err());

    // Rotation switched off.
    clock.set(start);
    let fixed = open_rotating(&tmp.path().join("fixed"), &clock, 0).await;
    let id = fixed.addr().id();
    fixed.shutdown().await;
    clock.set(start + 400 * DAY);
    let fixed = open_rotating(&tmp.path().join("fixed"), &clock, 0).await;
    assert_eq!(fixed.addr().id(), id);
    fixed.shutdown().await;
}

async fn open_as(dir: &std::path::Path, clock: &TestClock, role: Option<Role>) -> Node {
    let clock = clock.clone();
    Node::open(NodeConfig {
        role,
        clock: clock.as_clock(),
        gc_interval: std::time::Duration::from_millis(100),
        ..NodeConfig::new(dir)
    })
    .await
    .unwrap()
}
