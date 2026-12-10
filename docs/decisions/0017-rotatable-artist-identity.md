# 0017 — Artist identity that survives a lost or stolen key

- **Status:** accepted; implemented in `crates/core`, `crates/net` and `crates/node` (2026-12-08), except what "As implemented" at the end lists as open.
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

## The form of the recovery key

Asked for by the review of ADR 0019 (2026-12-08): evaluate SLIP-39
against plain BIP-39-style words and record the choice.

**Superseded 2026-12-08, built 2026-12-10, accepted as built by the
architect: BIP-39, twelve words** (the Rust SLIP-39 crates are
unmaintained; `docs/spec/identity.md`, section 8). Standard BIP-39
words; the key derived from their 128 bits with BLAKE3 under the
context `supersonic.zone/recovery-key/v0`; no passphrase. This also
replaces the SLIP-0010 derivation that A6 in the roadmap named:
hardware-wallet compatibility is not needed, and a derivation of our
own means the words give nothing useful in a wallet. Wherever the
words are shown or printed it is said: "These are not crypto wallet
words. Never enter them anywhere except Supersonic." What follows is
the earlier choice.

**Chosen: SLIP-39, a 128-bit master secret, one share of 20 words now.**
Decided by the engineer at implementation; to be confirmed by the
architect before any artist is given a sheet, because sheets cannot be
reissued in another format without the artist's help. Not built yet: the
desktop app's twelve words remain a stand-in, and the developer CLI
prints the key as hex.

| | BIP-39-style words | SLIP-39 |
|---|---|---|
| Words for 128 bits | 12 (2048-word list) | 20 per share (1024-word list) |
| Mistyped words | 4-bit checksum: one error in sixteen passes | RS1024 checksum: any three wrong words are detected |
| Splitting the key | None. A second scheme would be needed later, and a second kind of sheet | Built in: k-of-n shares, also in groups |
| One share only | The normal case | Allowed: a 1-of-1 share is a valid SLIP-39 backup |
| Passphrase | Optional, slow KDF | Optional, slow KDF, and a wrong passphrase gives a different secret and no error |
| Familiar to users | Yes, from wallets | Less |
| Implementations | Many | Fewer; the specification has test vectors |

What decides it:

- The protocol sees one Ed25519 recovery key and nothing of how it is
  written down. A quorum by secret sharing therefore needs **no protocol
  change**: an artist can go from one share to 2-of-3 by generating new
  shares of the same secret, and nodes cannot tell. With BIP-39 the same
  step means a new format and new sheets, or a protocol-level quorum of
  keys, which this ADR defers.
- An artist copies these words by hand, once, and reads them back years
  later under stress. The stronger checksum matters more than eight extra
  words.
- The cost is familiarity and a smaller choice of libraries. The word
  handling is small enough to implement from the specification against
  its published test vectors; it is security code and gets the same
  treatment as the rest (property tests, hostile input).

How the key is derived: the 16-byte master secret is expanded to the
32-byte Ed25519 seed with BLAKE3 `derive_key`, context
`supersonic/recovery-key/v0`. A 128-bit secret matches the security level
of Ed25519; a 256-bit one would cost 33 words a share for nothing. The
SLIP-39 passphrase is left empty at first; offering one is a client
decision that can be made later without changing sheets already written.

Shares of a secret are not a quorum of keys: whoever reassembles the
secret holds the whole key at that moment. A quorum of separate keys
(nobody ever holds the whole) is a protocol change and stays deferred.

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

