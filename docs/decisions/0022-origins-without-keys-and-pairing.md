# 0022 — An origin holds no key; the artist's device pairs with it

- **Status:** accepted (2026-12-08), as proposed, with point 4 reworded
  by the architect and applied to paired mirrors
- **Date:** 2026-12-08
- **Milestone:** M4

## Context

The roadmap's product decisions make the artist's own server the primary
origin, and say: the origin prints a one-time code, the artist enters it
in the app or CLI, which then pushes releases, also ahead of
`release_at`; the root key never touches the server; everything on the
server can be rebuilt from the artist's machine.

Until now "origin" in the code meant "the node that holds the artist's
signing key". That is the artist's laptop, not a server.

## Decision

1. **An origin is a node an artist's device has paired with.** It holds
   no artist key. For that artist it does what the key-holding node did
   as an origin: it treats its own knowledge of revocations as fresh
   (there is nobody else to ask: it is told), it serves the artist's
   releases under the ordinary serving rules, and it keeps the list of
   holders (ADR 0020).

2. **Pairing takes two proofs.**
   - *The code* shows that whoever pairs controls the server: twelve
     characters (60 bits) shown by the server, good for 15 minutes, five
     attempts and one use. The device dials the server by its key, so the
     code goes to that server and no other.
   - *A statement signed by the artist's current signing key*, naming the
     origin's key, the device's key and the artist, shows that whoever
     pairs is the artist. Without it, anyone who saw the code could make
     the server an origin for an artist of their choosing, and it would
     then vouch for that artist's revocation status to listeners.

   The origin records the device's network key. From then on that key,
   authenticated by the transport, is what authorizes requests. Nothing
   on the server can sign anything in the artist's name.

3. **The device pushes; the origin pulls.** A push is "fetch this
   release from me". The origin fetches the manifest first and alone,
   checks that its artist is one the device speaks for, and then fetches
   every rendition with the ordinary verified fetch. Profiles and
   revocations are sent whole and checked like any other. The origin
   queues what it is asked and answers at once; the device asks how far
   it is.

4. **Delivery to the artist's own servers is not serving.** "No peer
   serves audio before `release_at`" is a rule about the network: what
   one peer gives another that asks. The artist's own machine putting a
   release on the servers it has paired with, over a connection in which
   both ends are authenticated, is outside that rule: it is the artist
   moving their own files. So *the node that holds an artist's signing
   key sends that artist's audio before the date to a node it has paired
   with for that artist, and to nobody else.* That holds for every
   server paired with, the origin and mirrors alike: M3 showed mirrors
   halve the plays that fail while an origin is down, so a mirror must
   have the release when its date comes too. A paired server serves
   none of it until the date, to anyone, another paired server
   included. Core's rule for a copy (`LocalCopy::may_serve_chunk`) is
   unchanged; the node's gate, which knows who is asking, lets the
   delivery through.

## What this costs

- **A pre-release copy exists on a server.** Whoever controls the server
  has the audio early. It is the artist's server; a label's or a
  collective's server listed as an origin would be the same, and the
  artist chooses that by pairing.
- **A server compromise gives the attacker:** the unreleased audio, the
  ability to stop serving or to serve old data, and the ability to
  withhold a revocation from listeners who ask only that server. It does
  **not** give them a key: they cannot publish, revoke, or change the
  profile. The artist re-pairs a new server and lists it in the profile.
- **The device's network key becomes a credential** on the origin. If the
  device's data directory is copied, the copy can push to the origin, but
  only things the artist's key signed.
- An origin's address is stored on the device as given at pairing. If
  the server moves, the artist pairs again.

## Not decided, not built

- The status delegate (ADR 0014) the roadmap allows an origin to hold.
- Unpairing, and listing paired origins in the profile automatically.
- The installer, the systemd unit, the Docker image, automatic updates,
  TLS, the health display in the app, the warning before a scheduled
  release. `supersonic origin` runs in a terminal.
- A test vector for the pairing statement in `vectors-v0.txt`.
- The origin fetching what it lacks on its own after a restart: it is
  told again by `supersonic push`.

## Many artists on one origin

Added 2026-12-08, after an external review and by the architect's
direction: the service hosts nothing, so most artists will be on a
server someone else runs for twenty or fifty of them. That case is the
normal one, not the exception. The rules are in `docs/spec/origin.md`,
"One origin, many artists": pushes recorded per device, a limit on
pushes under way per device, outcomes forgotten by age, a pairing
stored before it is confirmed, releases fetched several at a time and
in turn between devices. Not built: a storage quota per artist, a cap
on what one artist's listeners may take of the uplink, more than one
device per artist, unpairing, and an operator's view of who is paired.

## Mirrors

A mirror is a second server the artist's device has paired with. Nothing
distinguishes it from the origin in the protocol: it is paired the same
way, pushed to the same way, and keeps a list of holders if the profile's
`origins` names it. `supersonic push` sends to every server paired for
the artist.

## Alternatives considered

- **Give the origin a `publish` delegate key.** Rejected: a server
  compromise would then let the attacker publish in the artist's name
  for up to a year.
- **The device uploads (push in the transport sense).** The origin would
  accept blobs from a peer. Pulling reuses the verified fetch with its
  size limits, and the only new permission is the narrow one in point 4.
- **Code only, no signature.** See point 2.
- **Encrypt pre-release audio and release the key at the date.** Would
  remove the exception and the early copy on the server. It is a larger
  design (key release needs the artist's device or a timelock) and was
  not asked for.
