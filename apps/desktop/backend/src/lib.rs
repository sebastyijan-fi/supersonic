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
#[cfg(feature = "real")]
pub mod real;

use contract::Node;

/// The node the app runs on, chosen by the environment.
///
/// `SUPERSONIC_NODE` is `mock` (the default) or `real` (for listening;
/// see `real`). `SUPERSONIC_MOCK_START` is `artist` (the default) or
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
        #[cfg(feature = "real")]
        "real" => {
            let dir = data_dir().ok_or("SUPERSONIC_NODE=real: set SUPERSONIC_DATA_DIR")?;
            Ok(Box::new(real::RealNode::open(dir)?))
        }
        #[cfg(not(feature = "real"))]
        "real" => Err("SUPERSONIC_NODE=real: this build has no real node".into()),
        other => Err(format!("SUPERSONIC_NODE: unknown node {other:?}")),
    }
}

/// Where the real node keeps what it holds: `SUPERSONIC_DATA_DIR`, or
/// `supersonic` in the user's data directory.
pub fn data_dir() -> Option<std::path::PathBuf> {
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(dir) = var("SUPERSONIC_DATA_DIR") {
        return Some(dir.into());
    }
    let base = match var("XDG_DATA_HOME") {
        Some(dir) => std::path::PathBuf::from(dir),
        None => std::path::PathBuf::from(var("HOME")?)
            .join(".local")
            .join("share"),
    };
    Some(base.join("supersonic"))
}
