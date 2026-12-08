# M3 results: what the simulator says

One thousand listeners, five thousand artists with one or two releases
each at the start and new ones arriving, ninety simulated days of which the first thirty are
warm-up and not measured. 79 runs. The simulator runs `core`'s real rules;
what it assumes about people, devices and networks is in
[ADR 0016](../../decisions/0016-simulator-model.md).

- [`suite.md`](suite.md): every table. [`comparison.csv`](comparison.csv): every number.
- [`baseline/`](baseline/): the baseline run's own report and per-day and per-artist data.
- [`release-night.md`](release-night.md): the separate, coarse model of a release-night crowd.

To reproduce: `cargo run --release -p supersonic-sim -- suite --scenario scenarios/default.txt --out sim-out --jobs 3`
and `cargo run --release -p supersonic-sim -- crowd`. The same scenario
gives the same numbers.

## How to read these numbers

- **The baseline is the protocol as built.** Every other run changes
  only what its name says, with the same listeners playing the same
  things.
- **Nothing was tuned to reach a target.** Where a number is poor it is
  reported as it came out.
- **Spread.** Over five seeds (five different worlds) the baseline's
  peer-served share is 40.5 ± 1.3% (95% confidence interval of the mean).
  Differences between runs with the same seed are much tighter than
  that: see the last column of each row below.
- **The earlier prototype's 91% is not comparable** with anything here.
  It had 50 artists; this has 5,000 and a long tail. With 50 artists
  this simulator gives 74.6% for the same protocol. The catalogue, not
  the protocol, is most of the difference between 91, 75 and 41.
- **Peer-served % can mislead.** A change can raise it by making devices
  fetch more in total. Bytes from artists' origins is the number that
  costs an artist money, and is given alongside.
- **Two things in these runs are behind the product decisions of
  2026-12-08.** Cohorts are formed from plays a server sees, which the
  server will not collect: read those runs as the best a server-side
  cohort could do. Earnings columns describe the future subscription
  model. An artist's own desktop holding their whole catalogue is not
  modelled.

## 1. Finding a holder is the bottleneck, not having one

In the baseline a device asks only its ten neighbours. Peers serve
41.9% of bytes. Yet for 78% of the plays that needed the network, some
online device held the whole track: the listener's device did not know
whom to ask.

Letting a device look further when its neighbours have nothing:

| Way of finding a holder | Peers % | Origins GB | First audio p50 / p95 ms | Least-played tenth of artists: peers % | Who learns what a listener wants |
|---|---:|---:|---:|---:|---|
| Neighbours only (baseline) | 41.9 | 1,216 | 312 / 792 | 5.7 | Ten neighbours, each time |
| A tracker | 81.0 | 397 | 423 / 1,243 | 43.0 | Neighbours, and one party that sees every lookup of every listener |
| The artist's origin as tracker | 81.0 | 397 | 423 / 1,243 | 43.0 | Neighbours, and each artist's origin for that artist's releases only |
| A hash table (DHT) | 79.4 | 430 | 959 / 21,319 | 43.0 | Neighbours, and whichever devices sit on the lookup path; holders are public |
| 30 more of the cohort | 59.4 | 850 | 492 / 1,293 | 15.7 | 26 devices per ask instead of 10 |

With the first chunks sent by the origin while the lookup runs
("hybrid start"):

| | Peers % | Origins GB | of which starts | First audio p50 / p95 ms |
|---|---:|---:|---:|---:|
| Tracker, hybrid | 80.7 | 404 | 7.1 GB | 348 / 866 |
| Origin as tracker, hybrid | 80.7 | 404 | 7.1 GB | 348 / 866 |
| DHT, hybrid | 79.1 | 437 | 8.1 GB | 372 / 1,312 |

Over five seeds, either hybrid lookup against the baseline with the same
seed: peers +39.6 ± 0.8 points, origin bytes −801 ± 34 GB (two thirds
less), first audio p95 +85 ± 8 ms.

What this suggests:

- **A holder lookup is the largest single improvement found**, and with
  the hybrid start it costs 85 ms at p95 and under 2% of the origin
  bytes that remain.
- **The artist's origin as tracker matches a central tracker** on every
  delivery number, and no party sees a listener's plays across artists.
  It needs no new infrastructure when origins are always-on servers.
- **It has one weakness the tracker does not.** When an origin is down,
  its lookups fail too: 1,733 failed plays (as in the baseline) against
  652 with a tracker. Peers could have served many of those. A fallback
  path for lookups when the origin is away is worth designing.
- **The hash table's tail is as bad as feared**: 189,000 attempts on
  devices that had already gone, and a 21-second p95 without the hybrid
  start. With it the start is acceptable, but the records still lag.
- **The lookup spreads the serving load**: supporter nodes carry 67% of
  uploads instead of 95%, and phones 13% instead of 1%. That is more
  upload on phones than the baseline asks for.

## 2. How many supporters are needed

Share of listeners who run a desktop node that is nearly always on.

