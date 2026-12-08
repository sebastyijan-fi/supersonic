# 0021 — Per-artist device identifiers

- **Status:** proposed (the engineer's; needs the architect)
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

## Recommendation

Option 2 with K = 4 on phones and option 1 on desktops is the most the
transport lets us do at a bounded cost, but I would not build either
before deciding what we claim about IP addresses, since the claim "artists
cannot link a listener across each other" is not true of any option while
connections are direct. If the honest claim is "artists cannot link by
key, and can by address unless the listener uses relays", option 3 is
nearly as good as option 2 and far simpler.

## What does not change

The wire format of `docs/spec/holders.md`. A tracker records the key of
the connection an announcement came on, whichever key the device chose to
connect with. Every option above is a change inside the device.
