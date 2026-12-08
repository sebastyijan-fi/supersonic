# Open questions for the architect

Most important first. Each has the context, the options, a
recommendation, and what is blocked by it.

## 1. The artist's name is not a field of the profile

**Context.** ADR 0017's profile table has keys, origins, support links
and extensions, and nothing that says what the artist is called. Every
client needs a name to show, and the index needs one to search. For now
it is the extension keys `name` and `about`. Extensions "can never be
relied on for anything that matters" (ADR 0018), and readers may ignore
them, so this is a stopgap.

**Options.**
a. Leave it an extension. No format change. Clients that ignore
   extensions show an id instead of a name.
b. Add `name` (text, 1 to 256 bytes, required) as a real profile field
   before the freeze. `about` stays an extension.
c. Add `name` and `about` as real fields.

**Recommendation.** b. A name is the one thing every reader needs; a bio
is not. It costs one field now and a version bump later.

**Blocked.** Nothing today. It must be settled before the v0 freeze,
and before the desktop app's identity screens are built on real
profiles. Adding it changes the test vectors once more.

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

## 5. Per-artist device identifiers cost a network identity each

**Context.** ADR 0020 decided that a device shows each artist a
different identifier. A holder has to be dialable, and our transport
dials a public key; so a different identifier per artist means running a
separate network endpoint per artist whose music the device holds. That
is hundreds on a phone. The tracker is built and works with the node's
one key; origins that compare lists can link a device. IP addresses link
devices regardless, unless connections are relayed.

**Recommendation.** ADR 0021 (proposed) lists four options. Mine: decide
first what we claim about IP addresses. If the claim is "not linkable by
key; linkable by address unless relayed", rotate one key every N days
(simple). If more is wanted, a small fixed number of keys per device.

**Blocked.** Nothing is blocked from working. What is blocked is saying
that artists cannot link listeners: today they can. The wire format does
not change whichever option is taken.

## 6. `supersonic origin`: the pairing design, and audio leaving the device early

**Context.** The roadmap's product decisions describe the origin and
pairing; no ADR specified them. I built them (branch `origin-pairing`,
ADR 0022 proposed, `docs/spec/origin.md`). Two things in it are yours to
decide:

- *The wire format and the two proofs.* Pairing needs the one-time code
  **and** a statement signed by the artist's signing key. The roadmap
  mentions only the code. Without the signature, whoever sees the code
  can make the server an origin for any artist.
- *An exception to a rule in the spec.* "No audio is served before
  `release_at`, by anyone" cannot hold if a release is to be on the
  server when its date comes. The exception: the node holding the
  artist's key sends early to an origin it has paired with for that
  artist, and to nobody else. Core's rule is untouched; the node's gate
  makes the exception.

**Recommendation.** Accept both. The alternative to the exception is
encrypting pre-release audio, which is a larger design.

**Blocked.** Merging `origin-pairing`. Everything after it in the
roadmap's row: installer, systemd unit, Docker image, updates, TLS,
health in the app. None of that is built.
