# 0020 — Finding holders and fetching, after M3

- **Status:** accepted (the architect's decisions on the M3 report; to be implemented in M4, after ADR 0017 and 0018)
- **Date:** 2026-12-08
- **Milestone:** M4

## Context

M3 (`docs/results/m3/`) measured the protocol as built and a set of
switches against it. The protocol as built serves about 42% of bytes
from peers; most misses are tracks that some online device holds and the
listener's neighbours do not. The numbers below are from that report.
ADR 0016 describes the model and its limits.

## Decision

1. **Holder lookup: the artist's origin is the tracker for that artist's
   releases.** A device that holds a release tells the artist's origin;
   a device that wants a track asks it who holds it. (M3: peer share
   from 41.9% to 81.0%; origin bytes from 1216 GB to 397 GB.)
   - **Hybrid start.** The origin sends the first chunks while the
     lookup runs, and the rest comes from the holders found. (M3: start
     time stays near the baseline, p95 866 ms against 792 ms, at 80.7%
     from peers.)
   - **When the origin is unreachable**, in order: the other origins
     and mirrors listed in the artist's profile (ADR 0017), which act as
     trackers too; then holders the device remembers from recent
     lookups.
   - **No hash table for now.** In M3 its stale records gave a p95 start
     of 21 s.
   - **Privacy.** An origin learns which devices hold its artist's
     music. A device shows each artist a different identifier
     (per-artist device identifiers), so that artists cannot link a
     listener across each other. One tracker for everything was
     rejected in ADR 0016: it would hold every device's cache, which is
     listening history in all but name.
2. **A node serves the verified chunks of an incomplete copy.** Core's
   rule already allows it (`may_serve_chunk`); M4 adds the requester
   that finds and uses such a source. (M3's release-night model: a crowd
   on a new track cannot feed itself without it.)
3. **Fetching: a window first, then the rest in one burst.** A window
   ahead of the playhead until the listener has passed 30 seconds, then
   the rest of the track at once. (M3: 11.5% fewer bytes than fetching
   whole tracks, because skipped tracks are not fetched; radio energy
   per play 18.9 J, against 12.2 J for whole tracks and 150 J for a
   window kept all the way through. Peer share drops two points,
   because fewer whole copies exist.)
4. **Prefetch the first chunks of the next queued track.**
5. **Eviction stays LRU; the grace period stays 24 hours; the scheduled
   refresh stays every 6 hours.** Rarity-weighted eviction is dropped:
   in M3 the server-hint variant raised peer share to 48.4% and origin
   bytes to 1438 GB, the wrong direction for the thing it was for.
   Longer grace periods changed nothing measurable.
6. **Deferred:** hedged fetching, taste sketches, cohorts.

## As implemented

Points 2, 3 and 4 are built (`supersonic_core::playback`,
`BlobTransport::fetch_range` and `read_range`, `Node::fetch_for_playback`
and `read_track`); `docs/spec/transfer.md`, "Fetching a track as it
plays". Choices made in building them, all changeable without touching a
signed format:

- **The window is 35 seconds**, the length M3 measured. The decision names
  only the 30-second threshold.
- **"30 seconds" is time listened in this play**, not the playhead's
  position: a seek into a track does not by itself fetch the rest of it.
- **The next track's prefetch is 32 KiB** (two chunks), the M3 setting.
- **Every partial copy includes the blob's last chunk.** A fetcher proves
  a blob's size from its last chunk before asking for content. A peer
  that held only the start of a track could not give that proof, so
  nobody could have fetched from it. The fetcher therefore always takes
  the last chunk along (at most 16 KiB a track).
- **Ranges are whole 16 KiB chunks.** A chunk is the smallest piece that
  can be verified, and so the smallest a peer can pass on.
- A fetcher does not yet know which ranges a source holds. It asks, and
  goes to the next source on failure. Knowing in advance belongs to the
  holder announcement (point 1).

Point 1 is built (per-artist identifiers were replaced by one key
rotated weekly: ADR 0021)
(`supersonic_core::holders`, `BlobTransport::holders`, `Node::play` and
`Node::announce`); `docs/spec/holders.md`. Choices made in building it:

- **An announcement lasts 24 hours**, the revocation grace period, and
  names blobs, not ranges. A tracker keeps the 64 most recent holders of
  a blob, at most 4096 blobs per holder, and the list is in memory only.
- **A lookup asks for 3 holders** (the M3 setting) and may ask for up
  to 8.
- **A mirror is a node the profile's `origins` names.** It keeps a list
  under the same rules as the origin. No new field in the profile.
- **Hybrid start: the first 32 KiB of the range from a tracker**, with
  the lookup in parallel.
- **Remembered holders: 4 per blob, in memory.**
- **Per-artist device identifiers were not built, and the decision was
  changed** (ADR 0021, accepted 2026-12-08). A holder must be dialable,
  and the transport dials a key, so a different identifier per artist is
  a different network identity per artist. Instead a device has one key
  and replaces it weekly.
- **A tracker lists nobody it has not checked** (added 2026-12-08, on
  the architect's instruction): a random verified chunk from the
  announcer before it is listed, limits per key, and a `Report` message
  by which a listener says a named holder gave nothing.
  `docs/spec/holders.md`, section 3a. This added a message to the wire
  format.
- Not built: withdrawing on deletion (announcements run out instead),
  and renewing on the refresh schedule without a play (`Node::announce`
  exists; nothing calls it on a timer yet).

- **Changed 2026-12-08, after review.** (1) An origin lists a holder at
  the address it saw the holder at, never at one the holder stated.
  (2) Sources and trackers are not waited for in turn: connections are
  raced, 300 ms apart, in order of preference. (3) Announcing and
  reporting are not part of `Node::play`; a player calls
  `Node::tell_trackers` beside it. (4) Limits on a tracker are counted
  per network address, and a full table or queue makes room instead of
  refusing. (5) Serving and tracking decisions use an index from blob
  to releases instead of reading every release.

## What is not decided here

- What a holder's announcement and a lookup look like on the wire, how
  long an origin keeps an announcement, and how a per-artist identifier
  is derived. These are M4 design, and get their section in `docs/spec`
  with the code.
- The second rendition. In M3 the 64 kbit/s rendition was served 1.5%
  from peers. **Decided 2026-12-08, after follow-up run (c): no extra
  measures.** Lookup alone took it to 46%. Both renditions are kept;
  supporters do not store both and 64k is not made origin-only. To be
  looked at again with real usage data.

## Consequences

- An artist's origin becomes load-bearing for finding music, not only
  for serving it. With the origin down and no mirror listed, a device
  has only what it remembers. In M3, with the origin as the only
  tracker, failed plays were 1,733 (as in the baseline) against 652
  with a tracker that is always up. A follow-up run measures mirrors and remembered holders.
- An origin holds a list of device identifiers per release. It is the
  artist's server, so this is the artist's data to protect; the
  per-artist identifier is what keeps it from being more than that.
- M3 measured lookup and eviction separately. Whether LRU is still the
  right choice with lookup on is a follow-up run; this ADR is revisited
  if it says otherwise.
