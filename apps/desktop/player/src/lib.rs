//! Plays Ogg Opus tracks as their bytes arrive (ADR 0027).
//!
//! A [`Player`] is given a queue of tracks, each a [`Source`] of bytes.
//! One thread decodes ahead into a small queue of samples; the sound
//! device takes from it. A track follows the one before without a gap.
//! When bytes are not here yet the player waits, and says so: it never
//! plays silence in the middle of a track as if it were music.
//!
//! The device is one function, [`Player::render`], called by whatever
//! makes sound: `device` (feature `device`) in the app, the tests
//! otherwise.

#[cfg(feature = "device")]
pub mod device;
pub mod ogg;
pub mod opus;
mod ring;
pub mod track;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

pub use opus::RATE;
use ring::Ring;
pub use track::{Bytes, Source};
use track::{Step, Track};

/// Samples the queue between decoder and device holds: 2.7 s of stereo.
const RING: usize = 1 << 18;
/// The decoder keeps this much ahead of the device, in sample pairs.
const AHEAD: usize = RATE as usize;
/// After running dry, sound starts again once this much is ready.
const RESUME: usize = RATE as usize / 4;

/// One track to play.
pub struct Item {
    /// The caller's name for it, given back in [`Status`].
    pub token: u64,
    /// Its bytes.
    pub source: Box<dyn Source>,
    /// A linear gain: the loudness rule's, not the listener's volume.
    pub gain: f32,
}

/// What the player is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing is queued, or the queue has been played to its end.
    Stopped,
    /// Waiting for bytes that are not here yet. No sound.
    Loading,
    /// Sound.
    Playing,
    /// Paused by the listener.
    Paused,
}

/// What is heard now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// What the player is doing.
    pub state: State,
    /// The track heard, by the token it was queued with.
    pub token: Option<u64>,
    /// Where in that track, in milliseconds.
    pub position_ms: u64,
    /// Why the queue stopped, if a track could not be played.
    pub failed: Option<String>,
}

enum Command {
    Play(Vec<Item>, u64),
    Seek(u64),
    Stop,
    Quit,
}

/// Where a run of samples in the queue belongs.
#[derive(Clone, Copy, Debug)]
struct Mark {
    /// The first sample pair of the run, counted since the last flush.
    frame: u64,
    token: u64,
    /// Its place in its track, in sample pairs.
    at: u64,
}

