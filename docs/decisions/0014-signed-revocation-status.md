# 0014 — Signed revocation status statements

- **Status:** proposed
- **Date:** 2026-12-07; revised 2026-12-08 (several signers)
- **Milestone:** design for M4; no code yet

## Context

A peer may serve a release only while its revocation check is fresh
(ADR 0006). Today "checked" means that a peer which can vouch just answered
"I know of no revocation" (ADR 0012). The asker cannot verify that answer:
a peer can say what it likes. A revocation is a signed fact; its absence is
not. Silence is not evidence.

## Proposal

### Status statements

A **status signer** periodically signs a short statement about an artist's
releases:

```
domain tag: supersonic/status/v0
{ format, artist_pubkey, signer_pubkey, as_of, revoked: [release_id, ...] }
```

meaning "as of `as_of`, these and only these releases of this artist are
revoked, as far as I know". (For artists with many revocations: a count plus
a hash of the sorted list, with the list fetched on demand.)

- Statements travel like any other signed message: by gossip, and from any
  peer on request. A peer needs no contact with a signer, only a recent
  statement from anyone.
- A peer's revocation check for a release is **the `as_of` of the newest
  valid statement it holds for that artist from any listed signer**, not
  the time it last talked to someone. Freshness becomes a signed fact that
  a peer cannot forge and cannot claim by staying silent.
- A statement with `as_of` in the future beyond a small tolerance is
  ignored.
- A signer issues a new statement at an interval well inside the grace
  period (say every 6 hours against 24).

### Who may sign: the artist profile lists status signers

A catalogue must not go dark because the artist's server lapsed, or because
the artist has died. So the statement is not tied to the artist's origin.
The **artist profile**, signed by the artist's root key, lists the keys
whose statements count for that artist:

- the artist's own **status key** (a separate key that can sit on an
  always-on machine; the root key need not);
- the **Supersonic index**, listed by default when a profile is created;
- optionally others, such as a label or a supporter node.

**One fresh statement from any listed signer satisfies freshness.** The
artist can change the list by signing a new profile version.

### Revocations stay with the root key

A status signer can say "nothing is revoked". It cannot revoke.

- A revocation is valid only when signed by the artist's root key
  (unchanged, ADR 0005).
- A revocation is accepted from any source: any peer, gossip, the index, a
  file. It needs no statement to take effect, and it wins over every
  statement, whatever their `as_of`: a peer that holds a valid revocation
  treats the release as revoked for good.
- A statement that lists a release as revoked makes a peer stop serving it
  and go looking for the revocation; only the revocation makes it final.

### The withheld-revocation risk

A dishonest or compromised status signer can keep signing "nothing is
revoked" after the artist has revoked a release. Peers that hear only that
signer keep serving.

This is limited, for three reasons:

1. **It cannot forge anything.** The signer can only omit. It cannot revoke,
   cannot publish, and cannot change what a release contains.
2. **One honest channel is enough.** The revocation itself is self-proving
   and travels on every channel: gossip, every peer that holds it (which
   hands it over with the manifest, see below), every other listed signer's
   statements, and the index. A peer that receives it from anywhere stops,
   regardless of what any statement says. To hide a revocation, the signer
   would have to control every path by which it can reach a peer, not only
   its own statements.
3. **It is attributable and removable.** A statement that omits a release
   whose revocation is older than the statement's `as_of`, by more than the
   propagation time, is signed evidence of the omission. The artist removes
   the signer in the next profile version.

What remains: a peer that is cut off from everyone except a dishonest signer
serves a revoked release for as long as it stays cut off. Without the
signer it would have stopped after one grace period. That is the price of
catalogues outliving their origin, and it is accepted.

## What exists today

Not the statements, and not the profile. What exists is the unsigned
stand-in over which statements will later travel (ADR 0012):

- A peer asks a source "do you hold a revocation of this release?" The
  source hands over the revocation if it has one, says "none known as of T"
  only if it can vouch (the artist's origin as of now; anyone else passing
  on, unchanged, the T it was given, while that is fresh), and otherwise
  says it cannot say. This is a statement's `as_of` without the signature.
- So a revocation already travels with the manifest: a node that holds one
  gives it to whoever asks about the release.

## Open questions

- The artist profile does not exist yet: its format, its versioning and
  how a peer learns of a new version need their own ADR. Removing a
  compromised signer is only as fast as profiles spread.
- With the index as a default signer, the index becomes part of the
  liveness of serving for artists with no other signer. It should be
  possible for an artist to run without it.
- Statement size for artists with very large catalogues.
- Whether a statement should also carry the latest version of each release,
  which would close the similar gap for "is there a newer version?".
