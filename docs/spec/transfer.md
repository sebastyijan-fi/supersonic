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
- A rendition whose verified size differs from the `size` in the manifest
  MUST be rejected.

## Fetch order

1. The manifest.
2. The artwork.
3. If `now >= release_at`: the audio blobs of the chosen bitrate, in track
   order. Before `release_at` a peer SHOULD NOT request audio.

A peer SHOULD keep verified data when a source fails and continue from
another source. A peer MUST stop using a source whose data failed
verification for at least the rest of that fetch.

## Serving

A peer MUST refuse a request unless one of these holds:

- the blob is a signed manifest of a release the peer knows and that is not
  revoked, or the artwork named by one;
- the blob is audio of a local copy and the chunk rules in
  [`states.md`](states.md) allow serving it now. In particular no audio is
  served before `release_at`, by anyone, the origin included.

A peer MUST refuse requests for blobs it cannot place in a known release.

## Wire format (not yet normative)

The current implementation uses the iroh-blobs get protocol over iroh
(QUIC): one request per stream, answered with the blob size and the
bao-encoded data for the requested ranges. This sits behind a transport
trait and may be replaced by a Supersonic-defined protocol before launch
(ADR 0010). Until then the wire format is not part of this specification.

## Measurements

The fetch reports time to manifest, time to first verified audio, bytes per
source and the number of verification failures. These are measured, not
estimated.
