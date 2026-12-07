# 0001 — Crate naming and pinned toolchain

- **Status:** accepted
- **Date:** 2026-12-07
- **Milestone:** M0

## Context

The brief names the crate folders `core`, `net`, `node` and so on. A package
literally named `core` would shadow Rust's built-in `core` crate. We also
need local builds and CI to agree on a compiler, since `core` and `sim` must
be reproducible.

## Decision

- Folders keep the brief's names (`crates/core`, ...). Packages are prefixed:
  `supersonic-core`, `supersonic-net`, etc. The CLI binary is `supersonic`.
- The toolchain is pinned in `rust-toolchain.toml` (currently 1.100.1). CI
  reads the same file.
- Workspace lints: `unsafe_code = "deny"`, `missing_docs = "warn"`, clippy
  `all`. CI turns every warning into an error.
- External dependencies are declared once in `[workspace.dependencies]`, and
  `Cargo.lock` is committed and enforced in CI with `--locked`. (Revised
  after the M2 review: requirements are ordinary caret versions, not `=`
  pins. Exact pins in library crates force every dependent onto one patch
  release and block security updates; the lock file is where exact versions
  belong.)
- No `license` field and `publish = false` until licensing is decided.

## Alternatives

- **Unprefixed package names** — `core` collides with the standard library;
  the others would be confusingly generic in dependency trees.
- **Floating `stable` toolchain** — new clippy lints would break CI on
  unrelated commits and builds would differ between machines.

## Consequences

- Bumping the compiler is a deliberate one-line commit. The pin was raised
  from 1.90.0 to 1.100.1 at the start of M2: iroh 1.6, iroh-blobs 0.105 and
  iroh-gossip 0.103 require Rust 1.91 or newer, and 1.100.1 was the current
  stable release.
- `unsafe_code` is `deny`, not `forbid`: `forbid` cannot be relaxed at crate
  level, and uniffi's generated code uses `unsafe`. `crates/ffi` will opt out
  with `#![allow(unsafe_code)]` in M6; every other crate stays strict.
