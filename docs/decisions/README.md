# Decisions

One short ADR per non-obvious decision. Copy `0000-template.md` to
`NNNN-title.md` with the next free number. ADRs are not edited after they are
accepted; a later ADR supersedes an earlier one.

| # | Title | Status |
|---|---|---|
| [0001](0001-crate-naming-and-toolchain.md) | Crate naming and pinned toolchain | accepted |
| [0002](0002-canonical-cbor.md) | Canonical CBOR with our own small codec | accepted |
| [0003](0003-signing-and-domain-tags.md) | Ed25519 strict verification and domain tags | accepted |
| [0004](0004-time-is-an-input.md) | Time is an input to core | accepted |
| [0005](0005-release-identity-versions-revocation.md) | Release identity, version ordering and revocation scope | accepted |
| [0006](0006-revocation-grace-period.md) | Revocation grace period: 24 hours | accepted |
| [0007](0007-chunk-verification.md) | 16 KiB verification chunks on the BLAKE3 tree | accepted |
| [0008](0008-licensing.md) | Licensing | accepted |
| [0009](0009-encrypted-pre-seeding.md) | Encrypted pre-seeding | proposed |
| [0010](0010-iroh-blobs-replaceable-transport.md) | iroh-blobs as a replaceable transport | accepted |
| [0011](0011-ingest-ffmpeg-and-gain.md) | Ingest with ffmpeg; gain reference −23 LUFS | accepted |
| [0012](0012-node-serve-gate-and-interim-revocation-check.md) | Node serve gate and interim revocation check | accepted |
| [0013](0013-untrusted-manifests-and-hard-limits.md) | Manifests are untrusted input: hard limits and `artwork.size` | accepted |
| [0014](0014-signed-revocation-status.md) | Signed revocation status statements from several signers | proposed |
| [0015](0015-keys-on-disk-and-in-memory.md) | Keys on disk and in memory | accepted |
| [0016](0016-simulator-model.md) | The simulator: what it runs, what it assumes | accepted |
| [0017](0017-rotatable-artist-identity.md) | Artist identity that survives a lost or stolen key | accepted |
| [0018](0018-manifest-additions-before-freeze.md) | Manifest additions before the v0 freeze | accepted |
| [0019](0019-desktop-app-on-a-contract.md) | The desktop app is built on a contract, against a mock | accepted |
| [0020](0020-finding-holders-and-fetching.md) | Finding holders and fetching, after M3 | accepted |
| [0021](0021-per-artist-device-identifiers.md) | Per-artist device identifiers: one device key, rotated weekly | accepted |
| [0022](0022-origins-without-keys-and-pairing.md) | An origin holds no key; the artist's device pairs with it | accepted |
| [0023](0023-static-web-origins.md) | Static web origins | proposed |
| [0024](0024-catalogues-and-picks-lists.md) | Catalogues and picks lists instead of a central index | accepted |
| [0025](0025-our-own-transfer-layer.md) | Our own transfer layer in place of iroh-blobs | accepted |
| [0026](0026-fair-sharing-on-shared-origins.md) | Fair sharing on an origin that serves many artists | proposed |
| [0027](0027-playback-in-the-desktop-app.md) | Playback in the desktop app: native, in Rust | accepted |
| [0028](0028-a-central-index.md) | A central index, built from origins' catalogues | proposed |
| [0029](0029-artists-servers-and-releases.md) | Artists, servers and releases: who lets what in | accepted |
