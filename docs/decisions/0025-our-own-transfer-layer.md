# 0025 — Our own transfer layer in place of iroh-blobs

- **Status:** accepted by the architect, 2026-12-08. Step 1 of the
  plan (the store) is built and merged; **the rest is paused** until
  the desktop app runs on the real node, which then serves as the
  acceptance test for the switch. No conversion of old stores
  (question 11, agreed: everything so far is a test, the architect
  keeps his masters and encodes again).
- **Date:** 2026-12-08
- **Milestone:** M4
- **Changes:** ADR 0010 (which chose iroh-blobs "as a replaceable
  transport" and said what would replace it)

## Context

ADR 0010 put iroh-blobs behind a trait of our own, `BlobTransport`,
because its README says it is "not yet considered production quality".
That is still what the README of the pinned version (0.105.0) says.

Reasons to replace it now, before anything real is stored in it:

- **Crash recovery.** Upstream issue #254 (open; read 2026-12-08): a
  partial copy is recorded only when a fetch ends. A process killed
  during a fetch leaves the data, outboard and sizes files on disk, and
  the reopened store answers `NotFound` for the blob: everything is
  downloaded again. An origin on a small VPS that is restarted during a
  push, or a laptop closed during an album, is this case.
- **An opaque store.** Blobs live in a database and files whose layout
  is the library's. Small blobs are inlined in the database. We cannot
  serve the files to a web server (roadmap, C14), cannot delete at once
  (deletion is removing a tag and waiting for a collector, by default
  every 5 minutes; a takedown must be a delete), and cannot say what a
  crash leaves behind.
- **Things we work around already:** a collector that must run and
  tags on everything; classifying its errors by where they arose
  (2026-12-08: a refusal that arrived late was taken for a peer that
  was away); a gate bolted on its request events.
- **A race we cannot fix from outside** (2026-12-08): a blob fetched
  again at the moment the collector is deleting its untagged bytes can
  end up tagged and gone. Our own part of that fault is fixed (a
  dropped blob is no longer taken for held); what is left is inside
  the library, and rare.
- What we use of it is small: one blob, ranges of it, verified. `core`
  verifies chunks with `bao-tree` itself already (`core::chunk`).

## Proposal

### 1. The boundary stays

`BlobTransport` (ADR 0010) is kept as it is. `node`, `core` and the
apps do not change. The new implementation is a second type in `net`
beside `IrohBlobs`, and replaces it when it passes the same tests.
iroh 1.x stays: endpoints, QUIC, hole punching, relays.

### 2. On disk: plain files

(Question 12, decided 2026-12-08: `.data` for every blob. What a file
is comes from the manifest.)

```
<data dir>/store/v1/<first two hex digits>/<hash in hex>.data
                                           <hash in hex>.obao
                                           <hash in hex>.part
<data dir>/store/v1/tmp/
```

- **`.data`**: the blob's bytes, at their own offsets. A partial copy is
  a sparse file of the blob's full length. For a track this file *is*
  the Ogg Opus file: a web server can serve it as it stands.
- **`.obao`**: the outboard, the tree of hashes above the 16 KiB
  groups (ADR 0007), in bao-tree's pre-order layout, at fixed offsets,
  so that a partial copy holds exactly the hashes on the paths of what
  it has. About 64 bytes per 16 KiB: 0.4% of the data.
- **`.part`**: only for a partial copy. A header (magic, version, the
  blob's size, which was proven by its last chunk) and a bitfield, one
  bit per 16 KiB group: verified and on disk. **No `.part` file means
  the copy is complete.**
- A blob is held if and only if its `.data` file is at its final path.
- Nothing is inlined and there is no database. A 300-byte manifest is
  three small files.

*Departure from the roadmap's wording,* which says `<hash>.opus`: the
store holds manifests, artwork and endorsement lists too and does not
know which blob is which, so the extension is `.data` for all. The web
layer names the content type. If the architect wants `.opus` on disk
for tracks, the node can tell the store the kind at import; it costs a
parameter on the trait.

### 3. Writing, and what a crash leaves

The rule: **the bitfield never says more than the disk holds.**

- Receiving: a group is verified against the root in memory, then
  written to `.data` and its parent hashes to `.obao`. Every 1 MiB or
  1 second, and when the transfer ends or fails: `fdatasync` of both,
  *then* the bitfield is updated and synced.
- After a kill at any point the bitfield names only groups that were
  synced before it was written. At worst the last megabyte is fetched
  again. Nothing unverified is ever marked.
- Importing a file (publish): hashed into `tmp/`, outboard written,
  synced, then renamed into place: `.obao` first, `.data` last.
- Completing a partial copy: sync, then remove `.part`.
- **Deleting:** rename `.data` into `tmp/` (the blob is gone from that
  instant, for every new request), then remove `.obao`, `.part` and the
  renamed file. Transfers under way hold the file open; the store
  cancels them (it keeps a count of readers per blob).
- At start: `tmp/` is emptied; `.obao` or `.part` files without a
  `.data` file are removed.
- No collector. The node already knows which blobs its releases name
  (the index of 2026-12-08). At start, and after a delete, the node
  gives the store the set to keep and the store removes the rest.
  Deletion is otherwise explicit and immediate.
- A bit that is set over bytes that have since rotted is caught by the
  receiver, which verifies everything. A serving node that reads a
  group which does not match its outboard clears the bit and refuses.

### 4. On the wire

ALPN `supersonic/blob/0`. One request per QUIC stream.

```
request  = CBOR [ root (32 bytes), [ [first group, groups], … ] ]
response = size (8 bytes, little-endian)
           then, in pre-order, the parent hash pairs and 16 KiB groups
           that the ranges need: bao-tree's encoding of a range query
```

- At most 16 ranges, ascending, not touching. A request is at most
  1 KiB.
- The answer is what `bao-tree` produces and verifies today, and what
  `core::chunk` checks. A receiver verifies each group before it keeps
  or passes on a byte, as now.
- **Refusals are explicit:** the stream is reset with a code: 1 not
  served (the gate said no: unreleased, revoked, not this node's to
  serve), 2 not held, 3 that part not held, 4 busy. A reset is always
  the peer's answer; a lost connection is something else. (The fault
  of 2026-12-08 came from having to guess this.)
- The size proof stays: a requester that does not know the size asks
  for the last group first and checks the size against the manifest
  before asking for content.
- This becomes normative in `docs/spec/transfer.md`, with test vectors
  (a small blob, the request, the exact response bytes).

The other protocols (revocation, artist, holders, origin) are ours
already and do not change.

### 5. What the store must never need

- Memory per transfer is bounded by a few groups (64 KiB or so),
  whatever the blob's size. No blob is read into memory to be served.
- A single-artist origin must fit in 512 MB with room (roadmap, D).
  Memory under load is measured and written down as part of this work.

## Migration plan

1. **The store** as a module of `net`, with no network: import, read,
   ranges held, write verified groups, delete, start-up repair. Unit
   and property tests (bitfield against a model; random interleavings
   of writes and "crashes" that drop unsynced writes).
2. **The protocol**: serving and fetching over iroh streams, with the
   gate, timeouts and the size proof. The hostile test peer (`RawPeer`)
   speaks it too.
3. **One test suite for both.** `crates/net/tests/transfer.rs` is made
   generic over the transport and runs against `IrohBlobs` and the new
   one. The new one is done when it passes everything the old one
   does.
4. **Kill tests** that the old one cannot pass: a child process is
   killed (SIGKILL) during a fetch and during an import; the store is
   reopened; what it says it holds must verify, and a fetch must resume
   instead of starting over.
5. **Switch** `node` and the apps to it. Run the whole workspace's
   tests. Measure memory and throughput against the old one on the
   same machine and write both down.
6. **Remove** iroh-blobs from the workspace, with its collector
   settings and tags. Update `transfer.md`, ADR 0010, the runbook.
7. Install on the VPS (with the architect's go-ahead).

**Old stores.** There is no real data anywhere: the VPS is empty and
every release so far is a test. I propose **no conversion**: the new
build refuses a data directory with an old store and says so. *If the
architect has published anything he wants to keep, say so before
step 5*: an artist's encoded audio exists only in the store, and
encoding the same source again need not give the same bytes, so a
conversion would then be needed (it means keeping iroh-blobs for one
more release, as an export tool).

**The two builds do not talk to each other** for audio (different
ALPN). There is no deployed network to keep compatible.

## Effort, honestly

In sessions of the length of the ones so far (one is roughly a working
day of the builder's):

| Step | Sessions | What could make it longer |
|---|---|---|
| 1. Store | 2 | bao-tree's API for a sparse outboard is low-level and thinly documented; iroh-blobs' own store is the only large example |
| 2. Protocol | 1 to 2 | cancelling cleanly on delete and shutdown |
| 3. Shared test suite | 1 | |
| 4. Kill tests | 1 | making them reliable in CI |
| 5. Switch and measure | 1 to 2 | about 250 tests exist; some depend on timing that will change |
| 6. Remove, document, vectors | 1 | |
| **Total** | **7 to 9** | |

Not in the estimate: Windows and macOS file semantics (renaming and
deleting files that are open differ on Windows; the desktop app will
meet this, and CI runs on Linux only today); fair sharing (ADR 0026);
web pages on an origin.

What I am least sure of: step 1. If bao-tree's outboard handling for
partial files turns out to need more than its public API gives, the
fallback is our own outboard layout (the tree is simple; `core`
already computes roots), at about one more session.

## Alternatives

- **Stay on iroh-blobs and wait.** Its crash recovery and production
  status are not ours to schedule.
- **iroh-blobs 0.35**, which its README names for production: an older
  line on an older iroh; we would move backwards across a rewrite and
  still have an opaque store.
- **Keep iroh-blobs for transfer, our own files for the store.** Its
  protocol code is tied to its store.
- **Plain HTTP range requests between nodes.** No verification of a
  range without the tree; no hole punching.

## Consequences

- A new on-disk format (`store/v1`) and a new wire protocol
  (`supersonic/blob/0`), both ours to keep stable and both to be frozen
  with the rest of v0.
- We own the code that touches the disk. A bug there loses music; the
  kill tests and the property tests are the defence, and they are part
  of the work, not after it.
- One dependency fewer, and a large one (iroh-blobs brings a database).
- Takedown is a delete that takes effect at once (roadmap, B9).
- The files can be served by an origin's web pages (C14) and counted
  per artist (ADR 0026).
