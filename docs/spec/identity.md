# Artist identity

Protocol version 0. Implemented in `crates/core` (`identity`,
`extensions`); decided in ADR 0017. Encoding and signatures are those of
[`manifest.md`](manifest.md), sections 1 and 2. Test vectors:
[`vectors-v0.txt`](vectors-v0.txt).

An artist is not a key. An artist is an **artist id**, fixed when the
identity is created, and a chain of signed **profiles** that says which
keys speak for that id now. Keys can be replaced; the id stays.

## 1. Genesis document

Signed once, when the identity is created.

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `format` | uint | Protocol version. MUST be 0. |
| 1 | `signing_key` | bytes(32) | The first signing key (Ed25519). |
| 2 | `recovery_key` | bytes(32) | The recovery key. MUST differ from `signing_key`. |
| 3 | `created_at` | uint | Unix seconds. Informational. |
| 4 | `nonce` | bytes(16) | Random. |
| 5 | `signature` | bytes(64) | By `signing_key`, over keys 0 to 4, in the genesis domain. |
| 6 | `recovery_signature` | bytes(64) | By `recovery_key`, over the same bytes. |

Domain tag: `supersonic/genesis/v0`. A signed genesis document MUST NOT
exceed 512 bytes. Both signatures MUST verify: an identity cannot be
created with a recovery key that nobody holds.

```
ArtistId = BLAKE3("supersonic/artist/v0" || signed genesis document)
```

over the full canonical encoding, signatures included. The tag is there so
that an artist id is never also the hash of some blob. A genesis document
that does not hash to the artist id asked about is not that artist's.

## 2. Profile

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `format` | uint | MUST be 0. |
| 1 | `artist_id` | bytes(32) | |
| 2 | `version` | uint | 1 to 4096. The genesis document counts as version 0. |
| 3 | `previous` | bytes(32) | Hash of the signed predecessor: the profile of version − 1, or for version 1 the hash of the signed genesis document (the plain hash, not the artist id). |
| 4 | `issued_at` | uint | Unix seconds. Not trusted as a clock; delegation limits are measured from it. |
| 5 | `signing_key` | bytes(32) | Signs manifests, revocations and profiles from this profile on. |
| 6 | `recovery_key` | bytes(32) | Signs profiles only. MUST differ from `signing_key`. |
| 7 | `delegated` | array of delegate | At most 16. Strictly ascending by (`key`, `scope`). No entry is the signing or recovery key. Always present; may be empty. |
| 8 | `previous_keys` | array of previous key | At most 32. Strictly ascending by `key`. No entry is the signing or recovery key. Always present; may be empty. |
| 9 | `endorsed` | endorsed | The endorsement list (section 5). Required if there are previous keys; optional otherwise. |
| 10 | `origins` | array of text | At most 8, each 1 to 512 bytes without control characters, no duplicates, in the order to try them. Always present; may be empty. |
| 11 | `links` | array of link | At most 16, in display order. Always present; may be empty. (Until 2026-12-10: `support_links`, at most 8, without `kind`.) |
| 12 | `name` | text | What the artist is called. 1 to 256 bytes, no control characters. Required in every profile; the artist may change it. A label, not an identity: names are not unique, and only the artist id tells two artists apart. |
| 13 | `extensions` | extensions | As in [`manifest.md`](manifest.md), section 5. Absent when empty. |
| 14 | `signer` | bytes(32) | The key that signed. |
| 15 | `signature` | bytes(64) | By `signer`, over every other key present, in the profile domain. |
| 16 | `about` | text | What the artist says about themselves. 1 to 4096 bytes; no control characters but the line feed. Absent when there is nothing: present and empty is invalid. |
| 17 | `photo` | photo | A picture of the artist. Optional. |
| 18 | `gigs` | array of gig | Where the artist plays. 1 to 24, in display order. Absent when there are none: present and empty is invalid. |