| Supporters | Peers % | Origins GB | Some online device holds the release, % of time | Releases available 99% of the time, % | No online holder, % of requests | First audio p95 ms |
|---:|---:|---:|---:|---:|---:|---:|
| 0% | 39.6 | 1,219 | 65.8 | 5.7 | 27.3 | 1,216 |
| 2% | 41.1 | 1,200 | 74.6 | n/a | 25.5 | 1,076 |
| 5% | 41.5 | 1,206 | 82.3 | n/a | 23.5 | 816 |
| 8% (baseline) | 41.9 | 1,216 | 86.9 | 39.2 | 21.9 | 792 |
| 15% | 42.4 | 1,244 | 92.8 | 53.8 | 19.2 | 756 |

- **Supporters buy availability and start time, not peer share**, as
  long as holders cannot be found: peer share moves three points from
  none to 15%.
- **About 5% is where the start time stops improving**; availability
  keeps climbing.
- **Not measured, and needed:** the supporter sweep with a holder lookup
  switched on. With lookup, availability is what limits peer share, so
  the supporter share should matter much more there. This is the first
  follow-up run I would make.
- At the busiest hour listeners fetch 5.4 Mbit/s and the devices online
  could upload 2,401 Mbit/s (757 with no supporters). **Bandwidth is not
  the limit; coverage is**, as the review expected.

## 3. Devices come and go together

Availability as measured, against what the holders' uptimes would give
if devices came and went independently:

| | Measured % | If independent % | Releases 99% available: measured | if independent |
|---|---:|---:|---:|---:|
| Baseline (8% supporters) | 86.9 | 87.7 | 39.2 | 39.8 |
| No supporters | 65.8 | 71.3 | 5.7 | 11.5 |
| 15% supporters | 92.8 | 93.0 | 53.8 | 53.5 |

With always-on nodes in the mix the independence formula is close
enough. Without them it overstates availability by five points and
doubles the share of the catalogue that looks safe. **Any replica target
computed from the formula should count always-on holders separately.**

At 64 kbit/s the picture is different: some online device holds a
release at that bitrate only 22.8% of the time, and peers serve 1.5% of
64k bytes against 49.3% of 128k bytes. Devices mostly hold the high
rendition, so a phone on mobile data gets almost nothing from peers.
This was not on the list of questions and may be the most important
thing not yet designed for.

## 4. What a full cache should evict

| Policy | Peers % | Origins GB | Plays already on the device % | Fetched GB | Availability % |
|---|---:|---:|---:|---:|---:|
| Least recently used (baseline) | 41.9 | 1,216 | 72.5 | 2,092 | 86.9 |
| Keep the rare, counted locally | 45.0 | 1,288 | 68.0 | 2,341 | 88.2 |
| Keep the rare, with hints | 48.4 | 1,438 | 59.9 | 2,787 | 88.6 |
| Keep-score, half-life 7 days | 43.0 | 1,216 | 71.7 | 2,134 | 87.5 |
| Keep-score, half-life 30 days | 45.8 | 1,279 | 67.7 | 2,359 | 88.2 |
| Marginal value, half-life 14 days | 42.2 | 1,215 | 72.3 | 2,100 | 86.9 |

- **Keeping the rare raises peer share and makes things worse.** Devices
  throw out what their own listener replays, fetch it again, and origins
  send 18% more.
- **Nothing beats least-recently-used on origin bytes.** The 7-day
  keep-score and the marginal-value policy tie with it; none is better.
- Replicas follow plays with exponent 0.74 under LRU, between
  proportional and the square-root reference.
- **Suggestion: keep LRU for a listener's own cache.** Rarity belongs to
  pinning and to supporter nodes' spare space, not to what a phone
  evicts. These runs had no lookup; with one, a rare copy is more useful
  because it can be found, so this is worth one more run before closing.

## 5. Release night

A separate, coarse model ([`release-night.md`](release-night.md)): one
new four-minute track at 160 kbit/s, fans arriving within thirty
seconds, an origin of 100 Mbit/s, uploaders giving 4 Mbit/s each.

| Fans | Uploading | Incomplete copies served | Origin share % | Fans that stalled % | First audio p50 ms |
|---:|---:|---|---:|---:|---:|
| 1,000 | 10% | yes | 27.3 | 2.7 | 1,040 |
| 1,000 | 10% | no | 87.1 | 100 | 1,564 |
| 10,000 | 2% | yes | 12.4 | 100 | 6,303 |
| 10,000 | 10% | yes | 2.9 | 10.3 | 1,735 |
| 10,000 | 30% | yes | 1.1 | 0.1 | 772 |
| 10,000 | any | no | 100 | 100 | 20,585 |

- **Serving incomplete copies is what makes release night work.**
  Without it a crowd of 10,000 does not finish within the hour whatever
  share uploads. `core` already allows it; the node does not do it yet.
- With it, 10% of fans uploading carries 10,000 fans with one in ten
  stalling; 30% makes it smooth.

