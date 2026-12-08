# 0018 — Manifest additions before the v0 freeze

- **Status:** accepted; implemented in `crates/core`, `crates/ingest` and the CLI (2026-12-08). See "As implemented" at the end.
- **Date:** 2026-12-08
- **Milestone:** before the v0 freeze

## Context

A reader rejects a manifest with a field it does not know (ADR 0005,
0013). That is right for a signed format and means nothing can be added
after the freeze without a new version. The design review named four
things that would be missed.

## Decision

### 1. Extensions

`Manifest` and `Track` each get an optional `extensions` map: text keys,
values that are text, bytes or unsigned integers. It is signed with the
rest. A reader MUST ignore keys it does not know and MUST NOT let any
extension change whether a manifest is valid or what audio it names.
Limits: 16 entries and 1 KiB per map. First keys: `isrc` on a track;
`upc` and `iswc` where they apply. Keys without a dot are reserved for
this spec; anyone else uses a reversed domain name.

Extensions can never be relied on for anything that matters: that is
what keeps them harmless. Whatever later has to be relied on becomes a
real field in a new version. The artist profile (ADR 0017) has an
`extensions` map under the same rules.

### 2. Loudness

- `Track.true_peak_centi_db`: the track's true peak, in hundredths of a
  dBTP, measured at ingest on the decoded highest rendition. One value
  per track, not per rendition: lossy encoding moves the peak by a few
  tenths of a dB, and the -1.0 dBTP ceiling below absorbs that.
- `Manifest.album_gain_centi_db` and `Manifest.album_true_peak_centi_db`:
  computed at publish over all tracks. For a single they equal the
  track's.
- **Player rule.** Playing a release in its own order: album gain.
  Otherwise: track gain. Either way the gain applied is
  `min(gain, -1.0 dB - true peak)`, so that the peak after gain is at
  most -1.0 dBTP.

With track gain only, a quiet interlude is raised above the loudest track
of its own album.

### 3. Codec on renditions

`Rendition.codec`: a short text. `ogg-opus` is the only value defined;
`flac` is reserved. A reader that does not know a codec ignores that
rendition and MUST NOT reject the manifest for it; a track needs at least
one rendition the reader knows.

This is a deliberate exception to "unknown means reject". It is the one
place where two readers accept the same manifest and see different audio
in it, and it is what lets a lossless tier arrive later without splitting
the network into readers that can and cannot verify a release. The size limit of ADR 0013
(`max_rendition_bytes`) is defined per codec; for lossless it has to be
derived from the sample format and the duration, not from a bitrate.

### 4. Seek table

`Rendition.seek`: optional, the byte offset of the Ogg page in which each
whole multiple of 10 seconds falls, as increasing unsigned integers:
about 100 bytes for four minutes. It lets a seek be one request.

The review put this on the track. **It belongs on the rendition**: byte
offsets differ between renditions of the same track.

It is a hint. It is signed, but an artist's ingest can be wrong, so a
player MUST cope with an offset that is not a page boundary (Ogg
resynchronises on the next page) and a validator only checks that the
offsets increase, are below `size`, and are no more than
`duration / 10 s + 1`.

## Alternatives

- **Add nothing and bump the version later.** Every later addition then
  splits the network into readers that can and cannot verify a release.
- **Accept unknown fields everywhere.** Then two readers can disagree
  about what a signed manifest means.

## Consequences

- The hard limits of ADR 0013 grow by the extension maps and seek tables;
  the maximum manifest size is recomputed when this is implemented, and
  the spec and ADR 0013 are updated with it.
- Ingest computes true peak, album gain and the seek table.
- Every test vector changes, once, together with ADR 0017.

## As implemented

Choices the text above left open, and one correction to it. The normative
form is `docs/spec/manifest.md`.

- **Extensions on the wire** are an array of `[key, value]` pairs in
  strictly ascending key order, absent when empty, and not a CBOR map: the
  canonical subset of ADR 0002 has maps with unsigned keys only, and a
  second key-ordering rule in the decoder for one field is not worth it.
  The 1 KiB limit is on the encoded array. Keys are 1 to 64 bytes of
  `a`–`z`, `0`–`9`, `.`, `-`, `_`.
- **Codec names** are 1 to 32 bytes of `a`–`z`, `0`–`9`, `-`. A track's
  renditions are one list ordered by (codec name, bitrate), so that there
  is one encoding. In memory a reader keeps the renditions it does not
  know apart from the ones it does, and re-encodes them unchanged, so that
  a manifest's hash survives a reader that cannot use all of it.
- **An unknown rendition's `bitrate` and `size` are not checked** against
  the limits of ADR 0013. Those limits are per codec and the reader does
  not know this one; nothing is fetched, stored or served on its account,
  so there is nothing to bound. Its codec name, its place in the order and
  the shape of its seek table are checked.
- **The seek table** is absent when there is none; an empty array is
  invalid. Entry `n` is the page in which the audio at `n` × 10 s falls.
- **Correction:** ingest did not already parse Ogg pages. It does now,
  for the seek table only: page headers and granule positions, with the
  pre-skip from the identification header. If the result would not be
  strictly ascending (pages longer than ten seconds) or the file is not
  what was expected, no table is written; no table is always correct.
- **True peak** is measured with ffmpeg's `loudnorm` on the 128 kbit/s
  rendition as decoded. **Album gain** is one gated measurement over all
  masters joined in order (not an average of track figures); for a single
  track it is the track's gain, exactly. **Album true peak** is the
  highest track peak.
- **The maximum manifest size stays 1 MiB.** Measured by a test in core:
  512 tracks with two renditions, full seek tables and an `isrc` each are
  287 KiB at six minutes a track and 707 KiB at twenty. At an hour a
  track, full tables do not fit; such a release signs shorter tables or
  none. Raising the limit for a case that has a free way out was not worth
  a larger worst case for every reader.
- The simulator and the desktop mock do not model any of this.
