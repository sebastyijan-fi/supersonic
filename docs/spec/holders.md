# Finding holders

Protocol version 0. Implemented in `crates/core` (`holders`), `crates/net`
and `crates/node`; decided in ADR 0020. Encoding is the canonical CBOR of
[`manifest.md`](manifest.md), section 1.

Most of a track's bytes should come from other listeners, not from the
artist's server. A listener's neighbours rarely hold the track it wants;
somebody online usually does. The artist's origin keeps the list of who.

## 1. Who keeps a list

A node is a **tracker** for an artist if

- it holds the artist's current signing key (it is the artist's origin); or
- the artist's device has paired with it ([`origin.md`](origin.md)); or
- the artist's current profile lists it in `origins`
  ([`identity.md`](identity.md), section 2): an entry whose text is a peer
  address naming the node's own key.

A tracker keeps a list for each blob that is the audio of a release of
that artist, while other nodes may serve that audio: the release date has
passed, the release is not revoked, and every manifest the tracker holds
of it counts for the artist. For any other blob (artwork, manifests,
another artist's audio, audio before its release date) it keeps nothing
and answers nothing.

There is no tracker for everything. One party that knew every device's
holdings would hold every listener's history (ADR 0016).

## 2. Messages

ALPN `supersonic/holders/0`. One request per stream, answered on the same
stream. A request is at most 40 KiB (40 960 bytes); an answer at most
17 KiB (17 408 bytes). A request that is malformed, over a limit, or not
one the node answers gets an empty answer (zero bytes), which is not a
valid answer to anything: the asker treats the node as not answering and
tries the next tracker.

The transport authenticates each side's key. Everything a tracker records
is recorded under the key of the connection the request came on.

| Request | Encoding | Answer |
|---|---|---|
| Announce | `[0, address, [root, …]]` | uint: how many of the roots the tracker lists the announcer for or has taken to check |
| Withdraw | `[1, [root, …]]` | uint 0 |
| Lookup | `[2, root, max]` | `[address, …]` |
| Report | `[3, root, holder key]` | uint 0 |

- `root`: bytes(32), a blob's BLAKE3 root. A list of roots has 1 to 1024
  entries in strictly ascending byte order.
- `address`: text, 1 to 2048 bytes, no control characters: a peer address
  in the text form `<key in hex>[@<address>[,<address>]…]`.
- `max`: uint, 1 to 8. A lookup's answer has at most `max` addresses.

**Announce.** "I hold some or all of each of these blobs." The address
MUST name the key of the connection; if it does not, the request is not
answered and nothing is recorded. **Nothing else in the address counts.**
A tracker MUST NOT check, list or hand out a socket address or relay that
an announcer states: listeners would be sent there, and it could be
anyone's. What the tracker records is where the announcement came from,
as its transport saw it: the remote ends of the connection's validated
paths (socket addresses, and the relay if the connection runs through
one), with the announcer's key. Roots the tracker keeps no list for are
skipped without error; the count says how many were taken. A tracker
lists nobody on an announcement alone (section 3a). Announcing again
renews, and replaces the address with the one seen then.

(The address field is therefore redundant on the wire. It stays in
version 0 of the protocol; removing it is a candidate for the freeze.)

**Withdraw.** Removes the announcer from the lists of these blobs. A node
SHOULD withdraw when it deletes a blob it announced. (Not built yet; the
announcement runs out by itself.)

**Report.** "This holder, which a lookup named, gave me nothing of this
blob." `holder key` is bytes(32). The tracker does not take the
reporter's word: if it lists that holder for that blob it checks the
holder again (section 3a) and drops it only if the check fails. A node
SHOULD report a holder a tracker named that it tried and got no verified
byte from.

**Lookup.** The answer names holders whose announcements still count,
never the asker itself. An empty array means the tracker keeps a list for
the blob and nobody is on it. When there are more holders than asked for,
which ones are named rotates from one lookup to the next, so that load
spreads.

## 3. What a tracker keeps, and for how long

- An announcement counts for **24 hours** from when the tracker last
  checked the announcer for that blob, by the tracker's clock. That is the revocation grace period
  ([`transfer.md`](transfer.md)): a holder that has been out of touch for
  longer has stopped serving anyway. A holder SHOULD renew on its
  revocation refresh schedule (every 6 hours).
- Per blob: the 64 most recently announced holders.
- Per holder: at most 4096 blobs.
- In all: a limit the tracker sets (default 262 144 entries). A full
  tracker drops what has run out. If it is still full it makes room by
  dropping one entry of the holder that is listed for the most blobs;
  only a newcomer that would then be listed for as many as that holder
  is refused. A few keys can therefore not fill a tracker and shut
  everyone else out: they lose places as others arrive.
- The list is kept in memory. After a restart it is empty and fills as
  holders renew.

## 3a. Nobody is listed unchecked

A tracker MUST NOT name a holder for a blob that it has not itself seen
serve a verified piece of that blob.

**The check.** The tracker connects to where it saw the announcer (section 2) and asks
for one 1 KiB chunk of the blob, at an offset it picks uniformly at
random and does not reveal beforehand, and verifies the chunk against the
blob's BLAKE3 root as in [`transfer.md`](transfer.md). The music proves
itself, so the check costs about a chunk and its proof. If the holder
does not have that place (it holds a part; section 4, "After fetching"),
the tracker asks for the blob's last chunk instead, which every holder
of any part has. The holder passes if either chunk arrives and verifies. A tracker
SHOULD try a second time before it fails a holder that did not answer;
a holder that sent a chunk which does not verify gets no second try.

- A tracker can check only blobs it holds some of itself, since it needs
  the blob's size. It lists nobody for a blob it has none of.
- A holder that passed is listed for that blob for 24 hours. Within 12
  hours of a check, an announcement is taken without another; after
  that, an announcement leads to a new check. A holder renewing every 6
  hours is checked on every second renewal.
- A holder that fails is removed from that blob's list, and the tracker
  takes no announcement from that key for 10 minutes.
- Checks are made after the announcement is answered, several at a time
  (the reference node: 8), and at most 2 at a time for one source, so
  that a source which answers slowly, under however many keys, keeps
  only that many busy.
- The reference node keeps at most 8192 checks waiting, at most 1024
  for one source. When the queue is full, a check of the source with
  the most waiting gives way to one of a source with fewer.

**Limits per source.** Keys cost nothing, so a limit per key bounds an
honest device and nobody else. A tracker counts against the network
address it saw: a whole IPv4 address, or the /64 of an IPv6 address. A
peer seen only through a relay is counted by its key. In any period of
6 hours a tracker takes at most 8192 announced roots and 256 reports
from one source; what is over is skipped without error. A tracker
counts at most 65 536 sources at once and forgets the oldest count when
there are more; it never refuses a source because of how many others
there are. (The pause after a failed check is per key, not per source:
people behind one address do not answer for each other.)

What the check does not show: that the holder has more than the two
places asked, or that it will serve a listener. A node that keeps the
last 16 KiB of every track and answers checks is listed, gives listeners
nothing else, and passes again when reported. It costs each listener one
failed request per such holder; see [`threats.md`](threats.md).

## 4. What an asker does with an answer

An answer is a list of claims by strangers, passed on by the tracker.

- Each address is parsed; one that does not parse, names the asker, or
  repeats another is dropped.
- Each holder is a source like any other: the blob's size is proven and
  every chunk verified as in [`transfer.md`](transfer.md). A holder that
  lacks the range, is away, or lies costs time and nothing else.
- Holders are tried first, in the order given; the trackers after them.

A node asks the trackers (the addresses it was given, then the
profile's `origins` in the profile's order) until one answers. It
prefers them in that order but does not wait for any: the next is asked
300 ms after the one before it, or as soon as that one fails, and the
first answer counts. A tracker that is away costs a lookup a fraction
of a second.

### Hybrid start

A lookup takes a round trip, and a holder may turn out to be gone. So
when a node needs a range it does not hold, it asks a tracker for the
first 32 KiB of the range **and** for holders at the same time, and
fetches the rest from the holders. Playback starts on the tracker's
bytes.

### When no tracker answers

The node tries the holders it remembers from earlier lookups for that
blob (up to 4 per blob, newest first, in memory). It cannot know whether
they are online or still hold the blob. If it remembers none, it has only
the trackers themselves as sources.

### After fetching

The node announces, to every tracker, the blobs of the copy it holds any
verified chunk of. Announcing and reporting MUST NOT delay playback: a
player does both beside it, and a tracker that is away is then nothing
a listener notices (the reference node: `Node::tell_trackers`). A node that fetched the first window of a track is a
holder of that track: it can serve what it has
([`transfer.md`](transfer.md), "Fetching a track as it plays"). A lookup
does not say which ranges a holder has.

## 5. What this exposes

- A tracker learns which keys hold which of its artist's tracks, and which
  key asked for which track when. It is the artist's server; it already
  sees every request it serves.
- An asker learns the keys and addresses of up to 8 holders per lookup.
- The key is the node's one network key. Two artists' trackers that
  compare lists can therefore tell that the same device holds music by
  both. A device that is not an origin SHOULD replace its key at least
  every 7 days (ADR 0021), so that no tracker follows it for longer by
  the key; its address and what it holds can still give it away
  ([`threats.md`](threats.md)).
- A tracker lists a holder at the address it saw the holder at. For a
  device behind a home router that is the router's address and the port
  it gave the connection, which other listeners may or may not get
  through to; they report it if not, and it passes the tracker's next
  check all the same. Relayed connections are what will make such
  holders useful; until then they cost a listener a short wait.
- A tracker connects to every device that announces to it, to check it
  (section 3a). A device that announces is one that serves, so this
  shows the tracker nothing an asker could not find out.
