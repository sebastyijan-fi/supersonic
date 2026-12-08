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
| Workload | Zipf popularity with the exponent swept from 0.8 to 1.2; catalogue scale configurable, by default 5,000 artists and about 50,000 tracks; about 30% of plays skipped early. |
| Head caching | Keeping the first chunks of tracks longer than the rest, compared with whole-track caching. |
| Keep-score eviction | Recency decay times a rarity boost, track starts kept; integer arithmetic; half-life swept at 7, 14 and 30 days. |
| NAT | A share of peers behind symmetric or carrier NAT; preferring directly reachable peers as a switch; relayed share of traffic reported. |
| Origin offload by popularity | Peer-served share for each tenth of artists. |
| Warm-up and seeds | The first 30 days are not measured. Every run compared uses the same workload; the baseline is repeated with other seeds. |
| Availability | Measured by time of day with devices that sleep together, next to what independent uptimes would predict; share of the active catalogue that is 99% available. |
| Marginal-value eviction | Recency plus demand times the chance that no other holder is online, from local counts or server hints; compared with LRU and keep-score, and with square-root replication as the reference. |
| Hedging | The second request after a delay; slowness on the peer's side and on the listener's side modelled separately. |
| Noisy sketches | One-bit MinHash with randomized response at epsilon 1, 2 and 3, against cohorts; estimation error reported. |
| Skip-gated fetching | A 35-second window against whole-track bursts, with radio wake-ups on mobile data. |
| Supply and demand | Upload capacity against demand at the busiest hour; share of requests with no online holder, by popularity. |
| Hostile peers | Devices that send bad chunks, at 0.5%, 5% and 20%. |
| Release night | A separate coarse model of a crowd on one new track, with and without serving incomplete copies. |
| Holder lookup | Not proposed beforehand: added because the baseline showed most misses are tracks some online device holds. Four ways compared (one tracker, the artist's origin, a hash table, asking more of the cohort), with what each reveals, and each with the start of the track coming from the origin while the lookup runs. |
| Freshness | Grace period of 24 h, 72 h and 7 days against a refresh every 1, 6 and 24 hours: peer share against the longest a revoked release can still be served. |
| Spread | The baseline, two lookup variants and everything together with five seeds each; confidence intervals for the headline numbers. |
| Baseline | The default run is the protocol as built. Taste overlay, hedging, prefetch, cohorts, rarity eviction and the fallback origin are switches, each reported as a difference from it. |

The simulator models these. Building them into `net` and `node` is M4.

## Proposed

| Milestone | Item | Notes |
|---|---|---|
| M4 | `BlobTransport::fetch_range` | Needed by the two items below. |
| M4 | Hedged head fetch | The start of a track from two peers at once. |
| M4 | Queue prefetch | The start of the next few queued tracks. |
| M4 | Revocation set reconciliation between peers | Range-based set reconciliation (as in Negentropy and Willow): sorted items, a fingerprint per range, recursion into ranges that differ. ADR before coding, on the fingerprint: XOR of hashes is broken by linear algebra; a sum mod 2^256 is open to generalised-birthday (Wagner) attacks when an attacker can add many elements, and here anyone can mint keys and revoke their own fake releases; an elliptic-curve multiset hash (Ristretto255) rests on discrete log but costs CPU. To evaluate as well: hashing elements with a nonce fresh to each session before summing, so that a collision cannot be prepared in advance. A collision hides a revocation between one pair of peers; gossip and checkpoints limit the damage. Read Meyer's RBSR paper and the Negentropy design notes first. |
| M4 | Holder lookup | A way to find a device that holds a track when no neighbour does. M3's largest single effect. Who answers decides what is revealed: one tracker would hold every device's cache, which is listening history in all but name; the artist's origin sees only its own artist's holders; a hash table shows holders to anyone; asking the cohort reveals least and finds least. ADR 0016 has the comparison; the choice needs its own ADR. With it: the start of the track from the origin while the lookup runs. |
| M4 | Serving incomplete copies | A device serves the verified part of a track it is still fetching. Core's rule already allows it (`may_serve_chunk`: the copy need not be complete); what is missing is a requester that finds and uses a source holding only part of a track. M3's release-night model says a crowd cannot feed itself without it. |
| M4 | Peer selection against free identities | Rejecting a peer after one bad chunk does not keep an attacker away: keys are free. Prefer established, long-lived, same-cohort peers; cap how many unknown peers one fetch uses; drop a peer whose throughput stays under twice the bitrate for 1 to 2 seconds. |
| M4 | Eclipse resistance of the gossip overlay | See `spec/threats.md`. |
| M4 | Skip-gated fetching | A window ahead of the playhead on wifi and desktop; bursts on mobile data, where every wake-up of the radio costs energy. Needs `fetch_range`. |
| M4 | Signed server revocation checkpoints | Commit to the whole revocation set. Supersedes the status statements of ADR 0014; the artist's status key becomes optional. One refresh then covers every release a node holds, instead of one question per release as today. |
| M4 | Fallback origin | Run by Supersonic. Stores blobs only and never holds keys; only for verified artists; on by default; listed last in the artist profile and tried last. Needs the artist profile ADR. Modelled in M3. |
| M4 / M6 | Patron pinning in the desktop node | A fan's node keeps an artist's catalogue. Needs the artist profile ADR. |
| M5 | Settlement spec | Payouts held past the chargeback window; trials funded separately from the paying pool; per-device signed plays, with tapering for extreme play counts. |
| M5 | Settlement: rounding without dust | Per listener, integer cents by the largest-remainder method: every artist gets the share rounded down, and the cents left over go one each to the largest fractional remainders, ties broken by BLAKE3(epoch, listener, artist). Each listener's allocations add up exactly to what that listener paid net. (The simulator's `split` already works this way, with a simpler tie-break.) |
| M5 | Settlement: monthly proof | A Merkle sum tree: u128 amounts, checked additions, leaf = BLAKE3("supersonic/sumleaf/v0", artist, salt, payout) with a salt per artist per month, node = BLAKE3("supersonic/sumtree/v0", left hash, left sum, right hash, right sum). It proves that a payout is included in the published total, not that the total is right: the service could add leaves paid to itself. So the service also publishes that the total equals the sum of all listeners' net payments, and every listener gets a receipt that the app checks against its own signed play log. Receipts are required, not optional. |
| Later | Archival layer for desktop supporters | For releases with few replicas. Assignment by weighted rendezvous hashing: score = weight / -ln(U) with U from BLAKE3(release, supporter); the highest score wins with probability weight / total, and when a supporter leaves only the releases it ranked for move. Weights from capacity; combining them with uptime is a heuristic to be justified. Holders are added in score order until their combined availability meets the target. Repair only when a node's long-run uptime estimate falls or it has been gone for days, never on a short absence: desktops are switched off at night. Needs `core::fixed`. Simulate the repair traffic. |
| Later | Rarest-first around a release | Fetch in order by default. Around a release, when most sources hold incomplete tracks, a share of requests for the rarest chunks within the lookahead may spread load; to be simulated at chunk level before it is built. |
| Later | ADR 0009 key-release modes | Artist-published by default; drand timelock and threshold escrow as options. |

