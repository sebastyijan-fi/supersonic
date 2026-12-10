# Roadmap

What is planned beyond the milestone briefs, with the milestone it is aimed
at and whether it has been decided. "Accepted" means the architect has
decided it; "proposed" means it is intended and gets an ADR when its
milestone starts. This file is a list, not a design: the designs live in
[`decisions/`](decisions/) and [`spec/`](spec/).

## Product decisions (accepted, 2026-12-08)

These came from the architect in one message, because several had not
reached the builder when they were made.

| Decision | What it means here |
|---|---|
| Free launch | No subscription and no payments at launch. Settlement, payouts and payment-provider work stay as specs and are not built. Subscriptions and "every euro to the artist" are the model aimed at, not a claim made today. Open, and the architect's to decide when money arrives: whether plays, listening seconds or capped seconds are what is weighed. |
| No listening history on the server | Play events stay defined for later and are not collected: there is no payment reason to, and there is GDPR. Taste cohorts cannot come from plays the server sees; the default candidate is a cohort each client computes from the genre tags of what it holds. |
| Free accounts | Device tokens are tied to free accounts (email or phone, rate-limited). Identities are cheap; see `spec/threats.md`. |
| The service hosts no audio and no artwork, ever | It runs the index, relays and the official apps. The index lists and links releases, which is legally significant: the blocklist, the takedown flow and the fingerprint check stay. An ADR decides whether the index stores cover art (recommendation: no). No streaming from the service for share links: previews come from an artist's origin or play in the app. |
| The artist's own VPS origin is the primary path | `supersonic origin`: one-step install on Debian or Ubuntu (one command or cloud-init, a systemd service; a Docker image as the alternative). Pairing: the origin prints a one-time code, the artist enters it in the desktop app or CLI, which then pushes releases, also ahead of `release_at`. The root key never touches the server; at most a status delegate. Hands-off: automatic updates, automatic TLS for any HTTPS endpoint, few open ports, no relays when the VPS has a public address. Health shown in the app, with a warning when the origin is unreachable before a scheduled release. Stateless: everything can be rebuilt from the artist's machine. Third parties (labels, collectives) can be listed as origins. |
| Durability behind origins | Patron pinning by fans' desktop nodes. |
| The desktop app is a listener node | It serves its cache within the user's limits, pinned artists, and the user's own releases if published from it. It is not listed as an origin by default; an artist may add it as an extra mirror. |

### Product decisions of 2026-12-08, second batch

From the architect, after the external review, for the builder to have
in mind when making design choices. **None of it is scheduled work
unless it says so.**

| Decision | Status | What it means here |
|---|---|---|
| No gatekeeping, open curation | Decided | Supersonic never judges taste, genre or how music was made. Removals only for legal reasons. Curation (picks, compilations) is welcome from anyone and clearly labelled; later possibly a signed "picks" list. Nothing in the protocol ranks or filters by kind. |
| AI-made music is welcome | Decided | The protocol stays tool-neutral. Artists may label their own work (for example "AI-generated"); listeners filter on their own client. A voice clone of a real artist is impersonation and falls under takedowns. A self-label would be a manifest extension; not designed. |
| Accountability at the edges | Decided, not yet scheduled | Artists answer for their rights, hosts for whom they host. The compliance blocklist gets three levels: (1) a release, by hash, on a verified notice; (2) an artist identity after repeated valid takedowns (strikes); (3) an origin's key when the operator is the problem (ignores notices, re-uploads, an obvious piracy server). The operator is notified first; notices are verified (fake takedowns will happen); counter-notices are possible; every compliance block can be reversed. **Blocking a server does not block its artists:** they pair elsewhere without signing their releases again. |
| Mirrors are the artist's insurance | Decided, not yet scheduled | The publish flow should encourage a second, independent origin or mirror. (The shared-origin runs: one mirror removed 92% of failed plays.) |
| Launch stays free; never a "Donate" button | Decided | Finnish fundraising law (rahankeräyslaki). Monetisation may come later and is undecided: the architecture stays independent of pricing. |
| A licence field in the manifest | Decided, not yet scheduled; **before the freeze** | Signed by the artist, non-commercial, allowing caching and re-sharing among Supersonic listeners. Wording from a lawyer later. |
| Rights in the publish flow | Decided, not yet scheduled | A rights confirmation, and a note that members of a collecting society (Teosto and others) may need to notify their society, using their right to grant non-commercial licences. |
| Recovery words: BIP-39 | Decided, not yet scheduled | In place of SLIP-39, which ADR 0017 chose: the Rust SLIP-39 crates are unmaintained. |
| Takedowns reach every device | Decided | A device that learns of one stops serving and evicts. For an artist's own revocation this is the rule already (`spec/transfer.md`, "Revocation"). For compliance blocks it needs a channel that does not exist yet. |
| Central index | **Decided 2026-12-09: Supersonic runs one at launch** (see "Correction, 2026-12-09"). What follows in this cell is the earlier state. Under discussion, not decided | One option is to launch without one: each origin publishes a signed catalogue, and listeners subscribe to catalogues and picks lists, as with podcast feeds. **No central index is built for now, and designs that work without one are preferred.** This puts the index part of M5 on hold, and with it what the first batch says the service's index does. |
| Release pages on an origin | Idea, design only | An origin serves a small public web page per release that plays Ogg Opus with a plain `<audio>` element straight from the origin (current browsers, Safari from 18.4), as the artist's link to share. Related: ADR 0023. |

What these mean for what is built now (the builder's reading; correct
it if wrong):

- **Blocking an origin's key** fits what exists: an origin is named by
  its key in profiles and pairings, and a server has a role and a key
  that never rotates. Releases are signed by the artist and name no
  origin, so moving is a new pairing and a new profile that lists the
  new origin. Nothing is signed again but that profile.
