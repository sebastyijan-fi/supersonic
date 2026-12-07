# Content states

Protocol version 0. Implemented in `crates/core` (`release`, `copy`,
`chunk`).

States are never stored or transmitted. Each party derives them from facts it
has verified itself (signed manifests, signed revocations, verified chunks)
and from the current time. Core code never reads a clock: the time is always
an input.

Everything is **fail-closed**: when a fact needed for "playable" or
"servable" is missing, the answer is no.

## 1. Release

```
draft -> scheduled -> published -> superseded
             \            \            \
              +------------+------------+--> revoked
```

The state belongs to one signed manifest (one version) of a release.

| State | Meaning |
|---|---|
| draft | Not yet signed. Exists only on the artist's side. |
| scheduled | Signed, and `now < release_at`. May be held, MUST NOT be played. |
| published | Signed, current, and `now >= release_at`. |
| superseded | A manifest that outranks it is known (see "Versions" in `manifest.md`). |
| revoked | A valid revocation of the release is known. |

Allowed transitions: draft to scheduled or published (a draft signed after
its release date is published at once); scheduled to published, superseded or
revoked; published to superseded or revoked; superseded to revoked. Revoked
is final.

A newer manifest takes effect as soon as it is known, even if its own
`release_at` is in the future: the older version becomes superseded
immediately.

## 2. Verification chunks

A blob (one rendition of one track) is verified in chunks of 16 KiB; the last
chunk may be shorter. Each chunk is a complete subtree of the blob's BLAKE3
hash tree, so it can be verified against `blake3_root` using the hashes of
the sibling subtrees on its path. `blake3_root` is the ordinary BLAKE3 hash
of the whole file. The blob's `size` is taken from the signed manifest, never
from the sender.

A chunk that fails verification MUST be discarded. It is never played,
stored as verified, or served.

## 3. Local copy

```
unverified -> verified -> playable (servable or not) -> expired | revoked
```

A local copy is one peer's copy of one signed manifest at one bitrate: one
blob per track.

| State | Condition (first match wins) |
|---|---|
| revoked | A valid revocation of the release is known. |
| expired | The copy's manifest is not the current manifest of the release. |
| unverified | Not every chunk of every track has been verified. |
| verified | `now < release_at`. |
| playable | Otherwise. |

So a copy is playable only if its manifest is valid and current, every chunk
is verified, the release date has passed, and the release is not revoked.

A playable copy is additionally **servable** only if the peer's last
successful revocation check is at most the grace period ago (default 24
hours, configurable; ADR 0006). A peer that has been unreachable for longer
keeps playing its copies but MUST NOT serve them until it has checked again.
A peer that has never checked does not serve.

Expired and revoked copies MUST NOT be played or served. A revoked copy MUST
be deleted.

Allowed transitions: unverified to verified or playable; verified to
playable; playable between servable and not servable in either direction;
any of those to expired; anything to revoked. Revoked is final, and an
expired copy never becomes playable again.

### Playing while downloading

Playback may start before a copy is complete. A single chunk may be played
if and only if that chunk is verified, the copy's manifest is current,
`now >= release_at`, and the release is not revoked. An incomplete copy is
never served.
