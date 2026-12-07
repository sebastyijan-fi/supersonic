# 0002 — Canonical CBOR with our own small codec

- **Status:** accepted
- **Date:** 2026-12-07
- **Milestone:** M1

## Context

Manifests and revocations are signed, so every party must derive exactly the
same bytes from the same message. General-purpose CBOR libraries (ciborium,
minicbor, serde_cbor) encode whatever order and integer widths they are
given, and their decoders accept non-canonical input. Determinism would rest
on us never misusing them.

## Decision

`crates/core/src/cbor.rs` implements the RFC 8949 core deterministic encoding
for the small subset we need: integers, byte and text strings, arrays, and
maps with unsigned integer keys. No floats, tags or indefinite lengths.

- The encoder cannot produce a non-canonical encoding (maps are `BTreeMap`s).
- The decoder rejects everything that is not canonical, so
  `decode(b) == Ok(v)` implies `encode(v) == b`. A property test checks this
  on random and mutated input.
- Messages use small integer map keys (as COSE does), and unknown keys are
  rejected.
- Values that would naturally be floats are stored as scaled integers. The
  track gain is in hundredths of a dB.

## Alternatives

- **ciborium / minicbor plus discipline** — no library-level guarantee; a
  second canonicality check on decode would be needed anyway.
- **A canonical-by-construction format (e.g. postcard, borsh)** — the brief
  fixes CBOR.
- **Text map keys** — self-describing but larger, and canonical ordering of
  text keys is easier to get wrong.

## Consequences

- About 250 lines we own and test, and no CBOR dependency in `core`.
- Adding a CBOR type (e.g. floats) means extending the codec deliberately.
- Rejecting unknown fields means any new field is a protocol version bump.
  That is intended for v0; revisit if we need forward-compatible extensions.
