# 0017 — Artist identity that survives a lost or stolen key

- **Status:** accepted (to be implemented before M4, together with ADR 0018)
- **Date:** 2026-12-08
- **Milestone:** before the v0 freeze

## Context

Today an artist *is* an Ed25519 public key: manifests and revocations
name `artist_pubkey`, and a release is identified by (key, release id).
If the key is lost the artist can never publish or revoke again. If it is
stolen the thief is the artist, for good. Nothing can be done about either
after the format is frozen. ADR 0014 already needs a place to list an
artist's status signers, and nodes need a place to learn an artist's
origins. All of that is one document: the artist profile.

## To decide at implementation

The form in which an artist keeps the recovery key (review of ADR 0019,
2026-12-08): evaluate SLIP-39 (Shamir shares as words: one share now, a
k-of-n quorum later in the same format) against plain BIP-39-style
words, and record the choice here. The desktop app's twelve words are a
stand-in and not a design.

## Decision

### Identity

- An **Artist Genesis Document** is signed once: the first signing key, a
  recovery key, a creation time and a random nonce.
  `ArtistId = BLAKE3("supersonic/artist/v0" || canonical bytes of the
  signed genesis document)`. It never changes.
- Manifests and revocations name the `ArtistId`, not a key. A release is
  identified by (`ArtistId`, release id). The signature envelope says
  which key signed.

### Profile

A versioned, signed **artist profile**:

| Field | Meaning | Limit |
|---|---|---|
| `artist_id`, `version`, `previous` | The version, one more than its predecessor's, and the predecessor's hash. Which profile a node keeps is decided by the fork-choice rule below. | |
| `signing_key` | The key that signs manifests, revocations and profiles now. | |
| `recovery_key` | Signs profiles only. Kept offline. (A quorum of keys later, optionally.) | |
| `delegated` | Keys with a scope and an expiry. `publish`: a label or distributor may sign manifests; the expiry is mandatory and at most one year ahead of the profile's own date, and is renewed by a new profile. `status`: may sign freshness statements only (ADR 0014). A delegate is withdrawn by publishing a profile without it. | 16 |
| `previous_keys` | Earlier signing keys, each marked `retired` or `compromised`. | 32 |
| `endorsed` | The hash and size of the endorsement list, if there are previous keys (see below). | |
| `origins` | The artist's origins and mirrors, in the order to try them. Chosen by the artist; the service hosts none. | 8 |
| `support_links` | Where to support the artist: a label and a URL each (shop, donations, merchandise, tickets). | 8 |
| `extensions` | As in ADR 0018, same rules. | as there |

A profile is at most 16 KiB. Like a manifest it is untrusted input, with
hard limits checked before anything else (ADR 0013).

### Who may sign a profile

- Version 0 is the genesis document. A profile is valid if it names a
  valid predecessor by hash, its version is the predecessor's plus one,
  and it is signed by the predecessor's `signing_key` or `recovery_key`.
- **Only the recovery key may change the recovery key.** A profile signed
  by the signing key that names a different recovery key is invalid.
  Without this, whoever steals the signing key could lock the artist out
  with one profile.

### Which branch wins

Valid profiles form a tree rooted at the genesis document. A thief with
the signing key can grow a branch of any length, so length alone cannot
decide.

- The **rank** of a profile is the pair (number of recovery-signed
  profiles on its path from the genesis document, version).
- A node holds, for each artist, the valid profile of the highest rank it
  has seen, comparing the first number and then the second.
- Two different valid profiles of equal rank are an anomaly: the node
  reports it and keeps the one it had.

What follows from it:

- A recovery-signed profile overrides every branch that leaves its
  predecessor through signing-key signatures only, however long. An
  artist who finds a thief ahead publishes one recovery-signed profile on
  top of the artist's own last profile and is back in control.
- Later profiles signed by the new signing key extend that branch and
  outrank it in the ordinary way: a routine rotation after a recovery is
  no different from one before.
- The thief's key is not the signing key anywhere on the new branch, so
  the thief cannot extend it.
- Two recovery-signed profiles on one predecessor mean the recovery key
  itself is in two hands. No rule can settle that; it is the case this
  ADR calls fatal.

Freshness statements and checkpoints (below) commit to the rank and hash
of the latest profile, not to a version alone.

