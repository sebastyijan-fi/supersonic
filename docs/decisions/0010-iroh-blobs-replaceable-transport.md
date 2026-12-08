# 0010 — iroh-blobs as a replaceable transport

- **Status:** accepted; revised 2026-12-07 after the external M2 review.
  **The replacement this ADR provides for has been decided**
  (2026-12-08, roadmap A2): iroh-blobs goes before any public launch,
  the `BlobTransport` boundary stays. How: ADR 0025 (proposed). Until
  that is built, this ADR describes the code.
- **Date:** 2026-12-07
- **Milestone:** M2

## Context

iroh 1.x is stable, but iroh-blobs (0.105.0 at the time of writing) says in
its own README that it is not yet considered production quality. We want its
verified streaming and resumable store now, without tying the protocol or the
rest of the code to it.

Checked against the pinned versions: iroh-blobs hashes with plain BLAKE3 and
groups chunks in 16 KiB blocks (`IROH_BLOCK_SIZE`, chunk log 4), the same
root and grouping as `core` (ADR 0007).

## Decision

- `core` depends only on `bao-tree`. It knows nothing about iroh.
- `net` defines a narrow trait of our own, `BlobTransport`: add bytes or a
  file, ask what is held locally (verified byte ranges), read, export, fetch
  one blob from one peer with progress, shut down. Its types are ours
  (`PeerAddr`, `FetchError`, `LocalBlob`, `ServeGate`); no iroh-blobs type
  crosses it.
- `IrohBlobs` is the only implementation and the only module that imports
  iroh-blobs. `node` is generic over the trait.
- Every incoming request passes a `ServeGate` supplied by the node, so what
  is served is decided by `core` state, not by what the store happens to
  hold. Only single-blob get requests are accepted; push and multi-blob
  requests are disabled.
- `FetchError::Tampered` is distinguished from "unavailable" and
  "unreachable", because the node treats a peer that sends bad data
  differently from one that is merely offline.
- Reachability defaults to `Direct`: no relay, no address lookup, no contact
  with any third party. `PublicRelays` (n0's public relays and discovery) is
  opt-in. Which relays production uses is an open architecture question.
- The exact versions of both crates are fixed by `Cargo.lock`.

If iroh-blobs is not production-ready by launch we replace `IrohBlobs` with
our own request/response over plain iroh streams, using the same bao-tree
encoding `core` already verifies. Nothing above `net` changes.

### Revision after the M2 review

- `PeerAddr` used to print and parse as an iroh-blobs ticket, which put an
  iroh-blobs format in every address users exchange and broke the promise
  above. It now has a text form of our own: the public key in hex, then
  `@` and a comma-separated list of socket addresses and `https://` relay
  URLs. Nothing outside `net` depends on iroh, iroh-blobs or bao-tree, test
  code included: the misbehaving test peer lives in `net` behind the
  `test-util` feature.
- `fetch` takes a `SizeLimit`. The transport first has the peer prove the
  blob's size (its last chunk, verified against the root) and refuses a
  blob of the wrong size before requesting any content.
- Connecting and waiting on a quiet peer both time out (10 s and 20 s by
  default).
- `revocation` asks a peer what it knows about a revocation of a release.
  It is our own protocol on plain iroh streams (ALPN
  `supersonic/revocation-status/0`), the first that does not go through
  iroh-blobs. `delete` removes blobs.
  With iroh-blobs, deletion is removing our tag and letting its collector
  reclaim the bytes, so the store now runs its collector (every 5 minutes
  by default) and every blob we keep is tagged.
- The connection cache is bounded and drops closed connections; `shutdown`
  closes the store as well as the endpoint.

## Alternatives

- **Use iroh-blobs types throughout** — less code now, but a rewrite of
  `node` and the apps if we move off it.
- **Write our own protocol now** — full control, but it duplicates a store
  with partial-blob resume before we know we need to.

## Consequences

- The wire format between peers is currently the iroh-blobs get protocol
  under its ALPN. That is an implementation fact, not yet a Supersonic
  protocol rule; `docs/spec/transfer.md` says what is normative.
- The trait fetches one blob from one peer. Fetching one blob from several
  peers at once is built above it (M4) by range, which will need a
  range-fetch method added to the trait.
