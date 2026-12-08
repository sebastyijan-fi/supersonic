# 0027 — Playback in the desktop app: native, in Rust

- **Status:** accepted by the architect, 2026-12-08. **Built**
  (`apps/desktop/player`), with the departures listed under "As
  built". Nobody has listened to it yet.
- **Date:** 2026-12-08
- **Milestone:** the desktop app on the real node (roadmap, step 2b)
- **Builds on:** ADR 0019 (the app on a contract), ADR 0020 (fetching a
  track as it plays)

## Context

The app has to play a track while the node is still fetching it. The
node can already do the fetching part: a window ahead of the playhead,
and `read_track` gives verified bytes of whatever range is here.

The architect's constraint: **no loopback TCP or HTTP server on the
desktop.** A web page in any browser on the machine can reach such a
server (DNS rebinding), and it would be handing out the user's music
and, by what it serves, their listening.

Two routes were allowed:

1. the webview's `<audio>` element, fed by a Tauri custom URI scheme
   that answers byte-range requests from the node;
2. native playback in Rust: decode Ogg Opus, send samples to the
   sound device.

## Decision

**Route 2: native playback.** The webview shows the player and sends
commands; it never touches audio.

- **Container:** the `ogg` crate (pure Rust).
- **Decoder:** libopus, the reference decoder, through the `opus`
  crate. Pre-skip and end trimming by the Ogg Opus rules (RFC 7845),
  so that tracks join without a gap or a click.
- **Output:** `cpal` (ALSA on Linux, CoreAudio, WASAPI), at 48 kHz, the
  rate Opus decodes to; resampled only if the device refuses 48 kHz.
- **Media keys and "now playing":** `souvlaki` (MPRIS, the Windows
  media controls, macOS's Now Playing). After playback itself works.
- **Where it lives:** a small crate of its own beside the app's
  backend, with the sound device behind a trait, so that everything
  but the device is tested without one: demuxing, decoding, trimming,
  gapless joins, seeking, running dry and catching up.
- **Feeding it:** the player asks the node for the bytes it needs next
  (`read_track`) and tells the node where the playhead is; the node
  fetches ahead as ADR 0020 describes. When the bytes are not here yet
  the player waits and the app shows "loading"; it never plays
  silence in the middle of a track as if it were music.
- **Seeking:** to a byte offset from the manifest's seek table (every
  10 seconds, ADR 0018), then decoding forward to the exact sample. One
  round trip to a source if that part is not here.
- **Volume and the loudness rule** (ADR 0018: album gain in album
  order, track gain otherwise, never above -1 dBTP) are applied to the
  samples by the player.

## Why not the webview

| | Webview `<audio>` and a custom scheme | Native |
|---|---|---|
| Gapless albums | No: `<audio>` has no sample-accurate handover between two files | Yes |
| Ogg Opus everywhere | Not on macOS before 15.4 (Safari 18.4); on Linux only if the GStreamer Opus plugin is installed | Yes, the decoder ships in the app |
| Playing while fetching | The scheme handler must behave like an HTTP server (ranges, lengths, a request that waits for bytes that have not arrived); I expect media elements over custom schemes to behave differently in each webview, and have not tried it | The player reads what it needs and waits |
| Seeking | The webview decides what to request | The seek table, exactly |
| Loudness rule | Needs Web Audio on top | A multiplication |
| Media keys | Whatever each webview does | One crate, three systems |
| New dependencies | None | Four crates, one of them C (libopus) |
| Builds on a bare Linux machine | Yes | Needs the ALSA development package |

The first two rows decide it. A music app whose albums click between
tracks, and which plays nothing on a two-year-old Mac, is not one. The
third row is where the bugs would be, and they would differ per
platform.

## What this costs

- **Dependencies** (the architect named this route, so I take it as
  allowed; listed so that it is checked): `ogg`, `opus` (bindings to the C library
  libopus; whether it is built from source with the app or taken from
  the system is to be settled when it is added, and I prefer built in),
  `cpal`, later `souvlaki`. All four are the usual choices for what they do.
  `symphonia`, the usual pure-Rust decoder, has no Opus decoder of its
  own; the pure-Rust Opus decoders on crates.io are young (versions
  0.1 and 0.2). libopus is what everything else uses.
- **Building on Linux needs `libasound2-dev`** (ALSA's headers), in CI
  and on a developer's machine. It is one more package beside the
  webview libraries CI installs already.
- **An audio thread** in the app's process, with a lock-free queue
  between it and the decoder. The usual shape; `cpal` gives the
  callback.
- **I cannot hear.** Everything up to the samples is tested by
  comparison with what ffmpeg decodes from the same file. That a
  device makes sound, and that it sounds right, is for a person to
  check.

## As built (2026-12-08)

Departures from the decision above, the builder's, for the architect
to check:

- **The decoder is `unsafe-libopus`**: libopus 1.3.1 translated to
  Rust by c2rust, not the C library through the `opus` crate. The C
  library needs CMake or the system's development package to build,
  on every developer's machine and every platform; this needs
  nothing. It is the same code, so the same output, and the tests
  compare it with ffmpeg's libopus sample by sample. It is one
  person's translation and holds a great deal of `unsafe`; the
  decoder sits behind one small file (`opus.rs`), and going to the C
  library is a change to that file.
- **The Ogg reader is our own** (`ogg.rs`, about 150 lines), not the
  `ogg` crate: it has to take bytes that arrive in pieces and start
  in the middle of a file, which is most of what it does.
- **No resampling.** A sound output that cannot do 48 kHz is refused
  with a message. Not met so far.
- **No media keys** (`souvlaki`) yet.
- The queue between decoder and device is a small lock-free ring of
  our own instead of a crate.

## What a person has to listen for

I cannot hear, so the pull request that adds playback carries this
list for the architect, and it is kept here:

1. **Gapless:** an album whose tracks run into each other plays
   through a track change with no gap, click or repeated moment.
2. **Seek:** forwards and backwards, into a part not yet fetched and
   into one that is; sound resumes at the place shown.
3. **Pause and resume:** resumes exactly where it stopped, also after
   minutes.
4. **Track change:** next, previous, and choosing another track while
   one plays; no burst of the old track.
5. **Volume:** from silent to full without steps or distortion; the
   same loudness between tracks of one album, and a comparable one
   between albums.
6. **Both bitrates:** 64 and 128 kbit/s both play, and the smaller one
   sounds like the same music.
7. **Running dry:** with the network cut in the middle of a track not
   yet fetched, playback stops and says it is loading; it carries on
   by itself when the network is back.

## Alternatives

- **Route 1**, above.
- **A loopback HTTP server.** Ruled out by the architect, for good
  reason. (It is still the plan on mobile, ADR-to-come, where the
  native players need a URL; there it gets a random port, a token and a
  Host check.)
- **Decode to WAV and hand the webview a blob.** No streaming, no
  playing while fetching, memory for a whole track at a time.
- **GStreamer directly.** A large system dependency on every platform,
  for one codec.

## Consequences

- The contract's playback methods (ADR 0019) stay as they are: play,
  pause, seek, next, volume, and events for position and state. The
  frontend does not change for this.
- The same player serves a later `supersonic play` on the command
  line.
- Mobile does not use this: there the system's player is the right
  thing (roadmap, C17).
