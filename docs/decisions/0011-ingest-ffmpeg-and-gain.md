# 0011 — Ingest with ffmpeg; gain reference −23 LUFS

- **Status:** accepted
- **Date:** 2026-12-07
- **Milestone:** M2

## Context

Ingest turns a lossless master (WAV, FLAC) into Opus in Ogg at 64 and
128 kbit/s and measures loudness. The brief: EBU R128 gain is stored, the
audio is never re-mastered.

## Decision

- Ingest runs the `ffmpeg` and `ffprobe` programs as subprocesses. ffmpeg
  must be built with libopus. This is a **runtime dependency of the artist
  tools only**; `core`, `net` and `node` do not need it, and listeners never
  encode.
- Before doing anything, ingest checks that the tools exist and that the
  libopus encoder is available, and otherwise fails with a message that says
  what is missing and how to install it.
- Encoding: first audio stream only, 48 kHz, `libopus`, VBR, `-application
  audio`, all source metadata stripped, bit-exact muxer flags so the output
  does not embed the encoder build or a random stream serial.
- Loudness is integrated loudness measured with ffmpeg's `loudnorm` filter
  in analysis mode (EBU R128). The manifest stores
  `gain_centi_db = round((−23.0 − measured) × 100)`: the gain a player
  applies to reach **−23 LUFS**, the R128 reference. Players wanting a
  different target add a constant offset. The audio itself is not changed.
- CI installs ffmpeg. Without ffmpeg the ingest tests skip with a printed
  notice rather than fail, so `core` work does not need it locally.

## Alternatives

- **Link libopus/libav (FFI)** — no external program, but C build
  dependencies in every build and `unsafe` in our tree.
- **Pure-Rust encoder** — none is mature for Opus encoding.
- **−18 or −14 LUFS reference** — common streaming targets, but a stored
  gain relative to the R128 reference is the standard meaning (as in
  `R128_TRACK_GAIN`), and the player offset covers the rest.

## Consequences

- The same master encoded with different ffmpeg/libopus versions gives
  different bytes and therefore a different rendition root. That is fine:
  the root is fixed when the artist signs, and nobody re-encodes afterwards.
- True-peak is not measured or stored yet; a positive gain could clip on
  quiet masters. Open question for the player (M5).
