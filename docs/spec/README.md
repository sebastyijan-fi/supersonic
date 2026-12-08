# Supersonic protocol specification

Status: **draft, protocol version 0**. Nothing here is stable yet.

This directory is the normative description of the Supersonic protocol. It is
kept in sync with the code: a commit that changes protocol behaviour updates
the spec in the same commit. Non-obvious choices are recorded as ADRs in
[`../decisions`](../decisions).

## Overview

Supersonic is a hybrid system.

- **Peer-to-peer:** content delivery. Listeners cache the releases they save
  and serve them to others; the artist's origin node is the source of last
  resort.
- **Central:** accounts, the release index, the play ledger and payments.

Everything is **fail-closed**: content that cannot be verified is neither
played nor served.

## Building blocks

| Concern | Choice |
|---|---|
| Transport | iroh 1.x (QUIC, peers addressed by public key) |
| Content verification | BLAKE3 verified streaming |
| Artist identity | An id fixed at creation; Ed25519 signing and recovery keys that can be replaced |
| Manifest encoding | Deterministic CBOR, signed and versioned |
| Updates and revocations | Gossip over iroh |
| Audio | Opus in Ogg, 64 kbps and 128 kbps renditions |
| Loudness | EBU R128 measured at ingest, stored as a gain value |

## Sections

| Section | File | Status |
|---|---|---|
| Threat model: what is trusted, and what never is | [`threats.md`](threats.md) | M2 |
| Encoding, signing, release manifest, revocation, extensions | [`manifest.md`](manifest.md) | M1, implemented; additions of ADR 0018 implemented |
| Artist identity: genesis, profiles, rotation and recovery | [`identity.md`](identity.md) | implemented (ADR 0017); withholding protection in M4 |
| Test vectors for every signed message | [`vectors-v0.txt`](vectors-v0.txt) | checked by `crates/core/tests/vectors.rs` |
| Content states (release, local copy), chunk verification | [`states.md`](states.md) | M1, implemented |
| Transfer and verified streaming | [`transfer.md`](transfer.md) | M2, implemented |
| Signed feeds; an origin's catalogue | [`feeds.md`](feeds.md) | head and catalogue implemented (ADR 0024); picks lists and HTTPS not |
| Links to an origin and to a release | [`links.md`](links.md) | implemented in the desktop app |
| Finding holders: announcements and lookups at an artist's origin | [`holders.md`](holders.md) | implemented (ADR 0020); per-artist identifiers open (ADR 0021) |
| Origins that hold no key, and pairing | [`origin.md`](origin.md) | implemented (ADR 0022) |
| Taste-topology mesh and fetch order | `mesh.md` | M3–M4 |
| Gossip: new versions and revocations | `gossip.md` | M4 |
| Plays and settlement | `settlement.md` | later: specified, not built at launch |

Sections not yet written follow the build brief until their milestone lands.

Not protocol, and kept here only so that it is written down: the boundary
between the desktop app's UI and its node, [`desktop-contract.md`](desktop-contract.md).

## Conventions

- The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.
- `PROTOCOL_VERSION` in `crates/core` is bumped on any incompatible change.
