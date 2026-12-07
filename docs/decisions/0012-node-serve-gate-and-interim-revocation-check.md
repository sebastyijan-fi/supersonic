# 0012 — Node serve gate and interim revocation check

- **Status:** accepted
- **Date:** 2026-12-07
- **Milestone:** M2

## Context

M2 has real nodes but no gossip yet (M4). The node still has to decide for
every request whether to serve, and `core` needs "time of the last
revocation check" to apply the grace period (ADR 0006).

## Decision

**Serve gate, fail-closed.** A blob is served only if it is

1. a signed manifest of a release that is not revoked, or the artwork such a
   manifest names (both may travel before the release date), or
2. an audio blob of a local copy for which `core` allows serving now
   (`LocalCopy::serving_allowed`): released, not revoked, not superseded,
   revocation check within the grace period.

Anything else, including a blob that is in the store but that the node
cannot place in a release, is refused.

**Interim definition of a revocation check**, until gossip exists:

- A node holding the artist's secret key is the authority for that artist's
  releases, so its check is always fresh.
- For any other node, successfully fetching and verifying a release's
  manifest from a peer counts as a check, for all releases. It is kept in
  memory only, so a restarted node plays but does not serve until it has
  reached a peer again.

**Fetch.** The manifest is fetched by its hash and fully verified before
anything else is requested. Sources are tried in the order given; each blob
comes from the first source that supplies it. Verified bytes are kept, so the
next source resumes where the previous one stopped. A source whose data fails
verification is rejected for the rest of that fetch.

## Alternatives

- **Serve whatever the store holds** — simplest, and wrong: it would serve
  before the release date and after a revocation.
- **Persist the last check time** — would let a node that was off for a
  week serve on start-up for a moment before syncing. In-memory is the safe
  side.

## Consequences

- The interim check is weak: a peer that holds the release need not know of
  a revocation. M4 replaces it with gossip and this ADR is then superseded.
- Rejection of a tampering source lasts one fetch. Remembering bad peers
  across fetches belongs with the mesh (M4).
- Deleting the audio of a revoked copy is not implemented yet; a revoked
  copy is neither played nor served, but its bytes stay on disk.
