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
| `crates/server`, `crates/sim`, `crates/ingest`, `apps/*`, `packages/*` | AGPL-3.0-only |
| `docs/` (the spec and the ADRs) | CC BY 4.0 |

- Each crate states its license in its own `Cargo.toml`. `publish = false`
  stays for now.
- The texts are in `LICENSE-MIT`, `LICENSE-APACHE`, `LICENSE-AGPL` and
  `docs/LICENSE`.
- Contributions are accepted under the Developer Certificate of Origin
  (DCO 1.1): every commit carries a `Signed-off-by` line, and CI enforces it.
  See `CONTRIBUTING.md`. There is no CLA.
- A permissively licensed crate must never depend on an AGPL crate. The
  reverse is fine.

## Alternatives

- **Everything permissive** — easiest adoption, but allows a closed fork of
  the whole service.
- **Everything AGPL** — would keep third parties from embedding the protocol
  in their own clients and nodes.
- **A CLA instead of the DCO** — keeps the right to relicense, at the cost of
  a hurdle for contributors and a central rights holder.

## Consequences

- Third-party clients can link the protocol crates under MIT or Apache-2.0.
- Anyone running a modified backend as a service must publish their changes.
- The mobile and desktop apps are AGPL. App store distribution of AGPL code
  by the copyright holders is fine; third parties redistributing through app
  stores may run into store terms.
- With the DCO and no CLA, contributors keep their copyright. **Relicensing
  the AGPL parts, including offering them under a commercial license, would
  need the consent of every contributor to those parts.** That is accepted:
  it fits a project meant to have no middlemen. Switching to a CLA later
  only covers contributions made after the switch.
- Commits made before the DCO was adopted (2026-12-07) are all by the
  founder.
