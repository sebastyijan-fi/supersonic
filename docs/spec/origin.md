# Origins and pairing

Protocol version 0. Implemented in `crates/core` (`pairing`),
`crates/net` and `crates/node`; decided in ADR 0022. Encoding is the canonical CBOR of [`manifest.md`](manifest.md),
section 1.

An **origin** for an artist is a node that the artist's device has paired
with, or the node that holds the artist's signing key. An origin paired
with holds no key of the artist's. A device may pair with several
servers for one artist; the others are **mirrors**, and nothing below
distinguishes a mirror from the origin. A paired node, and a node that
holds an artist's key, keeps its network key and does not rotate it
([`holders.md`](holders.md)).

## 1. The code

An origin that is willing to pair shows a code: 12 characters of
Crockford's base 32 (`0123456789ABCDEFGHJKMNPQRSTVWXYZ`), 60 random bits,
written `XXXX-XXXX-XXXX`. Read back, case, spaces and dashes are ignored,
`O` is `0`, and `I` and `L` are `1`.

- A code is good for 15 minutes.
- Five requests may present a code, right or wrong; after that the code
  is void.
- A code pairs one device and is then void.
- A new code replaces the old one.

## 2. The pairing statement

```
statement = CBOR [ origin key (32 bytes), device key (32 bytes), artist id (32 bytes) ]
signature = Ed25519( artist's current signing key,
                     "supersonic/pairing/v0" || 0x00 || statement )
```

The keys are the two nodes' network keys, as the transport authenticates
them. A statement is no use to any other origin or from any other device.

## 3. Messages

ALPN `supersonic/origin/0`. One request per stream, answered on the same
stream. A request is at most 4 MiB + 36 KiB (4 231 168 bytes); an answer
at most 1 KiB. A request that is not a request gets an empty answer.

| Request | Encoding |
|---|---|
| Pair | `[0, code (text), chain message (bytes), signature (64 bytes)]` |
| Push | `[1, manifest hash (32 bytes), address (text)]` |
| Status | `[2, manifest hash (32 bytes)]` |
| Revocation | `[3, signed revocation (bytes)]` |
| Profile | `[4, chain message (bytes)]` |
| Health | `[5]` |
| Endorsements | `[6, artist id (32 bytes), endorsement list (bytes, at most 524 288)]` |

| Answer | Encoding |
|---|---|
| Done, or accepted | `[0]` |
| Refused | `[1, reason]`: 0 not paired, 1 bad code, 2 invalid, 3 busy |
| Status | `[2, state, text]`: 0 unknown, 1 fetching, 2 held, 3 failed (text, at most 256 bytes, says why; empty otherwise) |
| Health | `[3, version (text, 1 to 64 bytes), now, started at, releases, complete, holders, checks waiting]`, all uint |

A chain message is that of [`identity.md`](identity.md), section 6. An
address is a peer address, 1 to 2048 bytes.

**Pair.** The origin checks, in this order: that a code is on offer and
this is it (every request that gets this far uses up an attempt); that
the chain message is a valid chain; that the statement is signed by the
artist's current signing key, taking into account any higher-ranking
chain the origin already holds for the artist. Then the device's key is
recorded for the artist, replacing any earlier device, and the code is
void. The origin MUST have the pairing in durable storage before it
answers that it was made; if it cannot store it, it answers *busy* and
the pairing is not made.

**Every other request** is refused as *not paired* unless the key of the
connection is the device recorded for the artist concerned (for Push and
Status, which name a release the origin may not know yet: for any
artist; what follows keeps artists apart all the same).

**Push.** "Fetch this release from me." The address MUST name the key of
the connection, and counts for nothing else: the origin fetches from
where the request came from, as its transport saw it, so that no device
can point it at anyone else. The origin answers at once and works in
the background:

1. It fetches the manifest alone, verifies it, and checks that its artist
   is one the device speaks for. If not, it keeps nothing and the push
   has failed.
2. It fetches every rendition that every track has, and the artwork, by
   the rules of [`transfer.md`](transfer.md), whether or not `release_at`
   has passed. A release with no bitrate that every track has is a
   failed push, not a held one.

**Status.** How far a release *this device* pushed is. Of a release it
did not push, a device is told *held* only if the release is of an
artist it speaks for and the origin holds it whole, and *unknown*
otherwise.

