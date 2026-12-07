# 0003 — Ed25519 strict verification and domain tags

- **Status:** accepted
- **Date:** 2026-12-07
- **Milestone:** M1

## Context

The artist key signs more than one kind of message. Without separation, a
signature on one kind could be presented as another. Plain Ed25519
verification also accepts some malleable signatures and small-order keys.

## Decision

- The signed bytes are `tag || 0x00 || body`. `body` is the canonical CBOR of
  the message without its signature field. Tags: `supersonic/manifest/v0` and
  `supersonic/revocation/v0`.
- The tags are defined once, in `crates/core/src/domain.rs`, and nowhere
  else.
- Tags contain no zero byte, so the terminator makes the set of tags
  prefix-free: no input in one domain can equal an input in another, now or
  when tags are added.
- The tag carries the protocol version. Each message also has a `format`
  field so a decoder can tell which version it is reading.
- Verification uses ed25519-dalek `verify_strict`.
- `SecretKey::sign` is private to `core`. The only way to sign is through a
  typed message (`Manifest::sign`, `Revocation::sign`), which picks its own
  domain.
- `SignedManifest` and `SignedRevocation` can only be built by signing or by
  a fully verifying `decode`, so an unverified one cannot exist in memory.
- `core` generates no keys: `SecretKey::from_seed` takes 32 bytes from the
  caller, keeping randomness out of `core`.

## Alternatives

- **Ed25519ctx (RFC 8032 contexts)** — equivalent separation, but less widely
  implemented across the platforms we target.
- **A `type` field inside the body** — relies on every parser checking it;
  a prefix cannot be forgotten.

## Consequences

- **The tags are frozen once real releases are signed.** They contain the
  working name "supersonic"; every signature covers its tag, so changing a
  tag afterwards invalidates every existing signature. If the product is
  renamed, decide before launch whether the tags follow. Until then a rename
  is a one-file change.
- Every future signed message (play events in M5) needs its own tag.
- Signing is deterministic, so the same manifest and key always give the same
  bytes and the same hash.