## v0 freeze checklist (proposed)

These change what manifests refer to or carry, so they cannot be added
after the freeze. Proposed in ADR 0017 (identity and profile) and ADR 0018
(the rest), each with open questions; to be implemented together, before
M4.

| Item | Notes |
|---|---|
| Rotatable artist identity | `ArtistId` = BLAKE3 of a signed Artist Genesis Document, and never changes. A versioned artist profile names the active signing key, a recovery key (a quorum later, optionally), scoped delegated keys that can be withdrawn (a publishing key for a label or distributor; a status key that can only sign freshness), and origins and mirrors. Manifests and revocations refer to the `ArtistId`, not to a raw public key. To specify: key rotation, and what becomes of releases signed by a key that was rotated out or compromised. Folds in the artist profile ADR. **The most important item here: today a lost or stolen key ends an artist's presence.** |
| Extensions field | A signed map that readers ignore where they do not understand it (noted in ADR 0005). First users: optional `isrc`, `iswc`, `upc`. |
| Loudness | `Track` gets `true_peak_centi_db`. `Manifest` gets `album_gain_centi_db` and `album_true_peak_centi_db`, computed at publish. Player rule: album gain when playing in album order, track gain otherwise, and the gain reduced so that the peak stays at or below -1.0 dBTP. With track gain only, a quiet interlude is boosted above the climax. |
| Codec field on renditions | `ogg-opus` now, `flac` reserved. Unknown fields are rejected, so this cannot be added later without a version bump. A lossless tier then becomes an ingest feature. |
| Seek table | Optional per track: a byte offset every 10 seconds, about 100 bytes a track, so that a seek is one round trip. |
| Tool-neutral core | No mandatory field about how music was made. Optional self-labels by artists go through attestations; filtering on them is client policy. Self-labels cannot be enforced: a filter only catches artists who were honest. |

## M5 (proposed)

| Item | Notes |
|---|---|
| Two-tier takedowns | Artist revocation stays at protocol level, permanent, signed only by the artist. In addition a service-level `ComplianceBlocklist`, signed by the server, reversible on counter-notice, synced with the revocation checkpoints; official clients and the hosted fallback refuse and purge blocked hashes. The protocol stays neutral; the service can meet EU and US takedown rules. |
| Acoustic fingerprinting at ingest | Server only, Chromaprint-style. An upload matching existing audio under another `ArtistId` is held for review. Never part of the protocol; BLAKE3 stays the content identity. Complements the `DuplicateAudio` anomaly, which only catches byte-identical copies. |
| Collaborator splits | In the server, versioned. Never in manifests. |

Later, not M5: DDEX ERN ingest for distributors.

## Later (proposed)

| Item | Notes |
|---|---|
| Browser share links | HTTP range requests to the fallback or an edge, verified in the browser by `core` compiled to WASM. Costs the service bandwidth. Open product question: does a non-subscriber hear the whole track or a preview, and who pays the artist? |
| Self-hosted relays | Our own relay fleet instead of public ones (M4 for the first). |
| Lossless tier | FLAC, for desktop. About 30 MB a track changes the mesh numbers completely. |
| Higher default bitrate | An ingest setting, not a protocol matter. M3 reports what 160 kbit/s costs against 128. |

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
