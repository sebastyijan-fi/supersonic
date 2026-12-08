//! Serves a mock node over HTTP on this machine, for tests and for
//! running the UI in a plain browser.
//!
//! `supersonic-desktop-bridge [--manual-clock] [--listener]`
//!
//! Built only with the `test-bridge` feature, and never in release.

use supersonic_desktop_backend::bridge::Bridge;
use supersonic_desktop_backend::mock::{Mock, Start};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start = if args.iter().any(|arg| arg == "--listener") {
        Start::Listener
    } else {
        Start::Artist
    };
    let bridge = match Bridge::bind(Box::new(Mock::new(start))) {
        Ok(bridge) => bridge,
        Err(error) => {
            eprintln!("cannot listen: {error}");
            std::process::exit(1);
        }
    };
    // Whoever started this reads the address and the token from the
    // first line. The second is for a person: the page to open.
    let (port, token) = (bridge.port(), bridge.token().to_string());
    println!("listening on http://127.0.0.1:{port} token {token}");
    println!(
        "with `npm run dev` running, open \
         http://localhost:1420/?bridge=http://127.0.0.1:{port}&token={token}"
    );
    bridge.serve(args.iter().any(|arg| arg == "--manual-clock"));
}
