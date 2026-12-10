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

## 7 to 9: decided 2026-12-08

- **7. The address fields of Announce and Push:** dropped at the
  freeze, not before. On the freeze checklist in `docs/roadmap.md`.
- **8. What one artist may take of a shared origin:** a storage quota
  per artist that the operator sets, and fair-share serving, after the
  first real deployment. The next simulation is a release night on a
  shared server.
- **9. The VPS:** updated to `main` (`998e84e`) on 2026-12-08, with the
  architect's go-ahead; the steps and the server's state are in the
  worklog.

## 3a. The recovery key as words: BIP-39, not SLIP-39 (decided 2026-12-08)

The architect decided BIP-39, because the Rust SLIP-39 crates are
unmaintained. This replaces the choice recorded in ADR 0017 and in
question 3 above. **Built 2026-12-10** (`docs/spec/identity.md`,
section 8): twelve words; the key derived with BLAKE3, no passphrase. What goes with SLIP-39: its built-in way
to split a key into shares. If splitting is wanted later it needs
another mechanism.

## 10. Support links: decided 2026-12-08

Shown in the official apps as plain outgoing links under the artist's
own label ("Bandcamp ↗", "Merch ↗"). Supersonic never asks for money
for itself; what an artist links to is the artist's responsibility.
Clicks are counted in aggregate only (roadmap, C15).

## 11. Old stores: decided 2026-12-08

No conversion. Everything so far is a test; the architect keeps his
masters and encodes again.

## 12 and 13: decided 2026-12-08

- **12.** `<hash>.data` for every blob; what a file is comes from the
  manifest.
- **13.** ADR 0024 accepted, with the answers written into it: starter
  feeds are tiny, removable and offered, never silent; an origin's
  signature is enough for listing, and an origin is an artist's
  "official host" only if the artist's profile lists it, otherwise
  "listed by"; SQLite with FTS5 in the app; upcoming releases listed
  with audio locked.

## 14. Decided 2026-12-08

Names on the wire take the `supersonic.zone/...` form too. On the
freeze checklist.

## 15. Decided 2026-12-09: the central index

Answers: (1) on by default and removable, starter picks offered;
(2) any server that registers and passes automatic checks (reachable,
valid catalogue, abuse contact), no human review, removal only on
verified notices; (3) the architect operates it for now, the legal
entity still open; (4) access logs one day. Written into ADR 0028 and
the roadmap. As asked:

Recorded: Supersonic runs a central index at launch (roadmap,
"Correction, 2026-12-09"). ADR 0028 proposes how, and asks:

1. Is the index on by default in the app (my reading), while starter
   picks stay "offered, never silent"?
2. May any origin that registers be listed, or only after a look?
3. Who operates it: the legal entity, the contact for notices, the
   domain, the server?
4. How long are the index's web access logs kept? Proposed: a day.

## 16. Decided 2026-12-10: after the pipeline slice

Answers: (1) real fields, all optional, not extensions: profile bio
(about 4 KiB), photo (blob hash and size), gigs (date, venue, city,
ticket URL), and the support links widened into one list of label,
URL and kind (support, social, other; about 16); release note (about
2 KiB); on the freeze checklist, with vectors. (2) By hand, offline
minisign key; CI builds and makes SHA256SUMS. (3) `v0.1.0-alpha.1` as
a pre-release now; `v0.1.0` after the walk. (4) On by default, never
locking the operator out; opt-out flags; time sync on. The questions
as asked:

Asked in the report at the top of `worklog.md`.

1. **Artist voice as extensions.** May the specification define these
   optional signed keys: on a profile `photo` (the BLAKE3 hash and size
   of an image, fetched like artwork) and `gigs` (text, at most what an
   extension holds); on a manifest `note` (the artist's words about the
   release)? `about` is specified already. Extensions cannot decide
   validity, and a reader that does not know them ignores them, so
   this is the cheapest place; the cost is the 1,024-byte limit on all
   extensions of one document together, which a bio and gigs will
   meet. The alternative is real fields in the profile and manifest,
   which is a format change to make before the freeze.
2. **The release signing key:** who holds it, and whether CI may sign
   (convenient; a compromised repository then signs too) or the
   architect signs each release by hand (slower; what "offline key"
   means).
3. **The first release tag**, which publishes binaries.
4. **Hardening the server** (firewall default-deny, SSH keys only,
   unattended upgrades, swap): build into the installer as defaults,
   as opt-in flags, or leave to the operator? The first two can lock
   an operator out of their own machine.
