# M3 follow-up runs

The five runs the roadmap asked for after the M3 report. Same world as M3
(1,000 listeners, 5,000 artists, 90 days of which 60 are measured, seed 1),
same rules about numbers: nothing tuned, poor results reported as they
came out. Every number is in [`follow-ups.csv`](follow-ups.csv); the
scripts that made the runs are in
[`follow-up-scenarios/`](follow-up-scenarios/).

Unless a row says otherwise, **origin-as-tracker lookup and hybrid start
are on** (ADR 0020), so the comparison is the first row of each table and
not M3's baseline (41.9% from peers, 1,216 GB from origins, no lookup).

One seed. M3 found a spread of about ±1.3 points of peer share across
five worlds; differences smaller than that between rows here mean
nothing. Failed plays in the baseline are 1,721 of 1,937,590 (0.09%).

## What they say, in short

| Question | Answer |
|---|---|
| a. Do supporters still matter with lookup on? LRU or rarity? | Yes: 73.6% from peers with none, 83.9% with 15%. LRU stays: rarity eviction gains 3 to 4 points of peer share but fetches 12 to 33% more bytes and fails more plays. |
| b. Lookup when the origin is down | One mirror removes 57% of failed plays, two remove 61%, which is nearly all a tracker that never goes down removes (62%). Remembered holders remove 1%. |
| c. The 64 kbit/s rendition | Lookup already took it from 1.5% to 46.1% from peers. Supporters keeping both takes it to 65.8% and cuts origin bytes 13%. Origins-only costs 37% more origin bytes. |
| d. The artist's own desktop | Between almost nothing and a great deal, depending entirely on how many hours a day it is on. |
| e. Genre cohorts computed on the device | As good as server-made artist cohorts or slightly better, and no use at all once lookup is on. |

## a. Supporters, and eviction, with lookup on

| Run | From peers | Origin GB | Failed plays | Fetched GB | Availability | p95 start, ms | 64k from peers | 128k from peers |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Supporters 0% | 73.6% | 532.6 | 1,762 | 2,015.6 | 65.8% | 1,252 | 47.2% | 79.4% |
| Supporters 2% | 76.3% | 482.1 | 1,733 | 2,035.9 | 74.6% | 1,076 | 47.1% | 82.5% |
| Supporters 5% | 78.8% | 436.5 | 1,740 | 2,062.3 | 82.3% | 926 | 46.6% | 85.2% |
| **Supporters 8% (the default), LRU** | 80.7% | 404.3 | 1,721 | 2,091.8 | 86.9% | 866 | 46.1% | 87.1% |
| Supporters 15% | 83.9% | 348.7 | 1,753 | 2,159.8 | 92.8% | 852 | 44.5% | 90.1% |
| Eviction: rarity, local estimate | 83.5% | 386.5 | 1,930 | 2,340.8 | 88.2% | 866 | 58.3% | 88.5% |
| Eviction: rarity, server hint | 84.8% | 424.2 | 2,205 | 2,785.3 | 88.6% | 926 | 59.9% | 90.2% |
| Eviction: keep score, 7 days | 81.5% | 393.5 | 1,754 | 2,132.9 | 87.5% | 866 | 49.6% | 87.5% |
| Eviction: keep score, 30 days | 83.4% | 391.5 | 1,907 | 2,358.0 | 88.2% | 866 | 56.7% | 88.7% |
| Eviction: marginal, 14 days | 81.1% | 397.3 | 1,736 | 2,099.9 | 86.9% | 866 | 48.4% | 87.1% |

- With lookup, the mesh works without supporters at all (73.6%), which it
  did not in M3. They still buy ten points and halve the tail of start
  times.
- Rarity eviction raises peer share by evicting what the listener is
  likely to play again: plays served from the device itself fall from
  72.5% to 59.9% with the server hint, total bytes fetched rise by a
  third, and origin bytes go *up*. ADR 0020's choice of LRU stands.
  "Marginal, 14 days" is the only variant that costs nothing, and it
  gains nothing measurable.

## b. Lookup when the origin is down

A mirror here is a supporter device that answers lookups for an artist
when the origin does not. It knows what the origin would know and holds
nothing on that account. A device waits one second for the origin before
asking a mirror, and one second for each mirror that is away.

At the default outage rate (each origin away once a month for 30 to 360
minutes, about 0.5% of the time):

| Run | Failed plays | Lookups a mirror answered | Unanswered, remembered holders tried | Unanswered, nothing to try | p95 start, ms |
|---|---:|---:|---:|---:|---:|
| Origin is the only tracker | 1,721 | 0 | 0 | 2,184 | 866 |
| + remembered holders | 1,701 | 0 | 196 | 1,994 | 866 |
| + 1 mirror | 746 | 1,849 | 0 | 198 | 866 |
| + 2 mirrors | 663 | 2,029 | 0 | 20 | 866 |
| + 2 mirrors and remembered holders | 663 | 2,029 | 0 | 20 | 866 |

M3's tracker that is never down: 652 failed plays.

With origins made unreliable on purpose (away ten times a month for 2 to
12 hours, about 10% of the time), to see the effect at a size where it
cannot be noise:

| Run | From peers | Origin GB | Failed plays | Lookups a mirror answered | Unanswered, nothing to try | p95 start, ms |
|---|---:|---:|---:|---:|---:|---:|
| No lookup at all | 43.1% | 1,134.3 | 34,398 | 0 | 0 | 778 |
| Origin is the only tracker | 80.7% | 385.3 | 34,513 | 0 | 45,488 | 866 |
| + remembered holders | 80.7% | 385.1 | 33,816 | 0 | 41,783 | 866 |
| + 1 mirror | 81.3% | 382.3 | 15,367 | 38,790 | 3,927 | 1,186 |
| + 2 mirrors | 81.4% | 381.9 | 13,644 | 42,100 | 345 | 1,216 |
| + 2 mirrors and remembered holders | 81.4% | 381.9 | 13,644 | 42,100 | 318 | 1,216 |

