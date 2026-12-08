//! What the desktop UI talks to.
//!
//! [`contract`] is the boundary: its types, and the [`contract::Node`]
//! trait behind it. [`mock`] is a node that is not there. [`dispatch`]
//! calls a node by command name with JSON. With the `test-bridge`
//! feature, which the app never enables, `bridge` serves that over HTTP
//! on this machine so that tests and a plain browser can use the same
//! mock the app does.

#[cfg(feature = "test-bridge")]
pub mod bridge;
pub mod contract;
pub mod dispatch;
pub mod mock;

use contract::Node;

/// The node the app runs on, chosen by the environment.
///
/// `SUPERSONIC_NODE` is `mock` (the default) or `real`, which is not
/// built yet. `SUPERSONIC_MOCK_START` is `artist` (the default) or
/// `listener`.
pub fn node_from_env() -> Result<Box<dyn Node>, String> {
    let which = std::env::var("SUPERSONIC_NODE").unwrap_or_else(|_| "mock".into());
    match which.as_str() {
        "mock" => {
            let start = std::env::var("SUPERSONIC_MOCK_START").unwrap_or_else(|_| "artist".into());
            let start = match start.as_str() {
                "artist" => mock::Start::Artist,
                "listener" => mock::Start::Listener,
                other => return Err(format!("SUPERSONIC_MOCK_START: unknown start {other:?}")),
            };
            Ok(Box::new(mock::Mock::new(start)))
        }
        "real" => Err("SUPERSONIC_NODE=real: the real node is not wired in yet".into()),
        other => Err(format!("SUPERSONIC_NODE: unknown node {other:?}")),
    }
}
