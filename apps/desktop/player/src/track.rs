//! One track: from the bytes of an Ogg Opus file, as far as they have
//! arrived, to samples with their place in the track.

use crate::ogg::{self, Packets, Parsed, END_OF_STREAM, NO_GRANULE};
use crate::opus::{Decoder, Head, RATE};

/// What reading from a [`Source`] gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bytes {
    /// Bytes from the offset asked for: at least one, at most as many as
    /// asked for.
    Some(Vec<u8>),
    /// Not here yet. Ask again later.
    NotYet,
    /// They will not come: the track cannot be played.
    Failed(String),
}

/// Where a track's bytes come from.
pub trait Source: Send {
    /// The file's size in bytes.
    fn size(&self) -> u64;
    /// Bytes at `offset`, which is less than the size.
    fn read(&mut self, offset: u64, most: usize) -> Bytes;
    /// A byte position at or before the audio at `at_ms`: where to start
    /// reading to play from there. Need not be the start of a page.
    fn start_of(&self, at_ms: u64) -> u64;
}

impl<S: Source + ?Sized> Source for Box<S> {
    fn size(&self) -> u64 {
        (**self).size()
    }
    fn read(&mut self, offset: u64, most: usize) -> Bytes {
        (**self).read(offset, most)
    }
    fn start_of(&self, at_ms: u64) -> u64 {
        (**self).start_of(at_ms)
    }
}

/// What a step of decoding came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Samples were appended to the output: interleaved stereo at 48 kHz.
    /// `at` is the place in the track of the first of them, in samples.
    Samples {
        /// Index of the first sample pair appended.
        at: u64,
    },
    /// Nothing to output from this step; call again.
    Again,
    /// The bytes needed next are not here yet.
    NotYet,
    /// The track is over.
    End,
    /// The track cannot be played.
    Failed(String),
}

/// How much is read from the source at a time.
const READ: usize = 16 * 1024;
/// No page is larger than this (27 + 255 + 255 * 255).
const MAX_PAGE: usize = 65_307;
/// A decoder needs this much audio before what it gives is right, after
/// starting in the middle of a stream: 80 ms (RFC 7845, 4.6).
const PREROLL_MS: u64 = 80;

enum Stage {
    Head,
    Tags,
    Audio,
}

/// Decodes one track.
pub struct Track<S> {
    source: S,
    offset: u64,
    buffer: Vec<u8>,
    packets: Packets,
    stage: Stage,
    head: Option<Head>,
    decoder: Option<Decoder>,
    /// The place in the track of the next sample decoded, if known. After
    /// a seek it is not, until a page with a granule has been read.
    at: Option<u64>,
    /// Samples still to drop before any is output.
    skip: u64,
    /// After a seek: nothing before this place is output.
    from: u64,
    /// Decoded samples of a page read after a seek, held until the
    /// page's granule says where they belong.
    held: Vec<f32>,
    /// A linear factor for every sample, from whoever plays the track.
    gain: f32,
    /// And the one the file's own header asks for.
    head_gain: f32,
    scratch: Vec<f32>,
    ended: bool,
    /// After a seek: how far before the place the seek table names
    /// reading began, because what was found there began too late.
    back: u64,
}

impl<S: Source> Track<S> {
    /// A track read from its start. `gain` is a linear factor on top of
    /// what the file's own header asks for.
    pub fn new(source: S, gain: f32) -> Self {
        Self {
            source,
            offset: 0,
            buffer: Vec::new(),
            packets: Packets::new(),
            stage: Stage::Head,
            head: None,
            decoder: None,
            at: Some(0),
            skip: 0,
            from: 0,
            held: Vec::new(),
            gain,
            head_gain: 1.0,
            scratch: Vec::new(),
            ended: false,
            back: 0,
        }
    }

    /// The source.
    pub fn source(&self) -> &S {
        &self.source
    }

    /// Continues from `at_ms` instead of from where it was. Takes effect
    /// at once if the headers have been read; otherwise after them.
    pub fn seek(&mut self, at_ms: u64) {
        self.from = at_ms * u64::from(RATE) / 1000;
        self.ended = false;
        self.back = 0;
        if self.head.is_some() {
            self.jump();
        }
    }

    /// Moves the reading position to where `self.from` is to be found.
    fn jump(&mut self) {
        let head = self.head.expect("only called with the header read");
        let from_ms = self.from * 1000 / u64::from(RATE);
        let offset = self
            .source
            .start_of(from_ms.saturating_sub(PREROLL_MS))
            .saturating_sub(self.back);
        self.buffer.clear();
        self.packets = Packets::new();
        self.held.clear();
        self.decoder = Decoder::new(head.channels);
        if offset == 0 || self.from == 0 {
            // From the top: the headers are read again, and the place of
            // every sample is known by counting.
            self.offset = 0;
            self.stage = Stage::Head;
            self.at = Some(0);
        } else {
            self.offset = offset.min(self.source.size());
            self.stage = Stage::Audio;
            self.at = None;
            self.skip = 0;
        }
    }

    /// Appends decoded samples to `out` as stereo, with the gain.
    fn emit(&self, samples: &[f32], channels: usize, out: &mut Vec<f32>) {
        let gain = self.gain * self.head_gain;
        if channels == 1 {
            for sample in samples {
                let sample = sample * gain;
                out.extend_from_slice(&[sample, sample]);
            }
        } else {
            out.extend(samples.iter().map(|sample| sample * gain));
        }
    }

