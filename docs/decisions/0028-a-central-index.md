# 0028 — A central index, built from origins' catalogues

- **Status:** proposed. That Supersonic runs an index at launch is the
  architect's decision of 2026-12-09 (roadmap, "Correction,
  2026-12-09"); how is the builder's proposal. Not built; to be
  implemented after the transfer layer (ADR 0025).
- **Date:** 2026-12-09
- **Builds on:** ADR 0024 (catalogues, as built: `docs/spec/feeds.md`),
  `docs/spec/links.md`

## Context

With catalogues and links alone, a new listener has to be handed a
server before hearing anything. The decision: Supersonic runs an index,
so that a listener can find all music on every listed server.

Fixed by the decision:

- Origins' signed catalogues stay the source of truth. The index is an
  **aggregator**: it reads the catalogues of origins that registered
  and combines them.
- The protocol does not depend on it. The app uses Supersonic's index
  by default and supports several; users add and remove them.
- Registration is opt-in per origin, asked by the installer ("List
  this server in the Supersonic index?", default yes).
- The app downloads a signed snapshot and searches on the device. No
  query reaches the index. A live query service may come later for
  scale, without query logs. No listening data, ever.
- Metadata only: no audio, no artwork.
- The index honours the blocklist by delisting, and needs a notice
  form, statements of reasons and an abuse contact.

## Proposal

### 1. What an index is

A signing key and an HTTPS address. The app knows an index as
`https://<host>/i/<index key>`, in the manner of a link. Supersonic's
is built into the official apps; any other is added by pasting its
address.

### 2. The snapshot is the catalogues themselves

The index does not rewrite what origins say. It publishes a feed
(ADR 0024's head, **kind 3**), signed by the index key, whose body is
a table:

```
body  = CBOR [ [ entry, … ] ]
entry = [ origin link, signed catalogue head (bytes) ]
```

and it serves each listed catalogue's body, unchanged, by its root:

```
<base>/feed                     the index's signed head
<base>/blob/<root in hex>       its table, and every catalogue body
```

- **The index cannot invent or alter an entry.** Every catalogue in
  the snapshot still carries its origin's signature, and the app
  checks it. An index can only leave an origin out or keep an old
  version of its catalogue (the app refuses one older than it has
  seen).
- **Updates are incremental for free.** A catalogue body that did not
  change has the same root and is not fetched again. A refresh is the
  head, the table, and the bodies that changed.
- **Compression** is HTTP's (zstd or gzip). The files are static: any
  web server or CDN serves them, and the index process need not face
  the internet at all.
- **Size.** A catalogue entry is about 120 bytes a release. 10,000
  releases: about 1.2 MB before compression; 1,000,000: about 120 MB,
  which is where the live query service, or a sharded table, becomes
  necessary. Not before.
- Limits: 65,536 origins a table; the catalogue limits of ADR 0024 per
  origin. An index may set lower ones.

### 3. In the app

- Snapshots go into the local full-text index that ADR 0024 already
  plans (SQLite FTS5). Search runs there. Each result says which
  server lists it; opening it is opening a release link.
- Refreshed a few times a day, head first.
- What the index's host learns: that an address fetched the snapshot,
  and when. Not what was searched, opened or played. Fetches carry no
  account and no device identifier.
- Removing an index removes its entries. Servers a person added
  themselves are unaffected.
- **This needs an HTTPS client in the app**, which it does not have
  today (links are opened over iroh). A new dependency, to be chosen
  and flagged when built.

### 4. Registering

- `supersonic origin` gains a setting, asked by the installer and
  changeable later: listed in which indexes (default: Supersonic's).
- To register, the origin sends the index its link and a statement
  signed with its network key: "list me in index `<index key>`", with
  a time. To leave: the same, saying so. Nothing but the origin's own
  key can do either.
- The index then reads the origin's catalogue from the origin itself,
  over iroh, as any listener does (`supersonic/feed/0`). That the
  origin answers under its key is the proof that the link is its own.
- **Re-reading:** when the origin tells it of a new catalogue (it
  sends its new signed head), and on a schedule (daily) regardless.
- An origin that has not answered for 30 days is dropped from the
  table, and returns by answering again.
- An artist who opted out of their origin's catalogue (ADR 0024, not
  built) is in no index, by construction.

### 5. Delisting, and saying so

- The index applies the compliance blocklist (roadmap, A7) by leaving
  out what it names: an origin, an artist at an origin, or a release.
  For the last two the origin's catalogue cannot be passed on
  unchanged; the table entry then carries the list of what is left
  out, and the app hides those.
- Every removal is published in a signed, public list with its reason
  (the statement of reasons), so that delisting is visible and can be
  contested.
- A notice form and an abuse contact belong to whoever operates the
  index. They are documents and an address, not code.

### 6. What Supersonic stores

For each registered origin: its link, its signed catalogue, when it
was last read, and whether it was delisted and why. No audio. No
artwork: covers are fetched by the app from the origin or the mesh.
No accounts. Web server access logs are the only personal data, and
how long they are kept is a decision (below).

## What this does not solve

- **Spam.** Anyone can run an origin, fill a catalogue with a million
  titles, and register. Per-origin limits bound the size, not the
  nuisance. Whether listing is open to all or needs a look first is a
  decision (below).
- **Ranking.** There is no listening data, by decision. Search orders
  by text match and date. Picks lists are how taste gets in.
- **Names.** Two artists may share one; the result shows the server,
  and "official host" only where the artist's profile says so (ADR
  0024).
- **One operator's reach.** Whoever runs the default index decides
  what most listeners can find. Other indexes and links stay possible,
  and the removal list is public; that is the whole counterweight.

## Decided by the architect, 2026-12-09

1. **On by default.** The index is on and removable; starter picks
   are offered, not on.
2. **Who is listed:** any server that registers and passes automatic
   checks: it is reachable, its catalogue is valid, and it gives an
   abuse contact. No human review. Removal only on verified notices.
   ("Hosts are accountable.")
   *What this adds, to be specified before it is built (a wire
   format, so flagged):* an origin has to publish an abuse contact,
   which nothing carries today; the registration statement of section
   4 is the natural place, and `supersonic origin` needs a setting for
   it. What "verified" means for a notice is the operator's procedure,
   not code.
3. **Operator:** the architect, for now. The legal entity is still an
   open decision.
4. **Access logs:** one day.

The questions as they were asked:

1. **Default on, or offered?** The correction says the app uses
   Supersonic's index by default. The answer on starter feeds
   (question 13) was "offered, never subscribed to silently". I take
   the index as on by default and removable, and starter picks as
   still offered. Say if that is wrong.
2. **Who may be listed?** Any origin that registers, or only after
   somebody looked? Open listing invites spam; review makes Supersonic
   a gatekeeper, which the second batch ruled out for publishing.
3. **Who operates it?** A legal entity, a contact for notices, a
   domain and a server. None of it is mine to set up.
4. **Access logs:** kept how long? I propose none beyond what running
   the server needs (a day), written into the privacy text.

## Alternatives

- **The index rewrites catalogues into one database file** and signs
  that. Smaller, and then nothing in it is verifiable but the index's
  word, and every refresh is the whole file.
- **A query service only.** Sees every search. Ruled out by the
  decision, except later and beside the snapshot.
- **No index** (ADR 0024 as first written). Corrected.

## Consequences

- A third feed kind, a registration message and the HTTPS layout, all
  before the freeze, with test vectors.
- An origin's catalogue is now republished by others, verbatim. An
  origin must not put in it what it would not publish.
- The app gains an HTTPS client and SQLite.
- Supersonic becomes an operator with duties: notices, reasons, a
  contact, uptime of a static site.