A profile is at most 16 KiB (48 KiB since 2026-12-10, when the artist's text, photo and gigs became fields and `support_links` became `links`; see `spec/identity.md`). Like a manifest it is untrusted input, with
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

## As implemented

- **The backup format is BIP-39 words, not SLIP-39** (the architect,
  2026-12-08): the Rust SLIP-39 crates are unmaintained. This replaces
  what this ADR says about SLIP-39 wherever it says it. Not built. The
  protocol is unaffected: it sees one recovery key however it is
  written down.

- **The artist's name is a field of the profile** (added 2026-12-08, by
  the architect's decision on question 1): `name`, required, 1 to 256
  bytes. It was an extension before, which readers may ignore. `about`
  stays an extension. The profile's keys from 12 on moved up by one and
  the test vectors changed.
- **Rotation and recovery have commands**: `supersonic rotate` and
  `supersonic recover`, on `Node::change_signing_key`. `recover` builds
  the endorsement list from what the node holds and shows it before
  anything is signed; the recovery key is read from standard input and
  not stored. It builds on the head of the chain the node holds: if that
  head is a thief's profile, the recovery still outranks it, but takes
  over what that profile says (origins, links, name) unless changed
  afterwards. Building on an earlier profile of the artist's own is not
  offered yet.

Where the text above was silent or said two things, this is what the code
does. The normative form is `docs/spec/identity.md`.

- **A profile has a date** (`issued_at`). The table above has none, but
  "at most one year ahead of the profile's own date" needs one. It is not
  trusted as a clock: it only bounds `publish` delegations (366 days).
- **The genesis document is signed by both keys**, so that an identity
  cannot be created with a recovery key nobody holds. The artist id is the
  tagged hash of the signed bytes, signatures included.
- **Every signed message says who signed it** (`signer`, inside the signed
  bytes). The signature is verified against that key at decoding; whether
  the key counts is a separate question, asked of the profile. Decoding
  therefore does not depend on what a node knows.
- **`delegated`, `previous_keys`, `origins` and `support_links` are always
  present**, possibly empty; `endorsed` and `extensions` are absent when
  there is nothing. One encoding either way.
- **The endorsement list covers a manifest whoever signed it.** The text
  above speaks of earlier signing keys only. A `publish` delegate's
  manifests would otherwise all fall away when the delegation expires
  (at most a year), which cannot be meant: the artist lists what the
  delegate published and keeps, at the next profile.
- **Revocations: the specific rule wins.** "Rotation" above says that
  everything signed by a previous key, retired or compromised alike,
  needs an endorsement. "Revocations and rotation" says that a revocation
  is permanent unless its key is declared compromised and it is not
  endorsed. They disagree about a revocation signed by a key that was
  later retired. Implemented: it stays in force without being listed. A
  release that was taken down does not come back because of a routine
  rotation and an incomplete list. **To check:** this is my reading.
- **A chain is bounded**: 4096 profiles and 4 MiB. A node verifies from
  the genesis document, so an unbounded chain is an unbounded cost for
  every new listener. A thief can fill the limit on a branch of the
  thief's own; the artist's recovery profile sits on the artist's branch
  and is not affected.
- **Equal rank:** the chain held is kept, as decided. The node's public
  API returns the conflict to its caller; it is not yet in the node's
  list of anomalies for the index.
- **The verdict is never stored.** Whether a manifest or revocation
  counts is computed from the current profile whenever it matters, and
  everything held of an artist is rechecked when a chain is adopted or an
  endorsement list arrives. While only a missing list can say, the answer
  is no for anything new, and what was already held is kept but neither
  played nor served.
- **How profiles travel today:** a node asks the peers it fetches from
  for the artist's chain at every fetch and at every revocation refresh
  (a new request type, `supersonic/artist/0`). It checks all of it and
  lets fork choice decide. Nothing is pushed yet.
- **After a forged higher version, a node holds nothing of the release**
  once the artist has recovered, until it fetches the genuine manifest
  again (nodes keep only what can still be on air, so the genuine one was
  dropped when the forgery arrived). Nothing false is played; the release
  is missing on that node in between. Recorded in the threat model.

Not implemented, and where it belongs:

- **Withholding.** Freshness statements and checkpoints that commit to
  the rank and hash of the current profile (ADR 0014, M4). Until then a
  node that reaches only stale or dishonest peers does not learn of a
  recovery.
- **Pushing** a newer profile to a peer that shows an older one (gossip,
  M4).
- **Rotation and recovery in the clients.** Core and the node do
  everything; the CLI creates identities but has no `rotate` or `recover`
  command, and the desktop app has no screens for it. An artist cannot yet
  rotate without writing code. Next in line after this ADR.
- **The recovery key as words** (above).
- **The artist's name.** The table has no field for it. It is the
  extension keys `name` and `about` for now; see `docs/questions.md`.