struct Shared {
    ring: Ring,
    /// Sample pairs the device has taken since the last flush.
    played: AtomicU64,
    /// The device is to throw away what waits and start counting anew.
    flush: AtomicBool,
    paused: AtomicBool,
    /// The device holds back until enough is ready.
    holding: AtomicBool,
    /// f32 bits, 0.0 to 1.0.
    volume: AtomicU32,
    marks: Mutex<VecDeque<Mark>>,
    /// Sample pairs queued since the last flush.
    queued: AtomicU64,
    /// Nothing more will be decoded: the queue is at its end.
    finished: AtomicBool,
    /// The decoder is waiting for bytes.
    starved: AtomicBool,
    failed: Mutex<Option<String>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A player. Dropping it stops the sound and the thread.
pub struct Player {
    shared: Arc<Shared>,
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

/// The device's side of a player: cheap to clone, safe to call from a
/// sound callback.
#[derive(Clone)]
pub struct Renderer(Arc<Shared>);

impl Renderer {
    /// Fills `out`, which holds `channels` interleaved channels at
    /// 48 kHz, with what is to be heard next, or with silence.
    pub fn render(&self, out: &mut [f32], channels: usize) {
        let shared = &self.0;
        out.fill(0.0);
        if shared.flush.swap(false, Ordering::AcqRel) {
            shared.ring.clear();
            shared.played.store(0, Ordering::Release);
            return;
        }
        if channels == 0
            || shared.paused.load(Ordering::Acquire)
            || shared.holding.load(Ordering::Acquire)
        {
            return;
        }
        let volume = f32::from_bits(shared.volume.load(Ordering::Relaxed));
        let wanted = out.len() / channels;
        let mut pair = [0.0f32; 2];
        let mut taken = 0;
        while taken < wanted {
            // Whole pairs only: the writer may be half-way through one.
            if shared.ring.len() < 2 || shared.ring.pop(&mut pair) < 2 {
                break;
            }
            let frame = &mut out[taken * channels..(taken + 1) * channels];
            if channels == 1 {
                frame[0] = (pair[0] + pair[1]) * 0.5 * volume;
            } else {
                frame[0] = pair[0] * volume;
                frame[1] = pair[1] * volume;
            }
            taken += 1;
        }
        shared.played.fetch_add(taken as u64, Ordering::AcqRel);
        if taken < wanted && !shared.finished.load(Ordering::Acquire) {
            // Ran dry in the middle of music: wait for a little to be
            // ready instead of stuttering.
            shared.holding.store(true, Ordering::Release);
        }
    }
}

impl Player {
    /// A player with no device yet: nothing is heard until something
    /// calls its [`Renderer`].
    pub fn new() -> Self {
        let shared = Arc::new(Shared {
            ring: Ring::new(RING),
            played: AtomicU64::new(0),
            flush: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            holding: AtomicBool::new(true),
            volume: AtomicU32::new(1.0f32.to_bits()),
            marks: Mutex::new(VecDeque::new()),
            queued: AtomicU64::new(0),
            finished: AtomicBool::new(true),
            starved: AtomicBool::new(false),
            failed: Mutex::new(None),
        });
        let (commands, inbox) = mpsc::channel();
        let worker = shared.clone();
        let thread = std::thread::Builder::new()
            .name("supersonic-decode".into())
            .spawn(move || Worker::new(worker, inbox).run())
            .expect("a thread can be started");
        Self {
            shared,
            commands,
            thread: Some(thread),
        }
    }

    /// What a device calls.
    pub fn renderer(&self) -> Renderer {
        Renderer(self.shared.clone())
    }

    /// Plays `queue` in order, starting `at_ms` into its first track, in
    /// place of whatever was playing.
    pub fn play(&self, queue: Vec<Item>, at_ms: u64) {
        let shared = &self.shared;
        shared.paused.store(false, Ordering::Release);
        // What is asked for shows at once, before the decoding thread
        // has got to it: it does the same again when it does.
        {
            let mut marks = locked(&shared.marks);
            marks.clear();
            if let Some(first) = queue.first() {
                marks.push_back(Mark {
                    frame: 0,
                    token: first.token,
                    at: at_ms * u64::from(RATE) / 1000,
                });
            }
        }
        shared.queued.store(0, Ordering::Release);
        shared.holding.store(true, Ordering::Release);
        shared.flush.store(true, Ordering::Release);
        shared.finished.store(queue.is_empty(), Ordering::Release);
        self.commands.send(Command::Play(queue, at_ms)).ok();
    }

    /// Moves to `at_ms` in the track heard now.
    pub fn seek(&self, at_ms: u64) {
        self.commands.send(Command::Seek(at_ms)).ok();
    }

    /// Stops and forgets the queue.
    pub fn stop(&self) {
        self.commands.send(Command::Stop).ok();
    }

    /// Pauses or resumes. Nothing is lost: sound resumes where it
    /// stopped.
    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Release);
    }

    /// The listener's volume, 0.0 to 1.0.
    pub fn set_volume(&self, volume: f32) {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.shared
            .volume
            .store(volume.to_bits(), Ordering::Relaxed);
    }

