# 0026 — Fair sharing on an origin that serves many artists

- **Status:** proposed. The shape (deficit round robin per artist, a
  global cap, a control lane, a connection ceiling) is the architect's
  decision of 2026-12-08 (roadmap, A5); the details are the builder's
  proposal.
- **Date:** 2026-12-08
- **Milestone:** M4, after ADR 0025
- **Builds on:** ADR 0022 (origins), ADR 0025 (the transfer layer)

## Context

One origin may serve 20 to 50 artists (a label, a collective, a
friend's server). The review fixes of 2026-12-08 keep their devices
from seeing or disturbing each other's pushes. Nothing yet keeps one
artist's listeners from taking the whole uplink: on a release night
the origin is what the crowd leans on (M3, `release-night.md`), and on
a shared server the other artists' listeners would wait behind it.

The simulator's shared-origin runs found no contention in ordinary
weeks (a busiest hour of 0.2 Mbit/s on 100 Mbit/s). They did not
include a release night. So this ADR describes a mechanism whose need
is expected and **not yet measured**; the run that measures it comes
first (below).

Also decided (question 8): an operator sets a storage quota per
artist.

## Proposal

### 1. Who is charged

Every blob an origin serves is named by releases (the index of
2026-12-08), and a release has one artist. A request for audio is
charged to that artist. A blob named by releases of several artists
(the same file published twice) is charged to the one with the lowest
artist id; it is rare and not worth more.

Requests that are not charged to any artist are **control traffic**:
holder lookups and announcements, revocations, artist chains,
pairing, push, status, health, catalogue heads.

### 2. Sending in turns

Sending is done in **quanta of 64 KiB** (four 16 KiB groups). The
transfer layer of ADR 0025 produces a response group by group, so a
stream can stop between any two.

- Each artist with something to send has a queue of its streams and a
  **deficit**, a number of bytes.
- The scheduler visits artists that have streams waiting, in a ring.
  On each visit the artist's deficit grows by one quantum, and its
  streams send, in turn among themselves, while the deficit covers the
  next piece. An artist with nothing waiting leaves the ring and its
  deficit is set to zero.
- **Work-conserving:** if one artist is alone, it gets everything. The
  scheduler never holds back bytes that could be sent.
- Among one artist's streams: round robin, one piece each, so one
  listener's album does not hold up another listener's first seconds.
- Weights are equal. An operator's weights per artist can be added
  later as a multiple of the quantum, without changing the mechanism.

"Could be sent" means QUIC accepts it: a stream whose receiver is slow
does not hold a turn; it is skipped until it can take a piece.

### 3. The cap

One token bucket for all audio the origin sends, set by the operator
in bytes per second (`--egress-limit`); off by default. Where a
provider bills traffic or the uplink is shared with something else,
this is the operator's knob. The round robin decides who uses what
the cap allows.

### 4. The control lane

Control traffic does not queue behind audio and is not counted against
the cap. It is small by construction (every such request and answer
has a size limit in its spec) and is bounded by the per-device limits
(roadmap, A4). So a revocation or a lookup goes out at once however
busy the origin is.

### 5. Ceilings

- A hard limit on connections (proposed default: 512), and on audio
  streams per connection (8).
- Of the connections, 16 are held back for devices the origin is
  paired with: an artist can always reach their own server.
- At the ceiling a new connection is refused at once (a busy code), not
  left to time out. The asker goes to the next source after 0.3 s as
  it is (the racing of 2026-12-08).
- **The numbers are placeholders until measured.** What a connection
  costs in memory with iroh is not something I know; the ceiling for a
  512 MB server (roadmap, D) is to be set from measurement, and the
  measurement written down.

### 6. Storage

A quota in bytes per paired artist, set by the operator
(`--quota`, default the same for all; per artist later). A push is
checked against it when the manifest has arrived and before any audio
is fetched: the manifest says how large everything is. Over quota, the
push fails and says by how much. What an artist uses is shown in
`Health`.

### 7. What the operator sees

Per artist: bytes sent, streams now, bytes waiting, stored bytes. No
listener addresses (roadmap, B13).

## To be done first: the simulation

A release night on a shared server (30 artists, one releasing), with
sending first-come-first-served and with this scheduler. To report:
for the other 29 artists, failed plays and time to first audio in both
cases; for the releasing artist, how much later the crowd is fed. If
the first case shows no harm at realistic sizes, this mechanism should
wait and the ceilings and quota (sections 5 and 6) go ahead alone.

## What this does not do

- Fairness between listeners of one artist beyond taking turns.
- Anything about incoming traffic (pushes are limited per device
  already).
- Protection against a flood of connections from many addresses: that
  is the ceiling and the limits, and beyond them the provider's
  network.
- Shaping by the kernel. Everything is inside the process.

## Alternatives

- **A token bucket per artist.** Simple, and not work-conserving: an
  artist alone on the server would be held to their share while the
  uplink sits idle.
- **Kernel queueing (tc, cgroups).** Does not know artists inside one
  process; needs root and a particular host.
- **One process per artist.** Fair by the kernel's scheduling, and
  thirty processes do not fit in 512 MB.
- **Nothing.** What there is today.

## Consequences

- The serving path gets a scheduler in the middle of it. It must cost
  nothing measurable when one artist is active (to be measured with
  ADR 0025's throughput figures).
- New operator settings: an egress limit, a connection ceiling, a
  quota. Security-relevant defaults, flagged as such.
- `Health` gains per-artist figures (a change to the origin protocol's
  answer, before the freeze).
