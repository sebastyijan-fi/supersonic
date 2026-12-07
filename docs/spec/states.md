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
"Outranks" and "live" are defined under "Versions" in `manifest.md`.

| State | Condition (first match wins) |
|---|---|
| draft | Not yet signed. Exists only on the artist's side. |
| revoked | A valid revocation of the release is known. |
| superseded | A known manifest outranks it and that manifest's `release_at` has passed. |
| scheduled | `now < release_at`. The manifest may be held and passed on. Its audio may be held but MUST NOT be played or served. |
| published | Otherwise: it is the live manifest. |

Allowed transitions: draft to scheduled or published (a draft signed after
its release date is published at once); scheduled to published, superseded or
revoked; published to superseded or revoked; superseded to revoked. Revoked
is final.

A newer version with a future `release_at` is scheduled while the older
version stays published. At the newer version's `release_at` the two switch:
the newer becomes published and the older superseded.

## 2. Verification chunks

A blob (one rendition of one track) is verified in chunks of 16 KiB; the last
chunk may be shorter. Each chunk is a complete subtree of the blob's BLAKE3
hash tree, so it can be verified against `blake3_root` using the hashes on
its path. This is BLAKE3 verified streaming (bao) with 16 KiB chunk groups;
a chunk travels as the bao encoding of its chunk group. `blake3_root` is the ordinary BLAKE3 hash
of the whole file. The blob's `size` is taken from the signed manifest, never
from the sender.

A chunk that fails verification MUST be discarded. It is never played,
stored as verified, or served.

## 3. Local copy

```
unverified -> verified -> playable -> expired | revoked
```

A local copy is one peer's copy of one signed manifest at one bitrate: one
audio blob per track, plus the artwork. The manifest names the artwork by
hash only, so it is verified as a whole rather than chunk by chunk.

| State | Condition (first match wins) |
|---|---|
| revoked | A valid revocation of the release is known. |
| expired | The copy's manifest is superseded, or the peer does not hold that manifest. |
| unverified | Not every chunk of every track, or not the artwork, has been verified. |
| verified | `now < release_at`. |
| playable | Otherwise. |

So a copy is playable only if its manifest is valid and live, every chunk is
verified, and the release is not revoked.

Allowed transitions: unverified to verified or playable; verified to
playable; any of those to expired; anything to revoked. Revoked is final, and
an expired copy never becomes playable again. A revoked copy MUST be deleted.

### Playing while downloading

Playback may start before a copy is complete. A single chunk may be played
if and only if:

- the chunk is verified;
- the copy's manifest is live (its `release_at` has passed and it is not
  superseded);
- the release is not revoked.

### Serving

The unit of serving is the verified chunk, not the copy. A peer may serve an
audio chunk if and only if:

- the chunk is verified;
- the copy's manifest is live (its `release_at` has passed and it is not
  superseded);
- the release is not revoked;
- the peer's last successful revocation check is at most the grace period
  ago (default 24 hours, configurable; ADR 0006).

The copy does not have to be complete.

**No audio chunk is served before `release_at`, by anyone, the artist's
origin included.** Signed manifests and the artwork they name may be passed
on before the release date, so that clients can show an upcoming release. Seeding audio ahead of release
needs encryption and is not part of protocol version 0 (ADR 0009).

A peer that has been unreachable for longer than the grace period keeps
playing its copies but MUST NOT serve any chunk until it has checked again. A
peer that has never checked does not serve. A check stamped later than the
present time (the clock went backwards) has no known age and counts as
stale. The check is per release; what counts as one is in
[`transfer.md`](transfer.md).

### Upgrading to a new version

When a peer starts a copy of a new version, every blob that is identical in
the old copy (same `blake3_root` and `size`) carries over with the chunks
already verified. Unchanged tracks are not fetched again.