    /// What is heard now.
    pub fn status(&self) -> Status {
        let shared = &self.shared;
        let failed = locked(&shared.failed).clone();
        let played = shared.played.load(Ordering::Acquire);
        // While a flush is waiting for the device, what was heard
        // before it no longer counts.
        let flushing = shared.flush.load(Ordering::Acquire);
        let played = if flushing { 0 } else { played };
        let mark = {
            let marks = locked(&shared.marks);
            marks
                .iter()
                .rev()
                .find(|mark| mark.frame <= played)
                .or(marks.front())
                .copied()
        };
        let finished = shared.finished.load(Ordering::Acquire);
        let queued = shared.queued.load(Ordering::Acquire);
        let state = match mark {
            None if finished => State::Stopped,
            _ if finished && played >= queued && !flushing => State::Stopped,
            _ if shared.paused.load(Ordering::Acquire) => State::Paused,
            None => State::Loading,
            _ if shared.holding.load(Ordering::Acquire) || flushing => State::Loading,
            _ => State::Playing,
        };
        let (token, position) = match mark {
            Some(mark) => (
                Some(mark.token),
                mark.at + played.saturating_sub(mark.frame),
            ),
            None => (None, 0),
        };
        Status {
            state,
            token: if state == State::Stopped { None } else { token },
            position_ms: position * 1000 / u64::from(RATE),
            failed,
        }
    }
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.commands.send(Command::Quit).ok();
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

struct Queued {
    token: u64,
    track: Track<Box<dyn Source>>,
    /// Whether anything of it was decoded: it must be rewound before it
    /// is decoded again.
    touched: bool,
}

struct Worker {
    shared: Arc<Shared>,
    inbox: Receiver<Command>,
    queue: Vec<Queued>,
    /// The track being decoded.
    current: usize,
    /// Decoded and not yet in the ring.
    pending: Vec<f32>,
    sent: usize,
    /// Where the next sample decoded is expected to belong, to tell
    /// when a mark is needed.
    expected: Option<(u64, u64)>,
    /// A place announced before any of its samples were decoded.
    pending_mark: Option<(u64, u64)>,
}

impl Worker {
    fn new(shared: Arc<Shared>, inbox: Receiver<Command>) -> Self {
        Self {
            shared,
            inbox,
            queue: Vec::new(),
            current: 0,
            pending: Vec::new(),
            sent: 0,
            expected: None,
            pending_mark: None,
        }
    }

    /// Throws away everything decoded and not yet heard.
    fn flush(&mut self) {
        let shared = &self.shared;
        self.pending.clear();
        self.sent = 0;
        self.expected = None;
        locked(&shared.marks).clear();
        shared.queued.store(0, Ordering::Release);
        shared.holding.store(true, Ordering::Release);
        shared.flush.store(true, Ordering::Release);
    }

    fn command(&mut self, command: Command) -> bool {
        let shared = self.shared.clone();
        match command {
            Command::Quit => return false,
            Command::Stop => {
                self.queue.clear();
                self.flush();
                shared.finished.store(true, Ordering::Release);
                shared.starved.store(false, Ordering::Release);
            }
            Command::Play(items, at_ms) => {
                self.flush();
                *locked(&shared.failed) = None;
                self.queue = items
                    .into_iter()
                    .map(|item| Queued {
                        token: item.token,
                        track: Track::new(item.source, item.gain),
                        touched: false,
                    })
                    .collect();
                self.current = 0;
                shared
                    .finished
                    .store(self.queue.is_empty(), Ordering::Release);
                if let Some(first) = self.queue.first_mut() {
                    // Known at once, so that the place is shown while
                    // the first bytes are still on their way.
                    let at = at_ms * u64::from(RATE) / 1000;
                    if at_ms > 0 {
                        first.track.seek(at_ms);
                    }
                    locked(&shared.marks).push_back(Mark {
                        frame: 0,
                        token: first.token,
                        at,
                    });
                    self.pending_mark = Some((first.token, at));
                }
            }
            Command::Seek(at_ms) => {
                // The track heard, which the decoder may be past.
                let heard = self.shared_token();
                let Some(index) = heard
                    .and_then(|token| self.queue.iter().position(|queued| queued.token == token))
                else {
                    return true;
                };
                self.flush();
                self.current = index;
                let queued = &mut self.queue[index];
                queued.track.seek(at_ms);
                queued.touched = true;
                let at = at_ms * u64::from(RATE) / 1000;
                locked(&shared.marks).push_back(Mark {
                    frame: 0,
                    token: queued.token,
                    at,
                });
                self.pending_mark = Some((queued.token, at));
                *locked(&shared.failed) = None;
                shared.finished.store(false, Ordering::Release);
            }
        }
        true
    }

