# Supersonic

A decentralized music streaming protocol and product. Artists sign their
releases, listeners form a peer-to-peer mesh that serves them, and each
listener's subscription is split only among the artists that listener played.

Supersonic is a hybrid: content delivery is peer-to-peer; accounts, the
release index, the play ledger and payments are central.

## Layout

```
crates/
  core/     manifest, hashing, signing, state machines, topology, fetch logic (no I/O)
  net/      iroh integration: endpoints, blob transfer, gossip
  node/     peer runtime (core + net + storage)
  sim/      simulator running the real core over a simulated network and clock
  ingest/   lossless -> Opus renditions, loudness, hashing, manifest build
  server/   axum API: accounts, release index, play ledger, settlement
  ffi/      bindings for the mobile app
apps/
  mobile/   Expo app
  desktop/  Tauri supporter node
  cli/      developer tool
docs/
  spec/       protocol specification
  decisions/  ADRs
```

## Development

Requires [rustup](https://rustup.rs); the toolchain in `rust-toolchain.toml`
is installed automatically.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p supersonic-cli
```

## Status

Milestone M1 (core: manifests, signing, state machines). See `docs/spec` for the protocol and
`docs/decisions` for the reasoning behind non-obvious choices.

## License

The licensing is split so that the protocol can be implemented by anyone,
while the service built on it stays open (ADR 0008).

| Part | License |
|---|---|
| `crates/core`, `crates/net`, `crates/node`, `crates/ffi` | MIT OR Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)) |
| `crates/server`, `crates/sim`, `crates/ingest`, `apps/*` | AGPL-3.0-only ([LICENSE-AGPL](LICENSE-AGPL)) |
| `docs/` (specification and decision records) | CC BY 4.0 ([docs/LICENSE](docs/LICENSE)) |

The protocol libraries are permissive: embed them in any client or node. The
backend, the simulator, the ingest tool and the apps are copyleft: if you run
a modified version as a network service, you must offer its source to its
users. The documentation may be shared and adapted with attribution.

Contributions are welcome under the Developer Certificate of Origin: see
[CONTRIBUTING.md](CONTRIBUTING.md).

Permissively licensed crates never depend on AGPL crates.

"Supersonic" is a working name and may change before launch.