    /// Does one step: reads a page if one is there, decodes it, and
    /// appends what is to be heard of it to `out`.
    pub fn step(&mut self, out: &mut Vec<f32>) -> Step {
        if self.ended {
            return Step::End;
        }
        let page = loop {
            match ogg::parse(&self.buffer) {
                Parsed::Page(page, used) => {
                    self.buffer.drain(..used);
                    break page;
                }
                Parsed::Skip(n) => {
                    self.buffer.drain(..n);
                }
                Parsed::NeedMore => {
                    if self.offset >= self.source.size() {
                        if self.head.is_none() {
                            return Step::Failed("not an Ogg Opus file".into());
                        }
                        // The file ended without saying so.
                        self.ended = true;
                        return Step::End;
                    }
                    if self.buffer.len() > 2 * MAX_PAGE {
                        return Step::Failed("not an Ogg file".into());
                    }
                    match self.source.read(self.offset, READ) {
                        Bytes::Some(bytes) if !bytes.is_empty() => {
                            self.offset += bytes.len() as u64;
                            self.buffer.extend_from_slice(&bytes);
                        }
                        Bytes::Some(_) | Bytes::NotYet => return Step::NotYet,
                        Bytes::Failed(why) => return Step::Failed(why),
                    }
                }
            }
        };
        let packets = self.packets.push(&page);
        match self.stage {
            Stage::Head => {
                let Some(head) = packets.first().and_then(|packet| Head::parse(packet)) else {
                    return Step::Failed("not an Opus stream this player knows".into());
                };
                let first = self.head.is_none();
                self.head = Some(head);
                // Output gain: 20 * log10(factor) = gain / 256.
                self.head_gain = 10f32.powf(f32::from(head.output_gain_q8) / (256.0 * 20.0));
                self.stage = Stage::Tags;
                if first && self.from > 0 {
                    // A seek was asked for before the headers were here.
                    self.jump();
                    return Step::Again;
                }
                self.decoder = Decoder::new(head.channels);
                self.skip = head.pre_skip;
                self.at = Some(0);
                Step::Again
            }
            Stage::Tags => {
                // The comment header may span pages; it is over when a
                // packet ends.
                if !packets.is_empty() {
                    self.stage = Stage::Audio;
                }
                Step::Again
            }
            Stage::Audio => self.audio(&page, &packets, out),
        }
    }

    fn audio(&mut self, page: &ogg::Page, packets: &[Vec<u8>], out: &mut Vec<f32>) -> Step {
        let head = self.head.expect("the header comes before audio");
        let Some(decoder) = self.decoder.as_mut() else {
            return Step::Failed("no decoder".into());
        };
        let channels = decoder.channels();
        let mut scratch = std::mem::take(&mut self.scratch);
        scratch.clear();
        for packet in packets {
            // A packet that does not decode is a gap, not the end.
            decoder.decode(packet, &mut scratch).ok();
        }
        let last = page.flags & END_OF_STREAM != 0;
        if last {
            self.ended = true;
        }
        let mut decoded = scratch.len() / channels;
        let step = 'step: {
            let at = match self.at {
                Some(at) => at,
                None => {
                    // After a seek. Where these samples belong is known
                    // from the granule of a page on which a packet ends:
                    // it counts to the end of that page.
                    self.held.extend_from_slice(&scratch);
                    if page.granule == NO_GRANULE {
                        break 'step Step::Again;
                    }
                    scratch.clear();
                    scratch.append(&mut self.held);
                    decoded = scratch.len() / channels;
                    let end = page.granule.saturating_sub(head.pre_skip);
                    let start = end.saturating_sub(decoded as u64);
                    // The decoder needs a run-up before the place asked
                    // for. If this page begins too late for that, read
                    // from further back.
                    let run_up = PREROLL_MS * u64::from(RATE) / 1000;
                    if start + run_up > self.from && start > 0 {
                        self.back += MAX_PAGE as u64;
                        self.ended = false;
                        self.jump();
                        break 'step Step::Again;
                    }
                    start
                }
            };
            // Drop the pre-skip, at the start of the stream only.
            let dropped = self.skip.min(decoded as u64) as usize;
            self.skip -= dropped as u64;
            let mut first = dropped;
            let mut end = decoded;
            let mut place = at;
            // The last page says how long the stream really is: what the
            // final packet decodes beyond that is padding.
            if last && page.granule != NO_GRANULE {
                let total = page.granule.saturating_sub(head.pre_skip);
                let left = total.saturating_sub(place) as usize;
                end = end.min(first + left);
            }
            // After a seek, nothing before the place asked for.
            if place < self.from {
                let early = ((self.from - place) as usize).min(end - first.min(end));
                first += early;
                place += early as u64;
            }
            let kept = end.saturating_sub(first);
            self.at = Some(place + kept as u64);
            if kept == 0 {
                break 'step if last { Step::End } else { Step::Again };
            }
            self.emit(&scratch[first * channels..end * channels], channels, out);
            Step::Samples { at: place }
        };
        self.scratch = scratch;
        step
    }
}