Tests to write with the implementation: a routine rotation; a thief three
profiles ahead overridden by one recovery-signed profile; a routine
rotation after that recovery; the thief's attempt to extend the recovered
branch; a signing-key profile that changes the recovery key; equal-rank
siblings; a node that receives the branches in either order ends in the
same state.

Whoever holds the recovery key has the last word. **Losing it, or having
it stolen, ends the identity**, until quorums exist. This is said plainly
to artists, and onboarding does not finish until the recovery key has
been backed up outside the device (a printable sheet or QR code).

### Rotation: every earlier signature needs an endorsement

There is no trusted clock in the protocol, so a node cannot tell whether
something was signed before or after a key changed hands. The rule
therefore does not depend on time, and does not depend on what a node
happened to see first:

- Something signed by the current `signing_key`, or by a `publish`
  delegate within its expiry, is valid on that signature.
- Something signed by a key in `previous_keys`, **retired or compromised
  alike**, is valid only if its hash is in the endorsement list.
- The **endorsement list** is a separate content-addressed blob: the
  sorted BLAKE3 hashes of every manifest and revocation signed by earlier
  keys that the artist stands by. The profile names it by hash and size.
  At most 16,384 entries (512 KiB); a hundred releases is about 3 KiB. A
  node fetches it once per artist and profile version and checks
  membership locally. Manifests carry no proofs, and nothing is signed
  again.
- The artist's app builds the list on every rotation, from everything the
  artist has published. The artist does not have to think about it. After
  a theft the artist reviews it, to leave out what the thief signed.

`retired` and `compromised` are kept as labels, for people and for
clients that want to warn; the rule is the same for both.

### Revocations and rotation

- Only the signing key revokes. A `publish` delegate cannot; a label that
  needs something pulled for legal reasons uses the service's compliance
  blocklist (roadmap, M5).
- A revocation is **permanent unless the key that signed it is declared
  compromised and the revocation is not endorsed**. It then stops
  counting. A node that purged the release does nothing until someone
  asks for it again, and then fetches it like any other.
- The side effect is accepted: an artist holding the recovery key could
  declare a key compromised in order to bring back something the artist
  revoked. It is the artist's catalogue. Takedowns that must stick are
  the compliance blocklist's business.

### How profiles travel, and withholding

- A node gets a profile from whoever serves the manifest, as it gets the
  manifest itself. A node that holds a newer profile than the one a peer
  shows sends it along, as with revocations. The origins in a profile are
  hints for the next fetch.
- A peer could serve an old profile, in which a stolen key still looks
  current. So freshness statements (ADR 0014) and the server's revocation
  checkpoints (roadmap, M4) commit to each artist's **latest profile
  version** as well as to revocations. A node that learns of a higher
  committed version than the profile it holds must fetch that profile
  before it trusts any manifest it has not already accepted. The same
  check that makes a node stop serving on stale revocation knowledge
  covers profiles; no second mechanism.

## Alternatives

- **Keep keys as identities and add a "successor" statement.** Does not
  help when the key is stolen: the thief signs the successor.
- **A registry run by the service.** Simple, and puts every artist's
  identity in one party's hands; the protocol would no longer work
  without it.
- **A DID method.** More machinery than this needs.
- **A softer rule for retired keys** (what they signed stays valid; nodes
  refuse only what they first see afterwards). Two honest nodes could
  then disagree about an old release, depending on what each saw when.
- **A Merkle root in the profile and a proof with every manifest.**
  Constant profile size, but every manifest of every artist who ever
  rotated would carry a proof. A list fetched once is simpler and small.

## Consequences

- `artist_pubkey` disappears from manifests, revocations and
  `ReleaseKey`; every test vector changes. There is no deployed network,
  so there is nothing to migrate.
- Verifying a manifest needs the profile chain, and after a rotation the
  endorsement list: up to two more objects to fetch and cache per artist.
- An artist with more than 16,384 manifests and revocations under earlier
  keys cannot rotate without a larger limit. That is far from any real
  catalogue; the limit is a constant that a later version can raise.
- ADR 0014's list of status signers lives in the profile, and its
  statements grow a profile version.
- The `DuplicateAudio` anomaly compares artist ids.
- `docs/spec/threats.md` gains profile handling: withholding, a stolen
  signing key, a stolen recovery key.
