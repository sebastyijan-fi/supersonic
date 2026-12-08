//! Serves a mock node over HTTP on this machine, for tests and for
//! running the UI in a plain browser.
//!
//! `supersonic-desktop-bridge [--port N] [--manual-clock] [--listener]`

use supersonic_desktop_backend::bridge::Bridge;
use supersonic_desktop_backend::mock::{Mock, Start};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let port = args
        .iter()
        .position(|arg| arg == "--port")
        .and_then(|at| args.get(at + 1))
        .and_then(|port| port.parse().ok())
        .unwrap_or(0);
    let start = if args.iter().any(|arg| arg == "--listener") {
        Start::Listener
    } else {
        Start::Artist
    };
    let bridge = match Bridge::bind(Box::new(Mock::new(start)), port) {
        Ok(bridge) => bridge,
        Err(error) => {
            eprintln!("cannot listen: {error}");
            std::process::exit(1);
        }
    };
    // Whoever started this reads the port from the first line.
    println!("listening on http://127.0.0.1:{}", bridge.port());
    bridge.serve(args.iter().any(|arg| arg == "--manual-clock"));
}
