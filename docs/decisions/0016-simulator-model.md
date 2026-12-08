# 0016 — The simulator: what it runs, what it assumes

- **Status:** accepted
- **Date:** 2026-12-08
- **Milestone:** M3

## Context

M3 asks how the mesh behaves with a thousand listeners over ninety days
and a catalogue with a long tail:
how much traffic peers carry, how fast playback starts, who serves and who
earns, and what lands on artists' origins. The answers are only worth
having if the simulator cannot be tuned towards them, and if it is clear
which parts are the real protocol and which are assumptions.

## Decision

### What is real

Each simulated peer holds real `supersonic-core` state:

- Every release is a real manifest, signed with a real (test-only) Ed25519
  key. A peer learns of a release by decoding and verifying those bytes.
- A peer's knowledge of a release is a real `ReleaseRecord`; a takedown is
  a real signed revocation applied to it.
- Every copy is a real `LocalCopy`. Whether a peer may serve a chunk is
  `LocalCopy::may_serve_chunk`: the release date, the revocation, and the
  freshness of the revocation check are core's rules, not the simulator's.
- What to evict (`cache::victims`), whom to keep as a neighbour
  (`topology::select_neighbours`, `jaccard_permille`) and whom to ask first
  and in parallel (`fetch::plan`, `hedge_width`) are core's policies. They
  are new in M3 and pure; the node adopts them in M4. The scored eviction
  policies compute in integers (`core::fixed`, Q32.32 with golden-value
  tests), so a phone, a server and the simulator rank alike.
- The steps of a fetch are the node's as built: connect, fetch the
  manifest if unknown, ask about a revocation, have the size proved,
  request the data. Each costs a round trip. A "none known" answer carries
  the time it is good as of and is passed on unchanged (ADR 0012).

The debug build asserts that no transfer ever starts for an unreleased
release or from a peer that knows the release is revoked.

### What is modelled

- **The network.** A link per device kind (download, upload, delay), an
  upload shared equally among the transfers running when a transfer starts
  (not re-divided later), and a cut when either end goes offline. No
  packet loss, no congestion control.
- **NAT.** A share of devices is behind a NAT that defeats hole punching.
  Two such devices reach each other only through a relay, which is slower.
  Everything else connects directly.
- **Slowness.** A request to a listener's device is sometimes slow for a
  reason on that device's side, independently each time; a play sometimes
  starts slowly for a reason on the listener's own side, which delays
  every request of that play. Hedging can help with the first and not
  with the second.
- **Requests and ranges, not chunks.** A transfer is one event for a
  range of a track; a request is a stream, not one round trip per chunk
  (as in iroh-blobs), so the size of a request is not a parameter. A
  device serves a track only once it holds all of it; serving the verified
  part of an incomplete track is modelled only in the release-night model
  below.
- **Bytes, not content.** Nothing is hashed. A faulty device's upload fails
  verification at the first chunk because the model says so. So "hash
  failures" counts injected faults and what recovering from them costs; it
  says nothing about whether verification works. That is tested in `core`
  and `net`.
- **Time to first audio** is the time until the first 16 KiB chunk is
  verified, the same definition as the M2 measurement.
- **Discovery.** With the random and cohort overlays a peer asks all its
  neighbours at once who has a track, which costs a round trip and tells
  each of them what it wants. With the sketch overlay and no noise, peers
  have shown each other their libraries, so no question is needed. With
  noise (`sketch_epsilon` 1 to 3) each peer publishes a 256-bit one-bit
  MinHash sketch with every bit flipped with probability
  1 / (e^epsilon + 1); the flips are fixed per device. Neighbours are then
  chosen by the estimated overlap, and the report gives the error of that
  estimate.