- **An origin that is the only tracker fails exactly as many plays as no
  lookup at all** when it is away (34,513 against 34,398): the lookup
  buys bytes, not availability.
- **One mirror does most of what can be done; a second adds a little.**
  What remains with two mirrors (13,644) is plays of tracks that no
  online device holds while the origin is away. A mirror that also held
  the audio would remove those; this model's mirror does not.
- **Remembered holders are worth almost nothing** as modelled. A device
  remembers holders of tracks it has looked up, and those are mostly
  tracks it then holds itself. They are cheap, and I built them in the
  node because ADR 0020 says so, but they are not what makes an outage
  survivable.
- The price of mirrors under heavy outages is start time: p95 goes from
  866 to about 1,200 ms, the wait for an origin that does not answer.
  A device that already knows an origin is away skips the wait; the cost
  is in finding out.
- Not modelled: a mirror being out of date, and a mirror being the same
  machine as a second origin. Both of the profile's kinds of entry are
  "a supporter device" here.

## c. The 64 kbit/s rendition

| Run | From peers | 64k from peers | 128k from peers | Origin GB | Failed plays | Fetched GB |
|---|---:|---:|---:|---:|---:|---:|
| Lookup on, nothing else (the comparison) | 80.7% | 46.1% | 87.1% | 404.3 | 1,721 | 2,091.8 |
| (i) Supporters keep both renditions of what they save | 83.4% | 65.8% | 87.1% | 352.9 | 1,497 | 2,129.7 |
| (ii) 64k from origins only | 73.5% | 0.0% | 87.1% | 554.5 | 1,727 | 2,092.1 |

- **The problem M3 reported is mostly gone already.** M3's 1.5% was
  without lookup: phones on mobile data hold the 64k files, and a phone
  could not find another phone. With lookup it is 46.1%.
- (i) costs the supporters 37.9 GB more fetched over the 60 days between
  the 80 of them, about 470 MB each, and saves origins 51 GB. **Storage
  is not a number the simulator reports**; bytes fetched for copies that
  are pinned and never evicted is the nearest thing to it.
- (ii) moves 150 GB onto origins. It is the simpler protocol. It is also
  the one in which an artist pays for every listener on mobile data.

## d. An artist's own desktop holding the catalogue

The model has no devices for artists. Each artist is given one existing
listener device, which keeps that artist's whole catalogue in both
renditions and serves it like any peer. With 5,000 artists and 80
supporter devices, a device stands in for about 60 artists.

| Run | From peers | Origin GB | Failed plays | Availability | 64k from peers |
|---|---:|---:|---:|---:|---:|
| Lookup on, nothing else (the comparison) | 80.7% | 404.3 | 1,721 | 86.9% | 46.1% |
| The desktop is on like a supporter (away at most 4 hours a day) | 93.6% | 139.0 | 1,557 | 98.8% | 85.7% |
| The desktop is on like a laptop | 82.4% | 383.7 | 1,724 | 88.8% | 55.6% |

- The first row is, in effect, a second origin at the artist's home. It
  takes two thirds of the origin's bytes. "From peers" is generous for
  it: these are the artist's own machine and the artist's own upload.
- The second row is what an artist who opens the app for part of the day
  contributes: two points.
- So the answer depends on a number nobody has: how long artists leave
  the app running. Worth building as a default ("keep my own catalogue
  on this computer") because it costs nothing in protocol; not worth
  counting on.
- Caveat: in the first row the stand-in devices have a supporter's 16
  upload slots shared between about 60 artists, which understates what
  5,000 separate desktops could serve; in the second, laptops' caches
  are small enough that evictions rose 14%.

## e. Cohorts by genre, computed on the device

M3's cohorts were made by the server from each listener's most-played
artist. Here a device takes the genre it has played most (8 genres), and
nobody else sees its plays.

| Run | From peers | Origin GB | Failed plays | p95 start, ms | Cohorts | Smallest |
|---|---:|---:|---:|---:|---:|---:|
| No lookup, cohorts by artist (server) | 42.5% | 1,203.4 | 1,716 | 816 | 5 | 43 |
| No lookup, cohorts by genre (device) | 44.7% | 1,157.0 | 1,627 | 852 | 8 | 89 |
| Lookup on, cohorts by artist | 80.7% | 404.7 | 1,695 | 866 | 5 | 43 |
| Lookup on, cohorts by genre | 80.6% | 405.3 | 1,636 | 926 | 8 | 89 |

- It was cheap: twenty lines.
- Without lookup, genre cohorts are two points better than artist
  cohorts and need no server. With lookup, cohorts of either kind change
  nothing: 80.6% and 80.7% against 80.7% without them.
- Cohorts stay deferred, as ADR 0020 has them. If they come back, the
  device-computed kind is the one to build.

## How the runs were made

- (a) used the simulator as of commit `08cbe62`.
- (b) added two settings (`lookup_mirrors`, `remember_holders`) and (c)
  to (e) five more. All are off by default. With them off, the
  simulator's output on three short scenarios (default; lookup with
  hybrid start; cohort overlay) is byte for byte what the build before
  the change gives. The full-size comparison row was run again with the
  changed simulator and gives the same 1,721 failed plays and 404.3 GB
  as (a).
- (b) ran from a binary built before the (c) to (e) settings were added
  to the same source file; (c) to (e) ran from commit `4885522`.
- Each group ran from a frozen copy of the binary, two runs at a time,
  on a four-core machine.
