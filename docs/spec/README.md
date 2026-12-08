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
| Artist identity | Ed25519 |
| Manifest encoding | Deterministic CBOR, signed and versioned |
| Updates and revocations | Gossip over iroh |
| Audio | Opus in Ogg, 64 kbps and 128 kbps renditions |
| Loudness | EBU R128 measured at ingest, stored as a gain value |

## Sections

| Section | File | Status |
|---|---|---|
| Threat model: what is trusted, and what never is | [`threats.md`](threats.md) | M2 |
| Encoding, signing, release manifest, revocation | [`manifest.md`](manifest.md) | M1, implemented |
| Content states (release, local copy), chunk verification | [`states.md`](states.md) | M1, implemented |
| Transfer and verified streaming | [`transfer.md`](transfer.md) | M2, implemented |
| Taste-topology mesh and fetch order | `mesh.md` | M3–M4 |
| Gossip: new versions and revocations | `gossip.md` | M4 |
| Plays and settlement | `settlement.md` | later: specified, not built at launch |

Sections not yet written follow the build brief until their milestone lands.

Not protocol, and kept here only so that it is written down: the boundary
between the desktop app's UI and its node, [`desktop-contract.md`](desktop-contract.md).

## Conventions

- The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.
- `PROTOCOL_VERSION` in `crates/core` is bumped on any incompatible change.
