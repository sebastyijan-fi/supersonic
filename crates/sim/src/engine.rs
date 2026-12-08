//! The run itself: an event queue, a clock, and peers.
//!
//! Each peer holds real `supersonic-core` state: a [`ReleaseRecord`] per
//! release it knows, built by decoding and verifying the real signed
//! manifest, and a [`LocalCopy`] per copy it holds. Whether a peer may
//! serve a chunk is core's answer, not the simulator's. What to evict, whom
//! to keep as a neighbour and whom to ask first are core's policies. The
//! simulator supplies the network, the clock and the listeners.

use crate::config::{Lookup, Overlay, Scenario};
use crate::metrics::{split, Day, Metrics, Takedown, FALLBACK, ORIGIN, PEER};
use crate::rng::{mix, Rng};
use crate::world::{timestamp, Class, Ms, World, DAY, HOUR, MINUTE};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use supersonic_core::cache::{self, Entry, Eviction};
use supersonic_core::chunk::CHUNK_SIZE;
use supersonic_core::copy::{CopyContext, LocalCopy};
use supersonic_core::fetch::{self, SourceClass};
use supersonic_core::fixed;
use supersonic_core::manifest::SignedManifest;
use supersonic_core::release::ReleaseRecord;
use supersonic_core::topology;
use supersonic_core::types::Timestamp;

/// A cohort nobody is told about: too few listeners share it.
const GENERAL: usize = usize::MAX;
/// How long a peer remembers that an origin did not answer.
const ORIGIN_DOWN_MEMORY: Ms = 5 * MINUTE;
/// How long a skipped track plays.
const SKIP_AFTER: Ms = 15_000;
/// A period of settlement.
const PERIOD_DAYS: u64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    /// A node goes offline. Sorted first, so that an interval ending and
    /// the next one starting at the same instant happen in that order.
    End { node: usize },
    /// A transfer ends, completely or because someone went offline.
    Segment { transfer: usize },
    /// A new day.
    DayStart { day: u64 },
    /// A node comes online, at the start of its interval `index`.
    Start { node: usize, index: usize },
    /// An artist revokes a release.
    Revoke { release: usize },
    /// A revocation reaches a peer by gossip.
    Gossip { peer: usize, release: usize },
    /// A peer's scheduled revocation refresh.
    Refresh { peer: usize, generation: u64 },
    /// A listener starts playing.
    Listen { peer: usize, index: usize },
    /// A listener plays the next track in the queue.
    Play {
        peer: usize,
        index: usize,
        position: usize,
    },
}

/// One peer's copy of one release at one bitrate.
struct Held {
    /// The real copy: which chunks are verified.
    copy: LocalCopy,
    /// Verified bytes of each track, from its start.
    have: Vec<u64>,
    /// When the start of each track, if fetched ahead, is on the device.
    ready: Vec<Ms>,
    /// Tracks being fetched.
    inflight: Vec<bool>,
    /// Tracks completely held.
    complete: usize,
    bytes: u64,
    last_used: Ms,
    pinned: bool,
    /// Evicted down to the start of each track.
    head_only: bool,
}

/// What one peer knows about one release.
struct Known {
    /// The real record, holding the verified manifest and any revocation.
    record: ReleaseRecord,
    /// The time the last "no revocation known" answer is good as of.
    last_check: Option<Timestamp>,
    held: [Option<Held>; 2],
}

#[derive(Clone, Copy)]
struct Queued {
    release: usize,
    track: usize,
    at: Ms,
    skipped: bool,
    save: bool,
}

#[derive(Default)]
struct Peer {
    known: BTreeMap<usize, Known>,
    /// Releases held in any copy, sorted: the peer's library.
    library: Vec<usize>,
    cache_bytes: u64,
    neighbours: Vec<usize>,
    /// End times of uploads in progress.
    uploads: Vec<Ms>,
    cell_day: u64,
    cell_bytes: u64,
    /// Revocations this peer has learned of.
    revoked: BTreeSet<usize>,
    queue: Vec<Queued>,
    /// What the listener played, oldest first (the listener's memory, not
    /// the device's).
    history: Vec<(usize, usize)>,
    /// New releases of followed artists up to here have been queued.
    followed_until: Ms,
    plays_now: Vec<u32>,
    plays_before: Vec<u32>,
    origin_down_until: Vec<Ms>,
    /// Holders that lookups named, newest first, by release and rendition
    /// (`release * 2 + bitrate`). Only kept with `remember_holders`.
    remembered: BTreeMap<usize, Vec<u32>>,
    refresh_generation: u64,
    /// Which peers' whole libraries this peer has seen, as a bit set.
    seen_libraries: Vec<u64>,
    /// The noisy sketch of the library, and the day (plus one) it was
    /// made.
    sketch: [u64; 4],
    sketch_day: u64,
}

struct Transfer {
    peer: usize,
    release: usize,
    bitrate: usize,
    track: usize,
    source: usize,
    class: SourceClass,
    bytes: u64,
    complete: bool,
    source_left: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The listener is waiting: hedge if configured.
    Play,
    /// Nobody is waiting: one source at a time.
    Background,
    /// Only the first chunks, ahead of time.
    Head,
}

enum Attempt {
    /// The source will serve; this long until it starts sending.
    Serves(Ms),
    /// It will not; this long was lost finding out.
    Fails(Ms),
    /// It handed over a revocation.
    Revoked,
}

enum Serve {
    Yes,
    Gone,
    No,
}

enum Answer {
    Revoked,
    NoneKnown(Timestamp),
    CannotSay,
}

/// A simulation in progress.
pub struct Sim {
    scenario: Scenario,
    world: World,
    peers: Vec<Peer>,
    /// The interval each node is in, if online.
    current: Vec<Option<usize>>,
    last_offline: Vec<Ms>,
    /// Online listener devices, for picking one at random.
    online: Vec<usize>,
    online_position: Vec<usize>,
    queue: BinaryHeap<Reverse<(Ms, Event, u64)>>,
    sequence: u64,
    now: Ms,
    rng: Rng,
    transfers: Vec<Transfer>,
    /// Peers holding each (release, bitrate), now and as the server last
    /// told everyone (once a day).
    replicas: Vec<u32>,
    replica_hint: Vec<u32>,
    /// The summed weight of those holders, now and as last told.
    weights: Vec<u32>,
    weight_hint: Vec<u32>,
    /// How many of those holders are online.
    online_holders: Vec<u32>,
    /// Who they are.
    holders: Vec<Vec<u32>>,
    /// Where each release's tracks start in `track_online`, which counts
    /// for every track and bitrate the online listener devices that hold
    /// all of it.
    track_base: Vec<usize>,
    track_online: Vec<u32>,
    /// Plays of each release today, and the server's running estimate of
    /// plays in a week.
    plays_today: Vec<u32>,
    demand_hint: Vec<u32>,
    /// When the next hourly sample is due.
    next_sample: Ms,
    /// `e^-(w / 1024)` in millionths, for `w` up to 16 x 1024.
    nobody_online_ppm: Vec<u32>,
    /// Per release, and per sketch position: what the sketches hash with.
    release_hash: Vec<u64>,
    sketch_salt: Vec<u64>,
    /// If set, a fetch stops once this many bytes of the track are held.
    limit: Option<u64>,
    /// How long the last search for sources took before any lookup.
    ask_delay: Ms,
    cohort: Vec<usize>,
    /// Per device: the artists whose own device it is (`artist_desktops`).
    desktop_of: Vec<Vec<usize>>,
    takedown_of: BTreeMap<usize, usize>,
    metrics: Metrics,
}

fn class_index(class: SourceClass) -> usize {
    match class {
        SourceClass::Neighbour | SourceClass::KnownHolder => PEER,
        SourceClass::Origin => ORIGIN,
        SourceClass::Fallback => FALLBACK,
    }
}

impl Sim {
    /// Sets up a run of `scenario`.
    pub fn new(scenario: &Scenario) -> Sim {
        let world = World::generate(scenario);
        let listeners = world.devices.len();
        let artists = world.artists.len();
        let nodes = listeners + artists + 1;
        let hours = (scenario.days * 24) as usize;
        let mut sim = Sim {
            scenario: scenario.clone(),
            peers: (0..nodes).map(|_| Peer::default()).collect(),
            current: vec![None; nodes],
            last_offline: vec![0; nodes],
            online: Vec::new(),
            online_position: vec![usize::MAX; listeners],
            queue: BinaryHeap::new(),
            sequence: 0,
            now: 0,
            rng: Rng::new(scenario.seed, &[9]),
            transfers: Vec::new(),
            replicas: vec![0; world.releases.len() * 2],
            replica_hint: vec![0; world.releases.len() * 2],
            weights: vec![0; world.releases.len() * 2],
            weight_hint: vec![0; world.releases.len() * 2],
            online_holders: vec![0; world.releases.len() * 2],
            holders: vec![Vec::new(); world.releases.len() * 2],
            track_base: world
                .releases
                .iter()
                .scan(0, |next, release| {
                    let base = *next;
                    *next += release.tracks.len();
                    Some(base)
                })
                .collect(),
            track_online: vec![0; world.releases.iter().map(|r| r.tracks.len()).sum::<usize>() * 2],
            plays_today: vec![0; world.releases.len()],
            demand_hint: vec![0; world.releases.len()],
            next_sample: 0,
            nobody_online_ppm: (0..=16 * 1024u64)
                .map(|weight| ((fixed::exp_neg(weight << 22) * 1_000_000) >> 32) as u32)
                .collect(),
            release_hash: (0..world.releases.len() as u64)
                .map(|release| mix(scenario.seed, &[11, release]))
                .collect(),
            sketch_salt: (0..256).map(|i| mix(scenario.seed, &[12, i])).collect(),
            limit: None,
            ask_delay: 0,
            cohort: vec![GENERAL; listeners],
            desktop_of: {
                let mut desktop_of = vec![Vec::new(); listeners];
                let supporters = listeners as u64 * scenario.supporter_percent / 100;
                let laptops = listeners as u64 * scenario.laptop_percent / 100;
                let (first, count) = if scenario.artist_desktops_are_laptops && laptops > 0 {
                    (supporters, laptops)
                } else {
                    (0, supporters)
                };
                if scenario.artist_desktops && count > 0 {
                    for artist in 0..artists {
                        let device = first + mix(scenario.seed, &[29, artist as u64]) % count;
                        desktop_of[device as usize].push(artist);
                    }
                }
                desktop_of
            },
            takedown_of: BTreeMap::new(),
            metrics: Metrics {
                days: vec![Day::default(); scenario.days as usize],
                artist_plays: vec![0; artists],
                artist_bytes: vec![[0; 3]; artists],
                artist_failed: vec![0; artists],
                origin_hours: vec![vec![0; hours]; artists],
                uploaded: vec![0; listeners],
                earned_user_centric: vec![0; artists],
                earned_pro_rata: vec![0; artists],
                artist_requests: vec![[0; 2]; artists],
                release_plays: vec![0; world.releases.len()],
                listed_hours: vec![0; world.releases.len()],
                available_hours: vec![[0; 2]; world.releases.len()],
                predicted_ppm: vec![[0; 2]; world.releases.len()],
                ..Metrics::default()
            },
            world,
        };
        for state in &mut sim.peers[..listeners] {
            state.plays_now = vec![0; artists];
            state.plays_before = vec![0; artists];
            state.origin_down_until = vec![0; artists];
            state.seen_libraries = vec![0; listeners.div_ceil(64)];
        }
        // Origins hold their own releases from the start, scheduled ones
        // included: core's rules keep them from serving early. The
        // fallback origin, if there is one, holds everything.
        for release in 0..sim.world.releases.len() {
            let origin = sim.origin_of(sim.world.releases[release].artist);
            sim.stock(origin, release);
            if scenario.fallback_origin {
                sim.stock(sim.fallback(), release);
            }
        }
        for node in 0..listeners + artists {
            for index in 0..sim.world.online[node].len() {
                let interval = sim.world.online[node][index];
                sim.push(interval.start, Event::Start { node, index });
                sim.push(interval.end, Event::End { node });
            }
        }
        for day in 0..scenario.days {
            sim.push(day * DAY, Event::DayStart { day });
        }
        for release in 0..sim.world.releases.len() {
            if let Some((at, _)) = &sim.world.releases[release].revoked {
                sim.push(*at, Event::Revoke { release });
            }
        }
        sim
    }

