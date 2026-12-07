# 0007 — 16 KiB verification chunks on the BLAKE3 tree

- **Status:** accepted
- **Date:** 2026-12-07
- **Milestone:** M1

## Context

The copy state machine needs a unit of "verified" finer than a whole file,
and M1 must show tampered chunks being rejected. `core` cannot depend on the
network stack, and the simulator needs the same rule without real bytes.

## Decision

- `blake3_root` in a manifest is the plain BLAKE3 hash of the file.
- The verification unit is a 16 KiB chunk (16 BLAKE3 chunks), each a complete
  subtree of the BLAKE3 tree. A chunk verifies against the root given the
  sibling subtree hashes on its path. This matches bao verified streaming
  with 16 KiB chunk groups.
- `core::chunk` implements `prove_chunk` and `verify_chunk` on the `blake3`
  crate's `hazmat` API: pure and synchronous.
- `LocalCopy::accept_chunk` verifies and then records. A separate
  `mark_chunk_verified` records without checking, for a transport that has
  already verified against the same root and for the simulator.

## Alternatives

- **Depend on `bao-tree` or `iroh-blobs` in core** — pulls the transport's
  dependency tree and release cadence into the crate that must stay small.
- **Whole-file hashing only** — cannot start playback before the download
  completes, and a single bad byte wastes the whole transfer.

## Consequences

- To confirm in M2: that iroh-blobs' chunk-group size and root hash agree
  with this (expected: 16 KiB groups, plain BLAKE3 root). If its group size
  differs, `CHUNK_SIZE` changes to match; nothing else depends on the value.
- `mark_chunk_verified` is a trust boundary. Its callers must be audited.
