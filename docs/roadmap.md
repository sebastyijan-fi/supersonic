# Roadmap

What is planned beyond the milestone briefs, with the milestone it is aimed
at and whether it has been decided. "Accepted" means the architect has
decided it; "proposed" means it is intended and gets an ADR when its
milestone starts. This file is a list, not a design: the designs live in
[`decisions/`](decisions/) and [`spec/`](spec/).

## M3: simulator scope (accepted)

| Item | Notes |
|---|---|
| Device mix | About 70% mobile (online only in sessions of 45 to 90 minutes a day; seeding only while playing, or on wifi and charging), 20% laptop (4 to 6 hours a day), 8% desktop supporter (20+ hours a day), 2% artist origins. Configurable. |
| Two overlays | Control and revocation gossip on a random graph. Content peer selection on a small-world taste overlay (about 80% taste-nearest, 20% random). Revocation spread time is measured separately. |
| Eviction | LRU, rarity by local count, and rarity by server hint, compared under storage and upload caps. |
| Playback start | Head-chunk hedging (the first 2 chunks from 2 peers) and prefetching the first chunks of the next 3 to 5 queued tracks. Time to first audio reported as a distribution (p50, p95, p99). |
| Discovery | Server-assigned taste cohorts compared with exchanging library sketches, on cache hit rate. Cohorts are the default candidate, for privacy. |
| Origin load | Origin and fallback-origin load reported for the bottom 10% and the top 10% of artists. |
| Fallback origin | Tried last; its load reported separately. |
| Supporter share | Swept at 2, 5, 8 and 15% of devices: how many supporters does the mesh need for small artists' origin load to stay low? |
| Revocation refresh | Every 6 hours, jittered, for held releases. |
| Baseline | The default run is the protocol as built. Taste overlay, hedging, prefetch, cohorts, rarity eviction and the fallback origin are switches, each reported as a difference from it. |

The simulator models these. Building them into `net` and `node` is M4.

## Proposed

| Milestone | Item | Notes |
|---|---|---|
| M4 | `BlobTransport::fetch_range` | Needed by the two items below. |
| M4 | Hedged head fetch | The start of a track from two peers at once. |
| M4 | Queue prefetch | The start of the next few queued tracks. |
| M4 | Revocation set reconciliation between peers | Range-based set reconciliation. |
| M4 | Signed server revocation checkpoints | Commit to the whole revocation set. Supersedes the status statements of ADR 0014; the artist's status key becomes optional. One refresh then covers every release a node holds, instead of one question per release as today. |
| M4 | Fallback origin | Run by Supersonic. Stores blobs only and never holds keys; only for verified artists; on by default; listed last in the artist profile and tried last. Needs the artist profile ADR. Modelled in M3. |
| M4 / M6 | Patron pinning in the desktop node | A fan's node keeps an artist's catalogue. Needs the artist profile ADR. |
| M5 | Settlement spec | Payouts held past the chargeback window; trials funded separately from the paying pool; per-device signed plays, with tapering for extreme play counts; per-listener settlement receipts; a monthly Merkle sum tree of artist payouts. |
| Later | Archival slices | For releases with few replicas. |
| Later | ADR 0009 key-release modes | Artist-published by default; drand timelock and threshold escrow as options. |

## Research

| Before | Item |
|---|---|
| M5 | Paying artists in the EU: identity checks (KYC), a marketplace setup with the payment provider, VAT and tax reporting. This may decide the company setup and fees more than any protocol choice. |

## Known and deferred

- Taste data is private. Whatever peers exchange to find each other
  reveals listening history; the server already sees plays for settlement.
  The spec must say plainly what the server holds.
- The "batch later" items from the M2 review (ingest cleanup, performance,
  CLI polish, artwork media type) are still open.