    /// Runs to the end and returns what was measured.
    pub fn run(mut self) -> Metrics {
        let horizon = self.scenario.days * DAY;
        while let Some(Reverse((at, event, _))) = self.queue.pop() {
            if at >= horizon {
                break;
            }
            while self.next_sample <= at {
                self.now = self.next_sample;
                self.sample();
                self.next_sample += HOUR;
            }
            self.now = at;
            self.metrics.events += 1;
            match event {
                Event::End { node } => self.go_offline(node),
                Event::Segment { transfer } => self.segment_ended(transfer),
                Event::DayStart { day } => self.day_started(day),
                Event::Start { node, index } => self.come_online(node, index),
                Event::Revoke { release } => self.revoke(release),
                Event::Gossip { peer, release } => {
                    if self.is_online(peer) {
                        self.learn_revocation(peer, release);
                    }
                }
                Event::Refresh { peer, generation } => {
                    if self.is_online(peer) && self.peers[peer].refresh_generation == generation {
                        self.refresh(peer);
                    }
                }
                Event::Listen { peer, index } => self.start_listening(peer, index),
                Event::Play {
                    peer,
                    index,
                    position,
                } => self.play(peer, index, position),
            }
        }
        while self.next_sample < horizon {
            self.now = self.next_sample;
            self.sample();
            self.next_sample += HOUR;
        }
        self.now = horizon;
        let rest = self.scenario.days % PERIOD_DAYS;
        if rest != 0 {
            self.settle(rest);
        }
        let listeners = self.listeners();
        self.metrics.release_replicas = (0..self.world.releases.len())
            .map(|release| self.replicas[release * 2 + 1])
            .collect();
        self.metrics.sketch_disclosures = (0..listeners)
            .map(|peer| {
                self.peers[peer]
                    .seen_libraries
                    .iter()
                    .map(|word| u64::from(word.count_ones()))
                    .sum::<u64>()
            })
            .sum();
        for peer in 0..listeners {
            self.metrics.uploaded_by_class[self.world.devices[peer].class as usize] +=
                self.metrics.uploaded[peer];
            self.metrics.devices_by_class[self.world.devices[peer].class as usize] += 1;
        }
        if self.scenario.overlay == Overlay::Cohort {
            let mut sizes: BTreeMap<usize, u64> = BTreeMap::new();
            for cohort in &self.cohort {
                *sizes.entry(*cohort).or_default() += 1;
            }
            self.metrics.cohort_sizes = sizes.into_values().collect();
        }
        self.metrics
    }

    // ---- who is who ----

    fn listeners(&self) -> usize {
        self.world.devices.len()
    }

    fn origin_of(&self, artist: usize) -> usize {
        self.listeners() + shared_origin(&self.scenario, self.world.artists.len(), artist)
    }

    /// The `n`th party besides the origin that answers lookups for
    /// `artist`: one of the supporter devices, if there are any.
    fn mirror_of(&self, artist: usize, n: u64) -> Option<usize> {
        let supporters = self.listeners() as u64 * self.scenario.supporter_percent / 100;
        (supporters > 0)
            .then(|| (mix(self.scenario.seed, &[23, artist as u64, n]) % supporters) as usize)
    }

    fn fallback(&self) -> usize {
        self.listeners() + self.world.artists.len()
    }

    fn is_listener(&self, node: usize) -> bool {
        node < self.listeners()
    }

    /// Whether the node speaks for the artist of `release`: it is that
    /// artist's origin.
    fn is_authority(&self, node: usize, release: usize) -> bool {
        node == self.origin_of(self.world.releases[release].artist)
    }

    fn push(&mut self, at: Ms, event: Event) {
        self.sequence += 1;
        self.queue.push(Reverse((at, event, self.sequence)));
    }

    fn day(&self) -> usize {
        ((self.now / DAY) as usize).min(self.metrics.days.len() - 1)
    }

    // ---- the network ----

    fn is_online(&self, node: usize) -> bool {
        node == self.fallback() || self.current[node].is_some()
    }

    fn online_until(&self, node: usize) -> Ms {
        match self.current[node] {
            Some(index) if node != self.fallback() => self.world.online[node][index].end,
            _ if node == self.fallback() => Ms::MAX,
            _ => self.now,
        }
    }

    /// Online, or gone so recently that others have not noticed.
    fn believed_online(&self, node: usize) -> bool {
        self.is_online(node)
            || self.now < self.last_offline[node] + self.scenario.presence_lag_secs * 1000
    }

    fn on_cell(&self, node: usize) -> bool {
        self.is_listener(node)
            && self.current[node].is_some_and(|index| self.world.online[node][index].cell)
    }

    /// Download and upload in kbit/s, and one-way delay in ms.
    fn link(&self, node: usize) -> (u64, u64, u64) {
        let s = &self.scenario;
        if node == self.fallback() {
            (s.fallback_up_kbit, s.fallback_up_kbit, s.origin_delay_ms)
        } else if !self.is_listener(node) {
            (s.origin_up_kbit, s.origin_up_kbit, s.origin_delay_ms)
        } else if self.on_cell(node) {
            (s.cell_down_kbit, s.cell_up_kbit, s.cell_delay_ms)
        } else if self.world.devices[node].class == Class::Supporter {
            (s.wired_down_kbit, s.wired_up_kbit, s.wired_delay_ms)
        } else {
            (s.wifi_down_kbit, s.wifi_up_kbit, s.wifi_delay_ms)
        }
    }

    /// Whether two listener devices cannot connect directly: both are
    /// behind a NAT that defeats hole punching.
    fn relayed(&self, a: usize, b: usize) -> bool {
        self.is_listener(a)
            && self.is_listener(b)
            && self.world.devices[a].hard_nat
            && self.world.devices[b].hard_nat
    }

    fn round_trip(&self, a: usize, b: usize) -> Ms {
        let relay = if self.relayed(a, b) {
            self.scenario.relay_delay_ms
        } else {
            0
        };
        2 * (self.link(a).2 + self.link(b).2 + relay)
    }

    fn upload_slots(&self, node: usize) -> u64 {
        if !self.is_listener(node) {
            return u64::MAX;
        }
        match self.world.devices[node].class {
            Class::Mobile => self.scenario.mobile_upload_slots,
            Class::Laptop => self.scenario.laptop_upload_slots,
            Class::Supporter => self.scenario.supporter_upload_slots,
        }
    }

    fn active_uploads(&mut self, node: usize) -> u64 {
        let now = self.now;
        self.peers[node].uploads.retain(|&end| end > now);
        self.peers[node].uploads.len() as u64
    }

    /// The rate, in kbit/s, at which `source` would send to `peer` now:
    /// its upload shared with the uploads already running, limited by the
    /// receiver's download and by a relay if the two need one.
    fn rate(&mut self, source: usize, peer: usize) -> u64 {
        let sharing = self.active_uploads(source) + 1;
        let mut rate = (self.link(source).1 / sharing).min(self.link(peer).0);
        if self.relayed(source, peer) {
            rate = rate.min(self.scenario.relay_kbit);
        }
        rate.max(1)
    }

    fn cache_limit(&self, node: usize) -> u64 {
        if !self.is_listener(node) {
            return u64::MAX;
        }
        1_000_000
            * match self.world.devices[node].class {
                Class::Mobile => self.scenario.mobile_cache_mb,
                Class::Laptop => self.scenario.laptop_cache_mb,
                Class::Supporter => self.scenario.supporter_cache_mb,
            }
    }

    // ---- what peers know and hold ----

    /// Makes `node` know `release`, by decoding and verifying its real
    /// signed manifest. Returns whether that was news.
    fn learn(&mut self, node: usize, release: usize) -> bool {
        if self.peers[node].known.contains_key(&release) {
            return false;
        }
        let info = &self.world.releases[release];
        let manifest = SignedManifest::decode(&info.manifest_bytes)
            .expect("the simulated network delivers the manifest intact");
        let mut record = ReleaseRecord::new(info.key);
        if self.peers[node].revoked.contains(&release) {
            let revocation = info
                .revoked
                .as_ref()
                .expect("a known revocation exists")
                .1
                .clone();
            record
                .apply_revocation(revocation)
                .expect("the revocation is of this release");
        } else {
            record
                .apply_manifest(manifest)
                .expect("a first manifest of a standing release");
        }
        self.peers[node].known.insert(
            release,
            Known {
                record,
                last_check: None,
                held: [None, None],
            },
        );
        true
    }

