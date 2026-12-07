# 0005 — Release identity, version ordering and revocation scope

- **Status:** proposed (interprets section 4.1 of the brief; needs architect sign-off)
- **Date:** 2026-12-07
- **Milestone:** M1

## Context

The brief lists the manifest fields but leaves open what identifies a
release, what `supersedes` refers to, what happens when two manifests share a
version, and what exactly a revocation revokes.

## Decision

- A release is named by (`artist_pubkey`, `release_id`). `release_id` and
  `track_id` are 16 opaque bytes chosen by the artist. One artist cannot
  affect another's releases.
- `version` starts at 1. `supersedes` is the BLAKE3 hash of the previous
  signed manifest: absent on version 1, required after. Peers do not need the
  referenced manifest; replacement is decided by `version` alone.
- Same version, different content: the smaller manifest hash wins, so peers
  converge whatever the arrival order.
- A newer version takes effect on arrival, even if its `release_at` is in the
  future. Copies of the older version expire immediately.
- A revocation names a release, covers every version, and is permanent. No
  manifest for that release is accepted afterwards.
- Well-formedness limits (sizes, counts, text lengths) are in
  `docs/spec/manifest.md`.

## Alternatives

- **Content-derived release ids** — would change with every version.
- **Per-version revocation** — superseding already retires a single version;
  a second mechanism adds states without a clear need.
- **Reversible revocation** — needs ordering between revocations and
  "un-revocations"; a new `release_id` is simpler and fail-closed.
- **New version waits for its own `release_at`** — keeps the old version
  playable until then, but lets the two rules interact in surprising ways.

## Consequences

- An artist who bumps a published release to a version with a future date
  takes it off air until that date. Tooling should warn.
- An artist cannot undo a revocation, only re-release under a new id. Play
  history then splits across the two ids.
- Copies of a superseded version expire as a whole, even if most tracks are
  byte-identical in the new version. Reusing those blobs is a later
  optimisation that needs no protocol change (same `blake3_root`).
