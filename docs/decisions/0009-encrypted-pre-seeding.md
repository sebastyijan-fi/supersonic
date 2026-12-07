# 0009 — Encrypted pre-seeding

- **Status:** proposed (design note only; no code, not part of protocol v0)
- **Date:** 2026-12-07
- **Milestone:** after M4

## Context

In protocol v0 no audio chunk is served before `release_at` (ADR 0005):
unencrypted audio on listeners' devices ahead of release would leak. The cost
is that a release cannot be seeded in advance, so on release day every
listener fetches at once and the artist's origin carries the first wave.

## Decision

Proposed, to be designed properly before it is built:

- At ingest the artist encrypts each rendition with a fresh random content
  key. The manifest names the BLAKE3 root of the **ciphertext**, so peers
  verify and serve encrypted chunks exactly as they do plain ones today.
- Encrypted chunks may be served before `release_at`. Peers hold them but
  cannot play them.
- At `release_at` the artist's origin publishes a **key release**: a message
  signed by the artist key, in its own signing domain, carrying the content
  keys for one manifest. It spreads by gossip and is tiny.
- A copy is playable when its chunks are verified, the key release is known,
  and the existing rules hold. Decryption happens at playback.
- The cipher must allow random access per chunk, so that streaming and
  seeking keep working (for example a stream cipher keyed per blob with the
  chunk index as the counter, or an AEAD per chunk).

## Alternatives

- **Keep v0 behaviour** — simple, no key handling; release-day load falls on
  the origin and on the first listeners.
- **Pre-seed only to trusted supporter nodes, unencrypted** — moves the leak
  risk to "whoever runs a supporter node".
- **DRM** — out of scope and against the point of the project. This proposal
  protects only the window before release; afterwards the key is public.

## Consequences

- Release day costs almost no extra bandwidth: only the key travels.
- The origin must be online at `release_at`, or delegate key publication.
  Whether keys may be escrowed with the server is an open question.
- Timed secrecy is only as good as the artist's key handling: one leaked
  content key leaks that release early.
- Adds a signed message type, a manifest field for the cipher, and a new
  condition in the copy state machine: a protocol version bump.
- Stored copies stay encrypted on disk, with the key alongside, unless nodes
  decrypt after release. Either is fine, since the key is public by then.
