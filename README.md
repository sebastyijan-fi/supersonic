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
cargo run -p supersonic-cli -- --help
```

Ingest (the artist side: `supersonic ingest` and `supersonic publish`) runs
[ffmpeg](https://ffmpeg.org) built with libopus, which must be on `PATH`
(`apt install ffmpeg`, `brew install ffmpeg`). Nothing else needs it.

## Two peers, one release

```sh
# Node A: the artist
supersonic --data-dir ./a keygen
supersonic --data-dir ./a publish --title "Demo" --artwork cover.png track1.flac track2.wav
supersonic --data-dir ./a seed          # prints the peer address and manifest hash

# Node B: a listener, in another terminal
supersonic --data-dir ./b fetch <manifest hash> --from <peer> --out ./fetched
```

Publishing the same title again makes the next version of the release.
`supersonic --data-dir ./a revoke <release id>` takes a release down for
good.

`fetch` verifies every chunk as it arrives, prints the time to first audio
and writes playable Ogg Opus files. `--from` may be repeated; a peer that
sends bad data is rejected and the fetch continues from the next one. By
default nodes connect directly and contact no third party, which works on one
machine or one network; `--public-relays` opts in to the public iroh relays.

## Status

Milestone M2 (two peers, one release: ingest, sign, seed, verified fetch). See `docs/spec` for the protocol and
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