    fn shared_token(&self) -> Option<u64> {
        let played = self.shared.played.load(Ordering::Acquire);
        let marks = locked(&self.shared.marks);
        marks
            .iter()
            .rev()
            .find(|mark| mark.frame <= played)
            .or(marks.front())
            .map(|mark| mark.token)
    }

    /// Moves what is decoded into the ring, as far as it fits. `true`
    /// if everything went.
    fn drain(&mut self) -> bool {
        if self.shared.flush.load(Ordering::Acquire) {
            // The device has not thrown away the old samples yet.
            return false;
        }
        let rest = &self.pending[self.sent..];
        // Whole pairs only.
        let fits = rest.len().min(self.shared.ring.room()) & !1;
        let pushed = self.shared.ring.push(&rest[..fits]);
        self.sent += pushed;
        if self.sent == self.pending.len() {
            self.pending.clear();
            self.sent = 0;
        }
        let shared = &self.shared;
        if shared.holding.load(Ordering::Acquire)
            && (shared.ring.len() / 2 >= RESUME
                || (shared.finished.load(Ordering::Acquire) && !shared.ring.is_empty()))
        {
            shared.holding.store(false, Ordering::Release);
        }
        self.pending.is_empty()
    }

    /// Decodes one step of the current track into `pending`. `false`:
    /// nothing to do right now.
    fn decode(&mut self) -> bool {
        let shared = self.shared.clone();
        let Some(queued) = self.queue.get_mut(self.current) else {
            shared.finished.store(true, Ordering::Release);
            return false;
        };
        let token = queued.token;
        let before = self.pending.len();
        match queued.track.step(&mut self.pending) {
            Step::Samples { at } => {
                queued.touched = true;
                shared.starved.store(false, Ordering::Release);
                let frames = ((self.pending.len() - before) / 2) as u64;
                let frame = shared.queued.load(Ordering::Acquire);
                if self.expected != Some((token, at)) {
                    let mut marks = locked(&shared.marks);
                    // A place announced ahead of its samples is put
                    // right, not doubled.
                    if self.pending_mark.take().is_some() {
                        marks.pop_back();
                    }
                    marks.push_back(Mark { frame, token, at });
                }
                self.pending_mark = None;
                self.expected = Some((token, at + frames));
                shared.queued.store(frame + frames, Ordering::Release);
                // Marks that the device is past are of no more use.
                let played = shared.played.load(Ordering::Acquire);
                let mut marks = locked(&shared.marks);
                while marks.len() > 1 && marks[1].frame <= played {
                    marks.pop_front();
                }
                true
            }
            Step::Again => {
                queued.touched = true;
                true
            }
            Step::NotYet => {
                shared.starved.store(true, Ordering::Release);
                false
            }
            Step::End => {
                self.current += 1;
                match self.queue.get_mut(self.current) {
                    Some(next) => {
                        if next.touched {
                            next.track.seek(0);
                        }
                    }
                    None => shared.finished.store(true, Ordering::Release),
                }
                true
            }
            Step::Failed(why) => {
                *locked(&shared.failed) = Some(why);
                self.queue.truncate(self.current);
                shared.finished.store(true, Ordering::Release);
                false
            }
        }
    }

    fn run(mut self) {
        loop {
            // Commands first, and all of them: the last one counts.
            let mut idle = true;
            while let Ok(command) = self.inbox.try_recv() {
                if !self.command(command) {
                    return;
                }
                idle = false;
            }
            if !self.pending.is_empty() {
                idle &= !self.drain() && self.shared.ring.room() < 2;
            }
            if self.pending.is_empty() && self.shared.ring.len() / 2 < AHEAD && self.decode() {
                idle = false;
            }
            // Let a held device go once the end of the queue is in.
            if self.pending.is_empty() {
                self.drain();
            }
            if idle {
                match self.inbox.recv_timeout(Duration::from_millis(5)) {
                    Ok(command) => {
                        if !self.command(command) {
                            return;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    }
}
