# Signed feeds and catalogues

Protocol version 0. Decided in ADR 0024. Implemented in `crates/core`
(`feed`), `crates/net` (the protocol) and `crates/node` (an origin's
catalogue, and reading one). **Built:** the head, the catalogue, the
iroh path. **Not built:** picks lists, the HTTPS path, an artist's
opt-out, starter feeds, the local search index.

A feed is a list that one key signs and replaces as a whole.

## 1. The head

```
head        = CBOR [ kind, key (32 bytes), sequence, issued_at,
                     body root (32 bytes), body size ]
signed head = CBOR [ head (byte string), signature (64 bytes) ]
signature   = Ed25519( key, "supersonic/feed/v0" || 0x00 || head )
```

- `kind`: 0 catalogue, 1 picks list. Any other number is refused.
- `key`: the key that signs. A feed is named by its kind and its key.
- `sequence`: counts up by one with every change. A reader keeps the
  highest it has seen from a key and refuses a lower one.
- `issued_at`: seconds since 1970, by the signer's clock.
- `body root`, `body size`: the body's BLAKE3 root and length. At most
  4 MiB.
- A signed head is at most 512 bytes. Encoding is the canonical CBOR
  subset of the manifest (`manifest.md`); anything else is refused.

## 2. Getting a feed over iroh

ALPN `supersonic/feed/0`. One request per stream, answered on the same
stream.

```
request = CBOR [ kind, key (32 bytes) ]        at most 64 bytes
answer  = the signed head, or nothing
```

A node answers only for a feed it publishes itself. The body is fetched
by the blob protocol (`transfer.md`), by its root, at exactly the size
the head states; a node serves the body of its own current catalogue to
anyone.

A reader MUST check, in this order: the signature; that `kind` and
`key` are the ones asked for; that the body has the stated size and
root; that the body decodes; that the sequence is not lower than one
seen before.

## 3. A catalogue: "this is what I host"

Signed by an origin's network key. The reader asks the node it is
connected to for the catalogue of that node's own key, so the answer
cannot be anybody else's.

```
body          = CBOR [ [ artist entry, … ] ]
artist entry  = [ artist id (32 bytes), name, [ release entry, … ] ]
release entry = [ release id (16 bytes), manifest hash (32 bytes),
                  version, release_at, title, [ tag, … ] ]
```

- Artists ascend by artist id, releases by release id; no id twice.
- At most 4,096 artists and 1,024 releases an artist. Names and titles:
  1 to 256 bytes, no control characters. At most 8 tags of 1 to 32
  bytes. (Nothing fills in tags yet.)
- **What an origin lists:** for every artist whose device it is paired
  with and whose profile it holds, the latest version of each release
  that is not revoked and of which it holds every rendition whole.
  A release whose date has not come is listed; its audio is not served
  before the date, as everywhere.
- The catalogue is made again whenever any of that changes, and at
  start. The last signed head is kept on disk (`catalogue.head`), so
  that the sequence survives a restart and does not move when nothing
  changed.
- **The contact for notices** (specified 2026-12-09, **not built**;
  section 3a). The body becomes
  `CBOR [ [ artist entry, … ], contact ]`.
- **Every entry is a hint.** A reader fetches the manifest named,
  verifies it and its artist's profile as always, and shows nothing as
  the artist's that this did not confirm.

## 3a. The contact for notices

Decided by the architect (roadmap, "Contact for notices"): whoever
hosts music says where a notice about it can be sent. Specified here;
the reference node does not carry it yet.

```
body    = CBOR [ [ artist entry, … ], contact ]
contact = text
```

- `contact` is where the origin's operator receives notices: one of
  - `mailto:` followed by one address, with no `?` part, or
  - an `https://` URL.

  3 to 256 bytes, no control characters, no whitespace. Anything else
  makes the catalogue invalid.
- It is **required**. `supersonic origin` will refuse to start
  listing without one configured (`origin.md`, section 6). It is a
  real field and not an extension because others rely on it: an index
  lists no origin without it (ADR 0028).
- It is covered by the origin's signature like the rest of the body,
  and changing it is a new catalogue. Nothing verifies that anybody
  reads the address: the signature says who named it, no more.
- It is public and republished by indexes, verbatim. An operator
  should use an address made for the purpose.
- A reader shows it as text, on the server's page and with "Report".
  A reader MUST NOT fetch an `https://` contact on its own, and opens
  either form only when the person asks, in the system's mail program
  or browser.
- **Until the freeze** a reader accepts a body of one element, as
  built on 2026-12-08, and treats that origin as having given no
  contact. At the freeze the one-element form goes.

An artist may name a contact of their own: the profile extension
`contact` (`manifest.md`, section 5), same form and limits. Optional,
shown beside the origin's, and relied on by nothing.

## 4. Open

- A sequence seen is remembered in memory only; after a restart a
  reader accepts whatever the origin signs. Persisting it belongs with
  the subscription store.
- An origin that loses `catalogue.head` starts its sequence again at 1,
  which readers that saw a higher one refuse until it has counted past
  it. To be settled before the freeze (a time-based sequence would not
  have this).
- Test vectors, with the freeze.
