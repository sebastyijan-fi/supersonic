# 0024 — Catalogues and picks lists

- **Status:** accepted by the architect, 2026-12-08, with the answers
  to its four questions written in below. **Built (2026-12-08):** the
  feed head, the catalogue, the iroh path, reading one in the desktop
  app (`docs/spec/feeds.md`). **Not built:** picks lists, HTTPS, the
  artist's opt-out, starter feeds, the search index. One departure:
  a subscription is the link of `docs/spec/links.md`, not the
  `supersonic:feed/…` form of section 1.
- **Corrected 2026-12-09:** this ADR was written on the premise "no
  central index at launch". The architect has corrected that: he did
  not decide it, and **Supersonic runs a central index at launch**.
  Catalogues stay as built and are the source of truth; the index is
  an aggregator of them (ADR 0028, proposed). Picks lists and links
  remain, as curation and discovery, not as the only way in. Where the
  text below says there is no index, read it with this.
- **Date:** 2026-12-08
- **Milestone:** M5 (beside the index)

## Context

A listener has to find music somehow. A central index is the usual
answer, and it makes whoever runs it the party that lists and links
everything, with the duties that go with that, and the party that sees
every search.

The premise when this was written (corrected, see above): none at
launch. Origins say what they host; anyone may
recommend; the app subscribes and searches on the device. Third
parties may build aggregators, as the Podcast Index does for feeds, and
then the index's duties are theirs.

What exists already: releases are signed by artists and name no host;
an artist's profile lists origins; a paired origin knows which
releases of which artists it holds.

## Proposal

### 1. One mechanism: a signed feed

Both things below are a **feed**: a list that one key signs and
replaces as a whole.

```
head      = CBOR [ kind, key (32 bytes), sequence, issued_at,
                   body root (32 bytes), body size ]
signature = Ed25519( key, "supersonic/feed/v0" || 0x00 || head )
```

- `kind`: 0 catalogue, 1 picks list. (2 is kept for the compliance
  feed, roadmap A7, which wants the same properties.)
- `sequence`: a counter. A reader keeps the highest it has seen from a
  key and ignores anything lower: an old list cannot be replayed.
- `body root`, `body size`: the body is a blob like any other, fetched
  and verified by the transfer rules. At most 4 MiB.
- A reader that has the head knows whether anything changed without
  fetching the body.

Where a feed is had from:

- **HTTPS:** `<base>/feed` (head and signature, CBOR) and
  `<base>/blob/<body root in hex>`. Any static host will do, which is
  what lets a curator without a server publish.
- **iroh:** ALPN `supersonic/feed/0`, request `[kind, key]`, answer
  head and signature; the body by the blob protocol.

A subscription is a key and one or more places:
`supersonic:feed/<key in hex>?at=<url or peer address>`. The key is
what is trusted; the place is only where to look.

### 2. A catalogue: "this is what I host"

Signed by an origin's network key.

```
body  = CBOR [ [ artist entry, … ] ]
artist entry  = [ artist id, name, [ release entry, … ] ]
release entry = [ release id, manifest hash, version, release_at,
                  title, [ tag, … ] ]
```

- Lists only releases that the origin holds whole, that are not
  revoked, and whose artist it is paired with. **Releases whose date
  has not come are listed too** (decided by the architect, 2026-12-08),
  with their date, cover and metadata, for the app's "Out soon" area;
  their audio stays locked until `release_at`, as everywhere. An artist
  who wants a surprise publishes on the day.
- **Opt-in per artist.** A paired device says whether its artist is
  listed (a new request on the origin protocol). Default: listed. An
  artist who shares links by hand and wants no listing can have that.
- Limits: 4,096 artists, 1,024 releases per artist, names and titles
  as in manifests, 8 tags of 32 bytes.
- Every entry is a hint and nothing more. The name and the title are
  there to be searched. **What a client shows as the truth comes from
  the artist's signed profile and manifest**, fetched from that origin
  and verified. An origin that lists a release under a false title is
  caught when the release is opened; until then a client marks text it
  has not verified, and never shows a catalogue's name for an artist
  whose profile it holds.

### 3. A picks list: "this is what I recommend"

Signed by any key. A curator is a key and a name; nothing registers
them.

```
body  = CBOR [ title, about, [ pick, … ] ]
pick  = [ artist id, release id or null, note, [ place, … ] ]
```

