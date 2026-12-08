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
question 3 above. Not built. What goes with SLIP-39: its built-in way
to split a key into shares. If splitting is wanted later it needs
another mechanism.

## 10. Support links: decided 2026-12-08

Shown in the official apps as plain outgoing links under the artist's
own label ("Bandcamp ↗", "Merch ↗"). Supersonic never asks for money
for itself; what an artist links to is the artist's responsibility.
Clicks are counted in aggregate only (roadmap, C15).

## 11. Is there anything in an existing store that must be kept?

ADR 0025 replaces the blob store. I propose no conversion of old
stores, because every release so far is a test and the VPS is empty:
the new build would refuse an old data directory and say so.

An artist's encoded audio exists only in the store, and encoding the
same source again need not give the same bytes. **If you have
published anything you mean to keep, say so before the switch** (step
5 of ADR 0025's plan); a conversion tool is then part of the work.

## 12. Tracks as `<hash>.data` or `<hash>.opus` on disk?

The roadmap says `<hash>.opus`. ADR 0025 proposes `.data` for every
blob, since the store also holds manifests and artwork and does not
know which is which; a web server names the content type. `.opus` for
tracks is possible at the cost of telling the store the kind at
import. I will build `.data` unless you say otherwise.

## 13. The four questions at the end of ADR 0024

The starter feeds and who chooses them; whether an origin's signature
on its catalogue is enough; SQLite in the desktop app; whether
upcoming releases are listed. None blocks the transfer layer.

## 14. The exact form of the `supersonic.zone` names

Decided: `supersonic.zone` is the namespace (2026-12-08). Proposed
form, to confirm: `supersonic.zone/<name>/<version>` for signing tags
and ALPNs (for example `supersonic.zone/manifest/v0`), and
`zone.supersonic.desktop` as the app's identifier. Applied with the
freeze, since it changes every signature and test vector.
