# Origins and pairing

Protocol version 0. Implemented in `crates/core` (`pairing`),
`crates/net` and `crates/node`; **proposed** in ADR 0022 and not yet
accepted. Encoding is the canonical CBOR of [`manifest.md`](manifest.md),
section 1.

An **origin** for an artist is a node that the artist's device has paired
with, or the node that holds the artist's signing key. An origin paired
with holds no key of the artist's.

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

| Answer | Encoding |
|---|---|
| Done, or accepted | `[0]` |
| Refused | `[1, reason]`: 0 not paired, 1 bad code, 2 invalid, 3 busy |
| Status | `[2, state, text]`: 0 unknown, 1 fetching, 2 held, 3 failed (text, at most 256 bytes, says why; empty otherwise) |

A chain message is that of [`identity.md`](identity.md), section 6. An
address is a peer address, 1 to 2048 bytes.

**Pair.** The origin checks, in this order: that a code is on offer and
this is it (every request that gets this far uses up an attempt); that
the chain message is a valid chain; that the statement is signed by the
artist's current signing key, taking into account any higher-ranking
chain the origin already holds for the artist. Then the device's key is
recorded for the artist, replacing any earlier device, and the code is
void.

**Every other request** is refused as *not paired* unless the key of the
connection is the device recorded for the artist concerned (for Push and
Status: for any artist).

**Push.** "Fetch this release from me." The address MUST name the key of
the connection. The origin answers at once and works in the background:

1. It fetches the manifest alone, verifies it, and checks that its artist
   is one the device speaks for. If not, it keeps nothing.
2. It fetches every rendition that every track has, and the artwork, by
   the rules of [`transfer.md`](transfer.md), whether or not `release_at`
   has passed.

**Revocation, Profile.** Checked like one received from any peer, then
applied.

## 4. Audio before the release date

[`transfer.md`](transfer.md) says no audio is served before `release_at`.
One case is excepted:

- The node that holds an artist's current signing key MAY serve the audio
  of that artist's release before `release_at` to a peer whose
  authenticated key is that of an origin it has paired with for that
  artist, if the release is not revoked and counts for the artist.
- To anyone else, and by anyone else, the rule stands. An origin holds
  what it fetched early and serves none of it before `release_at`.

## 5. What an origin is trusted with

- The audio of releases before their date.
- Being there: serving, and keeping the list of holders
  ([`holders.md`](holders.md)).
- Passing on revocations. An origin that withholds one keeps serving a
  release the artist took down, to listeners who ask nobody else.

It is not trusted with any key. It cannot publish, revoke, or change the
artist's profile, and nothing it serves is believed without the artist's
signature.
