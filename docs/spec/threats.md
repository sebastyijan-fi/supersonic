# Threat model

Status: M2. This section states what a Supersonic implementation may trust.
The other sections follow from it.

## The principle

**Anyone can generate an artist key.** A valid signature proves which key
made a statement. It proves nothing about the intent of whoever holds the
key. Therefore:

- Every manifest, revocation, blob and peer is **untrusted input**, signed
  or not.
- "Validly signed" means *authentic*, never *safe*. No size, count, length,
  offset, time or hash that comes out of a manifest may be used to allocate
  memory, reserve disk, request data or decide what to serve until it has
  been checked against a limit this specification states.

## What an attacker is assumed able to do

- Create any number of keys and artist identities and sign any manifests,
  revocations and profiles with them, including manifests that name
  another artist, or that refer to blobs the attacker does not have or
  that belong to someone else's release.
- Steal an artist's signing key (it lives on a machine that is online).
  The recovery key is assumed to be kept offline; what follows if it is
  not is stated below.
- Run any number of peers that speak the protocol correctly, incorrectly, or
  slowly, and that answer or stay silent as they choose.
- Read everything that is public: published and scheduled manifests, and so
  the hashes of audio that has not been released yet.
- Offer any bytes to a peer that asks for a blob.

The attacker cannot forge a signature for a key they do not hold, find a
second blob for a BLAKE3 hash, or make an honest peer's clock run correctly.

## Rules that follow

1. **Limits before use.** A manifest outside the limits in
   [`manifest.md`](manifest.md) is invalid. The limits are checked when a
   manifest is decoded, before its signature gives it any standing.
2. **Bounded decoding.** Decoding untrusted bytes MUST use memory in
   proportion to the bytes actually present, not to lengths they declare.
3. **Bounded transfers.** A peer knows how large a blob may be before it
   asks for it (the manifest states every size; a manifest itself is at most
   1 MiB) and MUST stop a transfer that would exceed it. A peer MUST bound
   how long it waits to connect and how long a transfer may stall.
4. **Content is verified, not believed.** See [`transfer.md`](transfer.md).
5. **Serving is decided per release.** That a blob is named by some validly
   signed manifest is not a reason to serve it. A peer serves a blob only in
   a role (manifest, artwork, audio) that a release it knows gives it, and
   only if that release allows it now. Audio of a release that is not yet
   out, or that is revoked, MUST NOT be served under any other role that
   another manifest assigns to the same hash.
6. **Silence is not evidence.** Not having heard of a revocation is not a
   revocation check. Only an exchange with another party counts, and a
   check whose age cannot be established is stale.
7. **A signature counts only by the artist's profile.** A message says
   who signed it; whether that key speaks for the artist is decided by the
   artist's current profile, verified link by link from the genesis
   document whose hash is the artist id ([`identity.md`](identity.md)).
   The verdict is never stored: when the profile changes, everything held
   of the artist is judged again. While a verdict needs an endorsement
   list that is not at hand, the answer is no.
8. **Arithmetic is checked.** Implementations run on 32-bit devices. Sizes
   and indexes are 64-bit on the wire and MUST NOT be truncated.

## Not yet addressed

- A peer cannot yet tell a revocation it has not received from one that does
  not exist; ADR 0014 proposes a signed status statement.
- Peers that waste resources within the limits (many small valid releases,
  many connections) are not yet rate-limited.
- A peer that misbehaves is rejected for one fetch only; reputation arrives
  with the mesh. Keys are free, so rejecting a key does not keep an
  attacker away; the defence has to be in which peers are chosen.
- **Eclipse of the gossip overlay.** Peer keys are free. An attacker can
  try to fill a victim's view of random neighbours with its own nodes and
  then withhold revocations from it. The freshness rule bounds the harm
  (a node that hears nothing from an authority stops serving after the
  grace period), but the victim would keep playing and holding what it
  should have dropped. To evaluate in M4: a limit on view slots per
  network prefix, a preference for long-lived neighbours, and the signed
  server checkpoints as a channel the overlay cannot block.
