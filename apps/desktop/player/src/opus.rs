//! The Opus decoder: libopus, as transpiled to Rust (`unsafe-libopus`).
//! The only unsafe code of the player is in this file.
#![allow(unsafe_code)]

use std::ptr::NonNull;

use unsafe_libopus::{opus_decode_float, opus_decoder_create, opus_decoder_destroy, OpusDecoder};

/// The rate Opus decodes to.
pub const RATE: u32 = 48_000;
/// The most samples per channel one packet decodes to: 120 ms.
pub const MAX_FRAME: usize = 5760;

/// A decoder for one stream of one or two channels.
pub struct Decoder {
    raw: NonNull<OpusDecoder>,
    channels: usize,
}

// The decoder owns its state and nothing else points at it.
unsafe impl Send for Decoder {}

/// A packet the decoder would not take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadPacket;

impl Decoder {
    /// A decoder for `channels` channels (1 or 2). `None` for any other
    /// number.
    pub fn new(channels: usize) -> Option<Self> {
        if !(1..=2).contains(&channels) {
            return None;
        }
        let mut error = 0;
        // SAFETY: the arguments are in range; the function returns null
        // or a decoder this value then owns.
        let raw = unsafe { opus_decoder_create(RATE as i32, channels as i32, &mut error) };
        NonNull::new(raw).map(|raw| Self { raw, channels })
    }

    /// How many channels.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Decodes one packet and appends its samples, interleaved, to `out`.
    /// Returns how many samples per channel there were.
    pub fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Result<usize, BadPacket> {
        let Ok(length) = i32::try_from(packet.len()) else {
            return Err(BadPacket);
        };
        if packet.is_empty() {
            return Err(BadPacket);
        }
        let before = out.len();
        out.resize(before + MAX_FRAME * self.channels, 0.0);
        // SAFETY: `raw` is a live decoder for `channels` channels; the
        // packet pointer and length describe `packet`; the output has
        // room for MAX_FRAME samples per channel, which is what is said.
        let frames = unsafe {
            opus_decode_float(
                self.raw.as_ptr(),
                packet.as_ptr(),
                length,
                out[before..].as_mut_ptr(),
                MAX_FRAME as i32,
                0,
            )
        };
        if frames < 0 {
            out.truncate(before);
            return Err(BadPacket);
        }
        let frames = frames as usize;
        out.truncate(before + frames * self.channels);
        Ok(frames)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: created by `opus_decoder_create`, destroyed once.
        unsafe { opus_decoder_destroy(self.raw.as_ptr()) }
    }
}

/// The identification header of an Ogg Opus stream (RFC 7845, 5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// 1 or 2.
    pub channels: usize,
    /// Samples at 48 kHz to drop from the start of the decoded stream.
    pub pre_skip: u64,
    /// A gain to apply, in 1/256 dB.
    pub output_gain_q8: i16,
}

impl Head {
    /// Reads the header. `None`: not one, or a channel layout that is
    /// not mono or stereo.
    pub fn parse(packet: &[u8]) -> Option<Self> {
        if packet.len() < 19 || &packet[..8] != b"OpusHead" || packet[8] >> 4 != 0 {
            return None;
        }
        let channels = usize::from(packet[9]);
        // Mapping family 0: one stream, mono or stereo.
        if packet[18] != 0 || !(1..=2).contains(&channels) {
            return None;
        }
        Some(Self {
            channels,
            pre_skip: u64::from(u16::from_le_bytes([packet[10], packet[11]])),
            output_gain_q8: i16::from_le_bytes([packet[16], packet[17]]),
        })
    }
}
