# 0006 — Revocation grace period: 24 hours

- **Status:** accepted
- **Date:** 2026-12-07
- **Milestone:** M1

## Context

The brief (4.2): if a peer cannot reach the network to check revocations for
longer than a configurable grace period, its copies stay playable but are not
served.

## Decision

- Default grace period: **24 hours** (`DEFAULT_REVOCATION_GRACE_SECS`),
  passed in by the caller so nodes and the simulator can configure it.
- The peer records the time of its last successful revocation check. Chunks
  may be served while `now - last_check <= grace`.
- A peer that has never checked does not serve.
- Playback is unaffected by the grace period.

## Alternatives

- **Shorter (1 to 6 hours)** — tighter bound on serving revoked content, but
  a phone that was offline overnight would stop seeding until it syncs.
- **Longer (7 days)** — more seeding from rarely-connected devices; too long
  a window for withdrawn content to keep circulating.

## Consequences

- A revoked release can be served by an unreachable peer for at most 24 hours
  after the revocation, and only to peers that have not heard of it either.
- What counts as a "successful check" is defined with gossip in M4. The M3
  simulator should report how often peers fall outside the grace period.