- **The central index** (ADR 0028, proposed; not built). What it can
  do: leave an origin, artist or release out, for everyone who relies
  on it, and show an old catalogue until an app has seen a newer one.
  What it cannot: add or change an entry, since every catalogue in a
  snapshot carries its origin's signature. What it learns: which
  addresses fetch snapshots and when; never a search, since search
  runs on the device. Open: spam origins that register in bulk; whoever
  takes the index's key or web server can delist at will until the key
  is replaced in the apps; removals must be published with reasons so
  that delisting is visible.
- **The hosting model** (ADR 0029; invites and operator pairing are
  being built, the rest is later). What each part must hold against:
  - *An operator code guessed:* five failed attempts in all, from any
    source, burn it; a new one needs SSH.
  - *An invite intercepted:* single use, expiring, bound to the first
    artist key that redeems it, and carried in a URL fragment so that
    link-preview crawlers never receive it. Whoever redeems first
    wins; the operator sees who did and can remove them.
  - *A trusted member's key stolen:* a quota bounds the damage, the
    operator can suspend, the artist rotates. Until then the thief
    publishes as the artist on that server.
  - *Bait and switch* (with approvals): an approval names the manifest
    by hash, and what was listened to is the audio under that hash.
  - *Application spam* (with applications): small, rate-limited per
    device key and per network, expiring, pausable.
  - *Stolen music:* nothing yet. Fingerprints at acceptance are
    planned; the same audio under another artist key would be flagged.
  - *Impersonation:* names are not unique. The identity must be shown
    wherever a name is; the index should flag duplicate names.
  - *Coming back after a removal with a new key:* nothing yet; the
    blocklist would have to match audio, not only keys.
  - *Unreleased music leaking from a server:* nothing but the artist's
    choice of server. The app must say plainly where it sends what.
  - *Phishing for the twelve words:* the app never sends words or keys
    anywhere and says so; no flow may ever ask for them except
    recovery, on the artist's own machine.
  - *The operator's app stolen:* whoever has it administers the
    server until `supersonic operator reset` is run over SSH.
- **A compromised origin.** An origin paired with an artist's device
  ([`origin.md`](origin.md)) holds unreleased audio and can withhold
  revocations from listeners who ask only it. It holds no key. Listing
  more than one origin, and the signed status statements of ADR 0014,
  are the answer to the second; nothing answers the first but the
  artist's choice of server.
- **Filling a tracker's list.** Announcements to an artist's origin
  ([`holders.md`](holders.md)) are free, and keys are free. The aim of
  the attack is to take the 64 places for a blob with keys that serve
  nothing, so that listeners fall back on the origin: nothing wrong is
  played, but the mesh is off for that blob.
  - *Defence:* a tracker lists nobody it has not checked. It asks the
    announcer for a chunk at a random place and verifies it against the
    blob's root; a holder a listener reports is checked again and
    dropped if it fails. Announcements and reports are limited per key,
    and the queue of checks is bounded.
  - *What is left.* (1) An attacker who really holds a little of each
    track (the last 16 KiB is enough to pass) and answers checks is
    listed. It has to run reachable nodes and fetch that much per track;
    each costs a listener one failed request before the next source.
    A tracker that preferred holders which passed at the random place
    would close most of this; not built. (2) Flooding the queue of
    checks with announcements from many keys delays or drops honest
    announcements. The list then stays short, which is the old fallback
    on the origin and no worse. Each fake key costs the tracker one
    connection attempt. (3) A report costs the tracker one check; 256 a
    period per source. (4) Closed 2026-12-08, was: a tracker checked,
    and handed to listeners, the address an announcer stated, so an
    announcer could aim an origin's checks and every listener's
    connection attempts at a third party. A tracker now uses only the
    address it saw the announcer at.
  - *Freezing a tracker.* Closed 2026-12-08, was: 64 keys listed for
    4096 blobs each filled the table, and a full table or a full budget
    refused everyone. Now a full table takes from the holder listed for
    the most; limits are counted per network address where one was
    seen, not per key; and one address has at most two checks running.
    What is left is an attacker with many addresses (a botnet, a large
    IPv6 allocation: one /64 counts as one). It can still crowd the
    64 places of a blob with nodes that pass the check, as in (1).
