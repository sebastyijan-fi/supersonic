# 0021 — Per-artist device identifiers

- **Status:** accepted (2026-12-08), option 3: one key, rotated
- **Date:** 2026-12-08
- **Milestone:** M4

## Context

ADR 0020 makes each artist's origin the tracker for that artist's
releases, and says: "A device shows each artist a different identifier
(per-artist device identifiers), so that artists cannot link a listener
across each other." It leaves the derivation to M4.

Building the tracker showed why this is not only a derivation. A holder
has to be *reachable*: what a lookup hands out is an address other
devices connect to. In the transport we use, the thing you connect to is
a public key, and a node has one. So the identifier a tracker stores is,
of necessity, the key other devices dial. A different identifier per
artist means a different dialable key per artist.

What is built today (`docs/spec/holders.md`) uses the node's one key. Two
origins that compare their lists can link a device across their artists.

## Options

1. **One network identity per artist.** The device derives a key per
   artist (`BLAKE3 derive_key("supersonic/device-for-artist/v0", device
   secret || artist id)`) and runs a transport endpoint for each artist it
   holds music of. Exactly what ADR 0020 asks for. Cost: an endpoint is a
   socket, a relay connection and keep-alives. A phone that holds music
   by 300 artists would keep 300. I do not think that is workable on a
   phone; on a desktop it may be.
2. **A small fixed number of identities.** The device has K keys (say 8)
   and uses key `hash(device secret, artist id) mod K` for an artist.
   Two artists can link a device only if they fall in the same bucket
   (1 in K), and cannot tell that from a coincidence of two devices
   without more evidence. Cost: K endpoints. Weaker than the decision as
   written.
3. **Identities that rotate.** One key at a time, replaced every N days;
   announcements are re-made under the new key. Artists comparing lists
   on the same day still link the device; what they cannot do is follow
   it over months. Cheap. Does not meet the decision as written.
4. **Leave it.** One key. Say so in the privacy notes.

None of these hides the device's IP address, which any tracker and any
peer that connects directly also sees. On a home connection the address
links a device across artists about as well as a key does. Only relayed
connections hide it, at the cost of the relay's bandwidth. This limits
what any of the options is worth.

## Decision (the architect, 2026-12-08)

**Option 3: one device key, replaced periodically.** No per-artist
endpoints for now.

- A device has one network key at a time. It is replaced when it is
  7 days old (the default; configurable, and 0 turns it off).
- A node that holds an artist's signing key, or is paired with an
  artist's device as an origin or mirror, keeps its key: its address is
  what the artist's profile names, and what the pairing was made with.
- Reasoning: IP addresses link a device's connections anyway unless they
  are relayed, so per-artist keys give weak protection for high
  complexity. Rotation stops any origin from building a long-term
  profile of a device.
- What stays linkable is stated in `docs/spec/threats.md` and in
  [`docs/privacy.md`](../privacy.md).
- Per-artist endpoints (option 1) and a privacy mode in which every
  connection is relayed stay as later options.

This replaces the sentence in ADR 0020, point 1, that a device shows
each artist a different identifier.

## As implemented

- The key is replaced **when the node starts** and finds its key a week
  old or older (`NodeConfig::key_rotation_secs`, `supersonic
  --key-rotation-days`). A node that runs for months without a restart
  keeps its key for as long: replacing the key of a running transport is
  not built. Phones and desktop apps restart often; a long-running
  `supersonic seed` does not.
- **A node has a role** (`NodeConfig::role`, added 2026-12-08 after
  review): listener, origin or mirror. Only a listener's key is
  replaced. The role is written to the data directory (`role`) when a
  node is first run as a server (`supersonic origin`, `supersonic seed
  --mirror`) and holds for every later start, whatever command it is.
  Before this, a server kept its key only once it was paired or held an
  artist's key: a mirror that nobody pairs with, or an origin waiting
  for its first pairing, would have changed key after a week and
  dropped out of every profile that names it. A `role` file that names
  no role stops the node from starting.
- The time the key was made is kept beside it (`node.key.since`). A key
  of unknown age, or one dated in the future, counts as made now.
- Announcements made under the old key are not withdrawn. They run out
  within 24 hours; until then a lookup may name a holder nobody answers
  for, and the asker goes to the next.
- A device paired with an origin (ADR 0022) is an artist's device and
  holds the artist's key, so it does not rotate.

## What does not change

The wire format of `docs/spec/holders.md`. A tracker records the key of
the connection an announcement came on, whichever key the device chose to
connect with. Every option above is a change inside the device.
