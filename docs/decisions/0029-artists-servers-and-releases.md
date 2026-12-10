# 0029 — Artists, servers and releases: who lets what in

- **Status:** accepted (the architect's model, 2026-12-10; design
  only). What is built of it is listed under "Now"; the rest is
  "Later" and is not designed in detail here.
- **Date:** 2026-12-10
- **Builds on:** ADR 0017 (identity), 0022 (origins and pairing),
  0024 (catalogues), 0028 (the index)

## Context

The architect wants to add artists, and today a server, an artist and
a release each need the command line. Before building screens for it,
the relations are fixed here, so that nothing built now contradicts
what comes later.

## Decision

### Roles

One person can be any combination.

- **Listener.** A device key, made without asking. Listens, keeps,
  follows.
- **Artist.** An identity with twelve recovery words (ADR 0017).
  Publishes and manages releases. **An artist exists without any
  server.**
- **Operator.** Runs a server. Invites artists, sets its house rules,
  removes artists.

### The release finds a home, not the artist

Releases of one artist may live on different servers, as an album on
one label and an EP on another. The artist's page gathers them from
wherever they are. This is already how the formats work: a manifest
names its artist and no server, and a profile lists servers only as
places to look.

### No open servers

The server software has no mode that takes in anybody automatically.
Every artist and every release on a server was let in by a person: an
invite, an approval, or the operator being the artist.

### Operators manage their servers from the app; Supersonic has no way in

- An operator's app holds an **operator key**, which the server
  accepts for administration over the authenticated channel that
  pairing already uses. No web admin panel, no new ports.
- **Supersonic has no access to any server**: no remote administration,
  no master key, no telemetry. Its only influence is what an operator
  chooses to take: signed updates, the blocklist feed, a listing in
  the index.

### Now

- **Invites.** A 256-bit random token, single-use, expiring (14 days
  unless set otherwise), bound to the first artist key that redeems
  it, with an optional note and quota, and the server's key in it so
  that the app knows whom it is talking to. As a link the token is in
  the URL fragment, which is never sent to a web server, so a
  messenger's link preview cannot see or use it. Redeemed only by an
  explicit request from the app.
- **Trusted membership.** Redeeming an invite makes the artist a
  member who may publish without approval of each release. Underneath
  it is today's pairing: the same authenticated channel and the same
  pushes.
- **Operator pairing.** The installer prints a one-time operator code.
  The app makes the operator key; the code only authenticates handing
  it over. Five failed attempts, from anywhere, burn the code; a new
  one is printed over SSH. `supersonic operator reset` revokes every
  operator key and prints a fresh code.
- **A server profile**, signed by the server's key, in its catalogue:
  name, description, contact for notices (`spec/feeds.md`, 3a).
- **Administrative actions are logged on the server**: who, what,
  when.

### Later

- **Approval of each release**, for members who are not trusted. An
  approval is bound to the exact signed manifest by its hash; a new
  version needs a new approval. What the operator listens to is the
  real tracks, verified against the roots in that manifest.
- **Applications:** an artist asks a server to take a release, with
  metadata, a note and a short preview, all pushed with the request
  (the artist's device may be off later). Small, rate-limited per
  device key and per network, expiring; an operator can pause them.
  Personal data in them is deleted after the decision (30 days).
- **A directory** of servers that take applications, through the
  index.
- **Removal with notice.** An operator who removes an artist gives a
  grace period (30 days) to move. Legal removals are immediate.
  Removal by hash (the blocklist) applies everywhere; an operator's
  ordinary removal applies to that server only.
- **Mirrors:** a release may live on several servers that each let it
  in; one is its home.
- **Drafts** that play offline on the artist's device, signed at
  publish time and not before.
- Suspension, quotas enforced, a second operator device and revoking
  one from the app.

## Threats this model must answer

Written into `docs/spec/threats.md`. In short: an approved release
swapped for another (bound to the hash); application spam (small,
limited, expiring); stolen music (fingerprints at acceptance, when
they exist); impersonation (names are not unique: show the identity;
the index flags duplicates); evading a removal with a new key (the
blocklist should match audio too); leaks of unreleased music (the app
says where it sends what); phishing for the words (the app never
sends them and says so); a stolen invite (single use, bound, expiring);
a stolen trusted key (quotas, suspension, rotation); a guessed
operator code (five attempts in all).

## Consequences

- Pairing stops being something a person sees. It stays as the
  channel; people see invites, memberships and "Your server".
- New signed or wire formats, to be specified as each is built and
  flagged for the freeze: the server profile in the catalogue, the
  invite, the operator's requests.
- An operator who loses every operator device needs SSH to get back
  in. That is deliberate: there is nobody else to ask.
