# 0017 — Artist identity that survives a lost or stolen key

- **Status:** proposed (from the design review; to be implemented before M4, together with ADR 0018)
- **Date:** 2026-12-08
- **Milestone:** before the v0 freeze

## Context

Today an artist *is* an Ed25519 public key: manifests and revocations
name `artist_pubkey`, and a release is identified by (key, release id).
If the key is lost the artist can never publish or revoke again. If it is
stolen the thief is the artist, for good. Nothing can be done about either
after the format is frozen. ADR 0014 already needs a place to list an
artist's status signers, and the fallback origin and patron pinning need a
place to list origins. All of that is one document: the artist profile.

## Proposal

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

| Field | Meaning |
|---|---|
| `artist_id`, `version` | Versions only go up. A node keeps the highest it has verified. |
| `signing_key` | The key that signs manifests, revocations and profiles now. |
| `recovery_key` | Signs profiles only. Kept offline. (A quorum of keys later, optionally.) |
| `delegated` | Keys with a scope and an optional expiry: `publish` (a label or distributor may sign manifests) or `status` (may sign freshness statements only, ADR 0014). Withdrawn by publishing a profile without them. |
| `retired` | Earlier signing keys, each marked `retired` or `compromised`. |
| `endorsed` | For compromised keys: the root of a Merkle tree over the hashes of the manifests and revocations the artist stands by. |
| `origins` | Origins and mirrors, in the order to try them; the fallback origin last. |

A profile is valid if it is signed by the `signing_key` or the
`recovery_key` of the previous version (the genesis document being
version 0), and its version is one higher. A node verifies the chain from
the genesis document, or from the highest version it already trusts.
Profiles travel as revocations do: a node that holds a newer one sends it
along with the manifest.

### Rotation, and what happens to old releases

There is no trusted clock in the protocol, so a node cannot tell whether
something was signed before or after a key changed hands. The rule
therefore does not depend on time:

- **Retired key** (routine rotation; the key is not believed to be in
  anyone else's hands): everything it signed stays valid. Nodes refuse
  what they first see signed by it after they have learned of its
  retirement. That is a local and imperfect test, and it is enough,
  because nobody hostile holds the key.
- **Compromised key**: nothing it signed is valid unless its hash is in
  the `endorsed` tree of the current profile. The artist, with the new
  key, endorses the real catalogue once. A manifest then travels with its
  proof of endorsement (a few hundred bytes).
- **Two valid profiles with the same version** (a thief and the artist
  both rotate): the one signed by the recovery key wins; between two
  signed by the same key, the conflict is reported as an anomaly and
  neither replaces what the node has.

Whoever holds the recovery key has the last word. Losing both keys, or
having the recovery key stolen, still ends the identity; a quorum of
recovery keys is the later answer to that.

## Open questions for the architect

1. **Revocations by a stolen key.** A revocation is permanent, and a thief
   with the signing key can revoke the whole catalogue. Proposed: the
   compromised-key rule applies to revocations too, so that one which is
   not endorsed stops counting and the release can be fetched again. That
   makes "permanent" mean "permanent unless the key that signed it is
   declared compromised", which the spec must then say.
2. **May a `publish` delegate revoke** what it published? Proposed: no;
   only the signing key revokes.
3. **Endorsement proofs** add a hash path to every manifest of an artist
   whose key was compromised. Acceptable? The alternative is to re-sign
   every manifest as a new version, which changes every release's hash
   chain.
4. **How a node first gets a profile.** Proposed: from whoever serves the
   manifest, like the manifest itself; the origins in a profile are then
   hints for the next fetch.

## Alternatives

- **Keep keys as identities and add a "successor" statement.** Does not
  help when the key is stolen: the thief signs the successor.
- **A registry run by the service.** Simple, and puts every artist's
  identity in one party's hands; the protocol would no longer work
  without it.
- **A DID method.** More machinery than this needs.

## Consequences

- `artist_pubkey` disappears from manifests, revocations and
  `ReleaseKey`; every test vector changes. There is no deployed network,
  so there is nothing to migrate.
- Verifying a manifest needs the profile chain: one more object to fetch
  and cache per artist, and one more thing a peer can withhold. The
  freshness rule of ADR 0012 has to cover profiles as it covers
  revocations.
- ADR 0014's list of status signers lives in the profile.
- The `DuplicateAudio` anomaly compares artist ids.
