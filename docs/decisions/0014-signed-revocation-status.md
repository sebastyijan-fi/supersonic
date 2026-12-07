# 0014 — Signed revocation status statements

- **Status:** proposed
- **Date:** 2026-12-07
- **Milestone:** design for M4; no code yet

## Context

A peer may serve a release only while its revocation check is fresh
(ADR 0006). Today "checked" means that some peer just confirmed it serves
the release (ADR 0012). That cannot tell "there is no revocation" from "the
peer I asked has not heard of it" or "the peer I asked is lying". A
revocation is a signed fact; its absence is not. Silence is not evidence.

## Proposal

The artist's origin periodically signs a short **status statement**:

```
domain tag: supersonic/status/v0
{ format, artist_pubkey, as_of, revoked: [release_id, ...] }
```

meaning "as of `as_of`, these and only these of my releases are revoked".
(For artists with many revocations: a count plus a hash of the sorted list,
with the list fetched on demand.)

- Statements travel like any other signed message: by gossip, and from any
  peer on request. A peer needs no contact with the origin, only a recent
  statement from anyone.
- A peer's revocation check for a release is **the `as_of` of the newest
  valid statement it holds from that artist**, not the time it last talked
  to someone. Freshness becomes a signed fact that cannot be forged by a
  peer and cannot be claimed by staying silent.
- A statement that lists a release is as good as its revocation for taking
  it off air; the full revocation is fetched for the record.
- A statement with `as_of` in the future beyond a small tolerance is
  ignored.
- The origin signs a new statement at an interval well inside the grace
  period (say every 6 hours against 24).

## Open questions

- An artist who stops running an origin: every copy of their catalogue stops
  being served one grace period later. Is that the intent ("the artist is
  the source of last resort"), or may an artist delegate statement signing
  to the supporter node or the index with a signed delegation?
- The index could co-sign or relay statements, which gives clients one
  place to ask. That makes the index part of the serving path's liveness.
- Statement size for artists with very large catalogues.
- Whether a statement should also carry the latest version of each release,
  which would close the similar gap for "is there a newer version?".

## Until this is decided

The strict interim rule of ADR 0012 applies: only an exchange with a remote
peer counts, per release, and a check of unknown age is stale.