    /// Makes sure `node` has a (possibly empty) copy at `bitrate`. False
    /// if the release is revoked as far as the node knows.
    fn open_copy(&mut self, node: usize, release: usize, bitrate: usize) -> bool {
        self.learn(node, release);
        let tracks = self.world.releases[release].tracks.len();
        let now = self.now;
        let known = self.peers[node]
            .known
            .get_mut(&release)
            .expect("just learned");
        if known.held[bitrate].is_some() {
            return true;
        }
        let Some(manifest) = known.record.latest() else {
            return false;
        };
        let copy = LocalCopy::new(manifest, self.world.bitrates[bitrate])
            .expect("every track has both renditions");
        known.held[bitrate] = Some(Held {
            copy,
            have: vec![0; tracks],
            ready: vec![0; tracks],
            inflight: vec![false; tracks],
            complete: 0,
            bytes: 0,
            last_used: now,
            pinned: false,
            head_only: false,
        });
        if let Err(position) = self.peers[node].library.binary_search(&release) {
            self.peers[node].library.insert(position, release);
        }
        true
    }

    /// Gives `node` complete copies of `release` at both bitrates (an
    /// origin's stock).
    fn stock(&mut self, node: usize, release: usize) {
        for bitrate in 0..2 {
            self.open_copy(node, release, bitrate);
            for track in 0..self.world.releases[release].tracks.len() {
                let size = self.world.releases[release].tracks[track].size[bitrate];
                self.grant(node, release, bitrate, track, size);
            }
        }
    }

    fn held(&self, node: usize, release: usize, bitrate: usize) -> Option<&Held> {
        self.peers[node].known.get(&release)?.held[bitrate].as_ref()
    }

    fn held_mut(&mut self, node: usize, release: usize, bitrate: usize) -> Option<&mut Held> {
        self.peers[node].known.get_mut(&release)?.held[bitrate].as_mut()
    }

    fn has_track(&self, node: usize, release: usize, bitrate: usize, track: usize) -> bool {
        self.held(node, release, bitrate).is_some_and(|held| {
            held.have[track] == self.world.releases[release].tracks[track].size[bitrate]
        })
    }

    /// Records `bytes` more verified bytes of a track, marking the chunks
    /// in the real copy, and makes room if the cache is now too full.
    fn grant(&mut self, node: usize, release: usize, bitrate: usize, track: usize, bytes: u64) {
        let size = self.world.releases[release].tracks[track].size[bitrate];
        let Some(held) = self.held_mut(node, release, bitrate) else {
            return;
        };
        let before = held.have[track];
        let after = (before + bytes).min(size);
        held.have[track] = after;
        held.copy
            .mark_range_verified(track, before / CHUNK_SIZE * CHUNK_SIZE..after)
            .expect("the track exists");
        held.bytes += after - before;
        if after > before {
            held.head_only = false;
        }
        let first_complete = after == size && before < size && {
            held.complete += 1;
            held.complete == 1
        };
        debug_assert_eq!(after == size, held.copy.is_track_complete(track));
        self.peers[node].cache_bytes += after - before;
        if after == size && before < size && self.is_listener(node) && self.is_online(node) {
            self.track_online[(self.track_base[release] + track) * 2 + bitrate] += 1;
        }
        if first_complete {
            self.holder_changed(node, release, bitrate, true);
        }
        self.evict(node);
    }

    /// A listener device starts or stops holding a whole track of a
    /// release.
    fn holder_changed(&mut self, node: usize, release: usize, bitrate: usize, gained: bool) {
        if !self.is_listener(node) {
            return;
        }
        let index = release * 2 + bitrate;
        let weight = self.world.devices[node].weight;
        let online = u32::from(self.is_online(node));
        if gained {
            self.replicas[index] += 1;
            self.weights[index] += weight;
            self.online_holders[index] += online;
            self.holders[index].push(node as u32);
        } else {
            self.replicas[index] -= 1;
            self.weights[index] -= weight;
            self.online_holders[index] -= online;
            let list = &mut self.holders[index];
            if let Some(position) = list.iter().position(|&holder| holder as usize == node) {
                list.swap_remove(position);
            }
        }
    }

    /// Counts a device's whole copies in or out of what is online.
    fn count_online(&mut self, node: usize, online: bool) {
        for (&release, known) in &self.peers[node].known {
            for (bitrate, held) in known.held.iter().enumerate() {
                let Some(held) = held else {
                    continue;
                };
                let change = |count: &mut u32| {
                    if online {
                        *count += 1;
                    } else {
                        *count -= 1;
                    }
                };
                if held.complete > 0 {
                    change(&mut self.online_holders[release * 2 + bitrate]);
                }
                for (track, &have) in held.have.iter().enumerate() {
                    if have == self.world.releases[release].tracks[track].size[bitrate] {
                        change(
                            &mut self.track_online
                                [(self.track_base[release] + track) * 2 + bitrate],
                        );
                    }
                }
            }
        }
    }

    /// The hourly sample, after the warm-up: which releases some online
    /// listener device holds, and how much the devices online could
    /// upload.
    fn sample(&mut self) {
        if self.now < self.scenario.warmup_days * DAY {
            return;
        }
        let now = self.now;
        for release in 0..self.world.releases.len() {
            if !self.release_is_listed(release, now) {
                continue;
            }
            self.metrics.listed_hours[release] += 1;
            for bitrate in 0..2 {
                let index = release * 2 + bitrate;
                self.metrics.available_hours[release][bitrate] +=
                    u32::from(self.online_holders[index] > 0);
                let weight = (self.weights[index] as usize).min(self.nobody_online_ppm.len() - 1);
                self.metrics.predicted_ppm[release][bitrate] +=
                    1_000_000 - u64::from(self.nobody_online_ppm[weight]);
            }
        }
        let hour = ((now / HOUR) % 24) as usize;
        self.metrics.hour_samples[hour] += 1;
        for position in 0..self.online.len() {
            let node = self.online[position];
            if !self.on_cell(node) {
                self.metrics.hour_capacity_kbit[hour] += self.link(node).1;
            }
        }
    }

    fn drop_copy(&mut self, node: usize, release: usize, bitrate: usize) {
        let Some(known) = self.peers[node].known.get_mut(&release) else {
            return;
        };
        let Some(held) = known.held[bitrate].take() else {
            return;
        };
        let gone = known.held.iter().all(Option::is_none);
        self.peers[node].cache_bytes -= held.bytes;
        if self.is_listener(node) && self.is_online(node) {
            for (track, &have) in held.have.iter().enumerate() {
                if have == self.world.releases[release].tracks[track].size[bitrate] {
                    self.track_online[(self.track_base[release] + track) * 2 + bitrate] -= 1;
                }
            }
        }
        if held.complete > 0 {
            self.holder_changed(node, release, bitrate, false);
        }
        if gone {
            if let Ok(position) = self.peers[node].library.binary_search(&release) {
                self.peers[node].library.remove(position);
            }
            // A device has no use for the manifest of a release it holds
            // nothing of; if the listener comes back to it, it is fetched
            // again. A revocation is remembered separately, for good.
            self.peers[node].known.remove(&release);
        }
    }

    /// Evicts copies, as core's policy chooses, until the cache fits.
    fn evict(&mut self, node: usize) {
        let limit = self.cache_limit(node);
        if self.peers[node].cache_bytes <= limit {
            return;
        }
        let policy = self.scenario.eviction;
        let now = self.now;
        let mut entries = Vec::new();
        for (&release, known) in &self.peers[node].known {
            for (bitrate, held) in known.held.iter().enumerate() {
                let Some(held) = held else {
                    continue;
                };
                // Not what is being fetched or played right now.
                if held.inflight.iter().any(|&busy| busy) || held.last_used == now {
                    continue;
                }
                let (mut local_replicas, mut local_weight) = (0, 0);
                if policy != Eviction::Lru {
                    for &neighbour in &self.peers[node].neighbours {
                        if self
                            .held(neighbour, release, bitrate)
                            .is_some_and(|h| h.complete > 0)
                        {
                            local_replicas += 1;
                            local_weight += self.world.devices[neighbour].weight;
                        }
                    }
                }
                let index = release * 2 + bitrate;
                // The server's figures count this device too, if it holds
                // a whole track.
                let own = held.complete > 0;
                let hints = self.scenario.eviction_hints;
                entries.push(Entry {
                    id: (release, bitrate),
                    bytes: held.bytes,
                    last_used: held.last_used,
                    local_replicas,
                    // The rarity policies take the hint as it comes; the
                    // scored ones want the number of other holders.
                    hinted_replicas: match policy {
                        Eviction::Lru | Eviction::RarityLocal | Eviction::RarityHint => {
                            Some(self.replica_hint[index])
                        }
                        _ if hints => Some(self.replica_hint[index].saturating_sub(u32::from(own))),
                        _ => None,
                    },
                    local_weight,
                    hinted_weight: hints.then(|| {
                        self.weight_hint[index].saturating_sub(if own {
                            self.world.devices[node].weight
                        } else {
                            0
                        })
                    }),
                    demand_permille: if hints {
                        (u64::from(self.demand_hint[release]) * 1000
                            / self.scenario.demand_full_plays_per_week)
                            .min(1000) as u32
                    } else {
                        1000
                    },
                    pinned: held.pinned,
                    head_only: held.head_only,
                });
            }
        }
        let need = self.peers[node].cache_bytes - limit;
        let before = self.peers[node].cache_bytes;
        for (release, bitrate) in cache::victims(policy, &entries, need, now) {
            if !(self.scenario.keep_heads && self.shrink_to_heads(node, release, bitrate)) {
                self.drop_copy(node, release, bitrate);
            }
            self.metrics.evictions += 1;
        }
        // Keeping the starts frees less than dropping; go round again
        // until the cache fits or nothing more can go.
        if self.peers[node].cache_bytes < before {
            self.evict(node);
        }
    }

