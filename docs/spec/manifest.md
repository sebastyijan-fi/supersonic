# Manifests, signing and revocation

Protocol version 0. Implemented in `crates/core` (`cbor`, `keys`,
`manifest`, `revocation`, `extensions`). Who an artist is, and whose
signature counts for one, is in [`identity.md`](identity.md). Test vectors:
[`vectors-v0.txt`](vectors-v0.txt).

## 1. Encoding

Every signed message is a CBOR map (RFC 8949) in the **core deterministic
encoding** (RFC 8949 section 4.2.1), restricted to this subset:

- unsigned integers, negative integers, byte strings, text strings (UTF-8),
  arrays, and maps whose keys are unsigned integers;
- every integer and length in its shortest form;
- map keys in strictly ascending order, no duplicates;
- no indefinite lengths, tags, floats or simple values;
- nesting at most 8 levels deep.

A receiver MUST reject input that is not the canonical encoding of a value in
this subset, including input followed by trailing bytes. Consequently a
message has exactly one valid encoding: decoding and re-encoding any accepted
message yields the identical bytes.

A receiver MUST also reject a message that contains a field it does not know
or lacks a required field. New fields require a new protocol version.

## 2. Signatures

Signatures are Ed25519. The signed bytes are

```
tag || 0x00 || body
```

where `tag` is the ASCII domain tag for the kind of message and `body` is the
canonical encoding of the message map **without** its signature field.

| Message | Domain tag |
|---|---|
| Release manifest | `supersonic/manifest/v0` |
| Revocation | `supersonic/revocation/v0` |
| Artist genesis document | `supersonic/genesis/v0` |
| Artist profile | `supersonic/profile/v0` |

Tags never contain a zero byte, so signing inputs of different domains can
never be equal: a signature made for one kind of message is never valid for
another. The `v0` suffix is the protocol version.

Verification MUST be strict: the signature must be canonical (`s` reduced),
and neither the public key nor the signature's `R` may be a small-order
point (`verify_strict` in ed25519-dalek).

The **hash** of a signed message is the BLAKE3 hash of its full canonical
encoding, signature included.

Manifests, revocations and profiles carry a `signer` field: the public key
that made the signature. It is part of the signed bytes. A receiver
verifies the signature against that key, and then asks separately whether
that key may sign this for the artist named
([`identity.md`](identity.md), section 4). A valid signature by a key that
is nothing to the artist is a well-formed message that does not count.

## 3. Release manifest

A release is named globally by the pair (`artist_id`, `release_id`).

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `format` | uint | Protocol version. MUST be 0. |
| 1 | `artist_id` | bytes(32) | The artist ([`identity.md`](identity.md), section 1). |
| 2 | `release_id` | bytes(16) | Chosen by the artist; unique among their releases. |
| 3 | `version` | uint | At least 1. |
| 4 | `kind` | uint | 0 single, 1 EP, 2 album. |
| 5 | `title` | text | 1 to 256 bytes. |
| 6 | `release_at` | uint | Seconds since the Unix epoch, UTC. |
| 7 | `artwork` | artwork | The artwork image. |
| 8 | `credits` | array of credit | At most 256. |
| 9 | `tracks` | array of track | 1 to 512, in play order. `track_id`s unique. |
| 10 | `supersedes` | bytes(32) | Hash of the previous signed manifest. Absent when `version` is 1, required otherwise. |
| 11 | `album_gain` | int | Gain in hundredths of a dB that brings the release, measured as one programme, to the reference level. Between -6000 and 6000. |
| 12 | `album_true_peak` | int | The highest true peak of any track, in hundredths of a dBTP. Between -6000 and 6000. |
| 13 | `extensions` | extensions | Section 5. Absent when empty. |
| 14 | `signer` | bytes(32) | The key that signed. |
| 15 | `signature` | bytes(64) | By `signer`, over every other key present, per section 2. |
| 16 | `note` | text | What the artist says about the release. 1 to 2048 bytes; no control characters but the line feed. Absent when there is nothing: present and empty is invalid. Decided 2026-12-10 (question 16); changes nothing about what the release is or how it is fetched. |

