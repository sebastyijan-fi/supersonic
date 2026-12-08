//! A scenario: every number the simulator runs on.
//!
//! A scenario file is plain `key = value` lines (`#` starts a comment).
//! Anything not set keeps its default. All values are integers, `true` /
//! `false`, or one of a few words, so that a scenario means the same thing
//! on every machine.

use supersonic_core::cache::Eviction;

/// How a peer finds the peers it fetches from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    /// Random peers. To find a track the peer asks its neighbours for it.
    Random,
    /// Peers exchange what they hold and prefer the most similar. A peer
    /// knows what its neighbours hold without asking.
    Sketch,
    /// The server puts listeners with the same favourite artist in a
    /// cohort; peers prefer their cohort. To find a track the peer asks its
    /// neighbours for it.
    Cohort,
}

/// How a peer finds a device that holds a track when none of its
/// neighbours does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// It does not: it goes to the artist's origin.
    None,
    /// It asks one tracker, which knows which online device holds which
    /// track.
    Tracker,
    /// It asks the artist's origin, which knows that for the artist's own
    /// releases only, and cannot answer while it is down.
    Origin,
    /// It looks in a distributed hash table where holders leave records.
    /// Slower, and a record outlives its device going offline.
    Dht,
    /// It asks more devices of its own cohort (any devices, if it has no
    /// cohort) whether they have the track.
    Cohort,
}

impl Setting for Lookup {
    fn parse(text: &str) -> Result<Self, String> {
        match text {
            "none" => Ok(Lookup::None),
            "tracker" => Ok(Lookup::Tracker),
            "origin" => Ok(Lookup::Origin),
            "dht" => Ok(Lookup::Dht),
            "cohort" => Ok(Lookup::Cohort),
            _ => Err(format!(
                "`{text}` is not none, tracker, origin, dht or cohort"
            )),
        }
    }
    fn show(&self) -> String {
        match self {
            Lookup::None => "none",
            Lookup::Tracker => "tracker",
            Lookup::Origin => "origin",
            Lookup::Dht => "dht",
            Lookup::Cohort => "cohort",
        }
        .into()
    }
}

/// A value that can be read from and written to a scenario file.
pub trait Setting: Sized {
    /// Parses the text after `=`.
    fn parse(text: &str) -> Result<Self, String>;
    /// The text to write after `=`.
    fn show(&self) -> String;
}

impl Setting for u64 {
    fn parse(text: &str) -> Result<Self, String> {
        text.replace('_', "")
            .parse()
            .map_err(|_| format!("`{text}` is not a whole number"))
    }
    fn show(&self) -> String {
        self.to_string()
    }
}

impl Setting for bool {
    fn parse(text: &str) -> Result<Self, String> {
        match text {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(format!("`{text}` is not true or false")),
        }
    }
    fn show(&self) -> String {
        self.to_string()
    }
}

impl Setting for Overlay {
    fn parse(text: &str) -> Result<Self, String> {
        match text {
            "random" => Ok(Overlay::Random),
            "sketch" => Ok(Overlay::Sketch),
            "cohort" => Ok(Overlay::Cohort),
            _ => Err(format!("`{text}` is not random, sketch or cohort")),
        }
    }
    fn show(&self) -> String {
        match self {
            Overlay::Random => "random",
            Overlay::Sketch => "sketch",
            Overlay::Cohort => "cohort",
        }
        .into()
    }
}