Keys 16 to 18 are the artist's voice (decided 2026-12-10, question
16): all optional, and a client shows nothing where one is absent. They
are real fields and not extensions because they are what a listener
comes to an artist's page for, and the 1,024 bytes all extensions of a
document share would not hold them. None of them decides whether a
profile is valid for any other purpose, who may sign, or what is
fetched, except that the photo names a blob.

Domain tag: `supersonic/profile/v0`. A signed profile MUST NOT exceed
48 KiB (49 152 bytes); it was 16 KiB before keys 16 to 18. The largest
profile the field limits allow is about 37 KiB.

Delegate:

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `key` | bytes(32) | |
| 1 | `scope` | uint | 0 `publish`: may sign manifests. 1 `status`: may sign freshness statements (ADR 0014) and nothing else. |
| 2 | `expires_at` | uint | Unix seconds. The delegation counts while `now < expires_at`. For `publish`: at most `issued_at` + 366 days. |

Previous key:

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `key` | bytes(32) | An earlier signing key. |
| 1 | `state` | uint | 0 retired, 1 compromised. |

Endorsed:

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `hash` | bytes(32) | BLAKE3 hash of the endorsement list. |
| 1 | `size` | uint | Its size in bytes: a multiple of 32, at most 524 288. |

Link:

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `label` | text | 1 to 64 bytes, no control characters. |
| 1 | `url` | text | 1 to 512 bytes, no control characters. Clients decide which schemes they open. |
| 2 | `kind` | uint | What the link is for: absent, somewhere to support the artist (a shop, donations); 1, where else the artist is (a website, a newsletter, an account); 2, anything else. Support is written only by leaving the key out; 0 and values above 2 are invalid. A client may show the kinds apart. |

Photo:

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `blake3_root` | bytes(32) | BLAKE3 root hash of the image, as for artwork. |
| 1 | `size` | uint | 1 to 16 MiB. |

How the image travels is not yet specified or built: until it is, a
profile may name a photo that nothing serves, and a client shows none.

Gig:

| Key | Field | Type | Rules |
|---|---|---|---|
| 0 | `date` | text | The day, `YYYY-MM-DD`, as it is where the gig is: ten bytes, month 01 to 12, day 01 to 31. Whether the month has that day is not checked. |
| 1 | `venue` | text | 1 to 96 bytes, no control characters. |
| 2 | `city` | text | 1 to 64 bytes, no control characters. Absent when not given. |
| 3 | `url` | text | Tickets or more. 1 to 512 bytes, no control characters, treated as a link's `url`. Absent when not given. |

A client decides what to do with a gig whose day has passed; ours will
not show it.

A profile is untrusted input like a manifest: every limit is checked
before anything is done on its account.

The `signer` field is in the signed bytes. A signature is checked against
the key the message itself states, and only then is it asked whether that
key may sign for the artist. This makes decoding independent of what a
node happens to know.

## 3. The chain

A sequence of profiles is a **valid chain** for an artist if, counting
from the genesis document, each profile

1. names the artist id;
2. has the version of its place in the chain (1, 2, 3, …);
3. names the hash of the one before it in `previous`;
4. is signed by the `signing_key` or the `recovery_key` **of the one
   before it** (for version 1: of the genesis document);
5. names the same `recovery_key` as the one before it, unless it is
   signed by that recovery key. Only the recovery key replaces itself;

and the chain has at most 4096 profiles whose signed encodings add up to
at most 4 MiB (4 194 304 bytes). A profile that would take its chain past
either limit is not valid. (An artist who rotated or renewed delegations
weekly would take 78 years to reach the first.)

### Which chain a node keeps

Valid chains form a tree rooted at the genesis document. The **rank** of a
chain is the pair

```
(number of profiles on it signed by the recovery key in force before them,
 version of its last profile)
```

compared by the first number, then the second.

- A node keeps, for each artist, the valid chain of the highest rank it
  has seen.