### One origin, many artists

An origin run by a label, a collective or a friend serves many artists,
each paired from their own device. Nothing one artist's device does may
be seen, changed or held up by another's:

- What a device pushed, and how far it is, is recorded per device. One
  device's push of a release neither shows another device's push of it
  nor changes it. Only the manifest's own artist's device can get a
  release onto the origin (step 1 above).
- A device has at most 16 pushes under way; a further one is refused as
  *busy*, to that device only. Asking again for one that is under way is
  not one more.
- The outcome of a push is remembered for 7 days, or until the origin
  needs the room (the reference node remembers 4096 in all and forgets
  the oldest outcome first). A push under way is never forgotten, and
  an origin never refuses a push because of what it remembers.
- Pushed releases are fetched several at a time (the reference node: 4),
  next for the device that has the fewest being fetched. A release is
  not fetched for two devices at once. Profiles, revocations and
  endorsement lists are applied in the order they came and do not wait
  for a release to be fetched.
- Revocation, Profile and Endorsements name their artist and are refused
  from any device but that artist's.
- Health counts only releases of the artists the device speaks for. (Its
  two tracker figures, holders listed and checks waiting, are the
  server's as a whole.)

The reference node pairs at most 64 artists with one origin.

**Revocation, Profile.** Checked like one received from any peer, then
applied.

**Endorsements.** The endorsement list the artist's current profile
names ([`identity.md`](identity.md), section 5). A device MUST send it
after a Profile whose profile names a list: a paired server has nobody
else to ask for it when the device is off, and without it serves nothing
that an earlier key signed. A list that is not the one the profile names
changes nothing.

**Health.** How the origin is doing, for the device's app to show: the
version of its software; its clock (`now`, Unix seconds) and when it
started; how many unrevoked releases it holds of the artists this device
speaks for, and how many of those it holds every rendition of, complete;
how many holders it lists ([`holders.md`](holders.md)) and how many
announcements wait to be checked.

## 4. Delivery before the release date

The rule of [`transfer.md`](transfer.md), "Serving", that no audio is
served before `release_at` is about the network: what a peer gives a peer
that asks. Delivery by an artist's own node to the servers it has paired
with is not serving in that sense, and is allowed before `release_at`,
within exactly these limits:

- **Who sends.** A node that holds the current signing key of the
  release's artist. No other node sends audio before `release_at` to
  anyone: not a paired server to another paired server, not a holder of
  a `publish` delegate key.
- **To whom.** A peer whose key, as the transport authenticated it for
  this connection, is that of a server the sending node has itself paired
  with (section 3, Pair) **for that artist**. A pairing for one artist
  gives nothing of another's.
- **What.** Audio of a release of that artist that is not revoked and
  counts for the artist ([`identity.md`](identity.md), section 4), from
  a copy the sending node holds.
- **The receiving server** MUST NOT serve any of it before `release_at`.
  For it the rule of `transfer.md` holds without exception.

A request that fails any of these is treated as any request for audio
before `release_at`: refused.

## 5. What an origin is trusted with

- The audio of releases before their date.
- Being there: serving, and keeping the list of holders
  ([`holders.md`](holders.md)).
- Passing on revocations. An origin that withholds one keeps serving a
  release the artist took down, to listeners who ask nobody else.

It is not trusted with any key. It cannot publish, revoke, or change the
artist's profile, and nothing it serves is believed without the artist's
signature.

## 6. The server's name and its contact for notices

Built 2026-12-10. An origin's operator is accountable for what it
hosts, and says where a notice can be sent.

- `supersonic origin` takes `--name`, `--contact` and `--description`,
  the first two also from `SUPERSONIC_SERVER_NAME` and
  `SUPERSONIC_CONTACT` in the service's environment. The contact is an
  email address or an `https://` URL; an address given bare is stored
  as `mailto:`. What is given replaces what was kept (the file
  `server-profile` in the data directory); what is not given stays.
- With a name and a contact, both are in the catalogue
  ([`feeds.md`](feeds.md), section 3a). Without, the origin pairs,
  receives, serves and lists as before, says at start that no index
  will list it, and its catalogue carries no profile.
- The contact is the operator's, and applies to every artist on a
  shared origin. An artist's own, optional contact is in their
  profile.
- It will also be on the origin's legal page, once origins have pages
  (roadmap B13).