Artwork:

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `blake3_root` | bytes(32) | BLAKE3 hash of the image file. |
| 1 | `size` | uint | File size in bytes, 1 to 16 MiB (16 777 216). |

Credit:

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `name` | text | 1 to 256 bytes. |
| 1 | `role` | text | 1 to 256 bytes. |

Track:

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `track_id` | bytes(16) | Stable across versions of the release. |
| 1 | `title` | text | 1 to 256 bytes. |
| 2 | `duration_ms` | uint | 1 to 86 400 000 (24 hours). |
| 3 | `gain_db` | int | Playback gain in **hundredths of a dB**, from the EBU R128 measurement at ingest. Between -6000 and 6000. |
| 4 | `renditions` | array of rendition | 1 to 8, strictly ascending by (`codec` as bytes, `bitrate`). At least one in a codec of this protocol version. |
| 5 | `true_peak` | int | True peak of the track in hundredths of a dBTP, measured at ingest. Between -6000 and 6000. |
| 6 | `extensions` | extensions | Section 5. Absent when empty. |

Rendition:

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `bitrate` | uint | Nominal bits per second, 1 to 512 000. |
| 1 | `blake3_root` | bytes(32) | BLAKE3 hash of the Ogg Opus file. |
| 2 | `size` | uint | File size in bytes, at least 1 and at most `duration_ms × bitrate / 4000 + 65 536` (integer division), with `duration_ms` of the track it belongs to. |
| 3 | `codec` | text | 1 to 32 bytes of `a`–`z`, `0`–`9` and `-`. The one codec of this protocol version is `ogg-opus`. |
| 4 | `seek` | array of uint | The seek table. Absent when there is none; never an empty array. |

A signed manifest MUST NOT exceed 1 MiB.

