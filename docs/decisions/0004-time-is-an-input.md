# 0004 — Time is an input to core

- **Status:** accepted
- **Date:** 2026-12-07
- **Milestone:** M1

## Context

The simulator must run the real core logic over 90 simulated days and be
reproducible from a seed. Release dates and the revocation grace period make
the state machines time-dependent.

## Decision

- `core` never reads a clock. Every time-dependent function takes
  `now: Timestamp` (whole seconds since the Unix epoch, UTC).
- States are not stored. `ReleaseRecord::state(now)` and
  `LocalCopy::state(ctx)` derive them from verified facts plus `now`, so
  there is no "tick" to forget and no stored state to go stale.
- `crates/core/clippy.toml` bans `SystemTime::now` and `Instant::now`, and CI
  fails on the lint.

## Alternatives

- **A `Clock` trait injected into core types** — works, but spreads a generic
  or a trait object through every type for no gain over passing a value.
- **Stored states advanced by events** — needs a timer event for
  scheduled to published, and can disagree with the facts.

## Consequences

- Callers own the clock. If a caller's `now` goes backwards, a published
  release can read as scheduled again; nodes should feed a monotonic-adjusted
  wall clock.
- One-second resolution. Enough for release dates and grace periods; network
  timing in the simulator will use its own finer clock.
