# 0005 — Release identity, version ordering and revocation scope

- **Status:** accepted (reviewed by the architect 2026-12-07, with the two changes marked below)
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
  referenced manifest.
- Manifests are ranked by `version`, then by smaller hash. Same version with
  different content is reported to the caller as an anomaly
  (`Anomaly::ConflictingVersion`); the rank rule still decides.
- **Changed in review:** the live manifest at `now` is the highest-ranking
  known manifest whose `release_at` has passed. A new version with a future
  date does not take the release off air; the version on air stays until the
  new one's date. The record keeps every manifest that may yet be live.
- A local copy is expired when its manifest is superseded. On upgrade, blobs
  with an unchanged root and size carry their verified chunks over
  (`LocalCopy::carry_over_from`).
- **Changed in review:** the unit of serving is the verified chunk. Any
  verified chunk may be served, from a complete or incomplete copy, while the
  manifest is live, the release is not revoked and the revocation check is
  fresh.
- **Changed in review:** no audio chunk is served before `release_at`, by
  anyone, the artist's origin included. Manifests may spread early.
- A copy is one bitrate across the whole release. Artwork joins the copy in
  M2.
- Artwork is not audio: it may travel with the manifest before `release_at`,
  so clients can show the cover of an upcoming release. A separate artwork
  reveal date, for artists who keep the cover secret, is a possible later
  manifest field.
- A revocation names a release, covers every version, and is permanent. No
  manifest for that release is accepted afterwards.
- Well-formedness limits (sizes, counts, text lengths) are in
  `docs/spec/manifest.md`. Unknown fields are rejected.

## Alternatives

- **Content-derived release ids** — would change with every version.
- **Per-version revocation** — superseding already retires a single version;
  a second mechanism adds states without a clear need.
- **Reversible revocation** — needs ordering between revocations and
  "un-revocations"; a new `release_id` is simpler and fail-closed.
- **New version replaces the old one on arrival** — the first draft of this
  ADR. Rejected: bumping a published release to a version with a future date
  silently took it off air.
- **Only whole copies are served** — the first draft. Rejected: it keeps
  partially downloaded peers from helping, which is most peers during a
  release-day rush.

## Consequences

- The only way to take a release off air is to revoke it.
- **Known limitation (accepted for v0):** if several scheduled versions are
  pending, each goes on air at its own date unless a higher version is dated
  the same or earlier. An artist who wants to cancel a scheduled version has
  to publish a higher one dated no later. A signed "withdraw this scheduled
  version" message can be added if artists turn out to need it.
- An artist cannot undo a revocation, only re-release under a new id. Play
  history then splits across the two ids.
- Because nothing is served before the release date, every peer fetches a
  new release on release day, and the origin carries the first wave. The
  simulator (M3) should measure that. Encrypted pre-seeding would remove the
  cost (ADR 0009, proposed).
- **Before public launch:** revisit adding a signed, ignorable `extensions`
  field, so that later additions do not all require a protocol version bump.