impl Setting for Eviction {
    fn parse(text: &str) -> Result<Self, String> {
        match text {
            "lru" => Ok(Eviction::Lru),
            "rarity_local" => Ok(Eviction::RarityLocal),
            "rarity_hint" => Ok(Eviction::RarityHint),
            _ => match text.strip_prefix("keep_score_").map(str::parse::<u64>) {
                // The half-life is given in days and kept in milliseconds,
                // the unit of the simulator's clock.
                Some(Ok(days)) if (1..=3650).contains(&days) => Ok(Eviction::KeepScore {
                    half_life: days * 86_400_000,
                }),
                _ => match text.strip_prefix("marginal_").map(str::parse::<u64>) {
                    Some(Ok(days)) if (1..=3650).contains(&days) => Ok(Eviction::Marginal {
                        half_life: days * 86_400_000,
                    }),
                    _ => Err(format!(
                        "`{text}` is not lru, rarity_local, rarity_hint, keep_score_<days> \
                         or marginal_<days>"
                    )),
                },
            },
        }
    }
    fn show(&self) -> String {
        match self {
            Eviction::Lru => "lru".into(),
            Eviction::RarityLocal => "rarity_local".into(),
            Eviction::RarityHint => "rarity_hint".into(),
            Eviction::KeepScore { half_life } => {
                format!("keep_score_{}", half_life / 86_400_000)
            }
            Eviction::Marginal { half_life } => {
                format!("marginal_{}", half_life / 86_400_000)
            }
        }
    }
}