    /// Reduces a copy to the first chunks of each track, keeping them
    /// verified in a fresh real copy. False if that would free nothing
    /// (it is already only starts) or the release no longer stands.
    fn shrink_to_heads(&mut self, node: usize, release: usize, bitrate: usize) -> bool {
        let head = self.scenario.kept_head_chunks * CHUNK_SIZE;
        let sizes: Vec<u64> = self.world.releases[release]
            .tracks
            .iter()
            .map(|track| track.size[bitrate])
            .collect();
        let rate = self.world.bitrates[bitrate];
        let Some(known) = self.peers[node].known.get_mut(&release) else {
            return false;
        };
        let (Some(held), Some(manifest)) = (known.held[bitrate].as_mut(), known.record.latest())
        else {
            return false;
        };
        if held.head_only {
            return false;
        }
        let mut copy = LocalCopy::new(manifest, rate).expect("every track has both renditions");
        let mut bytes = 0;
        let had_complete = held.complete > 0;
        held.complete = 0;
        let mut lost = Vec::new();
        for (track, &size) in sizes.iter().enumerate() {
            let keep = if held.have[track] == size && size <= head {
                held.complete += 1;
                size
            } else {
                if held.have[track] == size {
                    lost.push(track);
                }
                held.have[track].min(head) / CHUNK_SIZE * CHUNK_SIZE
            };
            copy.mark_range_verified(track, 0..keep)
                .expect("the track exists");
            held.have[track] = keep;
            bytes += keep;
        }
        let freed = held.bytes - bytes;
        held.copy = copy;
        held.bytes = bytes;
        held.head_only = true;
        let now_complete = held.complete > 0;
        self.peers[node].cache_bytes -= freed;
        if had_complete && !now_complete {
            self.holder_changed(node, release, bitrate, false);
        }
        if self.is_listener(node) && self.is_online(node) {
            for track in lost {
                self.track_online[(self.track_base[release] + track) * 2 + bitrate] -= 1;
            }
        }
        true
    }

    /// The fallback origin stores blobs and holds no keys. It keeps asking
    /// the artist's origin, so what it can say about a release is as fresh
    /// as the origin's last answer.
    fn touch_fallback(&mut self, release: usize) {
        let fallback = self.fallback();
        let origin = self.origin_of(self.world.releases[release].artist);
        let as_of = if self.is_online(origin) {
            self.now
        } else {
            self.last_offline[origin]
        };
        if let Some(known) = self.peers[fallback].known.get_mut(&release) {
            known.last_check = Some(timestamp(as_of));
        }
    }

