//! `supersonic` developer CLI.
//!
//! Will grow the subcommands keygen, ingest, publish, seed, fetch and
//! play-to-file in milestone M2.

fn main() {
    println!(
        "supersonic {} (protocol v{})",
        env!("CARGO_PKG_VERSION"),
        supersonic_core::PROTOCOL_VERSION
    );
}
