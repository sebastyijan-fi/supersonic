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
  subtree of the BLAKE3 tree. This is bao verified streaming with 16 KiB
  chunk groups, exactly what iroh-blobs uses (`IROH_BLOCK_SIZE`, confirmed
  against iroh-blobs 0.105 in M2).
- **Revised in M2:** `core::chunk` verifies with the `bao-tree` crate
  (0.17, default features off, so no async runtime and no file I/O). It is
  the same verification code iroh-blobs runs on the wire, so there is one
  verifier in production. A chunk travels as the bao encoding of its chunk
  group: the parent hash pairs on its path, then its bytes.
- The first implementation, written on the `blake3` crate's `hazmat` API,
  is kept under `cfg(test)` only, as an independent cross-check: the tests
  require the two to agree on what is accepted and what is rejected.
- `LocalCopy::accept_chunk` verifies and then records. A separate
  `mark_chunk_verified` records without checking, for a transport that has
  already verified against the same root and for the simulator.

## Alternatives

- **Keep our own verifier in production** — the M1 design. Two verifiers of
  the same hash tree would have to be kept in agreement forever.
- **Depend on `iroh-blobs` in core** — pulls the transport, an async runtime
  and a pre-production crate into the crate that must stay small and pure.
- **Whole-file hashing only** — cannot start playback before the download
  completes, and a single bad byte wastes the whole transfer.

## Consequences

- `core` gains `bao-tree` and its small dependencies (`bytes`,
  `range-collections`, `positioned-io`, `smallvec`, `self_cell`).
- `core` does not depend on iroh-blobs. If the transport is replaced
  (ADR 0010), verification stays the same.
- `mark_chunk_verified` is a trust boundary. Its callers must be audited.