- **Holder lookup** (switches, not in the protocol). When no neighbour
  has a track, the peer looks further, and fetches from up to three
  holders it is given. It was added because the baseline showed that most
  misses are tracks which some online device holds. Four ways are
  modelled, and what each would reveal in a real network differs more
  than what it finds:

  | Way | In the simulator | Who would learn what |
  |---|---|---|
  | `tracker` | One party has a perfect, instant index of which online device holds which whole track. | The tracker learns every device's cache as it changes, which is its listening history in all but play counts, and every request. This is data the project decided not to collect. |
  | `origin` | The same index, held per artist by the artist's origin; no answer while that origin is down. | Each artist learns which devices hold that artist's music, and who asks for it. Nobody sees a whole library. An origin already sees who fetches from it. |
  | `dht` | The same holders, found in 600 ms; a device stays listed for an hour after it goes offline. | Anyone who asks the table learns which addresses hold a track; a library can be reconstructed by asking for every track. No single collector, and no access control at all. |
  | `cohort` | 30 more online devices of the peer's cohort are asked directly (any devices, if it has no cohort). | 30 more devices learn one track the peer wants. Nobody learns what anyone holds, except by answering yes. |

  In all four a holder that is named learns what the peer wants, as a
  neighbour does today. The index is perfect and current in the first
  three; a real one lags.
- **Hybrid start** (a switch): when the neighbours have said no, the
  origin is asked for the first two chunks at the same moment as the
  lookup starts; the rest of the track comes from the holders found.
- **The server.** It appears three times: it lists releases (and delists a
  revoked one at once), it hands a peer random online peers to choose
  neighbours from, and, when switched on, it assigns cohorts and publishes
  once a day, per release, how many devices hold it, what they weigh as
  holders and how much it is asked for.
- **The fallback origin** holds every artist's blobs and no keys. It
  serves under the same rules as any peer, and its revocation check is as
  fresh as the artist's origin's last answer to it.
- **Eviction** is by copy (a release at one bitrate). "Last used" is the
  last play, not the last upload. With `keep_heads`, an evicted copy keeps
  the first chunks of each track.
- **Availability** is measured, not computed: every hour, for every
  listed release, is some online listener device holding a whole track of
  it? Devices follow a daily schedule in one time zone, so they are not
  independent. Next to the measurement the report gives what the
  independence formula predicts from the same holders' uptimes
  (1 - e^-W, W the sum of -ln(1 - uptime)). A device's weight uses its
  true uptime over the run, which a real server could only estimate.
  "Holds a release" means at least one whole track of it, so both figures
  flatter the mesh a little for a particular track. The share of requests
  that found no online holder, by contrast, is counted per track: no
  online listener device held all of that track at the bitrate wanted.
- **Freshness.** A device serves a release for `grace_hours` after its
  last revocation check and checks every `refresh_hours`, and also
  whenever it comes online. The longest a revoked release can still be
  served by a device that has not heard is the grace period.
- **Fetch window** (a switch): the player keeps 35 seconds ahead, so a
  skipped play fetches only its start. Bytes are modelled; the pacing of
  the top-ups is not (a full play still arrives in one transfer). Radio
  wake-ups on mobile data are counted by rule: one for a burst, one per
  10-second top-up otherwise, two for "burst once past 30 seconds". The
  energy figures (10 J per wake-up, 1 microjoule per byte) are round
  numbers of the right order, not measurements.
- **Warm-up.** Caches start empty. The first 30 days are simulated and
  not measured; earnings, takedowns and the per-day CSV cover all 90.

### The release-night model

`supersonic-sim crowd` is a separate and much coarser model: one new
track, one origin, a crowd arriving within 30 seconds, time in steps of
200 ms and data as a fluid. Fans fetch in order as fast as they can; an
uploading fan can serve anyone behind it. It exists to answer whether a
crowd can feed itself and whether that depends on serving incomplete
copies. It has no churn, no NAT and no verification, and the origin
shares its uplink equally, so everyone suffers alike when it is
overloaded.

### What is assumed

Every number in `Scenario` is an assumption. The ones that matter most,
and that nobody has measured for Supersonic:

