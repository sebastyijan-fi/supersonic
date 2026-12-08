# Supersonic

A decentralized music streaming protocol and product. Artists sign their
releases and serve them from an origin of their own; listeners form a
peer-to-peer mesh that carries most of the traffic.

Supersonic is a hybrid: content delivery is peer-to-peer; accounts and the
release index are central. The service hosts no audio and no artwork, and
does not collect what people listen to.

It launches free. The model it is designed towards, and does not claim
today, is a subscription in which each listener's payment is split only
among the artists that listener played.

## Layout

```
crates/
  core/     manifest, hashing, signing, state machines, topology, fetch logic (no I/O)
  net/      iroh integration: endpoints, blob transfer, gossip
  node/     peer runtime (core + net + storage)
  sim/      simulator running the real core over a simulated network and clock
  ingest/   lossless -> Opus renditions, loudness, hashing, manifest build
  server/   axum API: accounts, release index, artist verification, takedowns
  ffi/      bindings for the mobile app
apps/
  mobile/   Expo app
  desktop/  Tauri listener node that also seeds; the artist's publishing tool
  cli/      developer tool
packages/
  client-core/  TypeScript shared by the apps: node interface, state, validation
docs/
  spec/       protocol specification
  decisions/  ADRs
```

## Development

Requires [rustup](https://rustup.rs); the toolchain in `rust-toolchain.toml`
is installed automatically.

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -p supersonic-cli -- --help
```

The commands above cover everything but the desktop app's shell, which is
left out of the workspace's default members. On Linux that shell needs
the GTK and WebKit development packages (`-p supersonic-desktop`, or
anything run with `--workspace`):

```sh
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev \
  libjavascriptcoregtk-4.1-dev librsvg2-dev libayatana-appindicator3-dev
```

Ingest (the artist side: `supersonic ingest` and `supersonic publish`) runs
[ffmpeg](https://ffmpeg.org) built with libopus, which must be on `PATH`
(`apt install ffmpeg`, `brew install ffmpeg`). Nothing else needs it.

## Desktop app

The app runs against a mock node for now (ADR 0019); the boundary between
the two is in `docs/spec/desktop-contract.md`. Requires Node 24.

```sh
npm install
npm run tauri dev --workspace @supersonic/desktop   # the app
npm test                                            # frontend tests, against the Rust mock
npm run lint && npm run typecheck
```

`SUPERSONIC_MOCK_START=listener` starts it as someone who has never
published. To look at the UI in a plain browser, run `npm run dev` and
`npm run bridge` in `apps/desktop` and open the address the bridge
prints. The bridge is a test tool with a token of its own for each run;
it is not part of the app (`scripts/check-no-test-bridge.sh`).

## Two peers, one release

```sh
# Node A: the artist. keygen creates the identity: it stores the signing
# key and prints the recovery key once. Write the recovery key down.
supersonic --data-dir ./a keygen --name "Aava"
supersonic --data-dir ./a publish --title "Demo" --artwork cover.png track1.flac track2.wav
supersonic --data-dir ./a seed          # prints the peer address and manifest hash

# Node B: a listener, in another terminal
supersonic --data-dir ./b fetch <manifest hash> --from <peer> --out ./fetched
```

Publishing the same title again makes the next version of the release.
`supersonic --data-dir ./a revoke <release id>` takes a release down for
good.

An artist is an id, not a key: the signing key can be replaced, and a
stolen one cut off with the recovery key
([`docs/spec/identity.md`](docs/spec/identity.md)). The CLI does not have
commands for that yet.

`fetch` verifies every chunk as it arrives, prints the time to first audio
and writes playable Ogg Opus files. `--from` may be repeated; a peer that
sends bad data is rejected and the fetch continues from the next one. By
default nodes connect directly and contact no third party, which works on one
machine or one network; `--public-relays` opts in to the public iroh relays.

## Simulator

`supersonic-sim` runs the real protocol core for a thousand listeners and
five thousand artists over ninety simulated days, in about a minute and a
half (and 2.3 GB of memory):

```
cargo run --release -p supersonic-sim -- run   --scenario scenarios/default.txt --out sim-out
cargo run --release -p supersonic-sim -- suite --scenario scenarios/default.txt --out sim-out --jobs 3
cargo run --release -p supersonic-sim -- crowd
```

`run` writes `report.md`, `summary.csv`, `daily.csv` and `artists.csv`.
`suite` runs the baseline (the protocol as the node implements it today),
every proposed feature on its own, everything together, a sweep of how
many listeners run a desktop supporter node and checks on the main
assumptions, and writes a comparison (79 runs, about eighty minutes on
three cores). `crowd` is a separate, coarse model of release night.
`--set key=value` changes one setting; `supersonic-sim defaults` lists them
all. The same scenario always gives the same numbers.

The results of the M3 runs, and what they suggest, are in
[`docs/results/m3`](docs/results/m3/README.md). What the simulator assumes
is in [ADR 0016](docs/decisions/0016-simulator-model.md): read it before
quoting a number.

## Status

Milestone M3 (simulator). M2 gave two peers and one release: ingest, sign,
seed, verified fetch. See `docs/spec` for the protocol, `docs/decisions`
for the reasoning behind non-obvious choices and `docs/roadmap.md` for
what is planned.

## License

The licensing is split so that the protocol can be implemented by anyone,
while the service built on it stays open (ADR 0008).

| Part | License |
|---|---|
| `crates/core`, `crates/net`, `crates/node`, `crates/ffi` | MIT OR Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)) |
| `crates/server`, `crates/sim`, `crates/ingest`, `apps/*`, `packages/*` | AGPL-3.0-only ([LICENSE-AGPL](LICENSE-AGPL)) |
| `docs/` (specification and decision records) | CC BY 4.0 ([docs/LICENSE](docs/LICENSE)) |

The protocol libraries are permissive: embed them in any client or node. The
backend, the simulator, the ingest tool and the apps are copyleft: if you run
a modified version as a network service, you must offer its source to its
users. The documentation may be shared and adapted with attribution.

Contributions are welcome under the Developer Certificate of Origin: see
[CONTRIBUTING.md](CONTRIBUTING.md).

Permissively licensed crates never depend on AGPL crates.

"Supersonic" is a working name and may change before launch.
