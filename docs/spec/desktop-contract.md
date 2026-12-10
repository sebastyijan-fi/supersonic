# The desktop contract

**This is not protocol.** It is the boundary between the desktop app's
UI and the node behind it, on one machine, inside one program. It may
change whenever the app needs it to, with no versioning and no
compatibility promise. Nothing here is seen by another peer.

It exists so that the UI can be built against a stable shape while the
node behind it changes: first a mock, later the real node.

## Where it lives

| What | Where |
|---|---|
| The types and the `Node` trait (the source of truth) | `apps/desktop/backend/src/contract.rs` |
| A node that is not there | `apps/desktop/backend/src/mock.rs` |
| The app's commands, one per method | `apps/desktop/src-tauri/src/commands.rs` |
| The TypeScript twin, generated, never edited | `packages/client-core/src/generated/bindings.ts` |
| The interface every app codes against | `packages/client-core/src/client.ts` (`NodeClient`) |

The TypeScript file is generated from the Rust with tauri-specta. A test
(`apps/desktop/src-tauri/tests/bindings.rs`) fails when the copy in the
repository is not what the Rust would generate; regenerate it with
`UPDATE_BINDINGS=1 cargo test -p supersonic-desktop --test bindings`.

## Conventions

- Everything crosses as JSON. Field names are camelCase on the wire and
  in TypeScript, snake_case in Rust.
- Byte counts and times are whole numbers. Times are seconds since 1970,
  UTC; durations and positions are milliseconds; times of day are
  minutes after midnight, local time. They cross as JSON numbers, exact
  up to 2^53.
- Identifiers (`ArtistId`, `ReleaseId`, `DraftId`) are opaque text.
- Artwork is given as something an `<img>` can show.
- A command answers at once. Anything that takes time (a fetch, a
  publish) reports through events.
- A command that fails rejects with a `NodeError`: an object with a
  `kind` and, for some kinds, details.
- The node checks everything it is given. Checks in the UI
  (`packages/client-core/src/validation.ts`) only save a round trip and
  must never be stricter than the node's.

## Commands

| Area | Command | Arguments | Answers |
|---|---|---|---|
| Library | `get_library` | | `Library`: own releases, pinned artists, other releases held, every known artist, followed servers and what they list |
| | `get_release` | `releaseId` | `ReleaseDetails`: tracks, credits, the artist's description and liner notes, support links, the artist's other releases |
| | `get_artist` | `artistId` | `ArtistDetails`: bio, links (each with a `kind`: `support`, `social`, `other`), `gigs` still to come (soonest first; one is kept until the day after its day, in UTC), every known release, newest first |
| Playback | `play` | `releaseId`, `trackIndex` | `PlaybackState` |
| | `pause`, `resume` | | `PlaybackState` |
| | `seek` | `positionMs` | `PlaybackState` |
| | `next_track`, `previous_track` | | `PlaybackState` |
| | `set_volume` | `volume` (0 to 100) | `PlaybackState` |
| | `get_playback` | | `PlaybackState` |
| Links and servers (`links.md`) | `open_link` | `link` | `Opened`: a release's id, or a server and what it lists |
| | `add_server` | `link` | `ServerDetails` |
| | `get_servers` | | every followed server, as `ServerSummary` |
| | `get_server` | `id` | `ServerDetails` |
| | `remove_server` | `id` | nothing |
| Pinning | `pin_artist`, `unpin_artist` | `artistId` | `ArtistSummary` |
| Following | `follow_artist`, `unfollow_artist` | `artistId` | `ArtistSummary` |
| | `get_front_page` | | `FrontPage` |
| Keeping | `keep_release`, `unkeep_release` | `releaseId` | `ReleaseSummary` |
| Search | `search` | `query` | `SearchResults` |
| Removing | `remove_release` | `releaseId` | `ReleaseSummary` |
| | `remove_artist` | `artistId` | `ArtistSummary` |
| Publishing | `create_draft` | `input` (`DraftInput`) | `Draft` |
| | `update_draft` | `draftId`, `input` | `Draft` |
| | `validate_draft` | `draftId` | `Validation` |
| | `publish_draft` | `draftId` | nothing; progress comes as events |
| | `discard_draft` | `draftId` | nothing |
| Origin | `pair_origin` | `code` | `OriginStatus` |
| | `join_server` | `invite` | `OriginStatus` |
| Publishing | `read_folder` | `path` | `FolderDraft` |
| | `unpair_origin` | | `OriginStatus` |
| | `get_origin_status` | | `OriginStatus` |
| Sharing | `get_sharing_limits` | | `SharingLimits` |
| | `set_sharing_limits` | `limits` | `SharingLimits` |
| | `get_sharing_usage` | | `SharingUsage` |
| Quality | `get_quality` | | `Quality` (`standard`: 128 kbit/s, `dataSaver`: 64) |
| | `set_quality` | `quality` | `Quality` |
| Running a server | `get_operated_servers` | | `OperatedServer[]` |
| | `pair_operator` | `address`, `code` | `OperatedServer` |
| | `get_operator_overview` | `serverId` | `OperatorOverview` |
| | `set_server_profile` | `serverId`, `profile` | `OperatorOverview` |
| | `create_invite` | `serverId`, `note`, `days` | `NewInvite` |
| | `revoke_invite` | `serverId`, `inviteId` | `OperatorOverview` |
| | `get_artist_page` | | `ArtistPage`: what the artist says of themselves, to edit: `about`, `links`, `gigs` (past ones included) |
| | `set_artist_page` | `page` | `ArtistPage` as kept |
| Identity | `get_identity` | | `IdentityStatus` |
| | `create_identity` | `name` | `IdentityStatus` |
| | `export_recovery_backup` | | `RecoveryBackup` |
| | `confirm_recovery_backup` | `words` | `IdentityStatus` |