- A chain of lower rank than the one held is ignored.
- A different chain of **equal** rank is an anomaly (the recovery key, or
  the signing key with nobody yet recovering, is in two hands). The node
  keeps the chain it has and SHOULD report both.

It follows that one recovery-signed profile on top of the artist's own
last profile outranks any number of profiles a thief added with a stolen
signing key, and that the thief cannot extend the recovered chain: the
stolen key is not its signing key. The result does not depend on the order
in which a node sees the chains.

The profile at the end of the chain held is the artist's **current
profile**. Before any profile exists, the genesis document stands in for
it: its two keys, nothing else, and so no name. A client that creates an
identity SHOULD sign a first profile with the artist's name at once.

## 4. Whose signature counts

Whether a signed manifest or revocation counts for its artist is decided
against the current profile, at the time of asking. It is never decided
once and remembered: when the profile changes, everything held of the
artist is judged again.

A **manifest** counts if

- its `signer` is the current `signing_key`; or
- its `signer` is a `publish` delegate in the current profile with
  `now < expires_at`; or
- its hash is in the current endorsement list (section 5), whoever signed
  it.

A **revocation** counts if

- its `signer` is the current `signing_key`; or
- its `signer` is a previous key marked **retired**; or
- its `signer` is a previous key marked **compromised** and its hash is in
  the endorsement list.

Delegates do not revoke.

So after a rotation, every manifest signed by an earlier key, retired or
compromised alike, and every manifest of a delegate whose time has run
out, counts only if the artist lists it. Revocations by a retired key stay
in force without being listed: a release that was revoked stays revoked.
Revocations by a compromised key have to be listed, so that a thief's
takedowns fall away when the artist recovers.

If the rule needs the endorsement list and the node does not have it, the
answer is **not yet known**. The node MUST then treat the message as not
counting (it neither plays nor serves on its account, and does not accept
it as new) but keeps what it already held until the list arrives.

### When the profile changes

On adopting a new chain, and on receiving the endorsement list it names, a
node goes through what it holds of the artist:

- a manifest that no longer counts is removed, with its local copies. Its
  audio and artwork are deleted unless something that still stands names
  them;
- a revocation that no longer counts is removed. The release is then not
  revoked; what the node deleted because of it is fetched again like
  anything else, when someone asks;
- nothing of a release is played or served while one of its manifests is
  "not yet known".

A manifest that was replaced by a forged higher version before the artist
recovered is not held any more (a node keeps only what can still be on
air). After recovery the forged version is removed and the node holds
nothing of the release until it fetches the genuine manifest again.

## 5. Endorsement list

What the artist stands by of everything signed by keys that are no longer
current. A content-addressed blob, named by hash and size in the profile:

- the BLAKE3 hashes (32 bytes each) of signed manifests and signed
  revocations, concatenated, in strictly ascending byte order;
- at most 16 384 entries (524 288 bytes). The empty list is valid and is
  zero bytes long.

A list that is not a whole number of hashes, is not strictly ascending
(which also excludes duplicates), is too long, or does not have the hash
and size the profile states is not that profile's list.

It is fetched like any blob, with its exact size as the limit, and checked
locally. The empty list is not fetched: its hash and size say all of it. Manifests carry no proofs and nothing is ever signed again.

## 6. How a node learns an artist

Nothing signed in an artist's name can be checked without the artist's
genesis document. A node that meets a manifest of an artist it does not
know asks the peer it got the manifest from.

**Artist query** (ALPN `supersonic/artist/0`, one request per stream). The
request is the 32-byte artist id. The answer is one byte:

| Byte | Meaning | Followed by |
|---|---|---|
| 0 | Unknown here. | nothing |
| 1 | Known. | a **chain message** |

A chain message is the canonical CBOR encoding of an array of byte
strings: the signed genesis document, then the signed profiles of the
chain the peer keeps, in order. It is at most 4 MiB + 32 KiB. The asker
MUST check all of it: that the genesis document hashes to the artist id it
asked about, and that the profiles are a valid chain (section 3). Then
fork choice decides. A peer that answers with anything else is not asked
again in that fetch.

