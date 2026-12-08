# 0015 — Keys on disk and in memory

- **Status:** accepted
- **Date:** 2026-12-08
- **Milestone:** M2 (review fixes)

## Context

A node holds two kinds of secret: its own network key and, on an origin,
artist signing keys. Both are 32-byte Ed25519 seeds. The M2 review found
key files written non-atomically behind an `exists()` check, secrets
passing through `String`s, and nothing wiped after use.

## Decision

- **On disk:** one file per key, the seed as 64 hex digits, written with
  our own codec (no general hex crate touches a secret). A key file is
  created under a temporary name with mode 0600 and linked into place, so
  it is either absent or complete, and an existing key is never
  overwritten.
- **In memory:** buffers we own are `Zeroizing`; ed25519-dalek's `zeroize`
  feature wipes signing keys on drop. Secrets are never formatted into
  `String`s, logged, or put in error messages.
- **Test keys** are fixed seeds marked TEST-ONLY and never leave test code.

## Known limitations

- **Seed copies.** `SecretKey::from_seed` and `Node::add_artist_key` take
  the seed as a plain `[u8; 32]`. An array is `Copy`: the compiler may
  leave copies on the stack and in registers that nothing wipes. Wiping is
  therefore best effort. Closing this fully needs an API that only ever
  borrows the seed from a wiped buffer, and even then the language gives no
  guarantee about moved values.
- **Windows.** Key files are not restricted to the user there; the node
  prints a warning instead.
- **No protection at rest.** Keys are not encrypted on disk and not held in
  an OS keystore or hardware token. Whoever can read the data directory as
  the user has the keys.

## Alternatives

- **The `secrecy` crate or similar wrappers everywhere.** They make leaks
  harder to write but do not remove the copies above. Not worth a
  dependency in `core` yet.
- **OS keystores.** Right for the desktop and mobile apps (M5); the node
  library should take a key provider then.

## Consequences

- An artist's root key on an always-on origin is the weakest point of the
  design today. ADR 0014's separate status key means the root key need not
  be online for a catalogue to stay served.