`pause` and `resume` are two commands, not a toggle, so that a command
means the same whatever the player was doing when it arrived.

### Rules the node keeps

- **Publishing needs a backed-up identity.** `create_draft` and
  `publish_draft` fail with `noIdentity` when there is no artist
  identity and with `backupRequired` until `confirm_recovery_backup` has
  succeeded.
- **The recovery key is shown until it is backed up, and never again.**
  `export_recovery_backup` works only between `create_identity` and a
  successful `confirm_recovery_backup`. The backup names three word
  positions; the confirmation gives those three words. The UI must not
  store the backup anywhere.
- **Keys stay on the machine.** No command returns a signing key, and
  nothing sent to an origin contains one.
- **A draft is a list of files and what to call them.** The order of
  `tracks` is the track order. `releaseAt` absent means "now".
  `validate_draft` returns every problem with the field it is about
  (`title`, `artwork`, `releaseAt`, `origin`, `tracks`, `tracks.N`) and a
  severity: an `error` refuses publishing, a `warning` does not.
- **Publishing needs a paired origin.** No paired origin is an error. A
  paired origin that does not answer is a warning at validation, and
  fails the publish in its `pushing` stage with `originOffline`. A
  failed publish releases nothing and keeps the draft.
- **What an artist wrote is untrusted.** Descriptions, liner notes and
  bios are shown as plain text. A support link's address is the
  artist's choice: the UI offers only `https` addresses
  (`safeUrl` in client-core), and opens them in the user's browser, never
  inside the app.
- **Limits are checked.** At least 1 GB of storage; quiet hours need two
  different times and may cross midnight.

## Events

One event, `emitted`, carries a `NodeEvent`: `{ "type": …, "data": … }`.

| Type | Data | When |
|---|---|---|
| `playback` | `PlaybackState` | On every change, and about once a second while playing |
| `fetch` | `FetchProgress`: bytes done and in all, the source, how many peers | While a track is being fetched |
| `origin` | `OriginStatus` | When the origin comes or goes, is paired or unpaired |
| `sharing` | `SharingUsage` | Every couple of seconds, and when limits change |
| `publishProgress` | `PublishProgress`: stage and percent; the release's id at `done` | While publishing |
| `publishFailed` | `PublishFailed`: stage and `NodeError` | When a publish stops |
| `libraryChanged` | | When the library should be asked for again |

Publishing goes through `encoding`, `hashing`, `signing`, `pushing` and
ends in `done`.

