# 0013 — Manifests are untrusted input: hard limits and `artwork.size`

- **Status:** accepted
- **Date:** 2026-12-07
- **Milestone:** M2 (external review)

## Context

An external review of M2 found that code after signature verification
treated manifest contents as trustworthy. Anyone can generate an artist key,
so a valid signature says who signed, not that the content is sane. Three
concrete failures, each reproduced with a test before the fix:

- A rendition `size` near 2^64 made `LocalCopy::new` allocate a chunk bitmap
  of terabytes (and `as usize` would have truncated it on 32-bit).
- The manifest gave no size for the artwork, so a 20 GB "cover" would have
  been downloaded in full.
- A 1 MiB input of nested arrays, each claiming as many items as bytes
  remained, made the CBOR decoder reserve 256 MB.

## Decision

- The threat model is written down in `docs/spec/threats.md` and is
  normative.
- **Protocol change (still version 0, nothing is released):** `artwork`
  becomes a map of `blake3_root` and `size`.
- Hard limits, checked in `Manifest::validate`, which runs on both signing
  and decoding:

  | Field | Limit | Reasoning |
  |---|---|---|
  | rendition `size` | 1 GiB | About 18 hours at 128 kbit/s; leaves room for higher bitrates later. Bitmap for one blob: 8 KiB. |
  | artwork `size` | 16 MiB | Generous for a cover image. |
  | `duration_ms` | 24 hours | Bounds arithmetic on durations later (plays, settlement). |

- Arithmetic from sizes to chunk counts and bitmap words uses `try_from`,
  never `as`. `CopyError::TooLarge` exists for the case that cannot happen
  after validation, so that it is checked rather than assumed.
- The CBOR decoder reserves at most 256 array slots on the word of a length
  header and grows after that as items actually arrive.

## Alternatives

- **Flat `artwork_size` field** — avoids nesting, but splits one thing over
  two keys.
- **No cap on renditions, only checked arithmetic** — removes the crash but
  still lets one manifest commit a peer to an arbitrarily large download.
- **Smaller caps** — tighter, but 1 GiB already bounds memory to kilobytes
  per blob; the cap that matters for disk is the user's own choice of what
  to save.

## Consequences

- Manifests signed before this change no longer decode. There are none
  outside tests.
- A release cannot contain a single track longer than 24 hours or larger
  than 1 GiB per rendition.
- Decoding a maximal honest manifest still costs about 50 times its size in
  memory (a generic value tree). A streaming decoder would fix that; it is
  not needed at 1 MiB.