- `release id` null: the artist as a whole.
- `note`: up to 280 bytes of the curator's own words.
- `place`: where the artist is found (peer addresses or `https://`
  entries, as in a profile's `origins`), so that a pick can be opened
  by someone who has never heard of the artist's origin. Up to 4.
- Up to 4,096 picks.
- A pick names an identity, not a file: it cannot make anything play
  that the artist did not sign, and a revoked release stays revoked.

**An aggregator** is someone who reads many catalogues and publishes
what they found as picks lists (or as an HTTP search service of their
own, which is theirs to run and answer for). The format needs nothing
more for that; sharding one list over several for a large catalogue is
left until somebody has that problem.

### 4. In the app

- A few starter feeds are bundled: Supersonic's own picks, and
  catalogues of origins that agreed to it. They are subscriptions like
  any other and can be removed.
- Feeds are refreshed a few times a day, by head first.
- The bodies go into a local full-text index (SQLite FTS5). **Search
  never leaves the device.** What a feed's host learns is that a device
  subscribes, and when it refreshes; over iroh, under a key that
  rotates weekly (ADR 0021).
- Search results say which feed they came from. Blocking or muting an
  artist (roadmap, B11) is a local filter over the same index.
- Unsubscribing removes that feed's entries.

### 5. What follows for origins

`supersonic origin` builds its catalogue from what it holds, signs it
with the key it already has, and serves it on both paths once it has
an HTTPS endpoint (the same one as release pages, C14). Without one,
over iroh only.

## What this does not solve

- **Starting from nothing.** Somebody has to give a listener a first
  feed. The bundled ones do; who chooses them is an editorial decision
  of Supersonic's, small and visible, and removable by the user.
- **Spam.** Anyone can publish a feed of anything. Nobody is subscribed
  to it by default, which is the whole defence.
- **Completeness.** There is no "search everything". That is the
  price, and an aggregator's opening.
- **Names.** Two artists can have one name; a catalogue can use any
  name. Identity is the artist id and its verified profile.
- **The compliance blocklist** needs its own ADR. It can be a feed of
  kind 2 by this mechanism; what following it obliges a node to do is
  not decided here.

## The questions this ADR asked, and the answers (2026-12-08)

1. **Starter feeds:** tiny and removable. At first the architect's own
   origin's catalogue, and a "Commons" catalogue once there is one. On
   first run they are **offered** ("Start with these?"), never
   subscribed to silently.
2. **An origin's signature on its catalogue is enough for listing.**
   Every release is still verified by its artist's signature when
   fetched. **An origin is shown as an artist's official host only if
   the artist's profile lists that origin;** otherwise the app says
   "listed by <origin>", not that this is the artist's home.
3. **SQLite with FTS5 in the desktop app:** yes.
4. **Upcoming releases:** listed, audio locked (section 2).

As asked:

1. **Who may be in the bundled starter set**, and by what rule? (An
   editorial question; the format does not care.)
2. **Is a catalogue signed by the origin's key enough**, or should an
   artist also sign their part? I propose the origin's key only: the
   releases prove themselves when opened, and an artist's signature on
   a listing would need the artist's device at every change.
3. **SQLite in the app** (`rusqlite` with the bundled library): a
   large, very standard dependency, in the desktop app only, not in
   the node. Named as an example in the decision; I take that as a yes
   unless told otherwise.
4. **Upcoming releases.** *Decided 2026-12-08: listed, audio locked
   (section 2).*

## Alternatives

- **A central index** (the first batch of decisions). Withdrawn for
  launch by the architect.
- **A distributed hash table of releases.** Finds exact keys, not
  words; open to anyone's entries; ADR 0020 already declined one for
  holders.
- **Gossip of release announcements between nodes.** Every node then
  carries everyone's listings, wanted or not, and spam travels as far
  as music does.
- **RSS or ActivityPub.** Close in spirit. Neither carries our
  identities or hashes; a mapping can be published beside a feed later
  without changing it.

## Consequences

- M5's index is replaced by this. Accounts, the fingerprint check and
  verification, which were planned around an index, need another look.
- Two new signed formats before the freeze (the head and the two
  bodies), with test vectors.
- An origin's key now signs something people rely on. It must not
  change (the role of 2026-12-08 sees to that), and moving an artist
  to another origin changes which catalogue lists them.
- Supersonic lists nothing itself except what it picks, and those picks
  are a list like anyone's.