**Codecs.** A rendition whose `codec` a reader does not know is skipped:
it is never fetched, served or played, and its `bitrate` and `size` are not
checked against the limits above, because nothing acts on them (its codec
name, its seek table's shape and its place in the order are checked). The
manifest stays valid and its hash unchanged. `flac` is reserved for
lossless renditions. A track with no rendition in a known codec is
invalid.

**Seek table.** Entry `n` is the byte offset of the Ogg page in which the
audio at `n` × 10 seconds falls. At most `duration_ms / 10 000 + 1`
entries, strictly ascending, each less than `size`. It is a hint that lets
a seek be one request: a player MUST cope with an offset that is not a
page boundary (by scanning for the next page) and with a table that stops
early.

**Loudness.** Gains and peaks are measured at ingest (EBU R128; the
reference level is -23 LUFS) and stored, never applied to the audio. A
player applies

```
min(gain, -100 - true_peak)        (hundredths of a dB)
```

so that the true peak after gain is at or below -1.0 dBTP: with the album
pair (`album_gain`, `album_true_peak`) when it plays a release in its own
order, and with the track pair (`gain_db`, `true_peak`) otherwise. A track
therefore never clips, and a quiet track of an album stays quiet within
the album.

The 1 MiB limit holds with these additions. A release at the track limit,
512 tracks of two renditions each with full seek tables and an `isrc`,
is 287 KiB when the tracks are six minutes long and 707 KiB at twenty
minutes. At an hour a track it would not fit; such a release signs shorter
tables or none, which is always allowed. (Measured by a test in
`crates/core`.)

The rendition size limit is twice what the nominal bitrate gives for the
track's duration (slack for variable bitrate) plus 64 KiB for the container.
It depends on the duration so that the limits agree with each other at any
length, and so that a short track cannot state a huge file.

Every size and count above is a hard limit. A manifest outside any of them
is invalid and MUST be rejected before anything is allocated, requested or
stored on its account, whoever signed it (see [`threats.md`](threats.md)).

### Validity

A manifest is valid if and only if:

1. it is canonically encoded (section 1) and within the size limit;
2. it has exactly the fields above, each of the stated type;
3. every rule in the tables holds;
4. the signature verifies against `signer` (section 2).

An invalid manifest is ignored entirely. Nothing it describes is played or
served. A valid manifest still has to **count** for its artist: its signer
must be allowed to sign for the artist by the artist's current profile
([`identity.md`](identity.md), section 4). One that does not count is
treated like an invalid one.

### Versions

Manifests of one release are ordered by **rank**: a higher `version` ranks
higher. If two different valid manifests carry the same `version` (the artist
signed twice), the one whose hash is smaller as a big-endian number ranks
higher.

**The live manifest of a release at time `now` is the highest-ranking known
manifest with `release_at <= now`.** It follows that:

- a lower version never replaces a higher one that is on air, in whatever
  order they arrive;
- a new version with a future `release_at` does not take the release off
  air: the version on air stays live until the new version's `release_at`,
  then the new one takes over;
- peers that know the same manifests agree on the live one.

A peer keeps every manifest that is live or may yet become live. It MAY
discard a manifest once a higher-ranking manifest with the same or an earlier
`release_at` is known, and any manifest ranking below the live one.

Two different manifests with the same `version` are an anomaly. A peer that
sees both SHOULD report it (a tooling bug or a compromised key); the rank
rule still applies.

`supersedes` links versions into a chain for auditing. Peers do not require
the referenced manifest to be present.

## 4. Revocation

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `format` | uint | Protocol version. MUST be 0. |
| 1 | `artist_id` | bytes(32) | The artist revoking. |
| 2 | `release_id` | bytes(16) | The release revoked. |
| 3 | `revoked_at` | uint | When it was issued, Unix seconds. Informational. |
| 4 | `signer` | bytes(32) | The key that signed. |
| 5 | `signature` | bytes(64) | By `signer`, over keys 0 to 4, in the revocation domain. |

A signed revocation MUST NOT exceed 256 bytes.

A valid revocation that counts for its artist
([`identity.md`](identity.md), section 4: only signing keys revoke)
withdraws the **whole release, every version**. It takes effect as soon as
a peer learns of it, regardless of `revoked_at`. After it, the peer MUST
NOT play or serve any copy of the release and MUST NOT accept further
manifests for it. To publish the material again the artist uses a new
`release_id`.

A revocation is permanent with one exception: if the key that signed it is
later marked compromised in the artist's profile and the artist does not
endorse the revocation, it stops counting, and the release is as if it had
never been revoked. That is what undoes a thief's takedowns.

## 5. Extensions

Manifests, tracks and artist profiles each have an optional `extensions`
field: a small signed map for things that are not worth a protocol
version.

- On the wire: an array of `[key, value]` pairs, strictly ascending by key
  as bytes. An array and not a CBOR map, because maps in this encoding
  have unsigned integer keys only. With no entries the field is absent;
  an empty array is invalid.
- A key is 1 to 64 bytes of `a`–`z`, `0`–`9`, `.`, `-` and `_`. Keys
  without a dot are reserved for this specification. Anyone else uses a
  reversed domain name (`org.example.mood`).
- A value is a text string, a byte string or an unsigned integer.
- At most 16 entries, and at most 1024 bytes for the encoded array.

A reader MUST ignore keys it does not know, and MUST NOT let any extension
decide whether a message is valid, whose signature counts, or which audio
is fetched, served or played. Whatever has to be relied on becomes a real
field in a later protocol version.

Keys defined so far, all optional text: on a track, `isrc` and `iswc`; on
a manifest, `upc`; on a profile, `contact` (specified 2026-12-09, not built): where the
artist receives notices about their music, a `mailto:` address or an
`https://` URL as in [`feeds.md`](feeds.md), section 3a. A `contact`
of any other form is ignored, not an error. (`name` and `about` were
extension keys once; they are fields 12 and 16 of the profile now, and
as extensions they mean nothing.)
