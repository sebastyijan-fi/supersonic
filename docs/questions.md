# Open questions for the architect

Most important first. Each has the context, the options, a
recommendation, and what is blocked by it.

## 1. The artist's name as a profile field: decided and built

Decided 2026-12-08 (the recommendation, option b): `name` is a required
field of every profile, 1 to 256 bytes; `about` stays an extension.
Built: `docs/spec/identity.md`, section 2 (key 12; `extensions`,
`signer` and `signature` moved up by one), new test vectors,
`supersonic keygen --name`, `supersonic rename`. **This changed the
profile's encoding: profiles signed before it do not decode.** None
existed outside tests.

## 2. A revocation signed by a key that was later retired

**Context.** ADR 0017 says two things. "Rotation": everything signed by
a previous key, retired or compromised alike, needs an endorsement.
"Revocations and rotation": a revocation is permanent unless its key is
declared compromised and the revocation is not endorsed. For a
revocation signed by a key that is later *retired*, the first says it
needs listing and the second says it stays.

**Implemented.** It stays in force without being listed. Revocations by
a compromised key need listing.

**Options.** a. Keep that. b. Require listing for both, as for
manifests; then a rotation with an incomplete list brings revoked
releases back.

**Recommendation.** a. A takedown that silently lapses is the worse
failure.

**Blocked.** Nothing. ADR 0017 states the reading under "As
implemented"; the spec follows it.

## 3. The recovery key as words: SLIP-39

**Context.** The review of ADR 0019 asked for SLIP-39 to be weighed
against BIP-39-style words when ADR 0017 was implemented. Done, in ADR
0017: SLIP-39, a 128-bit secret, one 20-word share now, more shares
later with no protocol change.

**Recommendation.** Confirm, or say what should weigh differently
(familiarity of twelve words against a checksum that catches three
wrong words and a built-in way to split the key).

**Blocked.** The desktop app's real identity setup. Nothing in core:
the protocol sees one recovery key however it is written down.

## 4. Rotation and recovery have no user interface

**Context.** Core and the node implement rotation, recovery and
endorsement lists, with tests. The CLI creates identities but cannot
rotate; the desktop app runs on a mock. An artist cannot rotate or
recover today without writing code.

**Recommendation.** CLI commands `rotate` and `recover` (the second
takes the recovery key on standard input, builds the endorsement list
from what the node holds, and shows it for review) before the first
real deployment. I did not build them in this session because they are
not in the roadmap's list; say if they should come before M4's protocol
work.

**Blocked.** Nothing in the protocol. The first real artist should not
publish before this exists.

## 4a. Decided 2026-12-08: the recommendations above stand

The architect: "take your recommendations unless they change a Product
decision". Applied: question 2 (as implemented already), question 3
(SLIP-39 confirmed; not built, it comes with the app), question 4 (`supersonic rotate` and
`supersonic recover` built). Question 1 (the name as a profile field):
built, see above.

## 5. Per-artist device identifiers: decided

Decided 2026-12-08: one device key, replaced weekly; no per-artist
endpoints for now. ADR 0021 (accepted). Built.

## 6. Pairing and audio leaving the device early: decided

Decided 2026-12-08: accepted as proposed (ADR 0022). Pairing takes the
code and the artist's signature. Delivery to paired servers, mirrors
included, is outside the rule against serving before `release_at`;
`docs/spec/origin.md`, section 4, says exactly when.

## 7. The address fields of Announce and Push say nothing any more

Since the review fixes an origin uses only the address it saw a request
come from. `address` in Announce (`holders.md`) and in Push
(`origin.md`) must still name the sender's key and is otherwise
ignored.

- a. Leave them until the freeze, then remove them. *(Recommended: one
  format change instead of two; nothing depends on them.)*
- b. Remove them now.

Blocks nothing.

## 8. What one artist may take of a shared origin

A device has a limit on pushes under way and nothing else. On a server
with 30 artists, one artist can fill the disk, and one popular release
takes the uplink from the others (the simulator run says how much:
`docs/results/m4/shared-origin.md`).

- a. A storage quota per artist that the operator sets (default: none),
  and serving shared out between artists when the uplink is busy.
  *(Recommended, after the first real deployment: both need an
  operator's configuration, which does not exist yet.)*
- b. Nothing in the protocol; the operator's problem.

Blocks nothing now; matters before a label runs one.

## 9. Your VPS runs the build from before the review

The origin installed on your server on 2026-12-08 is unpaired and
holds nothing, and it is the build this review was about. I have not
touched it since. Updating it is one command from this machine
(`deploy/install.sh --binary`, as before); say if I should, or run it
yourself by the runbook.