| Assumption | Default | Why it matters |
|---|---|---|
| Device mix | 72% phones, 20% laptops, 8% supporters | Decides who can serve at all. |
| Phone online time | 45 to 90 min a day, all of it playing | Phones can only serve while online. |
| Phones seeding at night on wifi and charging | 25% of phones, 6 h | Mobile operating systems may not allow it. |
| Repeat plays | 55% of plays | Repeats are served from the device; only the rest touch the network. |
| Catalogue | 5,000 artists, about 50,000 tracks, for 1,000 listeners | Decides how long the tail is. |
| Popularity | Zipf, exponent 1.0 (0.8 and 1.2 also run) | Decides how often anyone nearby holds what is wanted. |
| Early skips | 30% of plays, after 15 seconds | Skipped plays are not paid, and need only a start. |
| Taste | 8 genres; a listener likes one six times and another three times as much | Decides how much a taste overlay can help. |
| Cache | 1 GB phone, 5 GB laptop, 50 GB supporter | Decides what is still held when someone asks. |
| Hard NAT | 40% of phones, 10% of other devices | Two such devices need a relay. |
| Slow requests | 10% peer-side, 10% listener-side, 400 ms each | Decides what hedging can gain. |
| Origin outages | one per 30 days, 30 to 360 min | The only time plays fail in the baseline. |
| One time zone, spread ±90 min | | Everyone sleeps at once. |
| Cold start | nobody holds anything on day 1 | Hence the warm-up. |

Three defaults changed after the first runs, on the architect's
instruction and before these results: the catalogue grew from 50 artists
to 5,000 (50 flattered the mesh: the peer share was 68%), early skips
went from 15% to 30%, and a fixed 15% of relayed pairs became the NAT
model above. The original catalogue is kept as
`scenarios/brief-50-artists.txt` and both are reported.

A thousand listeners is a small crowd for 5,000 artists: most releases
have a handful of listeners. Cohorts of 500, as proposed for production,
cannot be tried at this size; the cohorts here have a minimum of 20.

### Determinism

- Integer arithmetic for every decision during a run. The simulator has
  its own random number generator (xoshiro256**); no hash-map iteration
  order and no clock or thread influences a result. Floating point is
  used in two places, both with additions, multiplications and divisions
  only, which IEEE 754 fixes bit for bit, and never the platform's maths
  library: the popularity weights (rank to a fractional power, before the
  run) and one reported slope.
- Every run compared uses the same listeners doing the same things, from
  the same seed (common random numbers). The baseline is also run with
  four other seeds, to show how much is chance.
- Every purpose has its own random stream. In particular what listeners
  play comes from a stream that the protocol never touches, and a test
  checks that switching protocol features leaves every play unchanged.
  Otherwise a feature could look good by changing the question.
- The same scenario file gives byte-identical output; a test checks it.

### Honest numbers

- The default scenario is the protocol as the node implements it today.
  Every idea not yet built is a switch that is off by default, and is
  reported as a difference from that baseline.
- Defaults are stated above. Results are reported whatever they are. If a
  default turns out to be wrong it is changed in the open, with the
  reason, and both results are shown, as happened with the catalogue.

## Alternatives

- **Run real nodes in a virtual network.** The most faithful, and far too
  slow for 90 days of a thousand listeners; and iroh is not deterministic.
- **A closed-form model.** Fast, but it cannot show what churn and cache
  eviction do to each other.
- **TOML with serde for scenarios.** A flat `key = value` file needs no
  dependency and cannot hide structure.

## Consequences

- The eviction, neighbour and source-order policies exist in `core` before
  the node uses them. M4 wires them in; until then they are exercised only
  by the simulator and their unit tests.
- The rule for answering a revocation question lives in `node` and is
  repeated in the simulator. It should move into `core` in M4 so that both
  run the same code.
- A full run handles about 4.5 million events in about 90 seconds (some
  50,000 events a second on one core of an ordinary desktop) and needs
  2.3 GB, because every peer verifies and keeps real manifests. The suite
  of about 90 runs takes over an hour on three cores.
- Not modelled, and so not answered by M3: choosing chunks rarest-first
  around a release, devices that trickle data to hold a requester up,
  attackers who return under new keys, and the repair traffic of an
  archival layer. They are on the roadmap.
