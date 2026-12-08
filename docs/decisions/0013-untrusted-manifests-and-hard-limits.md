# 0013 — Manifests are untrusted input: hard limits and `artwork.size`

- **Status:** accepted; rendition limit revised 2026-12-08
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
  | rendition `bitrate` | 512 kbit/s | Opus stops at 510. Bounds the size limit below. |
  | rendition `size` | `duration_ms × bitrate / 4000 + 64 KiB` | Twice the nominal size, plus the container. See the revision note. |
  | artwork `size` | 16 MiB | Generous for a cover image. |
  | `duration_ms` | 24 hours | Bounds arithmetic on durations later (plays, settlement). |

- Arithmetic from sizes to chunk counts and bitmap words uses `try_from`,
  never `as`. `CopyError::TooLarge` exists for the case that cannot happen
  after validation, so that it is checked rather than assumed.
- The CBOR decoder reserves at most 256 array slots on the word of a length
  header and grows after that as items actually arrive.

### Revision: the rendition limit follows duration and bitrate

The first version capped a rendition at a fixed 1 GiB. That contradicted the
24-hour duration limit (24 hours at 128 kbit/s is 1.38 GB), and it let a
manifest state a three-minute track with a 1 GiB file. The limit is now
derived: twice the nominal size for the track's duration and the
rendition's bitrate, plus 64 KiB of container overhead.

- The factor of two is slack for variable bitrate. libopus asked for
  64 kbit/s averaged 74 on a plain test tone; nothing we have encoded came
  near twice nominal.
- Because the size limit now scales with the bitrate, the bitrate needs a
  limit of its own: 512 kbit/s.
- The largest rendition a manifest can state is therefore about 11 GB
  (24 hours at 512 kbit/s), which costs an 84 KiB bitmap to track. A
  maximal manifest (512 such tracks) costs about 43 MB to hold a copy of.
  That is the worst case a single manifest can cause, and only for a peer
  that chooses to fetch it.

### Revision: limits added with ADR 0017 and 0018 (2026-12-08)

Every new kind of untrusted input has its limits checked at decoding,
before a signature gives it any standing, like a manifest.

| Thing | Limit | Reasoning |
|---|---|---|
| Signed manifest | 1 MiB (unchanged) | A release at the track limit with full seek tables is 287 KiB at six minutes a track; see ADR 0018. |
| Extension map | 16 entries, 1024 bytes encoded, keys up to 64 bytes | Room for identifiers; too small to carry content. |
| Codec name | 32 bytes | A name. |
| Seek table | `duration_ms / 10 000 + 1` entries, ascending, below `size` | One per ten seconds. A 24-hour track could state 8 641. |
| Renditions per track | 8, known and unknown together (unchanged) | |
| Signed genesis document | 512 bytes | It is about 240. |
| Signed profile | 16 KiB | A full one (16 delegates, 32 previous keys, 8 origins, 8 links, extensions) is about 13 KiB. |
| Profile chain | 4096 profiles and 4 MiB of signed profiles | A node verifies a chain from the genesis document, so its length is what a new listener pays. Weekly changes for 78 years reach the first limit. |
| Chain message | 4 MiB + 32 KiB | The chain, the genesis document and framing. |
| Delegates, previous keys | 16, 32 | ADR 0017. |
| Origins, support links | 8 each; 512 bytes an address, 64 a label | ADR 0017. |
| `publish` delegation | 366 days from the profile's own date | ADR 0017. |
| Endorsement list | 16 384 hashes (512 KiB) | ADR 0017. Fetched with its exact size as the limit. |

A rendition in a codec the reader does not know has no size or bitrate
limit, because nothing is ever fetched or stored on its account
(ADR 0018).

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
- A release cannot contain a single track longer than 24 hours, or a
  rendition above 512 kbit/s or above twice its nominal size.
- Decoding a maximal honest manifest still costs about 50 times its size in
  memory (a generic value tree). A streaming decoder would fix that; it is
  not needed at 1 MiB.
