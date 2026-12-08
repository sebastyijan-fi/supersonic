# 0022 — An origin holds no key; the artist's device pairs with it

- **Status:** proposed (the engineer's design for a product decision
  already taken; the wire format and one exception to a serving rule need
  the architect)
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

4. **One exception to "no audio before the release date".** The spec
   says no audio is served before `release_at`, by anyone. A release that
   must be on the server when its date comes has to get there earlier.
   So: *the node that holds an artist's signing key serves that artist's
   audio before the date to a node it has paired with as an origin for
   that artist, and to nobody else.* The origin holds it and serves none
   of it until the date. Core's rule for a copy
   (`LocalCopy::may_serve_chunk`) is unchanged; the exception is in the
   node's gate, which now knows who is asking.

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

## Alternatives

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