    fn context<'a>(&self, node: usize, release: usize, known: &'a Known) -> CopyContext<'a> {
        let now = timestamp(self.now);
        CopyContext {
            record: &known.record,
            now,
            last_revocation_check: if self.is_authority(node, release) {
                Some(now)
            } else {
                known.last_check
            },
            revocation_grace_secs: self.scenario.grace_hours * 3600,
        }
    }

    /// Whether `source` would serve the track right now. The decision that
    /// matters, whether the copy may be served, is core's.
    fn would_serve(
        &mut self,
        source: usize,
        release: usize,
        bitrate: usize,
        track: usize,
    ) -> Serve {
        if !self.is_online(source) {
            return Serve::Gone;
        }
        if source == self.fallback() {
            self.touch_fallback(release);
        }
        if !self.has_track(source, release, bitrate, track) {
            return Serve::No;
        }
        let known = &self.peers[source].known[&release];
        let held = known.held[bitrate].as_ref().expect("has the track");
        if !held
            .copy
            .may_serve_chunk(track, 0, &self.context(source, release, known))
        {
            return Serve::No;
        }
        if self.active_uploads(source) >= self.upload_slots(source) {
            return Serve::No;
        }
        if self.on_cell(source) {
            let day = self.now / DAY;
            let peer = &self.peers[source];
            if peer.cell_day == day
                && peer.cell_bytes >= self.scenario.cell_upload_mb_per_day * 1_000_000
            {
                return Serve::No;
            }
        }
        Serve::Yes
    }

    /// What `source` says when asked about a revocation of `release`: the
    /// node's rule. The origin answers as of now; anyone else passes on
    /// the time of the answer it holds, while that is fresh.
    fn answer(&mut self, source: usize, release: usize) -> Answer {
        if source == self.fallback() {
            self.touch_fallback(release);
        }
        let Some(known) = self.peers[source].known.get(&release) else {
            return if self.peers[source].revoked.contains(&release) {
                Answer::Revoked
            } else {
                Answer::CannotSay
            };
        };
        if known.record.is_revoked() {
            return Answer::Revoked;
        }
        let context = self.context(source, release, known);
        match context.last_revocation_check {
            Some(as_of) if context.revocation_check_is_fresh() => Answer::NoneKnown(as_of),
            _ => Answer::CannotSay,
        }
    }

    fn note_check(&mut self, node: usize, release: usize, as_of: Timestamp) {
        let as_of = as_of.min(timestamp(self.now));
        if let Some(known) = self.peers[node].known.get_mut(&release) {
            if known.last_check.is_none_or(|held| held < as_of) {
                known.last_check = Some(as_of);
            }
        }
    }

    // ---- takedowns ----

    fn revoke(&mut self, release: usize) {
        let listeners = self.listeners();
        let holders = (0..listeners)
            .filter(|&peer| {
                self.peers[peer]
                    .known
                    .get(&release)
                    .is_some_and(|k| k.held.iter().any(Option::is_some))
            })
            .map(|peer| (peer, self.is_online(peer)))
            .collect();
        self.takedown_of
            .insert(release, self.metrics.takedowns.len());
        self.metrics.takedowns.push(Takedown {
            at: self.now,
            holders,
            ..Takedown::default()
        });
        let origin = self.origin_of(self.world.releases[release].artist);
        self.learn_revocation(origin, release);
        // The artist pushes it to the fallback origin directly.
        if self.scenario.fallback_origin {
            self.learn_revocation(self.fallback(), release);
        }
    }

    /// `node` receives the revocation of `release`: core's record applies
    /// the real signed revocation, the copies go, and with gossip on the
    /// node tells others.
    fn learn_revocation(&mut self, node: usize, release: usize) {
        if !self.peers[node].revoked.insert(release) {
            return;
        }
        let revocation = self.world.releases[release]
            .revoked
            .as_ref()
            .expect("revoked")
            .1
            .clone();
        if let Some(known) = self.peers[node].known.get_mut(&release) {
            known
                .record
                .apply_revocation(revocation)
                .expect("the revocation is of this release");
        }
        for bitrate in 0..2 {
            self.drop_copy(node, release, bitrate);
        }
        if self.is_listener(node) {
            let takedown = self.takedown_of[&release];
            self.metrics.takedowns[takedown]
                .learned
                .insert(node, self.now);
        }
        if self.scenario.control_gossip && node != self.fallback() && self.is_online(node) {
            for _ in 0..self.scenario.gossip_fanout {
                if let Some(peer) = self.random_online(node) {
                    let delay = self.round_trip(node, peer) / 2;
                    self.push(self.now + delay.max(1), Event::Gossip { peer, release });
                }
            }
        }
    }

    // ---- coming and going ----

    fn random_online(&mut self, not: usize) -> Option<usize> {
        if self.online.is_empty() || (self.online.len() == 1 && self.online[0] == not) {
            return None;
        }
        loop {
            let peer = self.online[self.rng.below(self.online.len() as u64) as usize];
            if peer != not {
                return Some(peer);
            }
        }
    }

    fn come_online(&mut self, node: usize, index: usize) {
        self.current[node] = Some(index);
        if !self.is_listener(node) {
            return;
        }
        self.online_position[node] = self.online.len();
        self.online.push(node);
        self.count_online(node, true);
        self.maintain(node);
        if self.scenario.control_gossip {
            // Catch up on what was missed: ask one peer for what it knows.
            if let Some(other) = self.random_online(node) {
                let news: Vec<usize> = self.peers[other]
                    .revoked
                    .difference(&self.peers[node].revoked)
                    .copied()
                    .collect();
                for release in news {
                    self.learn_revocation(node, release);
                }
            }
        }
        self.stock_desktop(node);
        self.peers[node].refresh_generation += 1;
        if self.scenario.refresh_hours > 0 {
            self.refresh(node);
        }
        let interval = self.world.online[node][index];
        if interval.listen_end > interval.start {
            self.push(self.now, Event::Listen { peer: node, index });
        }
    }

    fn go_offline(&mut self, node: usize) {
        self.current[node] = None;
        self.last_offline[node] = self.now;
        if self.is_listener(node) {
            self.count_online(node, false);
            let position = self.online_position[node];
            let last = self.online.pop().expect("an online node is in the list");
            if last != node {
                self.online[position] = last;
                self.online_position[last] = position;
            }
            self.online_position[node] = usize::MAX;
        }
    }

    /// The scheduled refresh: for every release held, ask the artist's
    /// origin (or the fallback origin when that is down) what it knows.
    fn refresh(&mut self, peer: usize) {
        let held: Vec<usize> = self.peers[peer]
            .known
            .iter()
            .filter(|(_, known)| known.held.iter().any(Option::is_some))
            .map(|(&release, _)| release)
            .collect();
        for release in held {
            let origin = self.origin_of(self.world.releases[release].artist);
            let source = if self.is_online(origin) {
                self.metrics.status_requests[0] += 1;
                origin
            } else if self.scenario.fallback_origin {
                self.metrics.status_requests[1] += 1;
                self.fallback()
            } else {
                continue;
            };
            match self.answer(source, release) {
                Answer::Revoked => self.learn_revocation(peer, release),
                Answer::NoneKnown(as_of) => self.note_check(peer, release, as_of),
                Answer::CannotSay => {}
            }
        }
        let every = self.scenario.refresh_hours * HOUR;
        let wait = every
            - self
                .rng
                .below(every * self.scenario.refresh_jitter_percent / 100 + 1);
        let generation = self.peers[peer].refresh_generation;
        if self.now + wait < self.online_until(peer) {
            self.push(self.now + wait, Event::Refresh { peer, generation });
        }
    }

    /// Keeps the peer's neighbour table full, as core's policy chooses.
    fn maintain(&mut self, peer: usize) {
        let k = self.scenario.content_neighbours as usize;
        let mut keep: Vec<usize> = self.peers[peer].neighbours.clone();
        keep.retain(|&n| self.believed_online(n));
        if keep.len() >= k || self.online.len() < 2 {
            self.peers[peer].neighbours = keep;
            return;
        }
        let overlay = self.scenario.overlay;
        // In a cohort, most random peers are in another one; the server
        // points the peer at more candidates to make up for it.
        let looks = self.scenario.candidate_sample * if overlay == Overlay::Cohort { 5 } else { 1 };
        let mut candidates = keep.clone();
        for _ in 0..looks {
            if let Some(other) = self.random_online(peer) {
                if !candidates.contains(&other) {
                    candidates.push(other);
                }
            }
        }
        let noisy = overlay == Overlay::Sketch && self.scenario.sketch_epsilon > 0;
        if noisy {
            self.refresh_sketch(peer);
            for &other in &candidates {
                self.refresh_sketch(other);
            }
        }
        let scored: Vec<(usize, u32)> = candidates
            .iter()
            .map(|&other| {
                let score = match overlay {
                    Overlay::Random => 0,
                    Overlay::Sketch => {
                        let overlap = topology::jaccard_permille(
                            &self.peers[peer].library,
                            &self.peers[other].library,
                        );
                        if noisy {
                            let estimate = self.sketch_estimate(peer, other);
                            let error = estimate - i64::from(overlap);
                            self.metrics.sketch_pairs += 1;
                            self.metrics.sketch_error_squares += (error * error) as u64;
                            self.metrics.sketch_true_sum += u64::from(overlap);
                            estimate.clamp(0, 1000) as u32
                        } else {
                            overlap
                        }
                    }
                    Overlay::Cohort => u32::from(
                        self.cohort[peer] != GENERAL && self.cohort[peer] == self.cohort[other],
                    ),
                };
                (other, score)
            })
            .collect();
        if overlay == Overlay::Sketch && !noisy {
            // To compare libraries the two must show them to each other.
            for &other in &candidates {
                self.peers[peer].seen_libraries[other / 64] |= 1 << (other % 64);
                self.peers[other].seen_libraries[peer / 64] |= 1 << (peer % 64);
            }
        }
        let taste = if overlay == Overlay::Random {
            0
        } else {
            self.scenario.taste_percent as u32
        };
        self.peers[peer].neighbours = topology::select_neighbours(k, taste, &scored);
    }

    /// The chance in millionths that a bit of a sketch is flipped:
    /// `1 / (e^epsilon + 1)`.
    fn flip_ppm(&self) -> u64 {
        [0, 268_941, 119_203, 47_426][self.scenario.sketch_epsilon as usize]
    }

    /// Makes the peer's sketch for today, if it has none yet: for each of
    /// 256 hash functions one bit of the smallest hash in the library,
    /// flipped with the configured chance. Which bits are flipped is
    /// fixed per device, or the noise could be averaged away.
    fn refresh_sketch(&mut self, node: usize) {
        let day = self.now / DAY + 1;
        if self.peers[node].sketch_day == day {
            return;
        }
        let seed = self.scenario.seed;
        let flip = self.flip_ppm();
        let mut smallest = [u64::MAX; 256];
        for &release in &self.peers[node].library {
            let hash = self.release_hash[release];
            for (slot, salt) in smallest.iter_mut().zip(&self.sketch_salt) {
                let mut value = (hash ^ salt).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                value ^= value >> 29;
                value = value.wrapping_mul(0x94D0_49BB_1331_11EB);
                value ^= value >> 32;
                *slot = (*slot).min(value);
            }
        }
        let empty = self.peers[node].library.is_empty();
        let mut sketch = [0u64; 4];
        for (position, &value) in smallest.iter().enumerate() {
            let own = mix(seed, &[13, node as u64, position as u64]);
            let bit = if empty {
                // Nothing to hash: a random bit, not the same for all.
                own >> 63
            } else {
                value.wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 63
            };
            let flipped = bit ^ u64::from(own % 1_000_000 < flip);
            sketch[position / 64] |= flipped << (position % 64);
        }
        self.peers[node].sketch = sketch;
        self.peers[node].sketch_day = day;
    }

    /// The overlap of two libraries as their sketches suggest, in
    /// thousandths; noise can take it below zero or above one.
    fn sketch_estimate(&self, a: usize, b: usize) -> i64 {
        let differing: u32 = (0..4)
            .map(|word| (self.peers[a].sketch[word] ^ self.peers[b].sketch[word]).count_ones())
            .sum();
        let matching = 256 - i64::from(differing);
        // Bits match with chance 1/2 + c J / 2, where c = (1 - 2f)^2.
        let keep = 1_000_000 - 2 * self.flip_ppm() as i64;
        let c_ppm = keep * keep / 1_000_000;
        (2 * matching - 256) * 1_000_000_000 / (256 * c_ppm)
    }

    // ---- fetching ----

    /// Who might serve the track, and how long finding that out takes.
    fn candidates(
        &mut self,
        peer: usize,
        release: usize,
        bitrate: usize,
        track: usize,
        exclude: Option<usize>,
    ) -> (Vec<(usize, SourceClass)>, Ms) {
        if self.scenario.low_rendition_from_origins_only && bitrate == 0 {
            // The data-saver rendition is not in the mesh at all.
            self.ask_delay = 0;
            let origin = self.origin_of(self.world.releases[release].artist);
            let mut out = Vec::new();
            if Some(origin) != exclude {
                out.push((origin, SourceClass::Origin));
            }
            if self.scenario.fallback_origin && Some(self.fallback()) != exclude {
                out.push((self.fallback(), SourceClass::Fallback));
            }
            return (out, 0);
        }
        // Only peers that have shown each other whole libraries know who
        // has what; a noisy sketch does not say.
        let knows_libraries =
            self.scenario.overlay == Overlay::Sketch && self.scenario.sketch_epsilon == 0;
        let mut out = Vec::new();
        let (mut asked, mut silent, mut slowest) = (0u64, false, 0);
        for neighbour in self.peers[peer].neighbours.clone() {
            if Some(neighbour) == exclude {
                continue;
            }
            let holds = self.has_track(neighbour, release, bitrate, track);
            if !self.is_online(neighbour) {
                // Gone, but not yet noticed. A peer that knows its
                // neighbours' libraries will try it; one that asks gets no
                // answer.
                if knows_libraries && holds {
                    out.push((neighbour, SourceClass::Neighbour));
                }
                silent = true;
                continue;
            }
            if !knows_libraries {
                asked += 1;
                slowest = slowest.max(self.round_trip(peer, neighbour));
            }
            if holds {
                out.push((neighbour, SourceClass::Neighbour));
            }
        }
        // A peer that needs a relay to reach some peers asks the ones it
        // can reach directly first.
        if self.scenario.nat_aware && self.world.devices[peer].hard_nat {
            out.sort_by_key(|&(neighbour, _)| self.world.devices[neighbour].hard_nat);
        }
        // Without libraries the peer asks every neighbour at once which of
        // them has the track, and each of them learns what it wants.
        let delay = if knows_libraries || (asked == 0 && !silent) {
            0
        } else if let Some(&(first, _)) = out.first() {
            self.round_trip(peer, first)
        } else if silent {
            self.scenario.ask_timeout_ms
        } else {
            slowest
        };
        let mut delay = delay;
        self.ask_delay = delay;
        let lookup = self.scenario.holder_lookup;
        let origin = self.origin_of(self.world.releases[release].artist);
        let artist = self.world.releases[release].artist;
        // What it costs to find out that the origin gives no answer, and
        // to ask the mirrors. Counted only when there is something to do
        // next: with the origin alone the device goes straight on to
        // fetching from it, and finds out there.
        let mut lookup_wait = 0;
        let mut by_mirror = false;
        let answered = match lookup {
            Lookup::None => false,
            Lookup::Origin if self.is_online(origin) => true,
            Lookup::Origin => {
                let mirrors = self.scenario.lookup_mirrors;
                if out.is_empty() && (mirrors > 0 || self.scenario.remember_holders) {
                    // Unless the device already knows the origin is away,
                    // it waits for it first.
                    if self.peers[peer].origin_down_until[artist] <= self.now {
                        lookup_wait += self.scenario.ask_timeout_ms;
                    }
                    for n in 0..mirrors {
                        match self.mirror_of(artist, n) {
                            Some(mirror) if self.is_online(mirror) => {
                                by_mirror = true;
                                break;
                            }
                            Some(_) => lookup_wait += self.scenario.ask_timeout_ms,
                            None => {}
                        }
                    }
                }
                by_mirror
            }
            _ => true,
        };
        delay += lookup_wait;
        self.metrics.mirror_lookups += u64::from(by_mirror);
        if !answered && out.is_empty() && lookup == Lookup::Origin {
            // Nobody answers. A device that remembers holders tries them,
            // without knowing whether they are online or still have it.
            let most = self.scenario.lookup_holders as usize;
            let remembered = self.peers[peer]
                .remembered
                .get(&(release * 2 + bitrate))
                .cloned()
                .unwrap_or_default();
            for holder in remembered {
                let holder = holder as usize;
                if holder != peer && Some(holder) != exclude && out.len() < most {
                    out.push((holder, SourceClass::KnownHolder));
                }
            }
            if out.is_empty() {
                self.metrics.unanswered_lookups += 1;
            } else {
                self.metrics.remembered_lookups += 1;
            }
        } else if answered && out.is_empty() {
            // No neighbour has it: look further. Where a list is started
            // varies, so that the load is spread.
            let start = mix(
                self.scenario.seed,
                &[17, peer as u64, release as u64, self.now],
            ) as usize;
            let most = self.scenario.lookup_holders as usize;
            let own_delay = self.link(peer).2;
            if lookup == Lookup::Cohort {
                // Ask more devices that are online, of the same cohort if
                // the peer has one. Each of them learns what it wants.
                let count = self.online.len();
                let mut asked_more = 0;
                for step in 0..count {
                    if asked_more == self.scenario.cohort_ask {
                        break;
                    }
                    let other = self.online[(start % count + step) % count];
                    if other == peer
                        || Some(other) == exclude
                        || self.peers[peer].neighbours.contains(&other)
                        || (self.cohort[peer] != GENERAL && self.cohort[other] != self.cohort[peer])
                    {
                        continue;
                    }
                    asked_more += 1;
                    if out.len() < most && self.has_track(other, release, bitrate, track) {
                        out.push((other, SourceClass::KnownHolder));
                    }
                }
                self.metrics.ask_disclosures += asked_more;
                // A connection and a question to devices on home networks.
                delay += 4 * (own_delay + self.scenario.wifi_delay_ms);
            } else {
                let index = release * 2 + bitrate;
                let count = self.holders[index].len();
                let record = self.scenario.dht_record_minutes * MINUTE;
                for step in 0..count {
                    let holder = self.holders[index][(start % count + step) % count] as usize;
                    // A tracker or an origin knows who is online; a
                    // record in a hash table lingers.
                    let listed = self.is_online(holder)
                        || (lookup == Lookup::Dht
                            && self.now.saturating_sub(self.last_offline[holder]) <= record);
                    if holder != peer
                        && Some(holder) != exclude
                        && listed
                        && self.has_track(holder, release, bitrate, track)
                    {
                        out.push((holder, SourceClass::KnownHolder));
                        if out.len() == most {
                            break;
                        }
                    }
                }
                delay += if lookup == Lookup::Dht {
                    self.scenario.dht_lookup_ms
                } else {
                    2 * (own_delay + self.scenario.origin_delay_ms)
                };
            }
            self.metrics.lookups += 1;
            if self.scenario.remember_holders && lookup == Lookup::Origin {
                // Newest first, without repeats, up to the limit.
                let limit = self.scenario.remembered_holders as usize;
                let list = self.peers[peer]
                    .remembered
                    .entry(release * 2 + bitrate)
                    .or_default();
                let mut merged: Vec<u32> = out
                    .iter()
                    .filter(|&&(_, class)| class == SourceClass::KnownHolder)
                    .map(|&(holder, _)| holder as u32)
                    .collect();
                for holder in list.iter() {
                    if !merged.contains(holder) {
                        merged.push(*holder);
                    }
                }
                merged.truncate(limit);
                *list = merged;
            }
        }
        self.metrics.ask_disclosures += asked;
        self.metrics.asks += u64::from(asked > 0);
        if Some(origin) != exclude {
            out.push((origin, SourceClass::Origin));
        }
        if self.scenario.fallback_origin && Some(self.fallback()) != exclude {
            out.push((self.fallback(), SourceClass::Fallback));
        }
        (out, delay)
    }

    /// One source, as the node does it: connect if needed, fetch the
    /// manifest if needed, ask about a revocation, have the size proved,
    /// then request the data.
    #[allow(clippy::too_many_arguments)]
    fn attempt(
        &mut self,
        peer: usize,
        source: usize,
        class: SourceClass,
        release: usize,
        bitrate: usize,
        track: usize,
        need_manifest: &mut bool,
    ) -> Attempt {
        let round_trip = self.round_trip(peer, source);
        let artist = self.world.releases[release].artist;
        let mut cost = 0;
        if !class.is_peer() {
            if class == SourceClass::Origin && self.peers[peer].origin_down_until[artist] > self.now
            {
                return Attempt::Fails(0);
            }
            // Neighbours are already connected; an origin needs a
            // handshake.
            cost += round_trip;
        }
        if class == SourceClass::KnownHolder {
            // Not a neighbour: a connection has to be made first.
            cost += round_trip;
        }
        if !self.is_online(source) {
            if class == SourceClass::Origin {
                self.peers[peer].origin_down_until[artist] = self.now + ORIGIN_DOWN_MEMORY;
            }
            self.metrics.dead_attempts += 1;
            return Attempt::Fails(self.scenario.dead_source_timeout_ms);
        }
        if *need_manifest {
            *need_manifest = false;
            cost += round_trip;
        }
        cost += round_trip;
        match self.answer(source, release) {
            Answer::Revoked => {
                self.learn_revocation(peer, release);
                return Attempt::Revoked;
            }
            Answer::NoneKnown(as_of) => self.note_check(peer, release, as_of),
            Answer::CannotSay => {}
        }
        cost += round_trip;
        match self.would_serve(source, release, bitrate, track) {
            Serve::Yes => {}
            Serve::Gone | Serve::No => {
                self.metrics.refusals += 1;
                return Attempt::Fails(cost);
            }
        }
        if self.is_listener(source)
            && self.world.devices[source].faulty
            && self.rng.percent(self.scenario.faulty_corrupt_percent)
        {
            // The first chunk does not verify. The source is not asked
            // again for this track.
            let rate = self.rate(source, peer);
            self.metrics.hash_failures += 1;
            self.metrics.wasted_bytes += CHUNK_SIZE;
            self.metrics.uploaded[source] += CHUNK_SIZE;
            return Attempt::Fails(cost + round_trip + CHUNK_SIZE * 8 / rate);
        }
        // Sometimes the other side is slow: busy, asleep, re-opening its
        // path through a NAT.
        if class.is_peer()
            && mix(
                self.scenario.seed,
                &[
                    15,
                    peer as u64,
                    source as u64,
                    release as u64,
                    track as u64,
                    self.now,
                ],
            ) % 100
                < self.scenario.slow_peer_percent
        {
            cost += self.scenario.slow_peer_ms;
        }
        Attempt::Serves(cost + round_trip)
    }

    /// Gets a track, or the rest of it, or just its start. Returns the
    /// time to the first verified chunk and where it came from, or `None`
    /// if nobody would serve it.
    fn acquire(
        &mut self,
        peer: usize,
        release: usize,
        bitrate: usize,
        track: usize,
        mode: Mode,
        exclude: Option<usize>,
    ) -> Option<(Ms, SourceClass)> {
        let mut need_manifest = self.learn(peer, release);
        if !self.open_copy(peer, release, bitrate) {
            return None;
        }
        let (candidates, mut elapsed) = self.candidates(peer, release, bitrate, track, exclude);
        let plan = fetch::plan(&candidates);
        let head = (self.scenario.head_chunks * CHUNK_SIZE)
            .min(self.world.releases[release].tracks[track].size[bitrate]);
        // With a hybrid start the origin sends the first chunks at once,
        // while the lookup that found these holders was still running.
        let mut head_start: Option<Ms> = None;
        if mode == Mode::Play
            && self.scenario.hybrid_start
            && plan
                .first()
                .is_some_and(|&(_, class)| class == SourceClass::KnownHolder)
        {
            let origin = self.origin_of(self.world.releases[release].artist);
            match self.attempt(
                peer,
                origin,
                SourceClass::Origin,
                release,
                bitrate,
                track,
                &mut need_manifest,
            ) {
                Attempt::Serves(cost) => {
                    let rate = self.rate(origin, peer);
                    let have = self
                        .held(peer, release, bitrate)
                        .map_or(0, |h| h.have[track]);
                    let bytes = head.saturating_sub(have);
                    self.account(peer, origin, SourceClass::Origin, release, bitrate, bytes);
                    self.metrics.hybrid_head_bytes += bytes;
                    self.grant(peer, release, bitrate, track, bytes);
                    head_start = Some(self.ask_delay + cost + CHUNK_SIZE * 8 / rate);
                }
                Attempt::Revoked => return None,
                Attempt::Fails(_) => {}
            }
        }
        let started = |first: Ms, class: SourceClass| {
            head_start.map_or((first, class), |at| (at, SourceClass::Origin))
        };
        let mut next = 0;
        let width = if mode == Mode::Play {
            fetch::hedge_width(&plan, self.scenario.hedge as usize)
        } else {
            1
        };
        if width >= 2 {
            // Hedged start: if the first chunk has not verified after a
            // while, the same chunks are asked of the next peer as well;
            // whoever delivers first carries on with the rest.
            let wait = self.scenario.hedge_after_ms;
            // (first chunk verified, data starts flowing, rate, source)
            let mut serving: Vec<(Ms, Ms, u64, usize)> = Vec::new();
            let mut failed_by = 0;
            let mut asked = 0;
            for (turn, &(source, class)) in plan[..width].iter().enumerate() {
                // The next request goes out when its turn comes, or as
                // soon as everyone asked so far has failed.
                let turn_at = turn as u64 * wait;
                let at = if serving.is_empty() {
                    failed_by.min(turn_at)
                } else {
                    turn_at
                };
                if serving.iter().any(|&(first, ..)| first <= at) {
                    break;
                }
                asked += 1;
                self.metrics.hedges_fired += u64::from(turn > 0);
                match self.attempt(
                    peer,
                    source,
                    class,
                    release,
                    bitrate,
                    track,
                    &mut need_manifest,
                ) {
                    Attempt::Serves(cost) => {
                        let rate = self.rate(source, peer);
                        serving.push((at + cost + CHUNK_SIZE * 8 / rate, at + cost, rate, source));
                    }
                    Attempt::Fails(cost) => failed_by = failed_by.max(at + cost),
                    Attempt::Revoked => return None,
                }
            }
            next = asked;
            let winner = serving
                .iter()
                .copied()
                .min_by_key(|&(first, _, _, source)| (first, source));
            if let Some((first, begins, _, winner)) = winner {
                // The others are cancelled when the first chunk verifies;
                // what they sent by then is thrown away.
                for &(_, begun, rate, source) in &serving {
                    if source != winner {
                        let sent = (first.saturating_sub(begun) * rate / 8).min(head);
                        self.metrics.wasted_bytes += sent;
                        self.metrics.uploaded[source] += sent;
                    }
                }
                let class = SourceClass::Neighbour;
                self.start_segment(
                    peer,
                    release,
                    bitrate,
                    track,
                    winner,
                    class,
                    elapsed + begins,
                );
                return Some(started(elapsed + first, class));
            }
            elapsed += failed_by;
        }
        for &(source, class) in &plan[next..] {
            match self.attempt(
                peer,
                source,
                class,
                release,
                bitrate,
                track,
                &mut need_manifest,
            ) {
                Attempt::Serves(cost) => {
                    let rate = self.rate(source, peer);
                    let first = elapsed + cost + CHUNK_SIZE * 8 / rate;
                    if mode == Mode::Head {
                        let have = self
                            .held(peer, release, bitrate)
                            .map_or(0, |h| h.have[track]);
                        let bytes = head.saturating_sub(have);
                        self.account(peer, source, class, release, bitrate, bytes);
                        self.grant(peer, release, bitrate, track, bytes);
                        let ready = self.now + elapsed + cost + head * 8 / rate;
                        if let Some(held) = self.held_mut(peer, release, bitrate) {
                            held.ready[track] = ready;
                        }
                    } else {
                        self.start_segment(
                            peer,
                            release,
                            bitrate,
                            track,
                            source,
                            class,
                            elapsed + cost,
                        );
                    }
                    return Some(started(first, class));
                }
                Attempt::Fails(cost) => elapsed += cost,
                Attempt::Revoked => return None,
            }
        }
        head_start.map(|at| (at, SourceClass::Origin))
    }

    /// Starts sending what the peer still lacks of a track, `delay` from
    /// now, until it is all there or one of the two goes offline.
    #[allow(clippy::too_many_arguments)]
    fn start_segment(
        &mut self,
        peer: usize,
        release: usize,
        bitrate: usize,
        track: usize,
        source: usize,
        class: SourceClass,
        delay: Ms,
    ) {
        let size = self.world.releases[release].tracks[track].size[bitrate];
        let have = self
            .held(peer, release, bitrate)
            .map_or(0, |held| held.have[track]);
        let target = self.limit.map_or(size, |limit| limit.min(size)).max(have);
        let remaining = target - have;
        if remaining == 0 {
            return;
        }
        let rate = self.rate(source, peer);
        let start = self.now + delay;
        let duration = (remaining * 8 / rate).max(1);
        let end = start + duration;
        let source_until = self.online_until(source);
        let cut = end
            .min(source_until)
            .min(self.online_until(peer))
            .max(self.now + 1);
        let bytes = if cut >= end {
            remaining
        } else {
            (u128::from(remaining) * u128::from(cut.saturating_sub(start)) / u128::from(duration))
                as u64
        };
        self.peers[source].uploads.push(cut);
        if self.on_cell(source) {
            let day = self.now / DAY;
            let sender = &mut self.peers[source];
            if sender.cell_day != day {
                sender.cell_day = day;
                sender.cell_bytes = 0;
            }
            sender.cell_bytes += bytes;
        }
        if let Some(held) = self.held_mut(peer, release, bitrate) {
            held.inflight[track] = true;
        }
        // Core has already decided this; the simulator only checks that
        // nothing reaches the wire that the protocol forbids.
        debug_assert!(self.world.releases[release].released_ms <= self.now);
        debug_assert!(!self.peers[source].revoked.contains(&release));
        let transfer = self.transfers.len();
        self.transfers.push(Transfer {
            peer,
            release,
            bitrate,
            track,
            source,
            class,
            bytes,
            complete: cut >= end,
            source_left: cut < end && cut == source_until,
        });
        self.push(cut, Event::Segment { transfer });
    }

    /// Books bytes that arrived and were kept.
    fn account(
        &mut self,
        peer: usize,
        source: usize,
        class: SourceClass,
        release: usize,
        bitrate: usize,
        bytes: u64,
    ) {
        let kind = class_index(class);
        let artist = self.world.releases[release].artist;
        let day = self.day();
        self.metrics.bytes[kind] += bytes;
        self.metrics.bytes_by_rendition[bitrate][kind] += bytes;
        self.metrics.days[day].bytes[kind] += bytes;
        self.metrics.artist_bytes[artist][kind] += bytes;
        self.metrics.hour_bytes[((self.now / HOUR) % 24) as usize][kind] += bytes;
        if self.on_cell(peer) {
            self.metrics.cell_bytes += bytes;
        }
        if self.is_listener(source) {
            self.metrics.uploaded[source] += bytes;
            if self.relayed(source, peer) {
                self.metrics.relayed_bytes += bytes;
            }
        } else if kind == ORIGIN {
            let hour =
                ((self.now / HOUR) as usize).min(self.metrics.origin_hours[artist].len() - 1);
            self.metrics.origin_hours[artist][hour] += bytes;
        }
    }

    fn segment_ended(&mut self, transfer: usize) {
        let Transfer {
            peer,
            release,
            bitrate,
            track,
            source,
            class,
            bytes,
            complete,
            source_left,
        } = self.transfers[transfer];
        self.account(peer, source, class, release, bitrate, bytes);
        if let Some(held) = self.held_mut(peer, release, bitrate) {
            held.inflight[track] = false;
        }
        self.grant(peer, release, bitrate, track, bytes);
        if source_left {
            self.metrics.source_losses += 1;
        }
        // Cut short: carry on with someone else, if still online and the
        // copy is still wanted (it may have been revoked meanwhile).
        if !complete
            && self.is_online(peer)
            && self.online_until(peer) > self.now
            && self.held(peer, release, bitrate).is_some()
        {
            self.acquire(
                peer,
                release,
                bitrate,
                track,
                Mode::Background,
                Some(source),
            );
        }
    }

    // ---- listening ----

    fn release_is_listed(&self, release: usize, at: Ms) -> bool {
        let info = &self.world.releases[release];
        info.released_ms <= at
            && info
                .revoked
                .as_ref()
                .is_none_or(|(revoked, _)| *revoked > at)
    }

    /// Builds the listener's queue for a stretch of listening. This is
    /// the listener, not the protocol: it uses its own random stream and
    /// depends on nothing the protocol does.
    fn start_listening(&mut self, peer: usize, index: usize) {
        let interval = self.world.online[peer][index];
        let mut rng = Rng::new(self.scenario.seed, &[7, peer as u64, index as u64]);
        let mut queue: Vec<Queued> = Vec::new();
        let mut at = interval.start;
        let mut add = |sim: &mut Sim,
                       rng: &mut Rng,
                       release: usize,
                       track: usize,
                       save: bool,
                       at: &mut Ms| {
            let skipped = rng.percent(sim.scenario.skip_percent);
            queue.push(Queued {
                release,
                track,
                at: *at,
                skipped,
                save,
            });
            let history = &mut sim.peers[peer].history;
            history.push((release, track));
            if history.len() > 300 {
                history.remove(0);
            }
            *at += if skipped {
                SKIP_AFTER
            } else {
                sim.world.releases[release].tracks[track].duration_ms
            };
        };
        // New releases by followed artists come first.
        let since = self.peers[peer].followed_until;
        self.peers[peer].followed_until = at;
        let mut fresh: Vec<usize> = Vec::new();
        for &artist in &self.world.devices[peer].follows {
            for &release in &self.world.artists[artist].releases {
                let released = self.world.releases[release].released_ms;
                if released > since && released <= at && self.release_is_listed(release, at) {
                    fresh.push(release);
                }
            }
        }
        for release in fresh.into_iter().take(2) {
            for track in 0..self.world.releases[release].tracks.len().min(3) {
                if at < interval.listen_end {
                    add(self, &mut rng, release, track, false, &mut at);
                }
            }
        }
        while at < interval.listen_end {
            let history = &self.peers[peer].history;
            let mut choice = None;
            if !history.is_empty() && rng.percent(self.scenario.repeat_percent) {
                // Something played before, more likely something recent.
                let len = history.len() as u64;
                let back = rng.below(len).min(rng.below(len)) as usize;
                let (release, track) = history[history.len() - 1 - back];
                if self.release_is_listed(release, at) {
                    choice = Some((release, track, false));
                }
            }
            if choice.is_none() {
                let artist = rng.weighted(&self.world.devices[peer].artist_cumulative);
                let mut total = 0;
                let listed: Vec<(usize, u64)> = self.world.artists[artist]
                    .releases
                    .iter()
                    .filter(|&&release| self.release_is_listed(release, at))
                    .map(|&release| {
                        // A release in its first two weeks draws five
                        // times the attention.
                        let released = self.world.releases[release].released_ms;
                        total += if released > 0 && at - released < 14 * DAY {
                            5
                        } else {
                            1
                        };
                        (release, total)
                    })
                    .collect();
                if let Some(&(_, total)) = listed.last() {
                    let pick = rng.below(total);
                    let release = listed[listed.partition_point(|&(_, sum)| sum <= pick)].0;
                    let track =
                        rng.below(self.world.releases[release].tracks.len() as u64) as usize;
                    choice = Some((release, track, rng.percent(self.scenario.save_percent)));
                }
            }
            match choice {
                Some((release, track, save)) => add(self, &mut rng, release, track, save, &mut at),
                // An artist with nothing listed right now: try again.
                None => at += 1000,
            }
        }
        self.peers[peer].queue = queue;
        if let Some(first) = self.peers[peer].queue.first() {
            self.push(
                first.at,
                Event::Play {
                    peer,
                    index,
                    position: 0,
                },
            );
        }
    }

    fn local_bitrate(&self, peer: usize, release: usize, track: usize) -> Option<usize> {
        [1, 0]
            .into_iter()
            .find(|&bitrate| self.has_track(peer, release, bitrate, track))
    }

    fn play(&mut self, peer: usize, index: usize, position: usize) {
        if self.current[peer] != Some(index) {
            return;
        }
        let Queued {
            release,
            track,
            skipped,
            save,
            ..
        } = self.peers[peer].queue[position];
        if let Some(next) = self.peers[peer].queue.get(position + 1) {
            self.push(
                next.at,
                Event::Play {
                    peer,
                    index,
                    position: position + 1,
                },
            );
        }
        if !self.release_is_listed(release, self.now) {
            return;
        }
        self.maintain(peer);
        let artist = self.world.releases[release].artist;
        let day = self.day();
        self.metrics.plays += 1;
        self.metrics.days[day].plays += 1;
        self.metrics.artist_plays[artist] += 1;
        self.metrics.release_plays[release] += 1;
        self.plays_today[release] += 1;
        if !skipped {
            self.metrics.paid_plays += 1;
            self.peers[peer].plays_now[artist] += 1;
        }
        // On mobile data the lower rendition is fetched; whatever is
        // already on the device is played as it is.
        let wanted = if self.on_cell(peer) { 0 } else { 1 };
        let now = self.now;
        let bitrate = self.local_bitrate(peer, release, track);
        let fetching = self
            .held(peer, release, wanted)
            .is_some_and(|held| held.inflight[track]);
        let started = self
            .held(peer, release, wanted)
            .map_or(0, |held| held.have[track]);
        // A play that will be skipped needs only its first seconds.
        let size = self.world.releases[release].tracks[track].size[wanted];
        let skip_bytes = (SKIP_AFTER / 1000 * u64::from(self.world.bitrates[wanted]) / 8).min(size);
        let enough = skipped && started >= skip_bytes;
        let window = self.scenario.fetch_window_secs;
        if skipped && window > 0 {
            // The player keeps a window ahead and stops when the listener
            // skips.
            self.limit =
                Some((SKIP_AFTER / 1000 + window) * u64::from(self.world.bitrates[wanted]) / 8);
        }
        if !(bitrate.is_some() || fetching || enough) {
            let request = &mut self.metrics.artist_requests[artist];
            request[0] += 1;
            request[1] +=
                u64::from(self.track_online[(self.track_base[release] + track) * 2 + wanted] > 0);
        }
        let waited: Option<Ms> = if bitrate.is_some() || fetching || enough {
            self.metrics.local_plays += 1;
            self.metrics.days[day].local += 1;
            None
        } else if started > 0 {
            // The start is here already (fetched ahead, or left from an
            // interrupted fetch). Play it and fetch the rest.
            let ready = self
                .held(peer, release, wanted)
                .map_or(now, |held| held.ready[track]);
            self.metrics.prefetched_plays += 1;
            self.acquire(peer, release, wanted, track, Mode::Background, None);
            Some(ready.saturating_sub(now))
        } else {
            match self.acquire(peer, release, wanted, track, Mode::Play, None) {
                Some((waited, class)) => {
                    self.metrics.first_from[class_index(class)] += 1;
                    Some(waited)
                }
                None => {
                    self.metrics.failed_plays += 1;
                    self.metrics.artist_failed[artist] += 1;
                    self.metrics.days[day].failed += 1;
                    None
                }
            }
        };
        self.limit = None;
        // Sometimes the listener's own side is slow: every request of
        // this play waits.
        let waited = waited.map(|waited| {
            let slow = waited > 0
                && mix(
                    self.scenario.seed,
                    &[14, peer as u64, index as u64, position as u64],
                ) % 100
                    < self.scenario.slow_client_percent;
            waited
                + if slow {
                    self.scenario.slow_client_ms
                } else {
                    0
                }
        });
        if waited.is_some() && self.on_cell(peer) {
            // How often the radio wakes for this play: once for a burst;
            // with a window, once at the start and then for every top-up.
            let seconds = self.world.releases[release].tracks[track].duration_ms / 1000;
            self.metrics.cell_network_plays += 1;
            self.metrics.cell_wakeups += if window == 0 || skipped {
                1
            } else if self.scenario.burst_after_secs > 0 {
                2
            } else {
                1 + seconds.saturating_sub(window).div_ceil(10)
            };
        }
        if let Some(waited) = waited {
            self.metrics.network_plays += 1;
            self.metrics.days[day]
                .ttfa
                .push(waited.min(u64::from(u32::MAX)) as u32);
        }
        let bitrate = bitrate.unwrap_or(wanted);
        if let Some(held) = self.held_mut(peer, release, bitrate) {
            held.last_used = now;
        }
        if save && self.open_copy(peer, release, bitrate) {
            if let Some(held) = self.held_mut(peer, release, bitrate) {
                held.pinned = true;
            }
            for other in 0..self.world.releases[release].tracks.len() {
                self.fetch_in_background(peer, release, bitrate, other, Mode::Background);
            }
            let both = self.scenario.supporters_keep_both
                && self.world.devices[peer].class == Class::Supporter;
            if both && self.open_copy(peer, release, 1 - bitrate) {
                if let Some(held) = self.held_mut(peer, release, 1 - bitrate) {
                    held.pinned = true;
                }
                for other in 0..self.world.releases[release].tracks.len() {
                    self.fetch_in_background(peer, release, 1 - bitrate, other, Mode::Background);
                }
            }
        }
        // Fetch the start of the next few tracks in the queue.
        for ahead in 1..=self.scenario.prefetch as usize {
            let Some(&Queued {
                release, track, at, ..
            }) = self.peers[peer].queue.get(position + ahead)
            else {
                break;
            };
            if self.release_is_listed(release, at)
                && self.local_bitrate(peer, release, track).is_none()
                && self
                    .held(peer, release, wanted)
                    .is_none_or(|held| held.have[track] == 0)
            {
                self.fetch_in_background(peer, release, wanted, track, Mode::Head);
            }
        }
    }

    fn fetch_in_background(
        &mut self,
        peer: usize,
        release: usize,
        bitrate: usize,
        track: usize,
        mode: Mode,
    ) {
        let busy = self
            .held(peer, release, bitrate)
            .is_some_and(|held| held.inflight[track]);
        if !busy && !self.has_track(peer, release, bitrate, track) {
            self.acquire(peer, release, bitrate, track, mode, None);
        }
    }

    /// An artist's own device fetches and keeps whatever it lacks of that
    /// artist's catalogue, both renditions.
    fn stock_desktop(&mut self, node: usize) {
        if self.desktop_of[node].is_empty() || !self.is_online(node) {
            return;
        }
        for artist in self.desktop_of[node].clone() {
            for release in self.world.artists[artist].releases.clone() {
                if !self.release_is_listed(release, self.now) {
                    continue;
                }
                for bitrate in [1, 0] {
                    if !self.open_copy(node, release, bitrate) {
                        continue;
                    }
                    if let Some(held) = self.held_mut(node, release, bitrate) {
                        held.pinned = true;
                    }
                    for track in 0..self.world.releases[release].tracks.len() {
                        self.fetch_in_background(node, release, bitrate, track, Mode::Background);
                    }
                }
            }
        }
    }

    // ---- days and money ----

    fn day_started(&mut self, day: u64) {
        // Once a day the server tells everyone how many peers hold what,
        // what they weigh as holders, and how much each release is asked
        // for.
        self.replica_hint.clone_from(&self.replicas);
        self.weight_hint.clone_from(&self.weights);
        for release in 0..self.plays_today.len() {
            self.demand_hint[release] =
                self.demand_hint[release] * 6 / 7 + self.plays_today[release];
            self.plays_today[release] = 0;
        }
        if day > 0 && day == self.scenario.warmup_days {
            self.metrics.forget_warmup((day * 24) as usize);
        }
        if day > 0 && day.is_multiple_of(PERIOD_DAYS) {
            self.settle(PERIOD_DAYS);
        }
        if self.scenario.artist_desktops {
            // New releases reach the devices that are online.
            for node in 0..self.listeners() {
                self.stock_desktop(node);
            }
        }
        if self.scenario.overlay == Overlay::Cohort && self.scenario.cohort_by_genre {
            // Each device works out which genre it played most in the last
            // one to two periods. Nobody else needs to see its plays.
            for peer in 0..self.listeners() {
                let state = &self.peers[peer];
                let mut plays = vec![0u64; self.scenario.genres as usize];
                for artist in 0..state.plays_now.len() {
                    plays[self.world.artists[artist].genre] +=
                        u64::from(state.plays_now[artist]) + u64::from(state.plays_before[artist]);
                }
                self.cohort[peer] = (0..plays.len())
                    .map(|genre| (plays[genre], Reverse(genre)))
                    .max()
                    .filter(|(plays, _)| *plays > 0)
                    .map_or(GENERAL, |(_, Reverse(genre))| genre);
            }
        } else if self.scenario.overlay == Overlay::Cohort {
            // The server, which sees plays for settlement, groups
            // listeners by the artist they played most in the last one to
            // two periods. A group too small to hide in is not used.
            let listeners = self.listeners();
            let mut size: BTreeMap<usize, u64> = BTreeMap::new();
            for peer in 0..listeners {
                let state = &self.peers[peer];
                let favourite = (0..state.plays_now.len())
                    .map(|artist| {
                        (
                            state.plays_now[artist] + state.plays_before[artist],
                            Reverse(artist),
                        )
                    })
                    .max()
                    .filter(|(plays, _)| *plays > 0)
                    .map_or(GENERAL, |(_, Reverse(artist))| artist);
                self.cohort[peer] = favourite;
                *size.entry(favourite).or_default() += 1;
            }
            for peer in 0..listeners {
                if size[&self.cohort[peer]] < self.scenario.cohort_min_size {
                    self.cohort[peer] = GENERAL;
                }
            }
        }
    }

    /// Splits each listener's subscription for the last `days` days among
    /// the artists that listener played, and, for comparison, the pooled
    /// subscriptions by total plays.
    fn settle(&mut self, days: u64) {
        let fee = self.scenario.subscription_cents * days / PERIOD_DAYS;
        let artists = self.world.artists.len();
        let mut pooled = vec![0u64; artists];
        let mut pool = 0;
        for peer in 0..self.listeners() {
            let plays: Vec<u64> = self.peers[peer]
                .plays_now
                .iter()
                .map(|&p| u64::from(p))
                .collect();
            if plays.iter().all(|&p| p == 0) {
                self.metrics.unallocated_cents += fee;
            } else {
                pool += fee;
                for (artist, cents) in split(fee, &plays).into_iter().enumerate() {
                    self.metrics.earned_user_centric[artist] += cents;
                    pooled[artist] += plays[artist];
                }
            }
            let state = &mut self.peers[peer];
            state.plays_before = std::mem::replace(&mut state.plays_now, vec![0; artists]);
        }
        for (artist, cents) in split(pool, &pooled).into_iter().enumerate() {
            self.metrics.earned_pro_rata[artist] += cents;
        }
    }
}

/// Which origin server an artist is on, as an index among the origins:
/// the artist's own, or with shared origins the one it was dealt to.
/// The origin's node is the listeners plus this.
pub fn shared_origin(scenario: &Scenario, artists: usize, artist: usize) -> usize {
    let per_origin = scenario.artists_per_origin.max(1) as usize;
    if per_origin == 1 {
        return artist;
    }
    artist % artists.div_ceil(per_origin).max(1)
}