- **A blocklist without a central index** has no place to live yet.
  Whatever carries it (a signed list that nodes fetch, as checkpoints
  are meant to be) should not assume an index.
- **A signed catalogue per origin** is close to what a paired origin
  already knows (the releases of the artists it serves). Not designed.
- The profile's `support_links` are links to places the artist chooses.
  Whether a client may show them at all is question 10 in
  `docs/questions.md`.

Answers given the same day: the address fields of Announce and Push are
dropped at the freeze, not before; on a shared origin, a storage quota
per artist set by the operator and fair-share serving, after the first
real deployment; a release night on a shared server is the next
simulation; limits per network address, the push cap per device, no bio
field and listing holders at the address seen are accepted.

### Decisions of 2026-12-08, third batch

One consolidated message from the architect, after two more rounds of
research. Where it differs from the batches above, **this one counts**;
the differences are listed at the end. "Scheduled" refers to the order
of work below.

**A. Architecture**

| # | Decision | Status | What it means here |
|---|---|---|---|
| A1 | **No central index at launch** | **Corrected 2026-12-09: there is one** (see "Correction, 2026-12-09"). The catalogues and picks lists described here stay. Was: decided; proposed ADR first, then built (step 4) | Each origin publishes a signed catalogue of its artists' releases, over HTTPS and over iroh. Anyone (Supersonic, collectives, artists, fans) can publish signed picks lists. The app subscribes to catalogues and picks lists (a few starter ones bundled) and searches them locally (for example SQLite FTS5). The catalogue format is specified so that third parties can run aggregators in the manner of the Podcast Index: they take on an index's duties, not Supersonic. |
| A2 | **Replace iroh-blobs with our own thin transfer layer** on iroh 1.x and bao-tree, before any public launch | Decided; proposed ADR, a migration plan and an honest estimate first (step 2) | Reasons: iroh-blobs is still marked non-production, has an open crash-recovery issue (#254: a hard kill during a fetch orphans files), and its store is opaque. Target: plain files on disk (`<hash>.opus` and an outboard), verified range requests over our own ALPN, partial copies tracked by a bitfield, atomic deletes (a takedown is a delete), the same files served by an origin's web pages. The `BlobTransport` boundary stays (ADR 0010, to be updated). |
| A3 | **Two self-hosted iroh relays** in the EU (for example Helsinki and Germany) | Decided; the architect provisions the servers (step 3 prepares) | n0's public relays are for development and rate-limited. To prepare: configuration, a runbook, and relay URLs passed explicitly (artist profiles, holder answers) so that dialling never depends on n0's DNS discovery. |
| A4 | **Limits per device are the primary control; per-address limits are a generous flood backstop** | Decided (step 3). **Changes what was accepted earlier the same day.** | Finnish mobile broadband puts many households behind one carrier address (CGNAT). Per device means per key or token. IPv6 is bucketed by /64. |
| A5 | **Fair sharing on shared origins** | Decided; proposed ADR (step 2), built in step 5, easiest after A2 | In-process and work-conserving: a per-artist scheduler (deficit round robin over quanta of 32 to 64 KiB), a global egress cap, a reserved lane for control traffic (lookups, revocations, catalogues), a hard ceiling on connections. An idle server gives one artist everything; under contention artists take turns. Next simulation: a release night on a shared server. |
| A6 | **Artist keys on the desktop** | Decided (step 5); ADR 0017 to be updated | The seed is in a file encrypted with a passphrase (Argon2id, XChaCha20-Poly1305), unlocked only to sign and zeroized after. Optional "remember on this computer" through the OS keychain (`keyring` crate). Keys are derived from the BIP-39 words with SLIP-0010 on a fixed, documented Supersonic path, with separate keys for the artist identity and for later uses. **Changed 2026-12-10 (architect): no SLIP-0010.** The words are standard BIP-39; the key is derived from their 128 bits with BLAKE3 under a context string of its own (`supersonic.zone/recovery-key/v0`), no passphrase, as built (`spec/identity.md`, 8). A later use gets its own context string, which keeps the keys separate. The encrypted seed file for the signing key is still to be built. |
| A7 | **The compliance blocklist is a signed, transparent feed** | Decided, not yet scheduled | As Bluesky's labelers: the official apps follow Supersonic's by default; the protocol stays neutral. Origins honour it for what they host. Its three levels are in the second batch. |

**B. Product and legal** (decided earlier; scheduled only where it says)

| # | Decision | Status |
|---|---|---|
| B8 | Licence field in the manifest before the freeze: signed by the artist, non-commercial, permitting caching and re-sharing among Supersonic listeners. Wording from a lawyer later; a DRAFT placeholder until then. | Step 5 |
| B9 | Takedowns reach every device: stop serving and evict **immediately**. | Step 5 |
| B10 | Publish flow: a rights confirmation; a note that members of collecting societies (Teosto, STIM, GEMA, PRS and others) may need to notify their society to use their right to grant non-commercial licences; encouragement to add a mirror. | Not yet scheduled |
| B11 | Reporting: a "Report" action in the app that opens the notice flow; block or mute an artist on the client; the default home can show curated picks. | Not yet scheduled |
| B12 | Takedown verification, to be written as `docs/operators/takedowns.md` for origin operators and Supersonic: check completeness (identifier, legal ground, notifier's name and email, good-faith statement); sanity-check the sender's identity; check that the content really matches; then act, log, and send a statement of reasons; allow counter-notices. Escalate to the artist only after repeated verified takedowns, to the server only after notifying the operator and confirming systemic refusal. Optionally a yearly count of notices. | Not yet scheduled |
| B13 | Origin operator's starter kit: `supersonic origin unpublish`; a generated page with an abuse contact, and templates for terms and privacy; holder tables in memory only, with short expiry; no IP addresses in logs. | Not yet scheduled; builds on A2 |

**C. Web, counting, distribution** (design and preparation)

| # | Decision | Status |
|---|---|---|
| C14 | Origin release pages: a small public page per release; Ogg Opus played by a plain `<audio>` element over HTTP range requests straight from the origin (all current browsers, Safari from 18.4). No MSE, no WebCodecs. Verification in the browser only for untrusted hosts, later. Respects `release_at`, revocations and the blocklist. | Design; builds on A2 |
| C15 | Counting without tracking: "supported by N fans" in thresholds (fewer than 5, then 5+, 10+ and so on), refreshed hourly; clicks on support links as daily aggregate counters; no IP addresses or user agents stored. | Design |
| C16 | Distribution: the Tauri updater key in CI secrets only, HTTPS only, no downgrades, the updater disabled for .deb and Flatpak; CI targets for macOS (signing ready but off until there is an Apple account), Windows (ready for SignPath Foundation), Linux .deb and Flatpak. Licensing stays OSI-only, with no commercial dual licensing. | Last |
| C17 | Mobile, later: standard uniffi Swift and Kotlin bindings wrapped in an Expo module; the native players (AVPlayer, ExoPlayer) play from a loopback HTTP server in the Rust core, which needs the protections of the desktop test bridge: a random port, a per-session token in the URL, a check of the Host header. | Later |

The proposed ADRs for step 2 are written: **0024** (A1, catalogues and
picks lists), **0025** (A2, the transfer layer, with a migration plan
and an estimate of 7 to 9 sessions), **0026** (A5, fair sharing). Each
ends with what the architect is asked.

Question 10 is answered (2026-12-08): support links are the artist's
own, shown in the official apps as plain outgoing links under the
artist's label ("Bandcamp ↗", "Merch ↗"). Supersonic never asks for
money for itself; what an artist links to is the artist's
responsibility. Clicks are counted in aggregate only (C15).

**D. Infrastructure.** The current VPS (512 MB) is enough for the
architect's own music; he may move to a larger one (for example 4 GB in
Helsinki) before inviting other artists. **Nothing may need more than
about 512 MB for a single-artist origin**, and real memory use under
load is to be measured and documented.

**Order of work** (the architect's):

1. The flaky test: find and fix the cause. *(Done: two causes, both
   real faults; worklog, fifth and eighth sessions.)*
2. Proposed ADRs for A1, A2 and A5 *(written: 0024, 0025, 0026; 0025
   accepted)*; then A2 (the transfer layer), since A5, B13 and C14
   build on it. **Reordered by the architect on 2026-12-08:**
   - **2a.** The transfer layer's step 1 (the store). *(Done, merged.)*
   - **2b. Now: the desktop app on the real node, for listening**
     (`SUPERSONIC_NODE=real`): library, release pages, playback,
     pinning, sharing settings and usage, origin status, with the
     trial albums on the server as the test case. Publishing stays on
     the command line until after the transfer layer.
     Playback while fetching: the builder's design, in an ADR, with
     one constraint: **no loopback TCP or HTTP server on the desktop**
     (web pages can reach those by DNS rebinding). Either the
     webview's `<audio>` fed by a Tauri custom URI scheme that serves
     byte ranges from the node, or native playback in Rust with the
     OS's media keys. To be chosen on gapless playback, seeking, media
     keys, and Ogg Opus in WebKitGTK on Linux.
     *Decided since:* playback is native (ADR 0027, accepted).
     Music is opened by links, ordinary `https` URLs on the origin
     (`docs/spec/links.md`): a field to paste a link, and "add this
     server" so that a server's catalogue appears in the library. The
     catalogue protocol of ADR 0024 is therefore the first thing this
     step builds, on the origin and in the node.
     *Built (2026-12-08):* the catalogue protocol, links and servers
     in the app, covers, playback through the native player. *Built
     (2026-12-09):* backing an artist up, storage used, the quality
     choice (64 or 128 kbit/s). *Built (2026-12-09):* the storage limit kept to
     by removing what went unplayed longest, and "Remove from this
     computer" for a release or an artist. Decided by the architect
     with it: stopping a backup deletes nothing; the artist's music
     becomes ordinary cache. *Left of 2b:* the limits on uploading and
     upload figures, origin status, media keys, a search of what
     servers list.
   - **Change of approach (architect, 2026-12-09):** flesh out the
     complete product now; detailed decisions come from using it. The
     desktop app becomes a complete product on the real node (Listen
     first, then Studio; the mock only for tests), in the zine look.
     UI and UX details are the builder's to choose, written down in
     `docs/ux-defaults.md` for review in use. Still asked first:
     protocol or signed-format changes, anything on a server, deleting
     user data, heavy dependencies. Order: (1) finish the listening
     slice; (2) the screens, Listen then Studio; (3) then the transfer
     layer (2c) with the app as acceptance test, then the index.
     The screen list is in the worklog entry of that date.
     *Built so far of (2):* Keep and the shelf, recently played,
     local search, following artists, the Front page.
   - **Order for the pilot (architect, 2026-12-10):** discovery
     (follows, Front page, first run, the index) → the transfer layer
     → packaging (macOS and Windows first; Linux exists) → safety
     (relay support, per-device and upload limits, the contact,
     unpublish, the minimum legal texts) → Studio in full. For the
     pilot the architect onboards the first artists himself with the
     command line, so Studio in the app does not block it. **One
     exception:** the BIP-39 twelve-word backup must exist (the
     command line is enough) before any real artist identity is made.
   - **State of that slice, 2026-12-10:** built and passing as one
     local test: server profile, operator pairing, invites, "Run a
     server", an artist made in the app, join by invite, publish from
     a folder, the installer's address-and-code ending. Not built:
     artist voice (question 16), machine hardening, signed releases
     (no key, no release yet). Not walked on a real server: the
     architect does that. Report at the top of `worklog.md`.
   - **The "walk the whole pipeline" slice (architect, 2026-12-10;
     before the index and the transfer layer).** The architect is
     blocked because adding a server, an artist or a release needs
     the command line. Goal: on a fresh cheap VPS he installs a server
     with one command, pairs his app as operator, invites a test
     artist, publishes an album from a folder as that artist, and sees
     it on the Front page, with no SSH after installation. Parts:
     (1) ADR 0029, the hosting model, design only *(written,
     accepted)*; (2) the twelve-word backup *(built 2026-12-10)*, and
     the app says it never sends words or keys; (3) the server: a
     one-line installer that verifies a release signed with an offline
     key, asks for name, contact and index listing, and hardens the
     machine (own user, systemd sandbox, firewall, SSH keys only,
     unattended security updates, swap, a free-disk floor), a signed
     server profile in the catalogue, a monthly traffic cap; (4)
     operator pairing with a one-time code and "Your server" in the
     app on the real node (profile, invites, artists and releases,
     storage, traffic, health), actions logged; (5) invites; (6) a
     minimal Studio on the real node: create an artist, join a server
     by invite, publish a release from a folder (tags and embedded
     cover read), your releases with status; (7) the artist's voice in
     Listen: photo, bio, links, gigs, a note per release. Then the
     next slice: the index, several operator devices, self-updates,
     then the transfer layer and packaging as planned. The whole loop
     is tested on a fresh VPS the architect provides when asked.
   - **2c.** Then the transfer layer from step 2, with the real app as
     the acceptance test.
3. A3 and A4 (relay support, the limits fix).
4. A1 (catalogues, picks lists, local search), and with it the
   central index (ADR 0028, proposed 2026-12-09), after the transfer
   layer.
5. A5, A6, B8, B9.
6. The rest as time allows; distribution preparation last.

**Publish flow, from the first trial** (architect, 2026-12-08; all of
it **before the real identity is made**):

- Track titles, track numbers, disc numbers and album metadata are
  read from the files' own tags (FLAC and Vorbis comments; ID3 where
  relevant). File-name order is only the fallback. Explicit reordering
  is possible.
- Artwork is optional; embedded cover art is used when a file has it.
- A command, and later a view in the app, that lists what an identity
  has published, with each release's status on each origin.
- A documented wipe of the server's trial data and pairing, done
  before the real identity is created.

**Real-network tests still to do, when possible:** a listener behind
carrier NAT (the architect can try through a phone's hotspot); two
listeners sharing with each other; a push from behind a home router,
once relays exist (A3).

### Correction, 2026-12-09: a central index at launch

The architect: he did not decide "no central index". (The builder's
record: the third batch as pasted on 2026-12-08 has A1 as "no central
index at launch", and ADR 0024 was written and accepted on it. This
correction replaces that.)

- **Supersonic runs a central index at launch**, so that listeners can
  find music across all listed servers.
- Per-origin signed catalogues stay the source of truth, as built. The
  index is an aggregator: it reads registered origins' catalogues and
  combines them. The protocol stays independent of it; the app
  supports several indexes, Supersonic's by default, and users add and
  remove others.
- Registration is opt-in per origin: the installer asks "List this
  server in the Supersonic index?" (default yes, asked plainly). The
  index reads again on a schedule and when an origin notifies it.
- Privacy: the app downloads a signed, compressed snapshot, with
  incremental updates, and searches on the device (SQLite FTS5). No
  query reaches the server. A live query service may come later for
  scale, with no query logging. No listening data, ever.
- Metadata only: the index stores no audio and no artwork; covers come
  from origins or the mesh. "Supersonic hosts no music" stays true.
- Compliance: the index honours the blocklist by delisting, and needs
  a notice form under the DSA, statements of reasons and an abuse
  contact, as in the operator kit. **The legal entity that operates
  it has to be decided** (question 15).
- Decided 2026-12-09 (question 15): the index is on by default and
  removable, starter picks are offered; any server that registers and
  passes automatic checks is listed (reachable, valid catalogue, an
  abuse contact), with no human review and removal only on verified
  notices; the architect operates it for now, the legal entity still
  open; the index's access logs are kept one day.
- **Contact for notices** (relayed 2026-12-09 as decided earlier, in
  a legal round that had not reached the builder; the record here had
  only B13's "generated page with an abuse contact"): an origin's
  configuration carries a required contact for notices, an email
  address or a URL; an artist's profile an optional one. It is
  published in the origin's catalogue and on its legal page, and the
  index's automatic checks require it. Specified in `spec/feeds.md`
  3a, `spec/origin.md` 6 and `spec/manifest.md` 5; not built.
- Scene bundles, picks and links remain, as curation and starter
  discovery.
- Order of work unchanged: the app's listening slice, then the
  transfer layer. The index's design is ADR 0028 (proposed); it is
  built after the transfer layer.

**Where the third batch changes what is written above or in an ADR:**

- The central index was "under discussion"; it is now decided: none at
  launch (A1). M5's index is replaced by catalogues and picks lists.
  The first batch's "the service runs the index" no longer describes
  the launch.
- Limits per network address were accepted as the main limit; they are
  now the backstop, and limits per device the main one (A4). The code
  on `main` does the earlier thing until step 3.
- ADR 0010 chose iroh-blobs; A2 replaces it behind the same boundary.
- ADR 0017: BIP-39 words (second batch), now with SLIP-0010 derivation
  and an encrypted seed file (A6). *(SLIP-0010 dropped 2026-12-10; see
  A6.)*
- B9 adds "immediately" to what the second batch said of takedowns.
- C15 counts clicks on support links, so the links are shown: the
  builder reads that as answering question 10 with (a), and asks the
  architect to confirm.

### Order of work after M3 (M3 approved 2026-12-08)

1. Done: M3 pushed; the desktop app's review changes made and the
   branch merged.
2. Done (2026-12-08): ADR 0017 and ADR 0018 implemented in core, the
   network crate, the node, ingest and the CLI, with spec
   (`docs/spec/identity.md`, `manifest.md`) and test vectors. Open from
   it: the questions in `docs/questions.md` (the artist's name as a real
   field; the recovery key as SLIP-39 words), rotation and recovery
   commands in the clients, and withholding protection, which is M4.
3. Done (2026-12-08), all on `main`: the decisions of ADR 0020 (lookup
   through the origin with checked announcers, hybrid start, mirrors,
   fetching as a track plays, incomplete copies), a device key rotated
   weekly (ADR 0021), `supersonic origin` with pairing (ADR 0022), key
   rotation and recovery commands, an installer and a runbook, and a
   first run on the architect's VPS with a test identity. Still to come
   of this item: the architect's own identity and music on that server;
   the desktop app on the real node; storage and upload caps; pinning.
   See the report at the top of `docs/worklog.md`.

   M4: the decisions of ADR 0020, then `supersonic origin` with pairing
   (requirements in the table above). The aim is one working path end to
   end: an artist publishes from the desktop app or CLI to a paired VPS
   origin; a listener finds the release by link or by artist and plays
   it; desktop nodes seed with storage and upload caps and pinning.
   First real deployment: the architect's own VPS origin with his own
   music.
4. Then the rest of M4 to M6.

### Decisions after the first autonomous session (accepted, 2026-12-08)

| Decision | What it means here |
|---|---|
| Device identifiers (ADR 0021) | One device key, rotated every 7 days by default (configurable); no per-artist endpoints for now. Remaining linkability stated in `spec/threats.md` and `privacy.md`. |
| Pairing and early audio (ADR 0022) | Accepted as proposed: the one-time code and the artist's signature. "No peer serves audio before `release_at`" is a rule about the network; the artist's own machine pushing to its paired origins over an authenticated channel is outside it. The same for paired mirrors. |
| 64 kbit/s | No extra measures. Both renditions are kept; revisit with real usage data. |
| Remaining questions | The engineer's recommendations stand unless they change a product decision. |

**Fix first (all done):** CI on every pull request and branch push; the
fuzz workflow run once, with targets for the two new codecs; an origin
lists no holder it has not checked.

**Next goal: Supersonic over a real network.** The architect's VPS runs
`supersonic origin`, paired with his desktop, serving his own music to a
second machine across the internet. Towards it: an installer for a
fresh Debian or Ubuntu VPS (system user, systemd unit, firewall rules,
updates of supersonic itself) and a Docker image; a public-address mode
for origins; a runbook for the first deployment; CLI commands to rotate
and recover an artist key; health output the desktop app can show.
**Status:** all built and run on the VPS with a test identity
(`docs/runbook-first-deployment.md` says what was and was not tried).
Open: no published release yet, so updates have nothing to fetch; the
artist's machine behind a home router is untried.

**Design only, low priority (written: ADR 0023, proposed):** a static web origin
(an HTTPS address in the profile; ranges fetched over HTTPS and verified
against the manifest's BLAKE3 roots).

### After the external review (architect, 2026-12-08)

**Shared origins are a first-class case.** The service hosts nothing, so
most artists will be on an origin that a label, a collective or a friend
runs for 20 to 50 of them. Isolation between artists, limits and
performance have to hold for that server, not only for an artist alone
on one. Rules: `docs/spec/origin.md`, "One origin, many artists";
ADR 0022, "Many artists on one origin".

The review's findings came before the deployment work. **Status: all
fixed and merged** (see the report at the top of `docs/worklog.md` for
each finding: confirmed, wrong, or already fixed). A simulator scenario
with 30 artists on one origin was added and run.

Open from it: a storage quota and a serving cap per artist on a shared
origin; more than one device per artist; unpairing; an operator's view
of who is paired; dropping the redundant address fields from Announce
and Push before the freeze (`docs/questions.md`).

### Follow-up simulation runs (accepted 2026-12-08; run beside the work above)

From a separate worktree and target directory, so that code changes do
not mix into results. **All five are done (2026-12-08):
[`results/m3/follow-ups.md`](results/m3/follow-ups.md).** Run (c) is the
architect's to decide.

| Run | Question |
|---|---|
| a | The supporter sweep, and LRU against rarity eviction, both with origin-as-tracker lookup and hybrid start on. |
| b | Lookup when the origin is down: profile mirrors as trackers plus remembered holders; failed plays against an origin-only tracker. |
| c | The 64 kbit/s problem, two options: (i) desktop supporters store both renditions for pinned artists; (ii) one mesh rendition, with 64k as a data saver from origins only. Peer share per bitrate, origin bytes, storage cost. The architect decides after. |
| d | An artist's own desktop holding the whole catalogue, as a listener node. |
| e | Genre-tag cohorts computed on the client, only if cheap; otherwise it stays on this roadmap. |

M5 becomes: accounts, the release index, artist verification, the
compliance blocklist and takedowns, and the acoustic fingerprint check at
publish.

### Desktop app (started 2026-12-08; ADR 0019 accepted with changes, merged)

The UI exists and runs against a mock node, on a contract that is not
protocol (ADR 0019, `spec/desktop-contract.md`): library, artists'
pages, release page, player bar, publish, your server, sharing limits,
and identity setup with the backup words that cannot be skipped.

Design direction (accepted): "zine", music culture and not tech. Paper
`#F1ECDF`, ink `#151515`, one riso red `#C22A16` (text on paper at
4.5:1 or better); Archivo Black, Space Mono, Work Sans; big covers, hard
shadows, halftone dots; no gradients, glows or network graphs. The mesh
shows only as small hints ("From a fan nearby"), with peers and hashes
behind "details". Plain words: "Back up this artist", "Your server",
"Backup words", "Out Friday", "You're sharing 1.2 of 5 GB". Two areas:
"Listen" for everyone, "Studio" for artists, never forced on listeners.
Artists' pages feel like the band's own site. The app already follows
this (ADR 0019); nothing new may fight it.

Still to do, in the order the end-to-end path needs them:

| What | Notes |
|---|---|
| The real node behind the contract | Implement `Node` for `supersonic-node`; `SUPERSONIC_NODE=real`. The trait's `tick` and `take_events` will probably give way to pushed events. |
| Audio output | The mock plays nothing. |
| Publishing for real | Ingest, sign, and push to a paired origin: needs `supersonic origin` and pairing. |
| Identity for real | Needs ADR 0017: genesis document, recovery key, the backup format (the mock's twelve words are a stand-in, not a design; SLIP-39 shares against BIP-39-style words is decided there). |
| Tray icon, start at login, packaging, updates | |
| Search | In the mockup; needs the index and the local search of ADR 0028. |
| A dark version of the look; translations | |

## M3: simulator scope (accepted)

| Item | Notes |
|---|---|
| Device mix | About 70% mobile (online only in sessions of 45 to 90 minutes a day; seeding only while playing, or on wifi and charging), 20% laptop (4 to 6 hours a day), 8% desktop supporter (20+ hours a day), 2% artist origins. Configurable. |
| Two overlays | Control and revocation gossip on a random graph. Content peer selection on a small-world taste overlay (about 80% taste-nearest, 20% random). Revocation spread time is measured separately. |
| Eviction | LRU, rarity by local count, and rarity by server hint, compared under storage and upload caps. |
| Playback start | Head-chunk hedging (the first 2 chunks from 2 peers) and prefetching the first chunks of the next 3 to 5 queued tracks. Time to first audio reported as a distribution (p50, p95, p99). |
| Discovery | Server-assigned taste cohorts compared with exchanging library sketches, on cache hit rate. Cohorts are the default candidate, for privacy. |
| Origin load | Origin and fallback-origin load reported for the bottom 10% and the top 10% of artists. |
| Fallback origin | Tried last; its load reported separately. |
| Supporter share | Swept at 2, 5, 8 and 15% of devices: how many supporters does the mesh need for small artists' origin load to stay low? |
| Revocation refresh | Every 6 hours, jittered, for held releases. |
| Workload | Zipf popularity with the exponent swept from 0.8 to 1.2; catalogue scale configurable, by default 5,000 artists and about 50,000 tracks; about 30% of plays skipped early. |
| Head caching | Keeping the first chunks of tracks longer than the rest, compared with whole-track caching. |
| Keep-score eviction | Recency decay times a rarity boost, track starts kept; integer arithmetic; half-life swept at 7, 14 and 30 days. |
| NAT | A share of peers behind symmetric or carrier NAT; preferring directly reachable peers as a switch; relayed share of traffic reported. |
| Origin offload by popularity | Peer-served share for each tenth of artists. |
| Warm-up and seeds | The first 30 days are not measured. Every run compared uses the same workload; the baseline is repeated with other seeds. |
| Availability | Measured by time of day with devices that sleep together, next to what independent uptimes would predict; share of the active catalogue that is 99% available. |
| Marginal-value eviction | Recency plus demand times the chance that no other holder is online, from local counts or server hints; compared with LRU and keep-score, and with square-root replication as the reference. |
| Hedging | The second request after a delay; slowness on the peer's side and on the listener's side modelled separately. |
| Noisy sketches | One-bit MinHash with randomized response at epsilon 1, 2 and 3, against cohorts; estimation error reported. |
| Skip-gated fetching | A 35-second window against whole-track bursts, with radio wake-ups on mobile data. |
| Supply and demand | Upload capacity against demand at the busiest hour; share of requests with no online holder, by popularity. |
| Hostile peers | Devices that send bad chunks, at 0.5%, 5% and 20%. |
| Release night | A separate coarse model of a crowd on one new track, with and without serving incomplete copies. |
| Holder lookup | Not proposed beforehand: added because the baseline showed most misses are tracks some online device holds. Four ways compared (one tracker, the artist's origin, a hash table, asking more of the cohort), with what each reveals, and each with the start of the track coming from the origin while the lookup runs. |
| Freshness | Grace period of 24 h, 72 h and 7 days against a refresh every 1, 6 and 24 hours: peer share against the longest a revoked release can still be served. |
| Spread | The baseline, two lookup variants and everything together with five seeds each; confidence intervals for the headline numbers. |
| Baseline | The default run is the protocol as built. Taste overlay, hedging, prefetch, cohorts, rarity eviction and the fallback origin are switches, each reported as a difference from it. |

The simulator models these. Building them into `net` and `node` is M4.

## Proposed

| Milestone | Item | Notes |
|---|---|---|
| M4, done | `BlobTransport::fetch_range` | Needed by the two items below. |
| Deferred | Hedged head fetch | The start of a track from two peers at once. Deferred by ADR 0020, with taste sketches and cohorts. |
| M4 (accepted, ADR 0020), done | Queue prefetch | The first chunks of the next queued track. |
| M4 | Revocation set reconciliation between peers | Range-based set reconciliation (as in Negentropy and Willow): sorted items, a fingerprint per range, recursion into ranges that differ. ADR before coding, on the fingerprint: XOR of hashes is broken by linear algebra; a sum mod 2^256 is open to generalised-birthday (Wagner) attacks when an attacker can add many elements, and here anyone can mint keys and revoke their own fake releases; an elliptic-curve multiset hash (Ristretto255) rests on discrete log but costs CPU. To evaluate as well: hashing elements with a nonce fresh to each session before summing, so that a collision cannot be prepared in advance. A collision hides a revocation between one pair of peers; gossip and checkpoints limit the damage. Read Meyer's RBSR paper and the Negentropy design notes first. |
| M4, done (ADR 0021, accepted) | Device key rotation | One device key, replaced weekly, instead of per-artist device identifiers. Per-artist endpoints and an all-relayed privacy mode stay as later options. |
| M4 (accepted, ADR 0020), done | Holder lookup | The artist's origin is the tracker for its artist's releases, with the start of the track from the origin while the lookup runs. Origin unreachable: the profile's other origins and mirrors, then holders remembered from recent lookups. No hash table for now. |
| M4 (accepted, ADR 0020), done | Serving incomplete copies | A device serves the verified part of a track it is still fetching. Core's rule already allows it (`may_serve_chunk`: the copy need not be complete); what is missing is a requester that finds and uses a source holding only part of a track. M3's release-night model says a crowd cannot feed itself without it. |
| M4 | Peer selection against free identities | Rejecting a peer after one bad chunk does not keep an attacker away: keys are free. Prefer established, long-lived, same-cohort peers; cap how many unknown peers one fetch uses; drop a peer whose throughput stays under twice the bitrate for 1 to 2 seconds. |
| M4 | Eclipse resistance of the gossip overlay | See `spec/threats.md`. |
| M4 (accepted, ADR 0020), done | Skip-gated fetching | A window ahead of the playhead until the listener passes 30 seconds, then the rest of the track in one burst. Needs `fetch_range`. |
| Dropped | Rarity-weighted eviction | M3: more origin bytes, not fewer. LRU, the 24-hour grace period and the 6-hour refresh stay (ADR 0020). Run (a) checked this again with lookup on: LRU stands. |
| M4 | Signed server revocation checkpoints | Commit to the whole revocation set. Supersedes the status statements of ADR 0014; the artist's status key becomes optional. One refresh then covers every release a node holds, instead of one question per release as today. |
| Withdrawn | Fallback origin | Was: run by Supersonic, blobs only, tried last. Withdrawn with the ADR 0017 review (2026-12-08): the service hosts no audio; origins are the artist's own. The M3 runs with a fallback origin are kept as a record of what it would have carried. |
| M4 / M6 | Patron pinning in the desktop node | A fan's node keeps an artist's catalogue. Needs the artist profile ADR. |
| Later (spec only) | Settlement spec | Payouts held past the chargeback window; trials funded separately from the paying pool; per-device signed plays, with tapering for extreme play counts. |
| Later (spec only) | Settlement: rounding without dust | Per listener, integer cents by the largest-remainder method: every artist gets the share rounded down, and the cents left over go one each to the largest fractional remainders, ties broken by BLAKE3(epoch, listener, artist). Each listener's allocations add up exactly to what that listener paid net. (The simulator's `split` already works this way, with a simpler tie-break.) |
| Later (spec only) | Settlement: monthly proof | A Merkle sum tree: u128 amounts, checked additions, leaf = BLAKE3("supersonic/sumleaf/v0", artist, salt, payout) with a salt per artist per month, node = BLAKE3("supersonic/sumtree/v0", left hash, left sum, right hash, right sum). It proves that a payout is included in the published total, not that the total is right: the service could add leaves paid to itself. So the service also publishes that the total equals the sum of all listeners' net payments, and every listener gets a receipt that the app checks against its own signed play log. Receipts are required, not optional. |
| Later | Archival layer for desktop supporters | For releases with few replicas. Assignment by weighted rendezvous hashing: score = weight / -ln(U) with U from BLAKE3(release, supporter); the highest score wins with probability weight / total, and when a supporter leaves only the releases it ranked for move. Weights from capacity; combining them with uptime is a heuristic to be justified. Holders are added in score order until their combined availability meets the target. Repair only when a node's long-run uptime estimate falls or it has been gone for days, never on a short absence: desktops are switched off at night. Needs `core::fixed`. Simulate the repair traffic. |
| Later | Rarest-first around a release | Fetch in order by default. Around a release, when most sources hold incomplete tracks, a share of requests for the rarest chunks within the lookahead may spread load; to be simulated at chunk level before it is built. |
| Later | ADR 0009 key-release modes | Artist-published by default; drand timelock and threshold escrow as options. |

## v0 freeze checklist (accepted)

These change what manifests refer to or carry, so they cannot be added
after the freeze. Decided in ADR 0017 (identity and profile) and ADR 0018
(the rest). Implemented together on 2026-12-08; what each ADR's "As
implemented" section lists as open is not.

| Item | Notes |
|---|---|
| Rotatable artist identity | ADR 0017. `ArtistId` from a genesis document; a versioned profile with signing, recovery and delegated keys, origins and support links; every earlier signature needs an entry in an endorsement list after a rotation; freshness statements and checkpoints commit to the latest profile version. **The most important item here: today a lost or stolen key ends an artist's presence.** |
| Extensions field | A signed map that readers ignore where they do not understand it (noted in ADR 0005). First users: optional `isrc`, `iswc`, `upc`. |
| Loudness | `Track` gets `true_peak_centi_db`. `Manifest` gets `album_gain_centi_db` and `album_true_peak_centi_db`, computed at publish. Player rule: album gain when playing in album order, track gain otherwise, and the gain reduced so that the peak stays at or below -1.0 dBTP. With track gain only, a quiet interlude is boosted above the climax. |
| Codec field on renditions | `ogg-opus` now, `flac` reserved. Unknown fields are rejected, so this cannot be added later without a version bump. A lossless tier then becomes an ingest feature. |
| Seek table | Optional per track: a byte offset every 10 seconds, about 100 bytes a track, so that a seek is one round trip. |
| Artist voice | Decided 2026-12-10 (question 16), in the formats the same day; vectors regenerated. All optional. Profile: `about` (4 KiB), `photo` (hash and size), `gigs` (24; day, venue, city, address), and `support_links` widened to `links` (16; each with a kind: support, social, other). Manifest: `note` (2 KiB). A signed profile may now be 48 KiB (was 16). **Open before the freeze:** how the photo travels (nothing serves it yet); whether a "made with" self-label belongs here (raised by the architect, not decided). |
| **Open: operator and invite messages** | Built 2026-12-10 (`spec/origin.md`, section 7): request tags 16 to 22 and answer tags 16 to 18 on the origin stream, and the invite link. Not signed, so not frozen by signatures, but a wire format between released apps and servers: settle before the freeze whether quotas and member removal change it. |
| **Open: a licence field in the manifest** | Decided 2026-12-08 (second batch), not built: signed by the artist, non-commercial, allowing caching and re-sharing among Supersonic listeners. Wording from a lawyer. A required field cannot be added after the freeze. |
| **Open: the `supersonic.zone` namespace** | Decided by the architect 2026-12-08: the project keeps the name Supersonic and owns the domain `supersonic.zone`. Domain-separation tags and other signed protocol names use the domain, as in `supersonic.zone/manifest/v0` (every tag, and any other signed namespace such as liner notes). App and package identifiers are reverse-domain, `zone.supersonic.*`, replacing `fi.supersonic.desktop` (a domain the project does not own). Display names may say "Supersonic"; "Supersonic Zone" where it must be told apart from the existing open-source player of that name, for example on Flathub. **Done with the freeze work, not now.** What it touches today: five signing tags (`supersonic/genesis/v0`, `/profile/v0`, `/manifest/v0`, `/revocation/v0`, `/pairing/v0`, and `supersonic/artist/v0`), four ALPNs (`supersonic/artist/0`, `/holders/0`, `/origin/0`, `/revocation-status/0`), the ones proposed in ADR 0024 and 0025 (`supersonic/feed/0`, `supersonic/blob/0`), and the desktop app's identifier (`fi.supersonic.desktop`). Names on the wire (ALPNs) take the same form: one rule (question 14, decided 2026-12-08). Changing a signing tag changes every signature and test vector, so it is done once, with the freeze. |
| **Open: drop the address fields of Announce and Push** | Decided 2026-12-08: at the freeze, not before. They are ignored since the review fixes. (Wire messages, not manifests; listed here so that it is done with the freeze.) |
| **Open: the contact for notices** | Decided by the architect (relayed 2026-12-09). **Built 2026-12-10** as a server profile (name, description, contact): a second element in the catalogue body, signed by the origin (`spec/feeds.md`, 3a). Still open for the freeze: test vectors, and whether the one-element form stays. The artist's optional one is a profile extension and changes no format. The one-element catalogue goes at the freeze. |
| Tool-neutral core | No mandatory field about how music was made. Optional self-labels by artists go through attestations; filtering on them is client policy. Self-labels cannot be enforced: a filter only catches artists who were honest. |

## M5 (proposed)

| Item | Notes |
|---|---|
| Two-tier takedowns | Artist revocation stays at protocol level, permanent, signed only by the artist. In addition a service-level `ComplianceBlocklist`, signed by the server, reversible on counter-notice, synced with the revocation checkpoints; official clients refuse and purge blocked hashes. The protocol stays neutral; the service can meet EU and US takedown rules. |
| Acoustic fingerprinting at ingest | Server only, Chromaprint-style. An upload matching existing audio under another `ArtistId` is held for review. Never part of the protocol; BLAKE3 stays the content identity. Complements the `DuplicateAudio` anomaly, which only catches byte-identical copies. |
| Collaborator splits | In the server, versioned. Never in manifests. |

Later, not M5: DDEX ERN ingest for distributors.

## Later (proposed)

| Item | Notes |
|---|---|
| Browser share links | HTTP range requests to the artist's origin or an edge, verified in the browser by `core` compiled to WASM. Costs the service bandwidth. Open product question: does a non-subscriber hear the whole track or a preview, and who pays the artist? |
| Self-hosted relays | Our own relay fleet instead of public ones (M4 for the first). |
| Lossless tier | FLAC, for desktop. About 30 MB a track changes the mesh numbers completely. |
| Higher default bitrate | An ingest setting, not a protocol matter. M3 reports what 160 kbit/s costs against 128. |

## Research

| Before | Item |
|---|---|
| M5 | Paying artists in the EU: identity checks (KYC), a marketplace setup with the payment provider, VAT and tax reporting. This may decide the company setup and fees more than any protocol choice. |

## Known and deferred

- Taste data is private. Whatever peers exchange to find each other
  reveals listening history, and the server does not collect plays. The
  spec must say plainly what the server holds.
- The simulator still forms cohorts from plays the server sees and still
  models subscriptions being split. Follow-up runs (d) and (e) above
  cover the artist's own desktop and client-computed cohorts.
- The "batch later" items from the M2 review (ingest cleanup, performance,
  CLI polish, artwork media type) are still open.