- **Artists sharing an origin.** Most artists will not run a server; a
  label, a collective or a friend runs one for many
  ([`origin.md`](origin.md), "One origin, many artists"). A device
  paired for one artist is a stranger to every other artist there: it
  cannot read or change their pushes, revoke or re-profile them, or
  crowd out their uploads. What they share is the operator, the disk
  and the uplink: the operator sees every artist's unreleased audio
  and can drop any of them; one artist's popular release takes
  bandwidth from the rest (no per-artist cap on serving yet); and the
  server's address ties its artists together for anyone who looks.
- **Whoever has a server's operator code runs the server** until
  somebody resets it there. The code is short (a day, five wrong tries
  in all), printed only on the server, and used once. An operator can
  set what the server says of itself and admit artists; it cannot sign
  as an artist, change a release, or read anything a listener could
  not. Somebody who can guess wrong five times can void the code, and
  so delay the first pairing: a nuisance, cured by a reset over SSH.
- **An invite token is a bearer secret** until used: whoever gets the
  link first joins. It is 256 bits, single use, expires, sits in the
  URL fragment, and the server keeps only its hash. What an invited
  artist can do is what a paired artist can: fill the disk up to the
  server's limits. Quotas are recorded and not yet enforced.
- **One key per device, replaced weekly** (ADR 0021). A device announces
  to every artist's origin under the same key. What remains linkable:
  - Origins that compare lists can tell that one device holds music by
    each of their artists, for as long as the key lasts (a week by
    default; longer if the node is not restarted, since the key is
    replaced at start).
  - Across a rotation, a device can still be followed by its **IP
    address**, which every tracker and every peer it connects to
    directly sees, and by *what it holds*: a device that announces the
    same unusual set of tracks under a new key is probably the same
    device.
  - An origin or a mirror (a node made one, by its role), and any node
    that holds an artist's key or a pairing, never rotates.
  Not linkable: a device's key in one week to its key in another, by the
  key alone. Hiding the address needs relayed connections; a mode that
  relays everything, and a key per artist, are later options.
- **Withholding an artist's newer profile.** A stolen signing key can
  publish and revoke until the artist publishes a recovery-signed profile;
  what the thief signed then stops counting on every node that has the new
  profile. A node gets it by asking, at each fetch and each refresh, the
  peers it fetches from. A node that only ever reaches peers that hold
  (or pretend to hold) the old profile keeps trusting the stolen key.
  Fork choice makes sure a newer chain is never replaced by an older one,
  but nothing yet tells a node that a newer one exists. Freshness
  statements and checkpoints that commit to the rank and hash of the
  current profile close this (ADR 0014, M4); until then the artist's
  origin is the party to ask.
- **A forged version replaces the genuine one until it is fetched
  again.** While a thief holds the signing key, a forged higher version of
  a release displaces the genuine manifest on nodes that take it (they
  keep only what can still be on air). After recovery those nodes drop the
  forgery and hold nothing of the release until they fetch the genuine
  manifest again. Nothing false is played after recovery, but the release
  is missing on those nodes in between.
- **The recovery key.** Whoever holds it has the last word on the
  identity. If it is stolen the identity is lost; if it is lost, the
  identity cannot survive the loss or theft of the signing key. Recovery
  by a quorum of keys is not specified yet. Two equally ranked chains are
  reported as an anomaly and the one held is kept; no rule can do better.
- **A long chain costs every new listener its download.** A chain is at
  most 4096 profiles and 4 MiB, and an artist's own key is what grows it.
  A thief with the signing key can pad the chain to its limit, after
  which the artist can still recover only if a recovery-signed profile
  fits: the limit counts profiles on the chain adopted, and the recovery
  profile sits on the artist's own last profile, not on the thief's, so
  it does. Checkpointing a chain so that it need not be fetched whole is
  left for later.
- **Accounts are free.** At launch a device's identity is tied to a free
  account (an email address or phone number, rate-limited), not to a
  paid one. Making many identities is therefore cheap, and every defence
  that counts identities (eclipse resistance, peer selection, any
  reputation) has to assume so.