## 6. Fetching only what is listened to

Thirty percent of plays are skipped early. Fetching about 35 seconds
ahead instead of the whole track:

| | Fetched GB | Origins GB | Mobile data GB | Radio wake-ups per play | Radio energy per play, J |
|---|---:|---:|---:|---:|---:|
| Whole track (baseline) | 2,092 | 1,216 | 329 | 1.0 | 12.2 |
| 35 s window | 1,851 | 1,110 | 289 | 14.8 | 150.3 |
| Window for 30 s, then the rest at once | 1,851 | 1,110 | 289 | 1.7 | 18.9 |

**Take the third row**: 11.5% fewer bytes, 9% fewer from origins, 12%
less mobile data, for half again the radio energy instead of twelve
times. Peer share drops two points because fewer whole copies exist.

## 7. Freshness: grace period and refresh interval

| Grace | Refresh | Peers % | Worst case a revoked release is still served, h | Online holders told: p50 min | Status requests per origin per day |
|---|---|---:|---:|---:|---:|
| 24 h | 1 h | 41.8 | 24 | 36 | 471 |
| 24 h | 6 h (baseline) | 41.9 | 24 | 272 | 143 |
| 24 h | 24 h | 41.8 | 24 | 578 | 106 |
| 72 h | 6 h | 41.9 | 72 | 272 | 143 |
| 7 d | 6 h | 41.9 | 168 | 272 | 143 |
| 24 h | never | 3.7 | 24 | n/a | 0 |

- **A longer grace period buys nothing**: peer share is the same to a
  tenth of a point, because devices also refresh when they come online.
  It only lengthens the worst case. **Keep 24 hours.**
- **The scheduled refresh is essential**: without it peers serve 3.7%.
- The interval trades origin load for how fast online holders hear of a
  takedown. With gossip switched on they hear within seconds at any
  interval, which makes 6 hours comfortable.

## Smaller findings

- **Fetching the next track's start ahead** brings first audio to 0 ms
  at the median and 287 ms at p95 for 93% of network plays. It is the
  start-time feature worth having.
- **Hedged requests barely matter**: p95 792 to 778 ms. With slow peers
  p99 improves from 1,095 to 969 ms; with slow clients not at all, as
  predicted. Sending the second request after a delay wastes 5 MB where
  sending it at once wastes 406 MB.
- **Noisy sketches** at epsilon 2 estimate overlap with error 0.12
  against a true mean of 0.10: mostly noise, and the peer share shows
  it (42.2%). Neither sketches nor cohorts move the result by more than
  a point; the lookup dwarfs both.
- **Bad devices**: with 20% of devices corrupting half of what they send,
  peer share falls 1.7 points and 499 MB is thrown away. Verification
  holds.
- **Popularity**: at exponent 0.8 peers serve 38.5%; at 1.2, 45.2%. The
  least-played tenth of artists gets 5.7% from peers in the baseline and
  43% with a lookup.
- **160 kbit/s** costs artists 28% more origin bytes than 128.
- **Who pays**: the Gini of origin bytes per play is 0.225. Origins of
  little-played artists send 94% of those artists' bytes; the most
  played tenth's send 39%.
- Speed: 4.55 million events in about 90 seconds a run, some 50,000 a
  second, 2.3 GB of memory.

## Suggested protocol changes, for the architect to decide

1. Add a holder lookup with the artist's origin as tracker and a hybrid
   start; design what happens to lookups when the origin is away.
2. Serve incomplete copies in the node.
3. Fetch a window first and the rest in one burst after 30 seconds.
4. Fetch the next track's start ahead.
5. Keep LRU eviction, the 24-hour grace period and the 6-hour refresh.
6. Decide what peers should hold for 64 kbit/s listeners.
7. Leave hedging, sketches and cohorts until a lookup exists; none of
   them is worth its cost today.

## Follow-up runs not yet made

- The supporter sweep with a lookup on.
- Eviction policies with a lookup on.
- Cohorts computed by each client from genre tags.
- An artist's desktop as a listener node holding the whole catalogue.
- Device identifiers that differ per artist, for the origin-as-tracker
  variant: no effect on these numbers, but part of what it reveals.

## Appendix: the fallback origin (withdrawn)

A fallback origin run by the service was withdrawn on 2026-12-08: the
service hosts no audio. These runs stay for the record.

| Run | Peers % | Origins % | Fallback % | Failed plays |
|---|---:|---:|---:|---:|
| baseline | 41.9 | 58.1 | 0.0 | 1,750 |
| fallback | 41.8 | 57.9 | 0.3 | 0 |
| all | 41.3 | 58.5 | 0.3 | 0 |

The fallback carried 0.3% of bytes and removed every failed play (1,750
of 1.94 million, 0.1%, all from an artist's origin being down with no
peer found). The `all` runs include it, so their zero failed plays is
the withdrawn feature's doing. A tracker removes about 60% of those
failures without hosting anything.