A node asks:

- when it fetches a manifest, before weighing the manifest; and
- on the schedule of its revocation refresh
  ([`transfer.md`](transfer.md), "Revocation"), for every artist it holds a
  standing release of.

That is how a rotation or a recovery reaches the nodes that hold an
artist's releases until profiles are pushed (M4). A node serves the
endorsement list of an artist's current profile to anyone who asks for it
by hash; it is public.

A node that cannot learn the artist, or cannot get an endorsement list it
needs, refuses the manifest and keeps nothing of it.

### Withholding

A peer can answer with an old chain, in which a stolen key is still
current. Fork choice means an old answer never replaces a newer chain a
node already has, but a node that has only ever asked dishonest or stale
peers does not learn of the recovery from them. Freshness statements
(ADR 0014) and the index's checkpoints will commit to the rank and hash of
each artist's current profile; a node that learns of a higher rank than it
holds must fetch that chain before trusting what it has not already
accepted. That is not built yet (M4). Until then the artist's origin is
the place to ask, and the artist's own node always has the current chain.

## 7. Keys and what losing them means

| Key | Kept | If lost | If stolen |
|---|---|---|---|
| Signing key | On the artist's node. | Publish a recovery-signed profile with a new one. | The thief is the artist until the artist publishes a recovery-signed profile; then everything the thief signed stops counting. |
| Recovery key | Offline. Never on a node. | Nothing breaks until the signing key is lost or stolen too. Then the identity cannot be recovered. | The thief has the last word. The identity is lost. |

Two chains with the same number of recovery-signed profiles and the same
length cannot be told apart by any rule. That is the case in which the
recovery key itself is in two hands, and it is fatal for the identity
until recovery by a quorum of keys exists.

The form in which an artist writes the recovery key down is not part of
the protocol, which sees one Ed25519 key. It is specified all the same,
in section 8, because paper outlives programs.

## 8. The recovery key as twelve words

Built 2026-12-10 (`core::recovery_words`). BIP-39 was the architect's
choice (questions, 3a).

- A new identity's recovery key comes from **128 random bits**.
- **The words** are those bits in BIP-39's English encoding: the bits,
  then the first 4 bits of their SHA-256, cut into twelve groups of 11
  bits, each a word of the 2048-word list. Any BIP-39 tool checks
  them.
- **The key** is not BIP-39's: the Ed25519 seed is
  `BLAKE3.derive_key("supersonic.zone/recovery-key/v0", the 16 bytes)`.
  No PBKDF2, no passphrase. (A passphrase forgotten is an identity
  lost, and these words are not a wallet's.)
- Read back in any letter case and with any space between words.
  Refused, each with its own message: not twelve words; a word not on
  the list, with its place; twelve listed words whose checksum fails.
- 128 bits is the strength of Ed25519 itself; twelve words lose
  nothing.
- Wherever a client shows or prints the words it says that they are
  not crypto wallet words and are never to be entered anywhere but
  Supersonic: they look like a wallet's seed, and scammers know that
  format.
- **This does not change.** People keep it on paper. A later scheme
  takes another context string and another number of words, and
  readers keep reading this one.
- **Where the words are.** A client that makes an identity shows the
  words and asks some of them back before anything is published. The
  command line prints them once and keeps nothing. The desktop app
  keeps the 16 bytes in a file only its owner can read
  (`recovery-pending`) so that closing the window does not lose them,
  and **deletes it when three of the words have been given back**:
  from then on they are on paper and nowhere else, and the app cannot
  show them again. No client sends the words, or any key, to a server
  or to anybody: joining a server sends a signed statement and the
  identity's public chain.
- Identities made before this have a recovery key that is no words:
  64 hex characters, which `supersonic recover` still reads.

Vectors (`vectors-v0.txt`, `recovery_words.*`): the words are BIP-39's
own test vectors; the seeds are ours.