macro_rules! scenario {
    ($( $(#[$doc:meta])* $name:ident : $ty:ty = $default:expr, )*) => {
        /// Every number a run depends on. See the field docs; the defaults
        /// are the default scenario.
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct Scenario {
            $( $(#[$doc])* pub $name: $ty, )*
        }

        impl Default for Scenario {
            fn default() -> Self {
                Scenario { $( $name: $default, )* }
            }
        }

        impl Scenario {
            /// Sets one field from text.
            pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
                match key {
                    $( stringify!($name) => {
                        self.$name = <$ty as Setting>::parse(value)
                            .map_err(|error| format!("{key}: {error}"))?;
                    } )*
                    _ => return Err(format!("unknown setting `{key}`")),
                }
                Ok(())
            }

            /// The whole scenario as a scenario file.
            pub fn dump(&self) -> String {
                let mut out = String::new();
                $( out.push_str(&format!("{} = {}\n", stringify!($name), self.$name.show())); )*
                out
            }
        }
    };
}

scenario! {
    // ---- size of the world ----
    /// Seed of every random choice.
    seed: u64 = 1,
        /// Simulated days.
    days: u64 = 90,
    /// Days at the start that are simulated but not measured: caches
    /// start empty, and what a cold mesh does says little about a warm
    /// one. Earnings, takedowns and the per-day CSV cover the whole run.
    warmup_days: u64 = 30,
    /// Listener devices. Each is one subscriber.
    listeners: u64 = 1000,
        /// Artists. Each has one origin. With the catalogue settings below,
    /// 5,000 artists have about 50,000 tracks.
    artists: u64 = 5_000,
    /// Genres. Each artist has one; each listener prefers two.
    genres: u64 = 8,

    // ---- devices ----
    /// Percent of listener devices that are laptops.
    laptop_percent: u64 = 20,
    /// Percent of listener devices that are always-on desktop supporters.
    /// The rest are phones.
    supporter_percent: u64 = 8,
    /// A phone is online this many minutes a day at least, in 1 to 3
    /// sessions, and is playing for all of it.
    mobile_minutes_min: u64 = 45,
    /// ... and at most.
    mobile_minutes_max: u64 = 90,
    /// Percent of phone sessions on wifi; the rest are on mobile data.
    mobile_wifi_percent: u64 = 60,
    /// Percent of phones that also seed at night, on wifi and charging.
    mobile_charging_percent: u64 = 25,
    /// Length of that nightly window, in hours.
    mobile_charging_hours: u64 = 6,
    /// A laptop is online this many hours a day at least, in 1 or 2 blocks.
    laptop_hours_min: u64 = 4,
    /// ... and at most.
    laptop_hours_max: u64 = 6,
    /// Percent of a laptop's online time spent playing.
    laptop_listen_percent: u64 = 40,
    /// A supporter is offline this many hours a day at most (0 to this).
    supporter_offline_hours_max: u64 = 4,
    /// Minutes a day a supporter spends playing.
    supporter_listen_minutes: u64 = 120,
    /// Listeners' local midnights are spread this many minutes either side
    /// of the simulation's.
    timezone_spread_minutes: u64 = 90,

    // ---- network ----
    /// Mobile data: download, kbit/s.
    cell_down_kbit: u64 = 20_000,
    /// Mobile data: upload, kbit/s.
    cell_up_kbit: u64 = 5_000,
    /// Mobile data: one-way delay to the middle of the network, ms.
    cell_delay_ms: u64 = 45,
    /// Home wifi (phones and laptops): download, kbit/s.
    wifi_down_kbit: u64 = 50_000,
    /// Home wifi: upload, kbit/s.
    wifi_up_kbit: u64 = 10_000,
    /// Home wifi: one-way delay, ms.
    wifi_delay_ms: u64 = 15,
    /// Desktop supporter: download, kbit/s.
    wired_down_kbit: u64 = 100_000,
    /// Desktop supporter: upload, kbit/s.
    wired_up_kbit: u64 = 20_000,
    /// Desktop supporter: one-way delay, ms.
    wired_delay_ms: u64 = 8,
    /// Artist origin: upload, kbit/s.
    origin_up_kbit: u64 = 100_000,
    /// Fallback origin: upload, kbit/s.
    fallback_up_kbit: u64 = 1_000_000,
    /// Origins of both kinds: one-way delay, ms.
    origin_delay_ms: u64 = 10,
        /// Percent of phones behind a NAT that defeats hole punching
    /// (symmetric or carrier-grade). Two such devices can only reach each
    /// other through a relay.
    hard_nat_percent_mobile: u64 = 40,
    /// The same for laptops and supporters.
    hard_nat_percent_other: u64 = 10,
    /// Throughput of a relayed connection, kbit/s.
    relay_kbit: u64 = 2_000,
    /// Extra one-way delay of a relayed connection, ms.
    relay_delay_ms: u64 = 40,
    /// A peer that went offline is still believed online for this long.
    presence_lag_secs: u64 = 30,
    /// Time lost on a source that turns out to be gone, ms (the node's
    /// connect timeout).
    dead_source_timeout_ms: u64 = 10_000,
    /// How long a peer waits for neighbours to say whether they hold a
    /// track when one of them does not answer, ms.
    ask_timeout_ms: u64 = 1_000,
    /// How many artists share one origin server (a label's, a
    /// collective's, a friend's). 1: every artist has an origin of their
    /// own. With more, the artists are dealt out to
    /// `artists / artists_per_origin` servers (rounded up) in turn by
    /// rank, so that every server has popular and obscure artists; a
    /// server's outages and its uplink are then those artists' together.
    artists_per_origin: u64 = 1,
    /// An artist origin fails this many times per 30 days on average.
    origin_outages_per_30_days: u64 = 1,
    /// An outage lasts at least this many minutes.
    origin_outage_minutes_min: u64 = 30,
    /// ... and at most.
    origin_outage_minutes_max: u64 = 360,

    // ---- caps ----
    /// Storage a phone gives to the cache, MB.
    mobile_cache_mb: u64 = 1_000,
    /// Storage a laptop gives to the cache, MB.
    laptop_cache_mb: u64 = 5_000,
    /// Storage a supporter gives to the cache, MB.
    supporter_cache_mb: u64 = 50_000,
    /// Uploads a phone serves at once.
    mobile_upload_slots: u64 = 2,
    /// Uploads a laptop serves at once.
    laptop_upload_slots: u64 = 4,
    /// Uploads a supporter serves at once.
    supporter_upload_slots: u64 = 16,
    /// Most a phone uploads per day on mobile data, MB.
    cell_upload_mb_per_day: u64 = 100,

    // ---- catalogue and listening ----
        /// The exponent of the artist popularity curve, in hundredths (100 =
    /// classic Zipf: the artist ranked n gets 1/n of the top artist's
    /// attention).
    popularity_exponent_percent: u64 = 100,
    /// An artist starts with at least this many releases.
    catalogue_min: u64 = 1,
    /// ... and at most.
    catalogue_max: u64 = 2,
    /// An artist puts out a new release about every this many days.
    new_release_every_days: u64 = 90,
    /// Bitrate of the higher rendition, kbit/s. The lower is 64.
    high_bitrate_kbit: u64 = 128,
    /// Percent of plays that repeat something played before.
    repeat_percent: u64 = 55,
        /// Percent of plays skipped after 15 seconds. They are not paid.
    skip_percent: u64 = 30,
    /// Percent of first plays after which the listener saves the release.
    save_percent: u64 = 8,
    /// A listener follows at least this many artists.
    follows_min: u64 = 3,
    /// ... and at most.
    follows_max: u64 = 8,
    /// Subscription per listener per 30 days, in cents.
    subscription_cents: u64 = 1_000,

    // ---- faults and takedowns ----
    /// Listener devices, per thousand, that sometimes serve corrupt data.
    faulty_permille: u64 = 5,
    /// Percent of a faulty device's uploads that are corrupt.
    faulty_corrupt_percent: u64 = 50,
    /// Releases revoked during the run.
    revocations: u64 = 6,

    // ---- protocol: the switches ----
    /// How peers find the peers they fetch from.
    overlay: Overlay = Overlay::Random,
    /// Neighbours a peer fetches from.
    content_neighbours: u64 = 10,
    /// Percent of them chosen by taste (sketch) or cohort; the rest are
    /// random.
    taste_percent: u64 = 80,
    /// Random online peers looked at each time neighbours are chosen.
    candidate_sample: u64 = 20,
    /// A cohort smaller than this is merged into the general cohort.
    cohort_min_size: u64 = 20,
    /// Whether revocations are pushed over a random gossip overlay, in
    /// addition to being found by the scheduled refresh.
    control_gossip: bool = false,
    /// Peers a revocation is forwarded to by each peer that learns of it.
    gossip_fanout: u64 = 6,
        /// What a full cache evicts.
    eviction: Eviction = Eviction::Lru,
    /// Whether an evicted copy keeps the start of each of its tracks, to
    /// be evicted only when nothing else is left.
    keep_heads: bool = false,
    /// How much of each track that is, in chunks of 16 KiB (16 chunks is
    /// 16 seconds at 128 kbit/s: longer than a skipped play).
    kept_head_chunks: u64 = 16,
        /// Whether a peer behind a hard NAT asks peers it can reach directly
    /// before peers it would need a relay for.
    nat_aware: bool = false,
            /// How a peer finds a holder when none of its neighbours has the
    /// track. Not in the protocol today.
    holder_lookup: Lookup = Lookup::None,
    /// How many holders a lookup names at most.
    lookup_holders: u64 = 3,
    /// How long a lookup in the hash table takes.
    dht_lookup_ms: u64 = 600,
    /// How long a holder's record stays in the hash table after the
    /// device went offline.
    dht_record_minutes: u64 = 60,
    /// How many devices beyond its neighbours a peer asks in a cohort
    /// lookup.
    cohort_ask: u64 = 30,
    /// With a lookup: whether the first chunks come from the artist's
    /// origin at once, while the lookup runs, and the rest from the
    /// holders it finds.
    hybrid_start: bool = false,
    /// With `holder_lookup = origin`: how many other parties also answer
    /// lookups for an artist, asked in order when the origin gives no
    /// answer (the mirrors an artist's profile names). Each is one of the
    /// supporter devices, chosen per artist. It answers only while it is
    /// online, knows what the origin would know, and stores nothing on
    /// that account. 0: the origin alone.
    lookup_mirrors: u64 = 0,
    /// With `holder_lookup = origin`: whether a device remembers the
    /// holders that lookups named, and tries them when a lookup gets no
    /// answer from anyone. It cannot know whether they are still online
    /// or still hold the track.
    remember_holders: bool = false,
    /// How many holders it remembers for each rendition of a release.
    remembered_holders: u64 = 4,
    /// Whether a supporter that saves a release keeps both renditions of
    /// it, not only the one it plays.
    supporters_keep_both: bool = false,
    /// Whether the lower rendition is fetched from origins only: peers are
    /// neither asked for it nor looked up. One rendition in the mesh, the
    /// other a data saver.
    low_rendition_from_origins_only: bool = false,
    /// Whether every artist has a device of their own among the listener
    /// devices that keeps their whole catalogue, both renditions, and
    /// serves it like any peer. The model has no extra devices for this:
    /// each artist is given one of the supporter devices, so one device
    /// may keep the catalogues of several artists.
    artist_desktops: bool = false,
    /// With `artist_desktops`: the device is one of the laptops instead
    /// (online for part of the day), or a supporter if there are none.
    artist_desktops_are_laptops: bool = false,
    /// With `overlay = cohort`: a device's cohort is the genre it has
    /// played most, which it can work out itself, instead of the artist
    /// it has played most, which the server works out.
    cohort_by_genre: bool = false,
    /// How long after its last revocation check a device goes on serving
    /// a release. Also the longest a revoked release can still be served
    /// by a device that has not heard.
    grace_hours: u64 = 24,
    /// Whether the scored eviction policies get the server's daily
    /// estimates (replicas, holder weight, demand). Without them a peer
    /// goes by what its neighbours hold.
    eviction_hints: bool = true,
    /// Plays a week at which a release counts as fully in demand, for
    /// marginal-value eviction.
    demand_full_plays_per_week: u64 = 10,
    /// Noise of the sketch overlay. 0: peers compare whole libraries.
    /// 1 to 3: peers publish a 256-bit one-bit MinHash sketch with each
    /// bit flipped with probability 1 / (e^epsilon + 1).
    sketch_epsilon: u64 = 0,
    /// With hedging, how long a peer waits for the first chunk before it
    /// asks the next peer as well. 0: all at once.
    hedge_after_ms: u64 = 120,
    /// Percent of requests to a listener's device that are slow for a
    /// reason on that device's side, independently each time.
    slow_peer_percent: u64 = 10,
    /// How much slower.
    slow_peer_ms: u64 = 400,
    /// Percent of plays that start slowly for a reason on the listener's
    /// own side (its radio waking, its own network): every request of
    /// that play is delayed.
    slow_client_percent: u64 = 10,
    /// How much slower.
    slow_client_ms: u64 = 400,
    /// 0: a track that is played is fetched whole, at once. Otherwise the
    /// player keeps this many seconds ahead of the playhead, so a play
    /// that is skipped fetches only its start.
    fetch_window_secs: u64 = 0,
    /// With a fetch window: once the playhead passes this many seconds,
    /// the rest of the track is fetched in one burst (0: never, the
    /// window is topped up every 10 seconds to the end).
    burst_after_secs: u64 = 0,
    /// Energy a phone's mobile radio spends each time it wakes to fetch,
    /// mostly in staying awake afterwards.
    radio_wake_millijoules: u64 = 10_000,
    /// Energy per KiB received over mobile data, in microjoules.
    radio_microjoules_per_kib: u64 = 1_000,
    /// Sources asked at once for the start of a track (1 = no hedging).
    hedge: u64 = 1,
    /// Chunks of 16 KiB fetched as the start of a track when hedging or
    /// prefetching.
    head_chunks: u64 = 2,
    /// Queued tracks whose start is fetched ahead (0 = none).
    prefetch: u64 = 0,
    /// Whether a fallback origin, tried last, stores every artist's blobs.
    fallback_origin: bool = false,
    /// Hours between scheduled revocation refreshes (0 = only on fetch).
    refresh_hours: u64 = 6,
    /// Each wait is shortened by up to this percent.
    refresh_jitter_percent: u64 = 10,
}

impl Scenario {
    /// Reads a scenario file on top of the defaults.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut scenario = Scenario::default();
        for (number, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| format!("line {}: expected `key = value`", number + 1))?;
            scenario
                .set(key.trim(), value.trim())
                .map_err(|error| format!("line {}: {error}", number + 1))?;
        }
        scenario.check()?;
        Ok(scenario)
    }

    /// Rejects scenarios the simulator cannot run.
    pub fn check(&self) -> Result<(), String> {
        let need = |ok: bool, what: &str| if ok { Ok(()) } else { Err(what.to_string()) };
        need(
            self.days >= 1 && self.days <= 3650,
            "days must be 1 to 3650",
        )?;
        need(
            (2..=100_000).contains(&self.listeners),
            "listeners must be 2 to 100000",
        )?;
        need(
            (1..=10_000).contains(&self.artists),
            "artists must be 1 to 10000",
        )?;
        need((1..=64).contains(&self.genres), "genres must be 1 to 64")?;
        need(
            (1..=10_000).contains(&self.artists_per_origin),
            "artists_per_origin must be 1 to 10000",
        )?;
        need(
            self.laptop_percent + self.supporter_percent <= 100,
            "laptop_percent + supporter_percent must be at most 100",
        )?;
        need(
            (1..=self.mobile_minutes_max).contains(&self.mobile_minutes_min)
                && self.mobile_minutes_max <= 900,
            "mobile minutes must be 1 <= min <= max <= 900",
        )?;
        need(
            (1..=self.laptop_hours_max).contains(&self.laptop_hours_min)
                && self.laptop_hours_max <= 15,
            "laptop hours must be 1 <= min <= max <= 15",
        )?;
        need(
            self.mobile_charging_hours <= 6,
            "mobile_charging_hours must be at most 6",
        )?;
        need(
            self.supporter_offline_hours_max <= 12,
            "supporter_offline_hours_max must be at most 12",
        )?;
        need(
            self.supporter_listen_minutes <= 600,
            "supporter_listen_minutes must be at most 600",
        )?;
        need(
            self.timezone_spread_minutes <= 720,
            "timezone_spread_minutes must be at most 720",
        )?;
        for (value, name) in [
            (self.cell_down_kbit, "cell_down_kbit"),
            (self.cell_up_kbit, "cell_up_kbit"),
            (self.wifi_down_kbit, "wifi_down_kbit"),
            (self.wifi_up_kbit, "wifi_up_kbit"),
            (self.wired_down_kbit, "wired_down_kbit"),
            (self.wired_up_kbit, "wired_up_kbit"),
            (self.origin_up_kbit, "origin_up_kbit"),
            (self.fallback_up_kbit, "fallback_up_kbit"),
            (self.relay_kbit, "relay_kbit"),
            (self.new_release_every_days, "new_release_every_days"),
            (self.head_chunks, "head_chunks"),
            (self.hedge, "hedge"),
            (self.kept_head_chunks, "kept_head_chunks"),
        ] {
            need(value >= 1, &format!("{name} must be at least 1"))?;
        }
        need(
            self.popularity_exponent_percent <= 300,
            "popularity_exponent_percent must be at most 300",
        )?;
        need(
            (65..=512).contains(&self.high_bitrate_kbit),
            "high_bitrate_kbit must be 65 to 512",
        )?;
        need(
            self.warmup_days < self.days,
            "warmup_days must be less than days",
        )?;
        need(self.sketch_epsilon <= 3, "sketch_epsilon must be 0 to 3")?;
        need(self.grace_hours >= 1, "grace_hours must be at least 1")?;
        need(
            self.demand_full_plays_per_week >= 1,
            "demand_full_plays_per_week must be at least 1",
        )?;
        need(
            (1..=self.catalogue_max).contains(&self.catalogue_min) && self.catalogue_max <= 100,
            "catalogue must be 1 <= min <= max <= 100",
        )?;
        need(
            self.origin_outage_minutes_min <= self.origin_outage_minutes_max
                && self.origin_outage_minutes_max <= 1200,
            "origin outage minutes must be min <= max <= 1200",
        )?;
        need(
            self.follows_min <= self.follows_max,
            "follows_min must be at most follows_max",
        )?;
        for (value, name) in [
            (self.mobile_wifi_percent, "mobile_wifi_percent"),
            (self.mobile_charging_percent, "mobile_charging_percent"),
            (self.laptop_listen_percent, "laptop_listen_percent"),
            (self.hard_nat_percent_mobile, "hard_nat_percent_mobile"),
            (self.slow_peer_percent, "slow_peer_percent"),
            (self.slow_client_percent, "slow_client_percent"),
            (self.hard_nat_percent_other, "hard_nat_percent_other"),
            (self.repeat_percent, "repeat_percent"),
            (self.skip_percent, "skip_percent"),
            (self.save_percent, "save_percent"),
            (self.taste_percent, "taste_percent"),
            (self.faulty_corrupt_percent, "faulty_corrupt_percent"),
            (self.refresh_jitter_percent, "refresh_jitter_percent"),
        ] {
            need(value <= 100, &format!("{name} must be at most 100"))?;
        }
        need(
            self.faulty_permille <= 1000,
            "faulty_permille must be at most 1000",
        )?;
        need(
            self.content_neighbours <= 200,
            "content_neighbours must be at most 200",
        )?;
        need(
            self.lookup_mirrors <= 8 && (1..=16).contains(&self.remembered_holders),
            "lookup_mirrors <= 8, remembered_holders 1 to 16",
        )?;
        need(
            self.hedge <= 4 && self.prefetch <= 20 && self.head_chunks <= 64,
            "hedge <= 4, prefetch <= 20, head_chunks <= 64",
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scenario_file_round_trips() {
        let default = Scenario::default();
        assert_eq!(Scenario::parse(&default.dump()).unwrap(), default);
        let text = "# a comment\nseed = 7\n\noverlay = cohort   # trailing\neviction = rarity_hint\nlisteners = 1_500\nfallback_origin = true\n";
        let scenario = Scenario::parse(text).unwrap();
        assert_eq!(scenario.seed, 7);
        assert_eq!(scenario.overlay, Overlay::Cohort);
        assert_eq!(scenario.eviction, Eviction::RarityHint);
        assert_eq!(scenario.listeners, 1500);
        assert!(scenario.fallback_origin);
        assert_eq!(Scenario::parse(&scenario.dump()).unwrap(), scenario);
    }

    /// The scenario file in the repository is the default scenario, with
    /// every setting written out, so that it cannot drift from the code.
    #[test]
    fn the_published_default_scenario_is_the_default() {
        let text = include_str!("../../../scenarios/default.txt");
        assert_eq!(Scenario::parse(text).unwrap(), Scenario::default());
        for line in Scenario::default().dump().lines() {
            assert!(text.contains(line), "scenarios/default.txt lacks `{line}`");
        }
    }

    #[test]
    fn mistakes_are_refused_with_the_line() {
        assert!(Scenario::parse("sed = 1")
            .unwrap_err()
            .contains("line 1: unknown setting `sed`"));
        assert!(Scenario::parse("\nseed = x")
            .unwrap_err()
            .contains("line 2"));
        assert!(Scenario::parse("seed 1").unwrap_err().contains("expected"));
        assert!(Scenario::parse("laptop_percent = 60\nsupporter_percent = 50").is_err());
        assert!(Scenario::parse("days = 0").is_err());
        assert!(Scenario::parse("hedge = 0").is_err());
        assert!(Scenario::parse("eviction = keep_score_0").is_err());
        let scored = Scenario::parse("eviction = keep_score_14").unwrap();
        assert_eq!(
            scored.eviction,
            Eviction::KeepScore {
                half_life: 14 * 86_400_000
            }
        );
        assert_eq!(Scenario::parse(&scored.dump()).unwrap(), scored);
    }
}
