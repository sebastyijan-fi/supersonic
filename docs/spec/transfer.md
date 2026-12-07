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

- **Manifest** of a release that is not revoked.
- **Artwork** of a release that is not revoked and whose revocation check is
  fresh. Artwork MAY be served before `release_at`.
- **Audio** of a release, if the peer holds it in a local copy of that
  release and the chunk rules in [`states.md`](states.md) allow serving it
  now. In particular no audio is served before `release_at`, by anyone, the
  origin included.

Further:

- If any manifest the peer knows, of any release, revoked or not, names a
  blob as audio, the blob MUST NOT be served as artwork or as a manifest.
- An origin (a peer holding an artist's key) MUST NOT serve audio of that
  artist on account of a release signed by any other key.
- A peer MUST refuse requests for blobs it cannot place in a known release.

## Revocation

A peer that learns of a valid revocation MUST stop serving and playing the
release at once, MUST keep the revocation, MUST refuse the release's
manifests from then on, and MUST delete the release's blobs, except those a
release that is not revoked also names.

How revocations travel is specified with gossip (M4). Until then a peer's
revocation check for a release is a source confirming, in an exchange with
that peer, that it serves the release's manifest. Data the peer already
holds MUST NOT count as a check, and a check whose age cannot be established
(its timestamp is later than the present) is stale.

## Wire format (not yet normative)

The current implementation uses the iroh-blobs get protocol over iroh
(QUIC): one request per stream, answered with the blob size and the
bao-encoded data for the requested ranges. This sits behind a transport
trait and may be replaced by a Supersonic-defined protocol before launch
(ADR 0010). Until then the wire format is not part of this specification.

## Measurements

The fetch reports time to manifest, time to first verified audio, bytes per
source, the number of verification failures and whether a source confirmed
the release. These are measured, not
estimated.
