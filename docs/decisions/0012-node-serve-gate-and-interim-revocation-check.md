# 0012 — Node serve gate and interim revocation check

- **Status:** accepted; revised 2026-12-07 after the external M2 review
- **Date:** 2026-12-07
- **Milestone:** M2

## Context

M2 has real nodes but no gossip yet (M4). The node still has to decide for
every request whether to serve, and `core` needs "time of the last
revocation check" to apply the grace period (ADR 0006).

The first version of this decision served a blob if *any* non-revoked
manifest named it as artwork, counted any fetch as a revocation check for
every release, including a fetch that found everything on disk and spoke to
nobody, and never applied a revocation at all. The review showed how each
could be abused; all three were reproduced with tests and are replaced
below. The underlying mistake, treating a validly signed manifest as
trustworthy, is addressed by `docs/spec/threats.md` and ADR 0013.

## Decision

### Serve gate: fail-closed, decided per release

A blob has a role only because a release gives it one. It is served only in
a role, and only if that release allows it now:

| Role | Served if |
|---|---|
| Audio of release R | the node keeps a copy of R that holds it, and `core` allows serving from that copy: R released, not superseded, not revoked, R's revocation check fresh |
| Artwork of release R | R is not revoked and R's revocation check is fresh (may travel before the release date) |
| Manifest of release R | R is not revoked |

Two rules stop one release from unlocking what another protects:

1. **Audio is only ever audio.** If any known manifest, of any release,
   revoked or not, names the blob as a rendition, the audio rule alone
   decides. An attacker's release naming someone's unreleased track as its
   "artwork" unlocks nothing.
2. **The origin answers only to its own artist.** If the blob is audio of an
   artist whose key this node holds, only that artist's releases decide.
   Another key's manifest naming the same hash as one of its own tracks
   does not get the origin to publish it early or to keep serving it after
   the artist revoked it.

Anything the node cannot place in a release is refused.

### Revocation check, interim, until gossip exists

- Tracked **per release**. A check of one release says nothing about
  another.
- Only **an exchange with a remote peer** counts. On every fetch, once it
  has the manifest, a node asks a source what it knows about a revocation
  of the release (`BlobTransport::revocation`, which always asks the peer).
  There are three answers:
  - the signed revocation, which the asker verifies and applies;
  - "none known as of T", which gives the asker a check of time T;
  - "cannot say", which is no check.
  Reading local data never counts. No answer means no check, and the grace
  period keeps running.
- A node answers "none known" only when it can vouch. One holding the
  artist's key answers as of now. Any other passes on the time of the
  answer it holds, unchanged, while that is fresh; otherwise it cannot
  say. If an answer were stamped with the time it was received, two peers
  asking each other would stay fresh for ever with nobody having heard
  from the origin.
- **Consequence:** a peer serves a release only for one grace period after
  the origin's word last reached it, directly or through peers. So a node
  that seeds refreshes on a schedule, not only when it fetches:
  `Node::refresh_revocation_checks` asks about every held release, and
  `supersonic seed --refresh-from <peer>` runs it every 6 hours (a quarter
  of the grace period), each wait shortened by up to a tenth so that nodes
  do not ask in step. This is one question per release; the checkpoints
  planned for M4 make one refresh cover every release.
- Under ADR 0014 any status signer the artist lists may answer "as of now".
  No profile and no signers exist yet, so in the code only a node holding
  the artist's key does; every other node relays unchanged.
- **Manifests are served without a check**, also for a revoked release. A
  manifest is metadata, whoever receives it asks about a revocation before
  playing or serving, and a node that holds the revocation hands it over.
  So the takedown spreads wherever the manifest does, and offline-ish nodes
  can still help others find releases. (Revised 2026-12-08; before, a
  revoked release's manifest was deleted and refused.)
- A check stamped later than the present (the clock went back) is stale.
- A node holding the artist's key is where that artist's revocations are
  made, so for those releases its check is always fresh.
- Kept in memory only, so a restarted node plays but does not serve until a
  peer has answered for the release again.

This is still weak: the peer that answers may itself not have heard of a
revocation, and a malicious peer can answer as it likes. ADR 0014 proposes
the real mechanism.

### Revocation is applied

`Node::revoke` (for an artist whose key the node holds) signs a revocation
and applies it; `Node::apply_revocation` applies one from anywhere. The
revocation is written to disk first, then: the release is revoked for good,
its copies are dropped, its manifests are no longer served and are refused
if offered again, and its blobs (manifests, artwork, audio) are deleted from
the store unless a release that still stands names them too. Starting the
node applies stored revocations again, which finishes a deletion that was
interrupted.

### Fetch

The manifest is fetched by its hash with a limit of `MAX_MANIFEST_BYTES` and
fully verified before anything else is requested. A manifest that does not
verify, belongs to a revoked release, or is stale (a version the node holds
already outranks it for good) is refused and its bytes discarded. Every
other blob is requested with the exact size the manifest states; the
transport establishes the blob's real size before asking for content and
refuses a mismatch. Sources are tried in the order given; verified bytes
are kept, so the next source resumes where the previous one stopped. A
source whose data fails verification is rejected for the rest of that
fetch; one that stalls or cannot be reached is skipped after a timeout.

### Storage

Files are written whole (temporary file, then rename). Key files are created
atomically and never overwritten. A file that cannot be read or does not
verify is moved to `quarantine/` and the node starts anyway. Each copy the
node keeps is marked on disk, so a copy that holds only artwork so far
survives a restart.

## Alternatives

- **Serve whatever the store holds** — simplest, and wrong: it would serve
  before the release date and after a revocation.
- **Deny a blob whenever any release naming it forbids it** — closes the
  same holes, but then anyone could stop a node from serving a released
  track by getting it to hold a scheduled manifest that names the same
  hash. Rule 2 is limited to the origin for that reason: an attacker cannot
  make a node the origin of someone else's release.
- **Persist the last check time** — would let a node that was off for a
  week serve on start-up for a moment before syncing. In-memory is the safe
  side.

## Consequences

- A listener's node that comes to hold a release by another key naming the
  same audio as a release it already has will serve that audio under
  whichever of the two allows it. Once audio is public that is unavoidable:
  whoever has the file can publish it under their own key.
- Deleted blobs are reclaimed by the store's collector, within seconds to
  minutes, not at the instant of revocation. They stop being served at once.
- Old versions of a release that have been superseded are not deleted yet.
- Rejection of a tampering source lasts one fetch. Remembering bad peers
  across fetches belongs with the mesh (M4).
- `may_serve` walks every known manifest per request. Fine for a node with
  hundreds of releases; it needs an index before a node holds many more.
