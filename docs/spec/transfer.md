# Transfer and verified streaming

Status: M2, implemented in `crates/net` and `crates/node`. Fetching from
several peers at once, source selection and gossip arrive with M3–M4.

## Blobs

Everything that moves between peers is a blob named by its BLAKE3 hash:

| Blob | Named by |
|---|---|
| Signed manifest (canonical CBOR, see [`manifest.md`](manifest.md)) | the manifest hash |
| Artwork | `artwork` in the manifest |
| One rendition of one track (Ogg Opus) | `blake3_root` in the manifest |

A release is addressed by the hash of its signed manifest.

## Verification

- A peer MUST verify every blob against its hash while receiving it, in
  16 KiB chunk groups on the BLAKE3 tree (see [`states.md`](states.md)), and
  MUST discard data that fails.
- A peer MUST NOT play, serve or store as verified any byte that has not
  passed this check.
- A fetched manifest MUST pass full manifest verification (encoding,
  limits, signature) before anything it names is requested.
- A blob whose size differs from the `size` the manifest states for it
  (rendition or artwork) MUST be rejected.

## Limits

Every request has a size limit known before it is made (see
[`threats.md`](threats.md)): at most 1 MiB for a manifest, and exactly the
stated `size` for artwork and renditions.

- A peer MUST NOT accept more bytes for a blob than its limit, and MUST
  enforce this before or during the transfer, not after it.
- A peer SHOULD establish the blob's size before requesting its content, by
  having the source prove it (the blob's last chunk verifies against the
  root only for the true size), and refuse on a mismatch.
- A peer MUST bound the time it waits to connect to a source and the time a
  source may send nothing, and treat a source that exceeds either as
  unavailable.

## Fetch order

1. The manifest.
2. The artwork.
3. If `now >= release_at`: the audio blobs of the chosen bitrate, in track
   order. Before `release_at` a peer SHOULD NOT request audio.

A peer SHOULD keep verified data when a source fails and continue from
another source. A peer MUST stop using a source whose data failed
verification for at least the rest of that fetch.

A manifest that is invalid, belongs to a revoked release, or is stale (see
[`states.md`](states.md)) MUST NOT be kept, and nothing it names is fetched.

## Serving

Serving is decided per release. A blob is served only in a role that a
release the peer knows gives it, and only if that release allows it now:

- **Manifest** of any release the peer has a record of, revoked or not. A
  manifest needs no fresh revocation check to be served.
- **Artwork** of a release that is not revoked and whose revocation check is
  fresh. Artwork MAY be served before `release_at`.
- **Audio** of a release, if the peer holds it in a local copy of that
  release and the chunk rules in [`states.md`](states.md) allow serving it
  now. In particular no audio is served before `release_at`, by anyone, the
  origin included.

Further:

- If any manifest the peer knows, of any release, revoked or not, names a
  blob as audio, the blob MUST NOT be served as artwork or as a manifest.
- An origin (a peer holding an artist's current signing key) MUST NOT
  serve audio of that artist on account of a release of any other artist.
- Nothing of a release but its manifests is served while one of the
  manifests the peer holds of it is not known to count for the artist
  (an endorsement list is awaited; [`identity.md`](identity.md),
  section 4).
- **The endorsement list** of an artist's current profile, as the peer
  holds it, is served to anyone who asks for it by hash.
- A peer MUST refuse requests for blobs it cannot place in a known release.

## Revocation

A peer that learns of a valid revocation MUST stop serving and playing the
release at once, MUST keep the revocation, MUST NOT accept further manifests
of the release, and MUST delete the release's artwork and audio, except
blobs that a release which is not revoked also names. It keeps the
manifests it already holds.

A revocation counts only if its signer may revoke for the artist
([`identity.md`](identity.md), section 4), and is accepted from any
source. A revocation that stops counting because its key was declared
compromised is removed, and the release is no longer revoked. A peer
that is handed a revocation that does not count ignores it and asks the
next source; the peer that handed it over may simply not have heard of a
recovery yet, and is not rejected for it.

### A revocation travels with the manifest

A peer can be asked what it knows about a revocation of a release. It MUST
answer with one of:

- **the signed revocation**, if it holds one. A peer that holds a
  revocation MUST hand it over when asked, and MUST still serve the
  release's manifest;
- **none known as of T**, only if it can vouch for that. A peer holding
  the artist's current signing key answers with the present time. Any other peer answers
  with the T of the answer it was itself given, unchanged, and only while
  that is fresh;
- **cannot say**, in every other case.

A peer that obtains a manifest MUST ask a source before it plays, serves or
fetches anything else of the release. If it receives a valid revocation of
that release it applies it. "None known as of T" from a source gives it a
revocation check of time T (or the present, if T is later), unless it
already holds a newer one. So every check traces back to the origin, and
peers cannot renew a check by asking each other. "Cannot say", no answer, an invalid answer and data
the peer already holds MUST NOT count as a check, and a check whose age
cannot be established (its timestamp is later than the present) is stale.

A peer that serves SHOULD ask again for every release it holds at
intervals well inside the grace period (the reference node: every 6 hours,
with jitter), not only when it fetches. On the same schedule it asks for
the profile chain of every artist it holds a standing release of
([`identity.md`](identity.md), section 6), before it asks about
revocations.

"None known" is a peer's word, not a signed fact. Signed status statements
that replace it are proposed in ADR 0014. Pushing revocations to peers that
do not ask is specified with gossip (M4).

## Anomalies

A peer SHOULD record, for reporting to the index, two things honest artists
do not cause. Neither is a reason to refuse anything:

- two different valid manifests with the same version of one release;
- releases of two different artists that name the same audio blob. A listener's peer serves such audio under whichever release allows
  it (otherwise anyone could block a released track by signing a copy of
  it); an origin serves its artist's audio only on account of that artist's
  own releases.

## Wire format (not yet normative)

The current implementation uses the iroh-blobs get protocol over iroh
(QUIC): one request per stream, answered with the blob size and the
bao-encoded data for the requested ranges. The revocation question is a
second protocol on the same endpoint (ALPN
`supersonic/revocation-status/0`): a 48-byte request (artist id, release
id) answered with one byte (0 none known, 1 revoked, 2 cannot say)
followed, for 0, by T as 8 bytes big-endian and, for 1, by the signed
revocation. The artist query is a third (ALPN `supersonic/artist/0`,
[`identity.md`](identity.md), section 6). This sits behind a transport
trait and may be replaced by a Supersonic-defined protocol before launch
(ADR 0010). Until then the wire format is not part of this specification.

## Measurements

The fetch reports time to manifest, time to first verified audio, bytes per
source, the number of verification failures and whether a source answered
the revocation question. These are measured, not
estimated.
