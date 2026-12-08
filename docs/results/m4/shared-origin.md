# Artists sharing an origin server

Asked for after the external review (roadmap, "After the external
review"): one origin that hosts 30 artists, with outages of that origin;
availability per artist and the load on the origin.

The world is `scenarios/brief-50-artists.txt` (1,000 listeners, 90 days
of which 60 are measured, seed 1; `base.txt` in the scripts) with 30
artists, or 300. Origin-as-tracker lookup and hybrid start are on, as in
the M3 follow-ups. `artists_per_origin = 30` puts the artists on shared
servers, dealt out in turn by rank so that every server has popular and
obscure artists; a server's outages and its 100 Mbit/s uplink are then
those artists' together. Nothing was tuned. Every number is in
[`shared-origin.csv`](shared-origin.csv); the scripts are in
[`shared-origin-scenarios/`](shared-origin-scenarios/) as they were run
(the simulator at commit `8d7042c`).

**One seed per row.** M3 found that failed plays and peer share move by
a few percent between worlds that differ only in their seed, and here
the number of outages is small (three for one server in 90 days), so
when they fall matters a great deal. Differences in failed plays between
"own" and "shared" below are in both directions and mean nothing by
themselves.

## What they say, in short

| Question | Answer |
|---|---|
| Does one server carry 30 artists? | In this model, easily: 12 GB in 60 days, a busiest hour of 0.2 Mbit/s on a 100 Mbit/s uplink. With 5,000 listeners: 25.5 GB and 0.3 Mbit/s. No server had an hour above half its uplink in any run. |
| Are the artists worse off than with a server each? | Not in total: failed plays are the same order (0.03% to 0.09% of plays either way, with one outage a month). What changes is that an outage hits all of them at once. |
| What helps when the shared server is down? | One mirror that answers lookups: 43 failed plays instead of 570. Remembering holders alone: 548, nothing. |
| What was not measured | A release night on a shared server; a server whose artists are all popular; quotas. |

## 30 artists, 1,000 listeners

| Run | Servers | Failed plays | Artists with a failed play | Worst artist, failed | Origin GB, all | Busiest server, GB | Busiest hour, Mbit/s | From peers |
|---|---|---|---|---|---|---|---|---|
| A server each | 30 | 845 | 24 of 30 | 0.3% | 11.8 | 0.8 | 0.1 | 98.6% |
| One shared server | 1 | 570 | 30 of 30 | 0.3% | 12.1 | 12.1 | 0.2 | 98.5% |
| Shared, 4 outages a month instead of 1 | 1 | 1,613 | 30 of 30 | 0.3% | 11.8 | 11.8 | 0.2 | 98.5% |
| Shared, listeners remember holders | 1 | 548 | 30 of 30 | 0.3% | 12.1 | 12.1 | 0.2 | 98.5% |
| Shared, remembered holders and one mirror | 1 | 43 | 9 of 30 | 0.0% | 12.1 | 12.1 | 0.2 | 98.5% |

1,932,273 plays in each; about 184,000 of them needed the network.
Median time to first audio is 236 ms in every row; the 95th percentile
is 852 ms, and 893 ms with the mirror.

- **Load.** The shared server serves what thirty servers served: 12 GB
  in 60 days. That is 0.02 Mbit/s on average and 0.2 Mbit/s in its
  busiest hour. With thirty artists and a thousand listeners nearly
  everything a listener wants is already on some other listener's
  device (98.5% of fetched bytes come from peers), so the origin mostly
  answers lookups and supplies starts.
- **Outages.** A server each means thirty servers that fail
  independently: on most days some artist's server is down, and few
  listeners notice. One server means three outages in 90 days during
  which every lookup for all thirty artists goes unanswered. The total
  of failed plays is the same order; all thirty artists have some,
  where 24 had with a server each.
- **Four outages a month** (a flaky shared server): about three times
  the failed plays, 0.08% of plays, and still at most 0.3% for the worst
  artist.
- **A mirror** (a second party that answers lookups; in the model one of
  the supporters' desktops) removes 92% of the failed plays. This is the
  M3 follow-up (b) again, more strongly, because here almost every
  track has a holder online and what an outage takes away is the means
  to find one. Remembered holders alone do not help: a listener who
  needs the network for a track mostly has not looked that track up
  before.

## 30 artists, 5,000 listeners

| Run | Servers | Failed plays | Artists with a failed play | Worst artist, failed | Origin GB, all | Busiest server, GB | Busiest hour, Mbit/s | From peers |
|---|---|---|---|---|---|---|---|---|
| A server each | 30 | 4,258 | 26 of 30 | 0.3% | 26.0 | 2.0 | 0.2 | 99.4% |
| One shared server | 1 | 2,607 | 30 of 30 | 0.2% | 25.5 | 25.5 | 0.3 | 99.4% |

9,667,205 plays. Five times the listeners is twice the origin's bytes,
not five times: more listeners are more holders.

## 300 artists on ten servers, 1,000 listeners

| Run | Servers | Failed plays | Artists with a failed play | 90th-percentile artist, failed | Worst artist, failed | Origin GB, all | Busiest server, GB | From peers |
|---|---|---|---|---|---|---|---|---|
| A server each | 300 | 1,516 | 233 of 300 | 0.3% | 0.6% | 133.5 | 1.3 | 92.8% |
| Ten shared servers | 10 | 1,669 | 228 of 300 | 0.4% | 1.1% | 133.4 | 14.8 | 92.8% |
| A server each, 4 outages a month | 300 | 4,662 | 299 of 300 | 0.8% | 1.7% | 132.6 | 1.3 | 92.9% |
| Ten shared servers, 4 outages a month | 10 | 4,807 | 296 of 300 | 0.9% | 2.0% | 132.8 | 14.8 | 92.8% |

1,904,317 plays; about 470,000 needed the network. With ten times the
catalogue fewer tracks have a holder online, the origins serve ten times
as much, and the busiest shared server still has a busiest hour of
0.1 Mbit/s. The worst-off artist loses about twice as many plays on a
shared server as on one of their own in the first pair (1.1% against
0.6%) and about the same in the second (2.0% against 1.7%). These are
obscure artists with few plays, where a handful of failures is a
percent.

## What the model does and does not show

- **It shows** that at this size the uplink is not what limits a shared
  origin, and that sharing does not cost artists availability in total.
  A mirror is worth more to a shared server than to a single artist's,
  because all its artists gain at once.
- **A release night was not run on a shared server.** M3's
  `release-night.md` is where an origin's uplink was the limit; a shared
  server with one artist's release night would take the uplink from the
  other 29. That is question 8 in `docs/questions.md`, and it is the
  run to do next.
- **Servers here mix popular and obscure artists** by construction. A
  label whose thirty artists are all popular would see the sum of thirty
  popular artists; the per-artist figures in M3 say what that is.
- A listener in the model learns that an origin is down per artist, not
  per server, so with a shared server it tries the dead server once per
  artist. That makes sharing look slightly worse than it would be.
- The model still charges 10 seconds for a source that does not answer
  (`dead_source_timeout_ms`). The node now moves on after 0.3 seconds.
  The runs were not changed for that, so that they compare with M3's;
  it affects waiting times during outages, not the counts above.
- Storage is not modelled for origins: thirty artists' catalogues on one
  disk are thirty catalogues.
