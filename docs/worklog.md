# Worklog

Short entries, newest last, written while working. The report for the
architect goes at the top when a session ends.

## Report: 2026-12-10, the "walk the whole pipeline" slice

Everything below is on `main` (PRs #35 to #40). The trail is at the
end of this file.

**Where it stands.** On one machine, in one automated test, the whole
loop runs: an operator's server, an invite, an artist made in the app,
an album published from a folder, and a listener who has only the
server's link, sees the release on the Front page and gets the audio
from the server (`apps/desktop/backend/tests/real.rs`,
`an_album_is_published_from_a_folder_…`). **It has not been walked on
a real server, and I have not seen any of it in a window.** The
architect walks it himself; the steps are in
`docs/runbook-first-deployment.md`, "The short way".

### Built

| Part of the slice | State |
|---|---|
| 1. Hosting model (ADR 0029) | Written, accepted. |
| 2. Twelve-word backup; the app sends no words or keys and says so | Built. In the app the words are kept owner-readable until three are given back, then deleted. |
| 3. Server: profile in the catalogue | Built (name, description, contact; signed). |
| 3. Server: installer | **Partly.** One line down a pipe, asks name and contact, ends with the address and code for the app, verifies a signed release *if a key is set*. The unit was already sandboxed and under its own user. |
| 4. Operator pairing and "Run a server" | Built: one-time code (a day, one app, five wrong tries in all), reset on the server, profile, invites, hosted artists, version and uptime; admin log on the server. |
| 5. Invites | Built: 256-bit, single use, 14 days by default, server keeps the hash only, token in the link's fragment, redeemed only when the person says so. |
| 6. Minimal Studio | Built: create an artist, join by invite, publish from a folder, the artist's releases in the library. |
| 7. Artist voice | **Not built.** Waiting for a decision (below). |
| 9. Walked on a fresh VPS | **Not done.** The architect's to do. |

### Not built, of what the slice listed

- Hardening beyond what the unit does: default-deny firewall, SSH
  keys only, unattended upgrades with a night reboot, swap, a
  free-disk floor, a monthly traffic cap. Deferred as not serving the
  goal; the first two can lock a person out and should be walked with
  the architect watching.
- "Index listing" in the installer: there is no index to list on.
- In the operator's area: storage, traffic and health figures; removing
  an artist; quotas (recorded on an invite, not enforced); the admin
  log in the app.
- In Studio: profile bio, photo, links, gigs; a release note; status
  per server beyond "your server holds N releases"; leaving a server;
  cancelling a publish.
- A signed release: there is no release at all yet, and no key.

### Decisions I made that touch formats or security (flagged)

Not signed formats unless said. All in the specs.

1. **Signed:** the catalogue body's optional second element, the
   server profile (`feeds.md` 3a). A server without one still serves.
2. Wire: operator and invite messages, tags 16 to 22 on the origin
   stream; the answer limit there raised from 1 KiB to 64 KiB
   (`origin.md` 7).
3. Wire: the invite link, `<server link>#invite=<64 hex>`
   (`links.md` 4a).
4. Security: an operator is a bare network key, proved once by the
   code. An operator's app stops replacing its network key weekly.
5. Security: the operator code is in the server's journal for whoever
   can read it (root, and the `adm` and `systemd-journal` groups).
6. Security: in the app the recovery words are on disk, owner-readable,
   until confirmed (`identity.md` 8).
7. Contract: 51 commands (was 43); errors `notOperator`, `badInvite`.
8. The installer's name and contact count only at first start.
9. The app needs `ffmpeg` with libopus on the artist's computer to
   publish. Packaging will have to carry it or say so.
10. CI: the desktop job installs ffmpeg.

### Found on the way

- A publish screen test raced its own clock (failed once in CI);
  fixed, cause found by reading and not reproduced.
- A release published "now" is dated by the artist's clock. A server
  whose clock is behind does not serve it until its own clock gets
  there. Seconds, with synchronised clocks; noted in the contract.
- The pairing-code form on "Your server" does nothing on the real node
  (a code names no server). It says so; it should go or grow an
  address field.

### What I need from the architect

1. **The fresh VPS walk** is yours. To do it without a published
   release you need a binary built for the server (runbook, section 1)
   and the desktop app built from `main`.
2. **Artist voice (part 7):** new optional signed fields. Proposed, as
   extensions (`manifest.md` 5), which readers ignore if unknown:
   on a profile `about` (already specified), `photo` (hash and size of
   an image blob), `gigs` (text); on a manifest `note` (text). Say yes,
   or say what instead. Links are the existing support links.
3. **The release key.** When you want signed releases: make a minisign
   key pair offline, keep the secret off every machine that builds or
   serves, and give me the public key (one line). I put it in
   `install.sh`; signing `SHA256SUMS` is then a step you do by hand per
   release, or a secret in CI, which is your call and weaker.
4. **The first release tag** (`v0.1.0`?) is a publication: say when.

## Report: third session of 2026-12-08, the external review

Everything below is on `main` (PRs #14 and #15). The trail is under
"2026-12-08, third session" further down.

The review was of `64a06ac..08ebdd5`. `main` had moved on since, so
each finding was checked against the code as it was when the review
arrived, and fixed test-first where it stood.

### The findings

| # | Finding | Verdict | What was done |
|---|---|---|---|
| 1a | Push and Status check only that the device is paired with the origin, not for that artist | **Confirmed, in part.** Another artist's device could read the status of a push and overwrite the record of it. It could not get audio onto the origin or replace any: the fetch already checked the manifest's artist. | Pushes are recorded per device. Status says nothing of what another device pushed. |
| 1b | The push table fills at 1024 and then refuses everything | **Confirmed.** | Outcomes are forgotten by age; a push under way never; a push is never refused for what is remembered. 16 under way per device. |
| 1c | Pair answers before the pairing is on disk | **Confirmed.** | Stored first; if it cannot be stored, the answer is *busy* and the pairing is undone. |
| 2a | Once the holder table is full nothing is evicted: a few keys freeze the tracker | **Confirmed**, for the table (64 keys), the per-key budget (65,536 keys) and the queue of checks (8 keys). | Each makes room at the cost of the heaviest instead of refusing. Limits are counted per network address. |
| 2b | A tracker hands listeners the address an announcer claims | **Confirmed.** It also dialled that address for its own check, and a push was fetched from a claimed address. | Only the address the transport saw is checked, listed or fetched from. |
| 2c | Check a holder before listing it | **Already fixed** (PR #11, before the review arrived). | |
| 3a | `play` waits for the announcement to every tracker | **Confirmed**, and for reports of failed holders too. | Both moved to `Node::tell_trackers`, which a player runs beside playback. |
| 3b | An unreachable origin costs 10 s before a mirror is tried | **Confirmed, and worse than reported:** 10 s for each thing asked (manifest, profile, revocation, lookup, audio). | Connections are raced 300 ms apart; a source found unreachable is not tried again in that fetch. A test with the real 10 s timeout asserts that a first play with the origin away takes under 4 s. I did not time the old code. |
| - | The port changes at every restart | **Already fixed** (`--port`, PR #12). | |
| 4 | `Node::open` waits for a relay without limit | **Confirmed.** | 3 s, then it starts. Tested against a relay address nothing listens on. |
| 5 | An unpaired mirror would rotate its key after 7 days | **Confirmed**; so would an origin waiting for its first pairing, which is what your VPS is. | A node has a role, kept in its data directory; only listeners rotate. |
| 6 | The artist's name as a profile field | **Already fixed** (PR #13). A bio stays the `about` extension: it is not needed to show or find an artist, and extensions are signed too. | |
| 7 | Serve and lookup checks rebuild a set of all roots under the lock | **Confirmed.** | An index from blob to the releases naming it; `may_serve`, tracking and early delivery use it. Checked against a rebuild in every debug build. |
| 8 | A push with no bitrate common to all tracks reports Held; `begin()` runs once per bitrate | **Confirmed**, both. | It fails and says why; manifest, artist and revocation are settled once. |
| 9 | Desktop durations are u32 | **Confirmed** (and harmless, as you say). | u64. The TypeScript is unchanged. |

No finding was wrong.

### Decisions I made that you should check

1. **Limits per network address** (an IPv4 address, an IPv6 /64), where
   the review said per device. Keys are free; an address is less so.
   People behind one address share a budget of 8,192 announced tracks
   per 6 hours. The pause after a failed check stayed per key.
2. **16 pushes under way per device**, not per artist as you wrote: the
   origin does not know a push's artist until it has the manifest.
3. **A public API between crates changed**: service handlers get the
   peer as seen, `BlobTransport::reach` is new, `PlayReport.announced`
   is gone.
4. **The `address` fields of Announce and Push are now ignored** but
   still sent (question 7).
5. **A holder behind a home router is now listed**, at the address the
   origin saw. Before, the origin could not check it at all. Other
   listeners often cannot reach that address; it then costs them 0.3 s.
   Relays are what make such holders useful.
6. A source that was overtaken by a faster one is recorded as "did not
   answer" and reported to the origin, which checks it again before
   dropping it.
7. A file `role` in the data directory; a `role` file that names no role
   stops the node (starting as a listener would replace a server's key).
8. `supersonic seed --mirror` makes a mirror.

### Simulation: 30 artists on one origin

`docs/results/m4/shared-origin.md`. One seed per run; small differences
mean nothing.

| Run (1,000 listeners, 60 days measured) | Failed plays of 1.93 M | Origin GB | Busiest hour |
|---|---|---|---|
| 30 artists, a server each | 845 | 11.8 | 0.1 Mbit/s |
| 30 artists on one server | 570 | 12.1 | 0.2 Mbit/s |
| the same, 4 outages a month | 1,613 | 11.8 | 0.2 Mbit/s |
| the same (1 outage), one mirror | 43 | 12.1 | 0.2 Mbit/s |

- One server carries 30 artists with room to spare in this model: its
  busiest hour is 0.2% of a 100 Mbit/s uplink.
- Sharing costs no availability in total. An outage hits all 30 artists
  at once instead of one.
- One mirror that answers lookups removes 92% of the failed plays.
- **Not run:** a release night on a shared server, where one artist
  would take the uplink from the rest. That is the run to do next.

### Not verified, and what is left

- **Your VPS still runs the build from before the review.** It is
  unpaired and holds nothing. I did not update it (question 9).
- The fixes ran between real processes on this machine and in tests
  with real nodes on loopback. Nothing ran across the internet this
  session. `push` from behind a home router is still untried; it now
  fetches over the address the desk connected from, which should help.
- Limits per address are tested with made-up addresses in unit tests;
  no test has nodes on different real addresses.
- An attacker with many addresses can still crowd a blob's 64 places
  with nodes that pass the check (`threats.md`).
- On a shared origin: no storage quota or serving cap per artist, one
  device per artist, no unpairing, no operator's view of who is paired.
- `Health` shows a device the server's total of holders and waiting
  checks, not its artist's.
- The flaky test noted last session did not fail again; still not
  explained.

### Open for you

`docs/questions.md`: 7 (drop the address fields at the freeze), 8 (what
one artist may take of a shared origin), 9 (update the VPS). ADR 0023's
two questions are still open.

### What I would do next

1. Update the VPS, then pair your desktop with it and push a release.
2. The release-night run on a shared origin; then decide question 8.
3. A `play` command, and listeners across the internet with relays.
4. The desktop app on the real node (it now calls `tell_trackers`
   beside `play`).

### Roadmap excerpt

**Product decisions** (accepted 2026-12-08; unchanged):

| Decision | Status in the code |
|---|---|
| Free launch; settlement stays a spec | Nothing built, as decided. |
| No listening history on the server | Nothing collects plays. |
| Free accounts | Not started (M5). |
| The service hosts no audio and no artwork | Holds. |
| The artist's own VPS origin is the primary path | Built; installed on a VPS (older build). **Shared origins are now a first-class case**: isolation between artists built and tested. |
| Durability behind origins: patron pinning | Not started. Paired mirrors and unpaired mirrors (role) exist. |
| The desktop app is a listener node | UI on a mock; not yet on the real node. |

**Milestones:**

| Milestone | Status |
|---|---|
| M1: formats, signing, state machines | Done. |
| M2: two nodes, verified transfer | Done. "Batch later" review items still open. |
| M3: simulator | Done; shared-origin runs added (`docs/results/m4/`). |
| M4: protocol | **Mostly done.** Added this session: isolation on shared origins, trackers that cannot be frozen or aimed, raced sources, background announcing, node roles, the blob index. Open: revocation set reconciliation, signed checkpoints, peer selection, eclipse resistance, withholding protection, patron pinning, relayed listener-to-listener transfer, quotas on shared origins. |
| M5: accounts, index, verification, blocklist, fingerprint check | Not started. |
| M6 and later | Not started. |

## Report: second session of 2026-12-08

Everything below is on `main` unless it says otherwise. The entries
under "2026-12-08, second session" further down are the trail.

### What was decided, and what I did with it

| Decision | Done |
|---|---|
| ADR 0021: one device key, rotated weekly | Built, merged (PR #9). The key is replaced when a node **starts** and finds it a week old; a node that never restarts never rotates. Origins, paired nodes and nodes holding an artist's key keep theirs. `docs/privacy.md` says what stays linkable. |
| ADR 0022: pairing and early delivery, also to mirrors | Accepted, spec reworded (`origin.md` section 4), mirrors tested, merged (PR #10). |
| 64 kbit/s: no measures | Recorded in ADR 0020. |
| Remaining questions: my recommendations | 1: `name` is a required profile field (**PR #13, see below**). 2: as implemented. 3: SLIP-39 confirmed, not built. 4: `rotate` and `recover` built. |

### Fix first

- **CI** runs on every push and every pull request (PR #8).
- **Fuzzing** ran for the first time: seven targets, five minutes each,
  no finding. Two new targets (holders and pairing codecs).
- **Announcers are checked** (PR #11): an origin asks each announcer for
  a chunk at a random place and verifies it before listing it; a
  listener reports a holder that gave nothing and the origin checks it
  again; limits per key. *What it does not stop* is in `threats.md`: a
  node that keeps the last 16 KiB of each track passes, and costs each
  listener one failed request.

### Over a real network (PR #12)

Built: `--port` and `--public-address`; `supersonic rotate`, `recover`,
`rename`, `server` (`--json` for the app); `deploy/install.sh` (system
user, hardened systemd unit, ufw rule, daily updater, `--rollback`,
`--uninstall`); a Dockerfile; a release workflow; the runbook.

**Run on your VPS**, which you allowed: installed, paired with a
throwaway identity from this machine, two test releases pushed (one
dated tomorrow), a listener served by the VPS with the artist's node
off, the future release withheld, restart, revocation, re-install,
rollback. Then I deleted the test data. **The server is running,
unpaired, waiting for your identity**: `supersonic-pairing-code` on it
gives the command to run on your machine. The runbook
(`docs/runbook-first-deployment.md`) is written for you and ends with
the exact list of what was and was not tried.

Running it found a bug that the tests had not: after a key rotation the
server did not get the endorsement list and stopped serving everything
the old key had signed. Fixed, with a regression test.

### Decisions I made that you should check

1. **Three additions to wire formats**: `Report` on the holders
   protocol; `Health` and `Endorsements` on the origin protocol.
2. **The profile's encoding changed** (PR #13): `name` is key 12 and the
   later keys moved up. Done now because a profile signed before the
   change would not decode after it, and no real profile exists yet.
3. **`pair` adds the server to the profile's `origins`** by itself.
4. **The installer does not turn a firewall on** that was off (yours is
   off). It adds the rule; `--enable-firewall` turns ufw on, allowing
   SSH first.
5. **Updates trust GitHub**: the daily updater takes the latest release
   and checks it against a checksum from the same release. Nothing is
   signed. There is no release yet, so today it does nothing. **Pushing
   a `v*` tag publishes binaries; I have not pushed one.**
6. **A check that fails once is tried again** before a holder is
   dropped, and a failed holder is left alone for ten minutes.
7. **Rotation at start only** (ADR 0021, "As implemented").
8. Default port: UDP 47800.

### Not verified, and known gaps

- **`push` needs the server to reach the artist's machine.** Both test
  machines had public addresses. Behind a home router it should work
  over the connection the machine has just opened, and has not been
  tried. This is the first thing to try from your desktop.
- **Listeners behind a router are not listed as holders**: the server
  cannot reach them to check them. Across the internet, listener to
  listener, nothing has run; it needs relays.
- No `supersonic` command plays a track the way the app will
  (`Node::play`), so lookup, announcing and checking have run between
  real nodes only on loopback.
- One unexplained flaky test (see the trail).
- The Docker image was run locally, not on a server. IPv6 untried. No
  update from a real release has happened.
- `recover` builds on the newest profile the node holds, also if a
  thief signed it.
- Not built: unpairing; withdrawing on deletion; renewing announcements
  on a timer; withholding protection for profiles; storage and upload
  caps; pinning; the desktop app on the real node.

### Open for you

- ADR 0023 (static web origins, proposed) asks two questions about
  playing without a fresh revocation check.
- Whether to publish a release (item 5 above).
- `docs/questions.md` has nothing else open.

### What I would do next

1. You: pair your desktop with the VPS and push a release, by the
   runbook. If `push` fails from behind your router, that is the next
   thing to fix.
2. A `play` command, then two listeners across the internet with
   relays, so that the mesh is tried for real.
3. The desktop app on the real node (`Node::play`, `read_track`,
   `origin_health` are what it calls).
4. Renew announcements on the refresh timer; unpairing.

### Roadmap excerpt

**Product decisions** (accepted 2026-12-08; unchanged):

| Decision | Status in the code |
|---|---|
| Free launch; settlement stays a spec | Nothing built, as decided. |
| No listening history on the server | Nothing collects plays. |
| Free accounts | Not started (M5). |
| The service hosts no audio and no artwork | Holds. ADR 0023 keeps it: a static host is the artist's. |
| The artist's own VPS origin is the primary path | Built, installed and run on a VPS with a test identity. No published release of the software yet. |
| Durability behind origins: patron pinning | Not started. Paired mirrors exist. |
| The desktop app is a listener node | UI on a mock (ADR 0019); not yet on the real node. |

**Milestones:**

| Milestone | Status |
|---|---|
| M1: formats, signing, state machines | Done. `name` added to the profile (PR #13). |
| M2: two nodes, verified transfer | Done. "Batch later" review items still open. |
| M3: simulator | Done; follow-up runs done. |
| M4: protocol | **Mostly done.** On `main`: ranged fetch, window then burst, prefetch, incomplete copies, holder lookup with checked announcers, hybrid start, mirrors, remembered holders, weekly device keys, origins without keys, pairing, rotation and recovery commands, installer. Open: revocation set reconciliation, signed checkpoints, peer selection, eclipse resistance, withholding protection, patron pinning, relayed listener-to-listener transfer. |
| M5: accounts, index, verification, blocklist, fingerprint check | Not started. |
| M6 and later | Not started. |

## Report: first autonomous session of 2026-12-08

Written at the end of the session. The entries below it are the trail.

### What is on `main`

| Change | PR | CI |
|---|---|---|
| ADR 0017 (artist identity that survives a lost or stolen key) and ADR 0018 (manifest additions), in core, net, node, ingest and the CLI, with spec and test vectors | #2 | green |
| ADR 0020 points 2, 3 and 4: fetch a track as it plays (35-second window, the rest after 30 seconds listened), prefetch of the next track, serving incomplete copies | #3 | green |
| The five M3 follow-up simulation runs and the simulator settings for them | #5 | green |

Each was a fast-forward of a branch whose pull request had passed
`check`, `desktop` and `dco`. This report itself is a docs-only pull
request.

### What is on branches, and why

| Branch | PR | State | Why it is not merged |
|---|---|---|---|
| `m4-lookup` | #4 | CI green | Holder lookup through the artist's origin (ADR 0020 point 1) works, but **without per-artist device identifiers**, which that ADR decided on. Merging would ship a tracker by which origins can link a device across artists. Your call: question 5, ADR 0021 (proposed). |
| `origin-pairing` | #6, stacked on #4 | **CI has not run** (it runs on pull requests to `main` only); fmt, clippy and all tests pass locally | `supersonic origin`, `pair`, `push`. No ADR specified pairing; the design is mine (ADR 0022, proposed) and it makes one exception to a rule in the spec. Your call: question 6. |

### Decisions I made that you should check

Hard to change later, or security-relevant:

1. **Every partial copy includes the file's last 16 KiB chunk** (on
   `main`). A fetcher proves a file's size from its last chunk before
   asking for content; a node holding only the start could not give that
   proof, so nobody could have fetched from it. Found by test. It is
   behaviour between nodes: `docs/spec/transfer.md`.
2. **The fetch window is 35 seconds and "30 seconds" means time listened
   in this play**, not playhead position (on `main`). ADR 0020 named only
   the threshold. A seek does not by itself fetch the rest.
3. **The holders protocol's wire format** (PR #4): announcements last 24
   hours and name files, not ranges; 64 holders a file; a lookup asks for
   3; a mirror is any node the profile's `origins` names.
   `docs/spec/holders.md`.
4. **Deviation from ADR 0020: no per-artist device identifiers** (PR #4).
   A holder must be dialable, and the transport dials a key; one
   identifier per artist is one network endpoint per artist, hundreds on
   a phone. I stopped and wrote ADR 0021 with four options. IP addresses
   link devices whatever is chosen, unless connections are relayed.
5. **Pairing needs the code and the artist's signature** (PR #6). The
   roadmap mentions the code only. With the code alone, whoever saw it
   could make the server an origin for any artist.
6. **An exception to "no audio before `release_at`, by anyone"** (PR #6):
   the node holding the artist's key sends early to an origin it has
   paired with for that artist, and to nobody else. Core's rule is
   unchanged; the node's serve gate, which now knows who is asking, makes
   the exception. A new signing domain, `supersonic/pairing/v0`.
7. **Chain limits** from the identity work, already on `main`: 4096
   profiles and 4 MiB a chain (ADR 0013, revised).
8. **The recovery key as words: SLIP-39**, chosen in ADR 0017, not built.

### Questions only you can answer

In `docs/questions.md`, each with context, a recommendation and what it
blocks:

1. The artist's name as a real profile field.
2. A revocation signed by a key that was later retired stays in force.
3. Confirm SLIP-39.
4. CLI commands to rotate and recover (none exist; no artist should
   publish for real before they do).
5. Per-artist device identifiers (blocks merging #4).
6. The pairing design and the early-audio exception (blocks merging #6).

And from the follow-up runs: **the 64 kbit/s rendition** (run c), below.

### Tests and CI

- `main`: `cargo fmt --check`, clippy with warnings denied, and the whole
  test suite pass, locally and in CI.
- Security code has adversarial and property tests: the holder table and
  both new message codecs (no input panics; whatever decodes re-encodes
  to the same bytes; the table's counts and limits hold under random
  operations), the fetch arithmetic (total for any input), pairing
  (wrong, reused, exhausted and expired codes; a forged signature; a
  signature made for another device; a device pushing another artist's
  release or revocation).
- Run by hand on this machine over loopback, with a throwaway identity:
  `keygen`, `publish` (one future-dated release, one current), `origin`,
  `pair`, `push`, then `fetch` from the origin with the artist's node not
  running.

**Not verified:**

- CI on #6.
- The fuzz workflow has never run. Three fuzz targets were added for the
  identity documents; none for the holders or pairing codecs.
- The Tauri window has never been looked at. Its build is checked in CI
  only.
- Nothing has run across a real network, through NAT or a relay. Every
  test is on loopback.
- No test vector for the pairing statement.
- Withholding protection for profiles (a peer serving an old chain) is
  not built.
- Not built in the lookup: withdrawing on deletion, renewing
  announcements on a timer, any check that an announcer has the bytes.
  Announcements are unchecked: a file's 64 places can be filled with
  keys that serve nothing, and listeners then fall back on the origin.
- Not built for origins: installer, systemd unit, Docker image, updates,
  TLS, health display, unpairing, the status delegate.

### Follow-up simulation runs

[`docs/results/m3/follow-ups.md`](results/m3/follow-ups.md). One seed;
nothing tuned; lookup and hybrid start on unless stated.

| Run | Result |
|---|---|
| a | Supporters still matter with lookup on: 73.6% of bytes from peers with none, 80.7% at 8%, 83.9% at 15%. Rarity eviction gains 3 to 4 points and fetches 12 to 33% more bytes with more failed plays. **LRU stands.** |
| b | Plays that fail at the default outage rate: 1,721 with the origin as the only tracker; 1,701 with remembered holders; 746 with one mirror; 663 with two (652 with a tracker that is never down). With origins away 10% of the time: 34,513; 33,816; 15,367; 13,644. **Mirrors matter; remembered holders hardly do.** An origin that is the only tracker fails as many plays as no lookup at all. |
| c | 64k from peers: 46.1% with lookup alone (M3 without lookup: 1.5%). (i) Supporters keep both renditions: 65.8%, origin bytes down 13%, about 470 MB more fetched per supporter over 60 days. (ii) 64k from origins only: 0%, origin bytes up 37%. **The simulator does not report storage.** Yours to decide; lookup has already removed most of the problem. |
| d | An artist's desktop that is on like a supporter: 93.6% from peers and origin bytes down two thirds. On like a laptop: 82.4%, two points. It depends on uptime nobody knows. |
| e | Genre cohorts computed on the device: 44.7% without lookup against 42.5% for server-made artist cohorts. With lookup on, neither changes anything. **Cohorts stay deferred.** |

### What I would do next

1. Your decisions on questions 5 and 6, then merge #4 and #6.
2. `rotate` and `recover` in the CLI (question 4): the identity work is
   not usable by an artist without them.
3. For the first real deployment: the systemd unit and install script,
   renewing announcements on the refresh timer, and a run across two
   machines, since nothing has yet left loopback.
4. A check that an announcer holds what it announces, before the tracker
   is exposed to strangers.
5. Run the fuzz workflow once, and add targets for the two new codecs.

### Roadmap excerpt

**Product decisions** (accepted 2026-12-08; unchanged in this session):

| Decision | Status in the code |
|---|---|
| Free launch; settlement stays a spec | Nothing built, as decided. |
| No listening history on the server | Nothing collects plays. Run (e) shows device-computed genre cohorts are enough if cohorts come back. |
| Free accounts | Not started (M5). |
| The service hosts no audio and no artwork | Holds: origins are artists' own; trackers are per artist. |
| The artist's own VPS origin is the primary path | Protocol and CLI built on a branch (#6, proposed). Install, updates, TLS, health: not built. |
| Durability behind origins: patron pinning | Not started. Run (d) measured the artist's own desktop. |
| The desktop app is a listener node | UI on a mock (ADR 0019). `Node::play` and `read_track` are what it will call. |

**Milestones:**

| Milestone | Status |
|---|---|
| M1: formats, signing, state machines | Done. Extended by ADR 0017 and 0018 this session. |
| M2: two nodes, verified transfer | Done. "Batch later" review items still open. |
| M3: simulator | Done and reported. Follow-up runs (a) to (e) done this session. |
| M4: protocol | **In progress.** On `main`: ranged fetch, window then burst, next-track prefetch, incomplete copies. On branches: holder lookup, hybrid start, mirrors, remembered holders (#4); origin and pairing (#6). Open: per-artist identifiers, revocation set reconciliation, signed checkpoints, peer selection, eclipse resistance, withholding protection, patron pinning. |
| M5: accounts, index, verification, blocklist, fingerprint check | Not started. |
| M6 and later | Not started. |

## 2026-12-08, autonomous session

- **Pushed `main`** (nine commits, up to the M3 results), as approved.
- **Desktop review changes** (ADR 0019 accepted with changes):
  - The HTTP bridge to the mock is behind the cargo feature
    `test-bridge`: off by default, not enabled by the app, and a
    `compile_error!` without debug assertions, so it cannot be in a
    release build. It binds 127.0.0.1 on a port the system picks and
    makes a 128-bit token per run; every request needs the token and a
    `Host` header naming the bridge's own address (a rebound DNS name
    fails that check even with the token). Decision of mine: the token
    travels in a header, `X-Bridge-Token`, not in the URL of requests,
    so it does not end up in logs; the page gets it from its own address
    bar (`?bridge=…&token=…`), which the bridge prints.
  - `scripts/check-no-test-bridge.sh`, run in CI: the app does not
    enable the feature; the feature does not build in release; the
    release binary and the built frontend do not contain the bridge.
  - The Tauri shell is out of the workspace's default members. CI has a
    `check` job without GTK or WebKit and a `desktop` job with them.
  - ADR 0017 notes that the backup format (SLIP-39 against BIP-39-style
    words) is decided at implementation.
- **Design direction recorded** in ADR 0019 and the roadmap. The message
  said "don't restyle the app yet"; the restyle had already been done
  from the mockup before that message arrived, and I kept it. Palette
  set to the exact values given; red on paper is 4.9:1.
- **ADR 0020** written from the M3 protocol decisions (accepted).
- Roadmap: order of work, follow-up runs, desktop section, the
  "Proposed" table brought up to ADR 0020.
- CI on the desktop pull request (#1) green: `check` 2m07, `desktop`
  7m44, `dco`. Merged `desktop-ui` into `main` by fast-forward and
  pushed.
- **Follow-up run (a)** started from `.worktrees/sim-followup` with a
  frozen copy of the simulator built from `main` at the M3 results
  commit; finished. Table in `followup/a/table.md` there; to be written
  up under `docs/results/m3/`.
- **ADR 0017 in core** (branch `identity`). Decisions of mine, all to be
  checked (they are hard to change after the freeze):
  - The genesis document is signed by **both** keys it names. The ADR
    says "signed once"; a second signature costs 64 bytes and means an
    identity cannot be created with a recovery key nobody holds.
  - Signing key and recovery key must differ, in the genesis document
    and in every profile; otherwise "recovery-signed" means nothing.
  - A signed manifest, revocation and profile each carry a `signer`
    field inside what is signed. Decoding proves "signed by the key it
    names"; `ArtistRecord` decides whether that key may sign.
  - Profiles got an `issued_at` (the ADR measures delegations from "the
    profile's own date" but lists no such field).
  - Chain length is bounded: `MAX_PROFILE_VERSION = 4096`. A chain is
    verified from the genesis document, so it has to be bounded; a thief
    burning versions does not hurt, because a recovery starts from the
    artist's own last profile.
  - **Endorsement covers any signer.** The ADR says something signed by
    a previous key needs endorsement. It says nothing about a `publish`
    delegate whose time ran out; read literally the label's releases
    would vanish at expiry. I made the rule: a manifest counts if signed
    by the current key, by an unexpired publish delegate, or if the
    artist endorses that exact manifest, whoever signed it.
  - Revocations: by the current key count; by a retired key count,
    endorsed or not; by a compromised key only if endorsed. (The ADR's
    rotation section and revocation section differ on retired keys; I
    followed the revocation section, which fails safe.)
  - Origins in a profile are text, at most 512 bytes; what the text is
    (an address format) is M4's to define.
  - Extensions are an array of `[key, value]` pairs on the wire, sorted
    by key, not a CBOR map: ADR 0002's canonical subset has maps with
    unsigned keys only.
  - Found while testing, and worth knowing: when a thief publishes a
    higher version of a release, nodes replace the genuine version with
    it, as with any newer version. After the recovery the forgery is
    dropped and those nodes hold nothing of that release until they
    fetch the genuine manifest again.
  - Not in the ADR's table and missing for the app: **the artist's
    name** (and a bio). Put in `docs/questions.md`; for now they are
    extension keys `name` and `about`, which needs no format change.
- **ADR 0018 in core.** Decisions of mine:
  - Renditions in unknown codecs are kept in a separate list
    (`unknown_renditions`) so that nothing can fetch, serve or play them
    by accident; on the wire there is one list, ordered by codec name
    and bitrate.
  - Seek table: entry n is for n × 10 s, offsets strictly increasing and
    below the size, at most duration/10 s + 1 entries.
  - `true_peak` and album fields limited to ±60 dB like gain.
  - The manifest size limit stays 1 MiB (numbers in the spec).
- **ADR 0017 in the network crate and the node.** A new request,
  `supersonic/artist/0`: "what do you hold of this artist?", answered
  with the genesis document and the profile chain. The node keeps an
  artist record per artist (a file per artist in `artists/`), refuses any
  manifest or revocation whose signer does not count by it, asks its
  sources for the chain at every fetch and every refresh, fetches the
  endorsement list when one is named, and rechecks everything it holds of
  an artist when the profile changes. Tests on real nodes: learning an
  artist from the source, a forged signer, rotation with an endorsement
  list, a stolen key cut off by recovery (the thief's release removed,
  the thief's revocation lifted), an empty list, all across restarts.
  Decisions of mine, to check:
  - A node that has never heard of an artist and whose sources cannot
    say refuses the manifest (`UnknownArtist`). Fail-closed.
  - "Authority" for an artist (its revocation check is always fresh)
    now means: holds the key that is the artist's *current* signing key.
    A stolen key stops making a node an authority once it has the
    recovered profile.
  - While a profile names an endorsement list the node does not have,
    a release that needs it is held but shown as not playable and not
    served. I reused the copy state `Verified` ("held, not played") for
    that instead of adding a state.
  - A chain is limited to 4096 profiles and 4 MiB (new limits, in ADR
    0013).
  - The empty endorsement list is never fetched or stored.
  - **Bug found by the theft test and fixed:** a peer that handed over a
    revocation which no longer counts (the thief's, from a node that had
    not heard of the recovery) made the whole refresh fail. Such an
    answer is now skipped and the next source asked; the peer is not
    rejected, since it may be honest and behind.
  - A lock held across a loop in the node's start-up made the first run
    of the new tests hang. Fixed; found by the tests, never shipped.
- **ADR 0018 in ingest and the CLI.** True peak (on the decoded 128k
  rendition, as the ADR says), album gain (one measurement over all
  masters joined; for one track the track's own gain), and the seek
  table, read from the Ogg pages. Tested against the real ffmpeg here.
  The ADR said ingest "already parses Ogg pages"; it did not. Corrected
  in the ADR.
- **CLI.** `keygen` now creates an identity: stores the signing key,
  prints the recovery key once (as hex; the word format is ADR 0017's
  open item) and stores it nowhere. `--key` became `--artist`. There are
  no `rotate` or `recover` commands yet (question 4).
- **Simulator.** Artists get real genesis documents so that ids are
  real; nothing about identity is simulated. Its manifests are about 40
  bytes larger each (the signer field), so a rerun of an M3 scenario with
  this code is not byte-for-byte the M3 run. The published M3 numbers and
  the follow-up runs use binaries frozen before this change.
- **Spec and vectors.** `docs/spec/identity.md` (new), `manifest.md`,
  `threats.md`, `transfer.md` updated; ADRs 0013, 0017, 0018 have "as
  implemented" sections; `docs/spec/vectors-v0.txt` holds one of every
  signed message from fixed test seeds, checked by a test that also
  reads the file back as another implementation would. Fuzz targets
  added for the genesis document, the profile and the chain message
  (the fuzz workflow has still never been run).
- **Recovery key format** evaluated as the review asked: SLIP-39, in
  ADR 0017 and `docs/questions.md` (question 3). Not built.
- **Disk.** `/mnt/dev` ran full during this work (the user noticed). I
  deleted the build caches of the merged desktop worktree and of the
  main checkout (45 GB together, all rebuildable) and now build in one
  target directory.
- **ADR 0017 and 0018 merged to `main`** (PR #2; `check`, `desktop` and
  `dco` green; fast-forward). The finished desktop worktree and its
  build output are removed.
- **M4, fetching** (branch `m4-fetch`; ADR 0020 points 2, 3, 4):
  - Core: `playback`, the arithmetic of what a player wants fetched: a
    35-second window until 30 seconds are listened to, then the rest;
    the first 32 KiB of the next track. Uses the seek table where it has
    an entry. A property test found that my first version could ask for
    *less* as the playhead moved past the end of a short seek table;
    fixed.
  - Transport: `fetch_range` and `read_range`. Found by test: a node
    holding only the start of a file could not pass it on. Two causes.
    A fetcher proves the file's size from its last chunk before asking
    for content, and a node with only the start cannot give that proof;
    and iroh-blobs records a partly fetched 16 KiB group as held but
    cannot serve it. So every ranged fetch takes the last chunk along
    and asks for whole 16 KiB chunks. Flagged: this is behaviour between
    nodes, written into `docs/spec/transfer.md`.
  - Node: `fetch_for_playback` and `read_track`. The first request for a
    release settles manifest, artist and revocation; later ones, while
    the check is fresh, ask for audio only. Reading goes through core's
    per-chunk play rule. Tests with real nodes: window, then rest, read
    as it arrives, restart, revocation; and a listener holding only the
    first window supplying it to a third node.
  - Not built: a fetcher does not know which ranges a source holds. It
    asks and moves on. That belongs to the holder announcement.
- **Follow-up simulations.** Run (a) finished earlier. For run (b) the
  simulator got `lookup_mirrors` and `remember_holders`; with both off
  the output is byte-identical to the build before the change (checked
  on two short scenarios). Eleven runs are going in the background.
- **M4 fetching merged to `main`** (PR #3; CI green; fast-forward).
- **M4, holder lookup** (branch `m4-lookup`; ADR 0020 point 1):
  - Core: `holders`, the tracker's table with bounds on everything a
    stranger can make it keep, and the announce, withdraw and lookup
    messages. Property tests on the table and the decoders.
  - Transport: ALPN `supersonic/holders/0`; the handler is told the
    asker's key as the connection proved it.
  - Node: an origin (or a node the profile's `origins` names) answers
    for its artist's audio only. `Node::play` asks for holders while an
    origin sends the first 32 KiB, fetches the rest from the holders,
    remembers them, and announces. Tests with real nodes: second
    listener served by the first; origin down, remembered holder used;
    a mirror standing in; what an origin refuses (another's address,
    other blobs, before release, after revocation, after a day).
  - **Flagged, wire format:** `docs/spec/holders.md`.
  - **Flagged, deviation from ADR 0020:** per-artist device identifiers
    are not built, because a dialable holder needs a network identity
    and one per artist is one endpoint per artist. Proposed ADR 0021 and
    question 5. I stopped that line there.
  - Known gap, written into the spec: announcements are unchecked, so a
    blob's list can be filled with keys that serve nothing.
- **Follow-up simulations done and merged** (PR #5):
  `docs/results/m3/follow-ups.md`. Mirrors remove about 60% of the plays
  lost to origin outages and remembered holders about 1%; lookup alone
  took the 64k rendition from 1.5% to 46% from peers; an artist's
  desktop helps in proportion to its uptime; device-computed genre
  cohorts equal server ones and neither matters with lookup on; LRU
  stays.
- **PR #4 (holder lookup) is green and left unmerged**: it ships the
  tracker without the per-artist identifiers ADR 0020 decided on.
- **`supersonic origin` with pairing** (branch `origin-pairing`, on top
  of `m4-lookup`; ADR 0022 proposed; question 6):
  - The serve gate is told who is asking (the key the connection
    proved).
  - Core `pairing`: the code, the signed pairing statement (a new
    signing domain, `supersonic/pairing/v0`), requests and answers.
  - Node: an origin is a node a device has paired with; it holds no
    key. The device pushes; the origin pulls, manifest first, and only
    releases of an artist that device speaks for. Revocations and
    profiles are pushed too (`revoke` tells the origins at once).
  - **Flagged, a rule in the spec excepted:** the artist's device sends
    audio before the release date to its own paired origin only.
  - CLI: `origin`, `pair`, `push`. Run for real on this machine over
    loopback with a throwaway identity: wrong and reused codes refused;
    a future-dated and a current release pushed; with the device not
    running, a listener got the current release from the origin and
    only the manifest of the future one. Not deployed anywhere.
  - Not built: installer, systemd unit, Docker image, updates, TLS,
    health display, unpairing, the status delegate.

## 2026-12-08, second session

Decisions received (roadmap, "Decisions after the first autonomous
session").

- **CI runs on every push and every pull request** (PR #8, merged).
- **ADR 0021 accepted as option 3 and built:** a listener's node replaces
  its network key when it starts and finds it a week old. Nodes that hold
  an artist's key keep theirs. `docs/privacy.md` says in plain words what
  stays linkable. Flagged: a node that never restarts never rotates.
- **64 kbit/s:** no measures; recorded in ADR 0020.
- **ADR 0022 accepted.** Spec reworded (`origin.md`, section 4): delivery
  by the artist's own node to servers it has paired with is not
  "serving"; who, to whom and what are spelled out. Mirrors are servers
  paired the same way; tested with two. A paired node keeps its network
  key (no rotation).
- **An origin lists no holder it has not checked.** `BlobTransport::probe`
  asks for one chunk and verifies it, keeping nothing. Announcements go
  to a queue; `Node::check_announcers` probes a random place (falling
  back to the last chunk, which every partial holder has) and lists who
  passes. New message `Report`: a listener says which named holder gave
  nothing; the origin checks again and drops on failure. Per-key limits
  (`holders::Budget`). Flagged: a wire-format addition; and what the
  check does not stop is written in `threats.md` (a node that keeps the
  last 16 KiB of each track passes).
- **Fuzz targets** for the holders and pairing codecs added to the
  nightly workflow.
- **The fuzz workflow ran for the first time** (by hand, on the
  `hardening` branch): all seven targets, five minutes each, no finding.
- **Towards a real network** (branch `real-network`):
  - `--port` and `--public-address`: a server listens on a fixed UDP
    port and gives out the address it is told, not its interfaces'.
  - `supersonic rotate` and `supersonic recover` (question 4), on
    `Node::change_signing_key`. `recover` shows what would be endorsed
    and changes nothing without `--yes`; the recovery key comes on
    standard input and is not stored.
  - `supersonic pair` adds the server to the `origins` of the artist's
    profile.
  - `supersonic server` (`--json` for the app): the paired server's
    version, clock, uptime, releases held and holders listed. New
    request `Health` on the origin protocol.
  - **Bug found by running it:** after a rotation the paired server had
    the new profile but not the endorsement list, and stopped serving
    everything the old key had signed. New request `Endorsements`; the
    device sends the list with the profile. Regression test.
  - Flagged: two more messages on the origin protocol (`Health`,
    `Endorsements`).
- **Deployment** (`deploy/`): `install.sh` (binary, system user,
  hardened systemd unit, ufw rule, daily update timer, `--rollback`,
  `--uninstall`), `update.sh`, a Dockerfile, a release workflow that
  builds on Debian 12 when a `v*` tag is pushed (no tag has been
  pushed: there is no release yet, so the updater finds nothing to do).
  The origin stops cleanly on SIGTERM; SIGUSR1 gives a new pairing code
  (`supersonic-pairing-code` on the server).
- **Run on the architect's VPS, with his go-ahead**, and tested over the
  internet with a throwaway identity; the list of what was and was not
  tried is at the end of `docs/runbook-first-deployment.md`. The test
  data was deleted afterwards: the server is running, unpaired, with a
  new identity.
- **Flagged:** `push` makes the server fetch from the artist's machine,
  so that machine must be reachable by the server. Both test machines
  had public addresses; a machine behind a home router is untested.
- **ADR 0023 (proposed):** static web origins, design only, with two
  questions for the architect.
- **Question 1 applied: `name` is a required profile field.** A change to
  the profile's encoding and to the test vectors, before any real
  profile exists. `supersonic keygen --name` signs the artist's first
  profile; `supersonic rename` changes the name.
- **A flaky test, not explained.** One CI run of
  `rotation_reaches_listeners_and_earlier_releases_need_the_endorsement_list`
  (`crates/node/tests/identity.rs`, from the identity work) failed with
  `TransportError("encode error: Io(Kind(NotFound)): entity not found")`
  when a new listener fetched from another listener right after that
  one's refresh. The same commit passed in the parallel run and on
  rerun, and it has not failed locally. It looks like a blob being read
  while the store drops it (the tests collect garbage every 100 ms). Not
  found; to be looked at.

## 2026-12-08, third session: the external review

The architect passed on an external review of `64a06ac..08ebdd5` with
his triage. Each finding was checked against `main` (`6066fc5`) before
anything was changed; the verdicts are in the report at the top.

- **The review is of older code.** Since `08ebdd5`: announcers are
  checked before they are listed (PR #11), limits per key (PR #11), a
  fixed port (PR #12), the name as a profile field (PR #13). Those
  findings are "already fixed"; the rest stood.
- **Transport** (`crates/net`): a handler is given the peer as the
  transport saw it (key and the remote ends of the connection's
  validated paths), not a key alone; `reach` opens a connection without
  asking for anything; starting with relays on waits 3 s for a relay
  and then starts anyway; relay servers can be named (and then no other
  third-party service is contacted), which is also how the offline
  start is tested without touching anybody's servers.
- **Origins** (`crates/node`): pushes are per device; the table of
  pushes forgets by age and never refuses; 16 pushes under way per
  device; pushed releases are fetched four at a time and in turn
  between devices, quick work beside them; a pairing is written before
  it is confirmed; a push is fetched from where it came from.
- **Trackers:** holders are checked and listed at the address seen;
  limits per network address; a full table, budget or queue makes room.
  First I also paused a whole address after one failed check. The
  existing tests (all nodes on one address) showed what that does to
  people behind one router, so the pause stayed per key and an address
  got a limit on checks running at once instead.
- **Playback:** connections to sources and trackers are raced 300 ms
  apart; announcing and reporting moved out of `play` into
  `Node::tell_trackers`. Racing changed one thing a test caught: a
  holder that never answers is no longer "failed" by a timeout, so it
  was no longer reported to the origin. A source that was asked and
  overtaken is now recorded as not having answered, and is reported.
- **Mistake caught by a test:** I first marked a source unreachable
  when it could not answer the artist or revocation question. A peer
  that serves blobs and does not speak those protocols was then never
  fetched from. Only failing to connect for data counts now.
- **Role** (`NodeConfig::role`, file `role` in the data directory):
  listener, origin, mirror. Only listeners rotate.
- **Index** from blob to the releases that name it, kept in step where
  records change and checked against a rebuild in every debug build.
- **CI caught a test of mine** that passed only on a machine with one
  network interface (it compared a listed address with everything the
  node says about itself). Fixed.
- **Run as real processes on this machine** (one server, two artists'
  desks, one listener; test tones): both paired, each pushed its own
  release, each sees one release on the server, the listener fetched
  one with both desks idle. `supersonic push` refuses a manifest the
  desk does not hold, so pushing another artist's release cannot be
  tried from the CLI; the integration test does it on the wire.
- **Not done on the VPS.** The server there still runs the build from
  before the review. I did not update it: the go-ahead I was given was
  for the first installation. Question 9 in `docs/questions.md`.
- **Simulator:** `artists_per_origin`; figures per server and per
  artist. Runs: `docs/results/m4/shared-origin.md`.

## 2026-12-08, fourth session: answers, and the VPS updated

- **Answers recorded:** questions 7 to 9 decided; BIP-39 in place of
  SLIP-39 (ADR 0017, question 3a); the departures from the review
  message's wording accepted. A second batch of product decisions is
  in `docs/roadmap.md`, with my reading of what they mean for what
  exists. One new question (10): whether a client may show an artist's
  support links, given "never a Donate button".
- **Noted, not acted on:** "no central index for now" puts the index
  part of M5 on hold, and the blocklist then has no place to live yet.
  The licence field is on the freeze checklist as open.
- **The VPS runs `main` (`998e84e`)**, with the architect's go-ahead.
  Steps, all from this machine:
  1. `podman build -f deploy/Dockerfile -t supersonic-origin:dev .`
     (Debian 12, for the server's glibc), then the binary copied out
     of the image with `podman create` and `podman cp`.
  2. `scp` of the binary and of `deploy/install.sh`, `update.sh`, the
     service unit and the update unit and timer to
     `/root/supersonic-install/` on the server.
  3. On the server, as root: `./install.sh --binary ./supersonic`
     (replaces the binary and units, keeps the data directory and the
     settings in `/etc/supersonic/origin.env`, restarts the service).
  4. Read back: `systemctl is-active` and `is-enabled`, the checksum
     of the installed binary, the `role` file, the checksum of
     `node.key` before and after, the unit's `ExecStart`, the UDP
     listener, the service's log, `ufw status`.
  5. From this machine: the same request for a release that does not
     exist, to the server's port and to an unused port beside it.
- **State afterwards:** service active and enabled; role `origin`
  (the file is new with this build); `node.key` unchanged, so the same
  key and address as before; started with `--public-address` and
  `--key-rotation-days 0` on UDP 47800; update timer active (there is
  still no release for it to find); ufw still off, as it was. The
  server answered the request in 0.13 s (it refused, having nothing);
  the unused port took the 13 s of a timeout. **Not paired, nothing
  published, no artist key on it:** the data directory holds `blobs`,
  `node.key`, `node.key.since` and `role`, and no pairing. The service
  printed a pairing code at start, as it does; it was not used and
  runs out after 15 minutes.
- **Not checked:** that a pairing made before the update survives it
  (there was none); the update path from a published release.
- Root over SSH for now; a deploy user later, as the architect says.

## 2026-12-08, fifth session: the flaky tests, and a third batch of decisions

- **The third batch of decisions** is in `docs/roadmap.md`, with the
  order of work and a list of where it changes what was written
  before. Nothing of it is built yet.
- **Two tests failed in CI on a change that touched only documents**
  (PR #17): `a_mirror_in_the_profile_stands_in_for_the_origin` (a
  holder that should have been listed was not) and
  `an_artist_recovers_with_the_recovery_key_on_a_new_machine` (a fetch
  from a single source found "no source").
- **First cause, found and fixed.** A peer that does not have the part
  asked for resets the stream. Depending on when that reset arrives,
  the transport reported it as "unavailable" or, about one time in
  twenty, as "unreachable". A tracker's check of a holder then did not
  fall back to the blob's last chunk, and a holder of a part failed its
  check; since the review fixes, a fetch also stopped asking such a
  source for anything else. A reset is now the peer's answer whenever
  it arrives. Test: 300 probes of a missing part, each must be
  "unavailable" (it failed at round 31 before the fix; three clean
  runs after). This was a real fault and not one of the garbage
  collector's.
- **I suspected the garbage collector and was wrong, as far as I can
  tell.** I read iroh-blobs 0.105's collector: what is written during a
  run is protected until the next, and our fetch sets the tag before
  the first byte. I found no race there.
- **Second failure: cause not found.** The log said only "could not
  fetch track 1 from any source". The error now carries what each
  source said, so the next occurrence names its cause. Not reproduced
  in 16 rounds of three test binaries side by side, nor in 8 rounds of
  four binaries pinned to one core. A candidate, unproven: the tests'
  500 ms idle timeout on a busy two-core runner. I did not lengthen it
  on a guess.
- **The failure noted in the second session** (`encode error ...
  NotFound`) did not recur and is still unexplained.
- **A mistake of mine:** I ran busy loops to load the machine while
  hunting; the architect stopped that. They are gone (checked), and
  the later runs used one pinned core instead. An earlier loop reported
  "50 of 50 failed" because the test binaries had not been built; that
  figure meant nothing and was not used.
- **Flagged:** `NodeError::NoSource` has a new field, `why` (a public
  type of the node crate).

## 2026-12-08, sixth session: step 2, the proposed ADRs

- Question 10 answered and recorded. The design direction (zine,
  plain words, Listen and Studio) and the static web origin (ADR 0023,
  low priority) were asked after: both were in the roadmap already.
- **ADR 0024, 0025, 0026 written, all proposed.** What I decided in
  them and flag: one signed "feed" mechanism for catalogues, picks
  lists and later the compliance feed; catalogues signed by the
  origin's key alone, artists listed unless they opt out; the store as
  plain files with `.data` for every blob (the roadmap says `.opus`;
  question 12); a rule that the bitfield never says more than the disk
  holds; refusals as explicit reset codes; no conversion of old stores
  (question 11); for fair sharing, that the release-night simulation
  comes before the scheduler is built, and that its ceilings are
  placeholders until memory is measured.
- **Checked, not assumed:** upstream issue #254 is open and says what
  the decision says (a kill during a fetch loses the partial copy); the
  README of the pinned iroh-blobs still says "not yet considered
  production quality".
- **Estimate for the transfer layer: 7 to 9 sessions**, least sure
  about the store itself. Not started.

## 2026-12-08, seventh session: a first trial with real music

At the architect's request, his own albums as a trial, from the
command line (the desktop app still runs on the mock).

- **Published locally** under a throwaway identity (the key derivation
  changes with A6, so nothing made now is kept): 8 releases, 60 tracks,
  from WAV and FLAC masters, 3.2 GB in, 392 MB out (64k and 128k Opus).
  About half an hour of encoding on this machine.
- **Paired** this machine with the VPS and **pushed** all eight. Each
  push took 1 to 6 seconds. The server reports 8 releases, 8 complete.
- **Fetched back as a fresh listener from the server alone** (the
  publishing node not running): all 8, 60 Ogg files, every copy
  playable; one track in 0.8 s, a 7-track album in 1.9 s.
- **The server:** 26 MB of memory used by the origin after the pushes,
  292 MB available of 512; 392 MB of disk.
- **Still not tried:** a push from behind a home router. This machine
  turned out to have a public address, so the trial does not show it.
  Also not tried: playing while fetching (there is no `play` command),
  two listeners sharing, relays.
- **Found while doing it:** `publish` requires artwork (three albums
  had none; a placeholder was used); track order and titles come from
  file names only, so albums without numbered files come out in
  alphabetical order; there is no way to list what an identity has
  published except the server's count. All three belong to the publish
  flow in the app; noted for it.
- The VPS is now paired with that throwaway identity and holds the
  trial releases. To be wiped before a real identity is made.

## 2026-12-08, eighth session: the second flaky cause, a real one

- CI failed again on a change of documents only, in a third test, with
  the error seen once before: `encode error ... NotFound`.
- **Cause found, in our code, and it loses data.** Deleting a blob
  removes our tag and leaves the bytes to the store's collector. Until
  the collector ran, the node still saw the blob as held. A fetch of
  the same blob in that window found it "complete", asked nobody,
  **and did not tag it again**; the collector then removed it. The
  release was left pointing at nothing: reads and serving failed with
  `NotFound`. In the tests the window is 100 ms; in a real node it is
  up to 5 minutes after a release is dropped (a revoked release
  published again, a fetch that failed and was retried, a release
  evicted and wanted again).
- **Fix:** a blob without our tag is not held, for every read of the
  store. A fetch then tags and fetches as for any blob it lacks (the
  bytes still on disk are used, not downloaded again).
- **Test:** drop a blob, fetch it again within one collector interval,
  read it after the next run; 150 rounds. Before the fix it failed in
  round 0.
- This explains the failure of the second session and today's. It may
  explain the "no source" failure of the fifth session; I cannot show
  that it does.
- I was wrong in the fifth session to conclude that the collector was
  not involved. The collector does what it says; our early return
  before tagging was the fault, and I had read only the collector.
- ADR 0025 removes the collector and the tags altogether. Until then
  this fix stands.

## 2026-12-08, ninth session: the VPS on current main; publish-flow items

- **The VPS runs `main` (`1c1279e`)**, with the architect's go-ahead,
  by the same steps as before (container build, `scp`,
  `./install.sh --binary`). Afterwards: service active, role origin,
  key unchanged, still paired, 8 releases held and complete, 392 MB.
- **Memory under load.** At rest after the restart: 20 MB. Then 16
  fresh listeners at once from this machine, fetching all 8 albums at
  both bitrates (392 MB) in 11 seconds: every copy playable; the
  origin's memory went from 22 to 52 MB and stayed at 52 MB
  afterwards; 267 MB of 512 still available on the server. One
  machine and one address as the load: it says nothing about many
  connections from many places.
- **Roadmap:** the publish-flow items from the trial (tags for titles
  and order, optional and embedded artwork, a list of what is
  published, a documented wipe), the app on the real node as step 2a,
  and the real-network tests still to do.
- **The wipe** is in the runbook and was tried on a local test server:
  same address afterwards, nothing held, nobody paired.

## 2026-12-08, tenth session: the transfer layer, step 1 (the store)

- **`crates/net/src/store.rs`: blobs as plain files**, as ADR 0025
  proposes. Not used by the node yet; `IrohBlobs` is still the
  transport. Import (bytes, file), what is held, read (whole, range),
  export, encode an answer for group ranges, take one in (verified
  group by group), delete, keep-only, and clearing up at start.
- **bao-tree does more of this than I feared.** Its synchronous API
  has an outboard over any file, including a sparse one, and a decoder
  that hands over each hash pair and group after checking it. The
  store is about 600 lines without tests. The estimate's largest
  uncertainty (step 1) is gone; the total stays 7 to 9 sessions until
  the protocol is done.
- **Tests:** round trips at awkward sizes; partial copies passed on
  between three stores; a lying stream, a wrong size, a stream cut
  short; delete and what a crash can leave; rot on disk found when
  serving; a property test that after any sequence of requests, whole
  or cut short, the store claims exactly the groups that arrived and
  every claimed byte is right.
- **Not tested yet:** that the order of syncing holds through a real
  kill (step 4 of the plan; the tests here cut streams, they do not
  kill processes); concurrent writers to one blob beyond the lock;
  Windows.
- **Decided, flagged:** `bao-tree` is now a direct dependency of
  `net` (it was one behind the test feature, and is `core`'s already);
  `proptest` for `net`'s tests; the on-disk layout `store/v1` as in the
  ADR, which is still proposed, so the format is not promised to
  anyone.
- CI: one job hung in the runner's package installation before any of
  our steps; cancelled and rerun. Nothing of ours.

## 2026-12-08, eleventh session

- **Decided by the architect: the `supersonic.zone` namespace** for
  protocol names and app identifiers. Recorded on the freeze checklist
  with what it touches; not applied. The exact form is question 14.
- Asked and not yet answered: whether to pause the transfer layer
  after step 1 and connect the desktop app to the real node first, and
  whether ADR 0025 is accepted.
- **Answers from the architect, the same session:** the reorder (the
  app on the real node for listening now; the transfer layer resumes
  at step 2 afterwards); ADR 0025 accepted; no conversion of old
  stores; upcoming releases are listed with audio locked (ADR 0024
  changed accordingly); the naming rules for the freeze. Question 12
  (`.data` or `.opus`) reached the architect cut off and is still
  open; the store uses `.data`.
- **ADR 0027 (proposed): playback in the app is native**, in Rust
  (`ogg`, libopus, `cpal`, later `souvlaki`), not the webview's
  `<audio>`. Decided by gapless playback and by Ogg Opus not existing
  in the webview on macOS before 15.4. Checked on crates.io today:
  `symphonia` has no Opus decoder of its own; the pure-Rust ones are
  at versions 0.1 and 0.2. **This machine lacks ALSA's development
  package**, which `cpal` needs to build on Linux; asked the architect
  to install it. Not tried: anything. This is a design.
- **What the real node behind the app still lacks, found while
  reading the contract:** the contract has no way to open a release
  from a link, and without an index a library starts empty. Needed for
  the trial albums to appear at all: a contract method and a field in
  the app to paste a link into. To be designed with the first slice.
- **Questions 12 and 13 answered; ADR 0024 accepted** with the answers
  written into it.
- **My regression test of the eighth session failed in CI, at round
  92.** It hammered the drop-and-fetch-again case against a collector
  running every 100 ms, and so also hit a second, rarer race that is
  inside iroh-blobs: a fetch that begins while the collector is
  deleting that blob's untagged bytes can leave it tagged and gone. I
  looked for a way to close it from outside (the library does not let
  a caller delete, nor hold off a sweep; its one hook runs before the
  sweep, not around it) and found none that is not worse than the
  fault. **So: the fault we could fix is fixed and now tested
  deterministically** (a long interval, the drop and the second fetch
  inside it); **the one inside the library remains**, needs a fetch of
  a just-dropped blob to coincide with a sweep that lasts
  milliseconds every five minutes, and goes when the store does (ADR
  0025). The tests still run the collector every 100 ms, so it may
  show in CI again as `encode error ... NotFound`; that message now
  has a known cause.

## 2026-12-08, twelfth session: answers, CI made trustworthy, links

- **Recorded:** ADR 0027 accepted, with a list of what a person has to
  listen for; names on the wire take the `supersonic.zone` form.
- **CI no longer runs the collector in the tests' way.** Test nodes
  collect every 120 s instead of every 100 ms: since the fix of the
  eighth session a node does not need the collector to consider a
  dropped blob gone, so no test waited for it (all pass unchanged).
  The 100 ms regime, and the stress test that shows the race inside
  iroh-blobs, moved to a new nightly workflow that is allowed to fail
  and says why. Jobs in CI now time out after 30 minutes instead of
  hanging.
- **Links** (`docs/spec/links.md`, `core::link`): an ordinary `https`
  URL on the origin, `/s/<origin key>` for an origin and
  `/s/<origin key>/<artist id>/<release id>` for a release. The key is
  in the link, so the app reaches the origin's node directly and makes
  no HTTPS request; the same URL can later be the release's page.
  Decided by me and flagged: the path prefix `/s/`, the key in the
  path, a release named by artist id and release id (not by a manifest
  hash, so that a link survives a new version), `udp=` for a port other
  than 47800, which becomes the documented default. Parser with tests,
  including text that is not a link and a property test.
- **Not built:** anything that opens a link. A release link needs the
  origin to answer "what is this release's manifest", which is the
  catalogue protocol of ADR 0024; that comes first in the next slice,
  and needs a new build on the server.

## 2026-12-08, thirteenth session: the app on the real node, for listening

The architect asked to play the trial albums in the app, and to build
it with the protocol instead of a shortcut.

- **Catalogue protocol** (ADR 0024; `docs/spec/feeds.md`): a signed
  head (`core::feed`, signing domain `supersonic/feed/v0`), the
  catalogue body, ALPN `supersonic/feed/0`. An origin lists, per
  paired artist with a profile, the releases it holds whole and that
  are not revoked; it signs with its network key, keeps the sequence
  across restarts, and makes the list again when anything in it
  changes. A listener reads it with `Node::catalogue_of`. New wire and
  signed formats: flagged.
- **Metadata without audio:** `Node::fetch_metadata` (manifest, artist,
  revocation, cover) and `Node::artwork`.
- **The player** (`apps/desktop/player`, ADR 0027): Ogg pages and
  packets from bytes that arrive in pieces; Opus decoding; pre-skip
  and end trimming, so two tracks join with no sample between; seeking
  by the manifest's seek table with a run-up for the decoder; a queue
  to the sound device that holds back instead of stuttering when it
  runs dry. Tested without a device against what ffmpeg decodes from
  the same files: equal in count, within 1e-4 in value. Departures
  from the ADR are listed in it ("As built"); the main one is the
  decoder (libopus translated to Rust, no C build).
- **The contract on a real node** (`backend/src/real.rs`,
  `SUPERSONIC_NODE=real`): servers by link, catalogues in the library,
  release and artist pages, covers as files through Tauri's asset
  protocol, playback with fetching that follows the playhead. An
  end-to-end test runs it against a real server on loopback.
- **In the app:** a field to paste a link, a page for a server with
  "Add this server", "Servers" and "From your servers" in the library.
- **Honest limits:** nobody has heard it yet (I cannot); the sharing
  figures are zeros and pinning, pairing, publishing and identity
  answer "not connected yet" on the real node; a server's whole
  catalogue is fetched to find one release; covers are shown at full
  size (the trial's are 2 to 9 MB each); only Linux has been built.
- **New dependencies:** `unsafe-libopus` (BSD-3-Clause), `cpal`
  (Apache-2.0; needs `libasound2-dev` to build on Linux, added to CI).

## 2026-12-09, fourteenth session: the server updated; a correction on the index

- **The architect played the trial albums in the app**, from the
  server, after it was updated (with his go-ahead) to a build that
  serves its catalogue. First sound from the native player.
- Two faults he met, fixed: a server that answers without a catalogue
  was called "not answering"; a track fetched while it played was
  labelled "from this computer" once all of it had arrived.
  `supersonic catalogue <server>` prints what a server lists.
- **Correction recorded:** Supersonic runs a central index at launch.
  My record had the opposite as decided (third batch, A1), and ADR
  0024 says so; both now carry the correction. Catalogues, as built,
  stay the source of truth.
- **ADR 0028 (proposed):** the index as an aggregator whose snapshot
  is the origins' own signed catalogues plus a signed table, served as
  static files; the app verifies every catalogue and searches locally.
  Four questions for the architect (question 15). Nothing of it is
  built.
- **Question 15 decided** by the architect (index on by default; open
  listing with automatic checks; he operates it for now; logs one
  day). In ADR 0028 and the roadmap. The abuse contact an origin must
  give is a new field, not yet specified.
- **Real node:** backing an artist up (fetched whole in the
  background, also when a server lists something new), storage used,
  and a quality choice, 64 or 128 kbit/s, on the Sharing screen.
  Stopping a backup deletes nothing: there is no eviction yet.
- **The contact for notices specified** (relayed as decided earlier;
  it had not reached me): a required `mailto:` or `https://` contact
  as a second element of the catalogue body, an optional `contact`
  extension in the profile, the origin setting, and a line on the
  freeze checklist. Not built: building it changes what the trial
  server must send, so it goes with the next server update.
- **Storage limit enforced; removal on request.** Decision relayed:
  stopping a backup does not delete, the music becomes cache, evicted
  least recently played first under the limit; an explicit "Remove
  from this computer" for a release and for an artist. Built so: the
  node gained `remove_audio` (audio and copies go, manifests and cover
  stay; refused where the node is the release's source), the app
  keeps when each release was last played and makes room. The limits
  on uploading are still not connected, and changing them is refused.
  Not counted yet: parts of tracks and covers.
- **Change of approach** (architect): build the whole product surface
  on the real node, choose UI defaults myself and list them in
  `docs/ux-defaults.md`. Screens asked for. Shell: Listen/Studio
  switch, sidebar, search, player bar, first run (welcome, starter
  servers, how much you carry: Light / Regular / Supporter), empty,
  offline and error states. Listen: Front Page, Browse, Search, Artist
  page, Server page, Release page (play, keep, lyrics, credits, note,
  share link, report), Shelf, Playlists with shuffle, Queue and Now
  Playing, Follows. You: sharing settings and figures, filters and
  blocks, playback and appearance, language (English, structured for
  Finnish). Studio: Artist Pass (create, 12 words, rotate, recover),
  Profile, New release, Catalogue, Your server and mirrors, Stats.
  To try as defaults: Keep as the main gesture; playback stops at the
  end of an album and suggests what next.
- **First of those built:** Keep (a release on the shelf, fetched
  whole, protected from eviction), "Recently played", and search over
  everything known locally, with a search box in the sidebar.

## 2026-12-10, fifteenth session: inventory, the pilot order, discovery begun

- A status inventory of the whole product was given to the architect
  (not kept as a file; the tables are in the conversation). Five gaps
  to a pilot, estimated at 26 to 36 sessions.
- **Order for the pilot** recorded in the roadmap: discovery, transfer
  layer, packaging, safety, Studio. Artists are onboarded by hand for
  the pilot; BIP-39 words must exist before a real identity.
- **Built:** following artists, and the Front page as the first
  screen. A followed artist's own servers are asked for news. That
  last part has no test of its own: nothing in the test set-up has an
  artist on a server the listener does not follow.
- **A larger hosting brief was put to me first; I argued for a small
  slice** (most of it answers problems a hand-run pilot does not
  have, and parts would be built twice across the transfer layer).
  The architect replaced it with the "walk the whole pipeline" slice,
  recorded in the roadmap.
- **ADR 0029** (accepted, design only): roles, the release finds a
  home, no open servers, operators manage from the app and Supersonic
  has no way in; invites and trusted memberships now, approvals and
  applications later.
- **Twelve recovery words built** (`core::recovery_words`, spec
  `identity.md` section 8, vectors). My choices, flagged: the words
  are BIP-39's encoding of 128 bits, but the key is derived with
  BLAKE3 under our own context, with no PBKDF2 and no passphrase; and
  the format is declared unchangeable. New dependency: `bip39` (the
  word list and checksum). `keygen` prints the words; `recover` reads
  them, and still reads the old 64 hex characters. Tried by hand with
  a test identity: made, recovered with its words, wrong words
  refused.
- **Recovery words accepted as built** by the architect; SLIP-0010
  (A6) is dropped and the records say so. The warning that these are
  not crypto wallet words is in `keygen`'s output and on the app's
  backup sheet. The derivation was already domain-separated and has
  vectors; the context is `supersonic.zone/recovery-key/v0`.
- **The server profile built:** name, description and contact for
  notices, signed in the catalogue, set with `supersonic origin
  --name --contact --description` (or the environment), kept in
  `server-profile`, shown on the server's page in the app with the
  server's address beside its name. **Changed from what I specified
  yesterday, flagged:** a server without a contact still serves its
  catalogue (in the old one-element form) and simply is not listed by
  an index, instead of listing nothing. A wire format: the catalogue
  body's optional second element.
- The architect will walk the whole loop on the fresh server himself;
  I test locally and hand over.
- **Operator pairing and invites built, server side and command
  line** (`spec/origin.md` 7). One-time operator code printed by
  `supersonic origin` (a day, one app, five wrong tries in all);
  `supersonic operator reset` beside the running service; operator
  requests: set profile, make/list/revoke invites, overview; an artist
  joins with `supersonic join`, which pairs as a code does. Kept on
  disk (`operators`, `invites` with token hashes only, `admin.log`).
  Tried by hand with three local processes as well as in tests.
  **Wire formats flagged** (not signed): tags 16 to 22 on the origin
  stream, the larger answer limit there (64 KiB), the invite link.
  **Security-relevant defaults chosen:** an operator's app stops
  rotating its network key; the operator is a bare network key with no
  second factor; a used invite cannot be revoked (member removal is
  not built); quotas are recorded but not enforced; the overview has
  no storage, traffic or health figures yet.
- A publish screen test failed once in CI (push run; the pull-request run of the same commit passed). Cause, found by reading and not reproduced here: the test advanced the fake clock right after clicking Publish, without waiting for the app to have asked the node, so the clock could pass the server-away window first. Both places now wait for the stages list, as the first test already did. 6 of 6 on one core.
- **"Run a server" in the app, on the real node:** pair as operator
  (link or printed address, and the code), the server's name,
  description and contact, invites (make, copy link once, list,
  revoke), hosted artists with stored releases and bytes, software
  version and uptime. Six commands (49 in all) and two new errors in
  the contract. Tested through the app's real node against a local
  server, and as a screen against the mock. **Not seen by me in a
  window.** Not built: storage, traffic and health figures; removing
  an artist; several operators or devices; the admin log in the app.
- **An artist in the app, on the real node:** create the identity
  (keys made on the computer; twelve words kept owner-readable until
  three are given back, then deleted), and join a server with an
  invite link. The joined server is followed and listed in the
  artist's profile. One new command, `join_server` (50). Tested
  through the real node against a local server and operator. **Not
  built:** leaving a server; pairing by code in the app.
- **Publishing from a folder in the app, on the real node:** a folder
  is read as a draft (tags, order, cover file or embedded picture),
  drafts survive a restart, and publishing encodes, signs and pushes
  with progress, waiting until the server holds the release. One new
  command, `read_folder` (51). **The whole pipeline passes in one
  local test** (`an_album_is_published_from_a_folder_…`): operator's
  server, invite, artist made in the app, album from a folder, a
  listener who has only the server's link sees it on the Front page
  and gets the audio from the server. Needs ffmpeg on the artist's
  computer. **Found while testing:** a release published "now" is
  dated by the artist's clock; a server whose clock is behind does not
  serve it until its own clock gets there. **Not built:** release
  note (a new signed field: needs the architect), cancelling a
  publish, status per server beyond "your server holds N releases".
- **Installer, for the operator flow:** `deploy/install.sh` works down
  a pipe (fetches its service files from the same release, checked),
  asks the server's name and contact, and ends by printing the server
  address and the operator code for the app; `supersonic-operator-reset`
  on the server. If a release key is set (`RELEASE_KEY` in the script)
  the installer and the daily update verify `SHA256SUMS.minisig` with
  minisign and refuse otherwise. `supersonic origin` prints the
  server's link. The name and contact from the installer count only
  until the server has a profile, so that a restart does not undo what
  the operator set from the app. **Run only against stand-ins for
  systemd in a local container; the signature path has not been run at
  all** (no key, no minisign here). **Deferred** as not serving the
  goal of walking the loop: default-deny firewall, SSH key-only,
  unattended upgrades, swap, free-disk floor, traffic cap.
- **Question 16 answered (architect, 2026-12-10):** artist voice as
  real fields, all optional, before the freeze (profile: bio, photo,
  gigs, and the support links widened to one list of label, URL and
  kind; release: a note); releases signed by hand with an offline
  minisign key; `v0.1.0-alpha.1` as a pre-release now; hardening on by
  default without lockouts, with time sync.
- **Hardening in the installer, on by default:** ufw on and closed to
  all but SSH (every port sshd listens on, and the one this session
  came in by) and the server's UDP port; SSH passwords off only if a
  key is installed for the account running it, checked with sshd's own
  test and undone if that fails; unattended security updates with a
  04:00 restart; time sync turned on and reported; 1 GB of swap under
  2 GB of memory. Opt-outs: `--no-firewall`, `--keep-ssh-passwords`,
  `--no-system-updates`, `--no-swap`. **Run against stand-ins only**
  (a container with fake ufw, sshd, apt and systemctl). Still not
  built: a free-disk floor, a traffic cap.
- `docs/releasing.md`: the key, the steps, what a signature means.
- **A second racing screen test, found by CI:** the search test read
  the page as soon as the release list appeared, which can be the
  answer to the first letters typed ("s" finds artists too), kept on
  screen until the whole word's answer is in. The test now waits for
  the artists to go. The app is right as it is. Cause found by
  reading; not reproduced here (three runs on one core passed after
  the change, and I did not see it fail before it).
- **`v0.1.0-alpha.1` tagged and published as a pre-release** (asked
  for by the architect). Its files match their checksums; the
  one-line installer was run from GitHub inside a local container with
  stand-ins for systemd, and installed the binary and the unit files.
  Not signed (no key yet). The binary says `supersonic 0.0.0`: the
  crate version was never set.
- **Artist voice in the signed formats** (core only; nothing shows or
  edits it yet). Profile keys 16 `about`, 17 `photo`, 18 `gigs`; a
  link's `kind`; `support_links` is `links`, up to 16; manifest key
  16 `note`. Empty is written by absence, so a profile or manifest
  without them has the bytes it had before, and old stores still
  read. **Flagged:** the profile size limit went from 16 to 48 KiB
  (the largest the field limits allow is 37.6 KiB); a server running
  older software refuses a profile or release that uses the new
  fields (unknown keys are rejected), so servers update before
  artists use them. A gig's day is text, `YYYY-MM-DD`, not a moment:
  a gig happens on a day where it is. The photo's transport is not
  built. "Made with" (a self-label) was raised and is not decided:
  not built.
- **Artist voice in the app** (no photo). Contract: `get_artist_page`,
  `set_artist_page` (53 commands), `ArtistPage`, `Gig`, a link's
  `kind`, `ArtistDetails.gigs`, `DraftInput.note`. Real node: the page
  is read from and signed into the profile (`Node::set_presentation`);
  a release's note goes into the manifest and comes back as
  `linerNotes`; a listener's artist page has the text, the links by
  kind and the gigs still to come. Screens: "Your page" in Studio, a
  note field on Publish, "Live" and two groups of links on the artist
  page. The end-to-end test now carries a page and a note from the
  artist's app through the server to a listener. Defaults 80 to 87.
  **Not seen in a window.** Not built: the photo; a screen test of the
  note field (the backend test covers it).