A `Source` is `device` (it was here already), `peer` (other listeners'
devices) or `origin` (the artist's own server). `PlaybackState.source`
says where the audio of the playing track is coming from right now.

## The mock, and the switch to the real node

`SUPERSONIC_NODE` chooses the node the app runs on: `mock` (the default)
or `real`.

**The real node is for listening** (`backend/src/real.rs`). It keeps
its data in `SUPERSONIC_DATA_DIR`, or `supersonic` in the user's data
directory. Built: following servers by link, their catalogues in the
library, release and artist pages with covers, playback (fetched
as it plays, decoded by `apps/desktop/player`, ADR 0027), backing an
artist up, and the quality choice.

- **Backing up** (`pin_artist`): everything of the artist that is out
  is fetched whole, in the quality chosen, at once and whenever a
  followed server lists something new of theirs (looked over every
  minute). The list is the file `backed-up` in the data directory.
  `unpin_artist` stops that and deletes nothing (decided
  2026-12-09): the music becomes ordinary cache.
- **Being an artist** (`backend/src/real/studio.rs`).
  `create_identity` makes the keys here and nowhere else: the signing
  key is kept by the node, the recovery key is twelve words
  (`identity.md`, section 8). `export_recovery_backup` shows them, with
  three places (`checkPositions`, the same each time) to ask back;
  `confirm_recovery_backup` with those three words deletes the kept
  copy, after which `export_recovery_backup` answers `busy`. The QR
  payload is the twelve words as text.
  `set_artist_page` (2026-12-10) signs a new profile with the page
  and sends it to the artist's servers; a server that is away gets it
  later. Everything in a page is optional. `noIdentity` without an
  artist; `invalid` with a problem per field (`about`, `links`,
  `links.N.label`, `links.N.url`, `gigs`, `gigs.N.date`, `.venue`,
  `.city`, `.url`) for what the profile could not hold or the app
  would not open: addresses must begin with `https://`. The photo is
  not in the page yet. A draft's `note` (at most 2,048 bytes) becomes
  the manifest's note and is what `get_release` gives as `linerNotes`;
  `description` is still always absent on the real node.
  `join_server` takes an invite link (`links.md`, 4a): `noIdentity`
  without an artist, `backupRequired` before the words are confirmed,
  `notALink` for anything else than an invite, `badInvite` if the
  server refuses it, `originOffline` if it does not answer (the invite
  is then not used up). On success the device is paired as by a code,
  the artist's profile lists the server, the server is followed, and
  its link (never the token) is kept in the file `joined`.
  `get_origin_status` is what the server last answered; it is asked
  once a minute, and a change is an `origin` event. `releasesServed`
  is how many releases it holds whole; traffic is always 0 (servers do
  not count it yet). **Not on the real node:** `pair_origin` (a code
  names no server: `busy`, with words saying so) and `unpair_origin`
  (changes nothing).
- **Publishing** (`backend/src/real/publish.rs`). Needs `ffmpeg` and
  `ffprobe` with libopus on the artist's computer (ADR 0011); a draft
  says so in words if they are missing.
  - `read_folder` reads one folder (not folders inside it): lossless
    files are the tracks, ordered by their disc and track tags, then
    by name; titles from the title tag, else the file name without a
    leading track number; the release's title from the album tag if
    the tracks agree, else the folder's name; the cover is an image
    called cover, folder, front or artwork, else the only image, else
    the picture embedded in the first track that has one (written to
    the app's work folder). Lossy files are named in `lossy` and left
    out. Tags are untrusted text: control characters are dropped and
    titles cut to 256 bytes. Nothing is kept: it fills the form.
  - Drafts are kept in `drafts.json` and survive a restart.
    `validate_draft` adds to the checks every node makes: files that
    are gone, missing tools, no server joined (error), server silent
    (warning).
  - `publish_draft` starts a job and answers at once; the job says
    where it is with `publishProgress`. **Encoding**: each track to
    Opus 64k and 128k with its loudness, then the album's.
    **Hashing**: the cover. **Signing**: the manifest is signed here
    with the artist's key and the release stored on this computer.
    **Pushing**: the artist's server is told, fetches from this
    computer, and the job waits until it holds everything (30 minutes
    at most; a server silent for 20 seconds has gone away). **Done**
    carries the release's id; the draft is gone.
  - The release id comes from the artist and the title, as on the
    command line: publishing a title again is the next version of the
    same release.
  - A publish that fails while pushing has signed already. The draft
    is kept and remembers the manifest: publishing it again unchanged
    only sends. Changed, it signs the next version.
  - "As soon as it is published" is dated by this computer's clock at
    signing. A server whose clock is behind serves it once its own
    clock gets there.
  - Not built: a release note (it would be a new signed field), and
    cancelling a publish.
- **Running a server** (`spec/origin.md`, section 7). `pair_operator`
  takes the server's link or the address it printed
  (`<key>@<ip>:<port>`) and the operator code; the code goes only to
  the server whose key is in that address. A wrong code is
  `pairingRejected`. The servers this app runs are kept in the file
  `operated` in its data directory, and from the first one on the
  node keeps its network key. `get_operator_overview` asks the server
  each time (it is not cached by the node): `originOffline` if it does
  not answer, `notOperator` if the operators were reset on the server.
  `set_server_profile` takes the contact as typed (a bare address
  becomes `mailto:`) and answers `invalid` with a problem on `contact`
  or `name`. `create_invite` answers the link **once**
  (`<server link>#invite=<token>`); neither the node nor the server
  keeps it. `revoke_invite` on a used or unknown invite is
  `badInvite`. Two new errors: `notOperator`, `badInvite`.
- **A server's page** (`ServerDetails`) carries what the server says
  of itself: `description` and `contact`, and `address`, the host of
  its link. `ServerSummary.name` is the server's own name where it
  gives one, otherwise the host; the address is always shown beside
  it, because a name is only a claim.
- **Following** (`follow_artist`; the file `followed`): the artist's
  releases show first on the front page, and their own servers, as
  their profile names them, are asked for their catalogue at every
  refresh, also where the user follows none of those servers. Backing
  an artist up counts as following. `get_front_page` gives, at most
  24 each: releases out by artists followed, newest first; releases
  out that followed servers list by anybody else; and what is
  announced, soonest first.
- **Keep** (`keep_release`): the release goes on the shelf
  (`Library.kept_releases`, `ReleaseSummary.kept`), is fetched whole
  like a backup, and is protected. The list is the file `kept`.
  `unkeep_release` deletes nothing. `Library.recent_releases` is what
  was played lately and is still here.
- **Search** (`search`) is over what this device knows: artists,
  servers, and the verified manifests of releases (titles, track
  titles, names in credits). Every word of the query must be in the
  text, whatever the case; at most 20 results of each kind. It is
  plain matching in memory; the full-text store comes with the index
  (ADR 0028). Nothing typed leaves the device.
- **The storage limit is kept to.** What is here is either protected
  (kept; of an artist backed up; the release playing; the user's own)
  or cache. When the cache puts the device over the limit, the release
  that has gone unplayed longest is removed, and so on until it fits
  (`played` in the data directory keeps when each was last played;
  never played counts as oldest). It is looked at when something
  starts playing, after each backup fetch, when the limit changes, and
  every minute, so the device can be over by about what one play
  fetched. If what is protected is alone over the limit it stays, and
  nothing more is fetched for backing up; playing still works. The
  limit is at least 1 GB and is kept in the file `storage-limit`.
- **Remove from this computer** (`remove_release`, `remove_artist`)
  deletes audio at once. The release stays known and listed, with its
  cover, and playing it fetches it again. A single release of an
  artist backed up is refused; removing the artist ends the backup
  too. The user's own releases are refused.
- **Quality** applies from the next track started and is kept in the
  file `quality`. "Held" always means: in the quality chosen. What is
  here in the other one stays on disk and shows as not held.
- **Storage used** counts whole tracks, in both qualities. Parts of
  tracks and covers are not counted yet, for the figure or the limit.

Not built, and answered with an error that says so: publishing and
identity (the command line does those), pairing, and the limits on
uploading (changing one is refused, not accepted and ignored);
uploads and connected devices show as zero. Covers reach the webview as files
through Tauri's asset protocol, limited to the covers folder; nothing
listens on a port.


`SUPERSONIC_MOCK_START` is `artist` (an identity, a paired origin, two
releases out; the default) or `listener` (none of those).

The mock has a few releases with cover art, two pinned artists, a fake
origin that is silent for ten seconds of every minute, fake peers, fetch
progress, and a publish that takes about seven seconds. Its time passes
only when it is told to, which is what makes the tests exact. A pairing
code is two groups of four letters or digits; `0000-0000` is refused.
Its recovery words are fixed and are not a key.

## The bridge

`supersonic-desktop-bridge` serves a mock node over HTTP on 127.0.0.1,
for the two places that have no app around the page: the frontend tests
and a plain browser. **It must never ship**: a local HTTP server in a
desktop app can be reached from web pages, by DNS rebinding if not
directly.

- It is built only with the cargo feature `test-bridge` of
  `apps/desktop/backend`: off by default, not enabled by the app, and a
  compile error in a release build. CI proves a release build of the app
  does not contain it (`scripts/check-no-test-bridge.sh`).
- It listens on 127.0.0.1 only, on a port the system picks.
- It makes a random token for each run and prints it with its address.
  Every request must carry the token in `X-Bridge-Token` and name this
  address in `Host`; anything else gets 403.

- `POST /invoke` with `{"cmd": …, "args": {…}}` answers `{"ok": …}` or
  `{"error": …}`. Names and arguments are those of the table above.
- `GET /events?after=N` answers `{"next": M, "events": […]}`.
- `POST /advance` with `{"ms": …}` lets time pass, when started with
  `--manual-clock`.

The page side (`apps/desktop/src/dev/bridge.ts`) puts this under Tauri's
own test hooks, so the page runs the same generated bindings either way.
