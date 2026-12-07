# 0008 — Licensing

- **Status:** accepted (decided by the architect)
- **Date:** 2026-12-07
- **Milestone:** M1

## Context

The repository is going public. The protocol only matters if others can
implement and embed it; the service built on top should not be taken closed.

## Decision

| Part | License |
|---|---|
| `crates/core`, `crates/net`, `crates/node`, `crates/ffi` | MIT OR Apache-2.0 |
| `crates/server`, `crates/sim`, `crates/ingest`, `apps/*` | AGPL-3.0-only |
| `docs/spec` | CC BY 4.0 |

- Each crate states its license in its own `Cargo.toml`. `publish = false`
  stays for now.
- The texts are in `LICENSE-MIT`, `LICENSE-APACHE`, `LICENSE-AGPL` and
  `docs/spec/LICENSE`.
- A permissively licensed crate must never depend on an AGPL crate. The
  reverse is fine.

## Alternatives

- **Everything permissive** — easiest adoption, but allows a closed fork of
  the whole service.
- **Everything AGPL** — would keep third parties from embedding the protocol
  in their own clients and nodes.

## Consequences

- Third-party clients can link the protocol crates under MIT or Apache-2.0.
- Anyone running a modified backend as a service must publish their changes.
- The mobile and desktop apps are AGPL. App store distribution of AGPL code
  by the copyright holders is fine; third parties redistributing through app
  stores may run into store terms.
- Not yet decided: contribution terms (DCO or CLA). Relicensing later needs
  either a CLA or every contributor's consent.
- Everything else under `docs/` (ADRs) is not covered by the table.
