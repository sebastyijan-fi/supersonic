//! A node that is not there: fake releases, fake peers, a fake server.
//!
//! It keeps the contract honestly (every command validates what the real
//! node will validate, every flow reports through the same events) so
//! that the UI can be built and tested before the node is wired in. Time
//! only passes when [`Node::tick`] is called, which makes it exact to
//! test.

use supersonic_core::link::{Link, LinkError, OriginLink};

use crate::contract::*;

const GB: u64 = 1_000_000_000;
/// The mock's clock starts at noon on 1 January 2027, UTC.
const START_SECS: u64 = 1_798_804_800;
const DAY: u64 = 86_400;
/// The fake server answers for this long, then is silent for
/// [`ORIGIN_DOWN_MS`], and so on.
const ORIGIN_UP_MS: u64 = 50_000;
const ORIGIN_DOWN_MS: u64 = 10_000;
/// Bytes of audio per millisecond of a track (128 kbit/s).
const BYTES_PER_MS: u64 = 16;
/// How long each stage of a publish takes.
const STAGES: [(PublishStage, u64); 4] = [
    (PublishStage::Encoding, 3000),
    (PublishStage::Hashing, 1000),
    (PublishStage::Signing, 400),
    (PublishStage::Pushing, 3000),
];
/// The words of the mock recovery key. Not a key: nothing is derived
/// from them.
const WORDS: [&str; 12] = [
    "mock", "amber", "birch", "candle", "delta", "ember", "fjord", "garnet", "harbor", "iris",
    "juniper", "kelp",
];
const CHECK_POSITIONS: [u32; 3] = [3, 7, 11];
/// The servers the mock can reach: a host, the digit its made-up key
/// repeats, and the releases it lists (ids of the mock's own). Not real
/// hosts, not real keys.
const SERVERS: [(&str, &str, &[&str]); 2] = [
    (
        "music.example",
        "a",
        &["aava-tidelines", "aava-first-frost", "kivi-granite"],
    ),
    ("radio.example", "b", &["static-shortwave"]),
];

/// How the mock starts out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// A listener who has never published: no identity, no server.
    Listener,
    /// An artist with an identity, a paired server and two releases out.
    Artist,
}

struct Track {
    title: String,
    duration_ms: u64,
    held: bool,
}

struct Release {
    id: ReleaseId,
    artist: usize,
    title: String,
    kind: ReleaseKind,
    release_at: u64,
    colour: &'static str,
    own: bool,
    /// Where its audio comes from when it is not on the device.
    source: Source,
    credits: Vec<Credit>,
    tracks: Vec<Track>,
    description: &'static str,
    liner_notes: String,
}

struct Artist {
    id: ArtistId,
    name: String,
    pinned: bool,
    bio: &'static str,
    links: &'static [(&'static str, &'static str)],
}

/// The server the mock's user runs.
struct Operated {
    link: supersonic_core::link::OriginLink,
    paired_at_ms: u64,
    profile: ServerProfileInput,
    invites: Vec<ServerInvite>,
    next_invite: u8,
}

/// A server somebody else runs, which lists music.
struct Server {
    host: &'static str,
    /// Its network key as a link gives it: 64 hex digits.
    key: String,
    /// What it lists, as indexes into the mock's releases.
    releases: Vec<usize>,
    added: bool,
    last_answered: Option<u64>,
}

struct Fetch {
    release: usize,
    track: usize,
    done: u64,
}

struct Publishing {
    draft: DraftId,
    stage: usize,
    in_stage_ms: u64,
}

/// The mock node.
pub struct Mock {
    now_ms: u64,
    artists: Vec<Artist>,
    releases: Vec<Release>,
    playing: Option<(usize, usize)>,
    /// Releases on the shelf, and those played, last played last.
    kept: Vec<usize>,
    recent: Vec<usize>,
    /// Artists followed, as indexes.
    followed: Vec<usize>,
    status: PlaybackStatus,
    position_ms: u64,
    since_report_ms: u64,
    loading_ms: u64,
    volume: u8,
    fetch: Option<Fetch>,
    drafts: Vec<Draft>,
    next_draft: u32,
    publishing: Option<Publishing>,
    paired: bool,
    /// The server this app runs, once it paired as operator.
    operated: Option<Operated>,
    last_seen: Option<u64>,
    was_online: bool,
    traffic: u64,
    limits: SharingLimits,
    quality: Quality,
    uploaded: u64,
    since_sharing_ms: u64,
    identity: Option<(String, bool)>,
    /// What the artist of this app says of themselves.
    page: ArtistPage,
    servers: Vec<Server>,
    events: Vec<NodeEvent>,
}

/// Cover art in the manner of a photocopied poster, as a data URL: a
/// colour, a field of dots, the title on a paper strip.
fn artwork(colour: &str, title: &str) -> String {
    // The title goes into markup: keep only what cannot break it.
    let title: String = title
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ')
        .take(18)
        .collect::<String>()
        .to_uppercase();
    let strip = 14 + title.chars().count() * 7;
    format!(
        "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100'>\
         <defs><pattern id='d' width='4' height='4' patternUnits='userSpaceOnUse'>\
         <circle cx='2' cy='2' r='0.8' fill='%23141414'/></pattern></defs>\
         <rect width='100' height='100' fill='%23{colour}'/>\
         <rect y='44' width='100' height='56' fill='url(%23d)' opacity='0.55'/>\
         <rect x='8' y='12' width='{strip}' height='18' fill='%23f2ede1' \
         transform='rotate(-2 8 12)'/>\
         <text x='14' y='25' font-size='10' font-weight='900' \
         font-family='Archivo Black, Arial Black, sans-serif' fill='%23141414' \
         transform='rotate(-2 8 12)'>{title}</text></svg>"
    )
}

fn problem(field: &str, message: &str, severity: Severity) -> Problem {
    Problem {
        field: field.into(),
        message: message.into(),
        severity,
    }
}

impl Mock {
    /// A mock node.
    pub fn new(start: Start) -> Mock {
        let artist = |id: &str, name: &str, pinned| Artist {
            id: id.into(),
            name: name.into(),
            pinned,
            bio: "",
            links: &[],
        };
        let tracks = |held: bool, list: &[(&str, u64)]| {
            list.iter()
                .map(|&(title, seconds)| Track {
                    title: title.into(),
                    duration_ms: seconds * 1000,
                    held,
                })
                .collect::<Vec<_>>()
        };
        let mut mock = Mock {
            now_ms: 0,
            artists: vec![
                artist("artist-aava", "Aava", true),
                artist("artist-kivi", "Kivi Kollektiv", true),
                artist("artist-static", "Northern Static", false),
            ],
            releases: vec![
                Release {
                    id: "aava-tidelines".into(),
                    artist: 0,
                    title: "Tidelines".into(),
                    kind: ReleaseKind::Album,
                    release_at: START_SECS - 90 * DAY,
                    colour: "c3290f",
                    own: false,
                    source: Source::Peer,
                    credits: vec![Credit {
                        name: "Aava".into(),
                        role: "written, performed and produced".into(),
                    }],
                    description: "",
                    liner_notes: String::new(),
                    tracks: tracks(
                        true,
                        &[
                            ("Low Water", 214),
                            ("Salt Road", 187),
                            ("Tidelines", 251),
                            ("Harbour Lights", 233),
                            ("Spring Ebb", 198),
                        ],
                    ),
                },
                Release {
                    id: "aava-first-frost".into(),
                    artist: 0,
                    title: "First Frost".into(),
                    kind: ReleaseKind::Single,
                    release_at: START_SECS - 10 * DAY,
                    colour: "141414",
                    own: false,
                    source: Source::Peer,
                    credits: Vec::new(),
                    description: "",
                    liner_notes: String::new(),
                    tracks: tracks(false, &[("First Frost", 203)]),
                },
                Release {
                    id: "kivi-granite".into(),
                    artist: 1,
                    title: "Granite Sessions".into(),
                    kind: ReleaseKind::Ep,
                    release_at: START_SECS - 30 * DAY,
                    colour: "d9a21b",
                    own: false,
                    source: Source::Peer,
                    credits: vec![Credit {
                        name: "Kivi Kollektiv".into(),
                        role: "performed".into(),
                    }],
                    description: "",
                    liner_notes: String::new(),
                    tracks: tracks(
                        true,
                        &[("Quarry", 242), ("Feldspar", 176), ("Moss on Stone", 305)],
                    ),
                },
                Release {
                    id: "static-shortwave".into(),
                    artist: 2,
                    title: "Shortwave".into(),
                    kind: ReleaseKind::Ep,
                    release_at: START_SECS - 3 * DAY,
                    colour: "2c5d8a",
                    own: false,
                    // Too new for anyone nearby to hold: from the
                    // artist's own server.
                    source: Source::Origin,
                    credits: Vec::new(),
                    description: "",
                    liner_notes: String::new(),
                    tracks: tracks(
                        false,
                        &[
                            ("Carrier Wave", 221),
                            ("Numbers Station", 264),
                            ("Sign-off", 189),
                        ],
                    ),
                },
            ],
            playing: None,
            kept: Vec::new(),
            recent: Vec::new(),
            followed: Vec::new(),
            status: PlaybackStatus::Stopped,
            position_ms: 0,
            since_report_ms: 0,
            loading_ms: 0,
            volume: 80,
            fetch: None,
            drafts: Vec::new(),
            next_draft: 1,
            publishing: None,
            paired: false,
            operated: None,
            last_seen: None,
            was_online: false,
            traffic: 0,
            limits: SharingLimits {
                storage_cap_bytes: 20 * GB,
                monthly_upload_cap_bytes: 50 * GB,
                wifi_only: true,
                quiet_hours: None,
            },
            quality: Quality::Standard,
            uploaded: 3_200_000_000,
            since_sharing_ms: 0,
            identity: None,
            page: ArtistPage::default(),
            servers: Vec::new(),
            events: Vec::new(),
        };
        mock.servers = SERVERS
            .iter()
            .map(|&(host, digit, listed)| Server {
                host,
                key: digit.repeat(64),
                releases: listed
                    .iter()
                    .filter_map(|id| mock.find_release(id).ok())
                    .collect(),
                added: false,
                last_answered: None,
            })
            .collect();
        // One track of the newest Shortwave is here already: a partly held
        // release.
        mock.releases[3].tracks[0].held = true;
        mock.artists[0].bio = "Aava writes slow songs about the sea from a flat above a \
                               fishmonger. Everything is recorded at home and released from \
                               her own server.";
        mock.artists[0].links = &[
            ("Bandcamp", "https://example.com/aava/shop"),
            ("Merch", "https://example.com/aava/merch"),
            ("Tickets", "https://example.com/aava/live"),
        ];
        mock.artists[2].bio = "Two radios and a drum machine.";
        // An address that must never be opened: artists choose these.
        mock.artists[2].links = &[("Tip jar", "javascript:alert(1)")];
        mock.releases[0].description = "Songs for low tide. Self-released from her own server, \
                                        shared by the people who listen.";
        mock.releases[0].liner_notes = "Recorded over one long winter with the windows open. \
                                        Thanks for listening, and for keeping these songs alive."
            .into();
        if start == Start::Artist {
            mock.identity = Some(("Lumen Drift".into(), true));
            mock.artists.push(artist("artist-me", "Lumen Drift", false));
            mock.artists[3].bio = "That is you.";
            let me = mock.artists.len() - 1;
            for (id, title, kind, colour, release_at, list) in [
                (
                    "me-night-ferry",
                    "Night Ferry",
                    ReleaseKind::Ep,
                    "3f7d5a",
                    START_SECS - 40 * DAY,
                    vec![("Departure", 232), ("Open Deck", 201), ("Night Ferry", 288)],
                ),
                (
                    "me-landfall",
                    "Landfall",
                    ReleaseKind::Single,
                    "c3290f",
                    START_SECS + 14 * DAY,
                    vec![("Landfall", 247)],
                ),
            ] {
                mock.releases.push(Release {
                    id: id.into(),
                    artist: me,
                    title: title.into(),
                    kind,
                    release_at,
                    colour,
                    own: true,
                    source: Source::Device,
                    credits: vec![Credit {
                        name: "Lumen Drift".into(),
                        role: "everything".into(),
                    }],
                    description: "",
                    liner_notes: String::new(),
                    tracks: tracks(true, &list),
                });
            }
            mock.paired = true;
            mock.was_online = true;
            mock.last_seen = Some(START_SECS);
            mock.traffic = 1_400_000_000;
        }
        mock
    }

    fn now_secs(&self) -> u64 {
        START_SECS + self.now_ms / 1000
    }

    fn origin_online(&self) -> bool {
        self.paired && self.now_ms % (ORIGIN_UP_MS + ORIGIN_DOWN_MS) < ORIGIN_UP_MS
    }

    fn find_release(&self, id: &str) -> Result<usize, NodeError> {
        self.releases
            .iter()
            .position(|release| release.id == id)
            .ok_or_else(|| NodeError::NotFound {
                what: format!("release {id}"),
            })
    }

    fn find_artist(&self, id: &str) -> Result<usize, NodeError> {
        self.artists
            .iter()
            .position(|artist| artist.id == id)
            .ok_or_else(|| NodeError::NotFound {
                what: format!("artist {id}"),
            })
    }

    fn find_draft(&self, id: &str) -> Result<usize, NodeError> {
        self.drafts
            .iter()
            .position(|draft| draft.id == id)
            .ok_or_else(|| NodeError::NotFound {
                what: format!("draft {id}"),
            })
    }

    /// The artist id a link to one of the mock's releases carries. The
    /// mock's own ids are words, and a link wants hex: artist 0 is
    /// `a0a0…`, artist 1 `a1a1…`.
    fn link_artist_id(artist: usize) -> String {
        format!("{:02x}", 0xa0 + artist).repeat(32)
    }

    /// The same for a release: release 0 is `e0e0…`.
    fn link_release_id(release: usize) -> String {
        format!("{:02x}", 0xe0 + release).repeat(16)
    }

    fn find_server(&self, id: &str) -> Result<usize, NodeError> {
        self.servers
            .iter()
            .position(|server| server.added && server.key == id)
            .ok_or_else(|| NodeError::NotFound {
                what: format!("server {id}"),
            })
    }

    /// The server a link points at, if it is one that answers: the
    /// right key at the right host.
    fn reach(&mut self, origin: &OriginLink) -> Result<usize, NodeError> {
        let key = origin.key.to_string();
        let index = self
            .servers
            .iter()
            .position(|server| server.key == key && server.host == origin.host)
            .ok_or(NodeError::OriginOffline)?;
        self.servers[index].last_answered = Some(self.now_secs());
        Ok(index)
    }

    fn server_summary(&self, index: usize) -> ServerSummary {
        let server = &self.servers[index];
        let mut artists: Vec<usize> = server
            .releases
            .iter()
            .map(|&release| self.releases[release].artist)
            .collect();
        artists.sort_unstable();
        artists.dedup();
        ServerSummary {
            id: server.key.clone(),
            name: server.host.into(),
            link: format!("https://{}/s/{}", server.host, server.key),
            added: server.added,
            artist_count: artists.len() as u32,
            release_count: server.releases.len() as u32,
            last_answered: server.last_answered,
        }
    }

    /// Releases as summaries, newest first.
    fn newest_first(&self, mut releases: Vec<usize>) -> Vec<ReleaseSummary> {
        releases.sort_by_key(|&index| std::cmp::Reverse(self.releases[index].release_at));
        releases
            .into_iter()
            .map(|index| self.summary(index))
            .collect()
    }

    fn operated_server(&self, operated: &Operated) -> OperatedServer {
        OperatedServer {
            id: operated.link.key.to_string(),
            address: operated.link.host.clone(),
            link: Link::Origin(operated.link.clone()).to_string(),
        }
    }

    fn server_details(&self, index: usize) -> ServerDetails {
        ServerDetails {
            summary: self.server_summary(index),
            releases: self.newest_first(self.servers[index].releases.clone()),
            address: self.servers[index].host.to_owned(),
            description: "A small label's server. Mostly tape hiss.".to_owned(),
            contact: Some(format!("mailto:notices@{}", self.servers[index].host)),
        }
    }

    fn summary(&self, index: usize) -> ReleaseSummary {
        let release = &self.releases[index];
        let held = release.tracks.iter().filter(|track| track.held).count();
        ReleaseSummary {
            id: release.id.clone(),
            artist_id: self.artists[release.artist].id.clone(),
            artist_name: self.artists[release.artist].name.clone(),
            title: release.title.clone(),
            kind: release.kind,
            release_at: release.release_at,
            artwork: Some(artwork(release.colour, &release.title)),
            track_count: release.tracks.len() as u32,
            own: release.own,
            state: if release.release_at > self.now_secs() {
                ReleaseState::Scheduled
            } else {
                ReleaseState::Live
            },
            held: match held {
                0 => Held::None,
                n if n == release.tracks.len() => Held::Complete,
                _ => Held::Partial,
            },
            kept: self.kept.contains(&index),
        }
    }

    fn artist_summary(&self, index: usize) -> ArtistSummary {
        let of_artist = self.releases.iter().filter(|r| r.artist == index);
        ArtistSummary {
            id: self.artists[index].id.clone(),
            name: self.artists[index].name.clone(),
            pinned: self.artists[index].pinned,
            followed: self.followed.contains(&index),
            release_count: of_artist.clone().count() as u32,
            held_bytes: of_artist
                .flat_map(|release| &release.tracks)
                .filter(|track| track.held)
                .map(|track| track.duration_ms * BYTES_PER_MS)
                .sum(),
        }
    }

    fn links(&self, artist: usize) -> Vec<SupportLink> {
        self.artists[artist]
            .links
            .iter()
            .map(|&(label, url)| SupportLink {
                label: label.into(),
                url: url.into(),
                kind: LinkKind::Support,
            })
            .chain(
                self.own(artist)
                    .map(|page| page.links.clone())
                    .unwrap_or_default(),
            )
            .collect()
    }

    /// The page the artist of this app has written, if `artist` is them.
    fn own(&self, artist: usize) -> Option<&ArtistPage> {
        (self.artists[artist].id == "artist-me").then_some(&self.page)
    }

    /// An artist's releases, newest first, without one of them.
    fn releases_of(&self, artist: usize, except: Option<usize>) -> Vec<ReleaseSummary> {
        let mut found: Vec<usize> = (0..self.releases.len())
            .filter(|&index| self.releases[index].artist == artist && Some(index) != except)
            .collect();
        found.sort_by_key(|&index| std::cmp::Reverse(self.releases[index].release_at));
        found.into_iter().map(|index| self.summary(index)).collect()
    }

    fn storage_used(&self) -> u64 {
        (0..self.artists.len())
            .map(|artist| self.artist_summary(artist).held_bytes)
            .sum::<u64>()
            + 2_100_000_000
    }

    fn pause_reason(&self) -> Option<SharingPause> {
        // The mock's day starts at noon.
        let minute = ((self.now_ms / 60_000 + 12 * 60) % 1440) as u16;
        let quiet = self.limits.quiet_hours.is_some_and(|hours| {
            if hours.start_minute <= hours.end_minute {
                (hours.start_minute..hours.end_minute).contains(&minute)
            } else {
                minute >= hours.start_minute || minute < hours.end_minute
            }
        });
        if quiet {
            Some(SharingPause::QuietHours)
        } else if self.uploaded >= self.limits.monthly_upload_cap_bytes {
            Some(SharingPause::UploadCapReached)
        } else {
            None
        }
    }

    fn report_playback(&mut self) {
        let state = self.playback();
        self.events.push(NodeEvent::Playback(state));
    }

    fn start_track(&mut self, release: usize, track: usize) {
        self.playing = Some((release, track));
        self.position_ms = 0;
        self.since_report_ms = 0;
        self.loading_ms = 0;
        if self.releases[release].tracks[track].held {
            self.status = PlaybackStatus::Playing;
            self.fetch = None;
        } else {
            self.status = PlaybackStatus::Loading;
            self.fetch = Some(Fetch {
                release,
                track,
                done: 0,
            });
        }
    }

    fn advance_origin(&mut self) {
        let online = self.origin_online();
        if online {
            self.last_seen = Some(self.now_secs());
        }
        if self.paired && online != self.was_online {
            self.was_online = online;
            let status = self.origin_status();
            self.events.push(NodeEvent::Origin(status));
        }
    }

    fn forget(&mut self, release: usize) {
        if self.playing.is_some_and(|(playing, _)| playing == release) {
            self.playing = None;
        }
        if self
            .fetch
            .as_ref()
            .is_some_and(|fetch| fetch.release == release)
        {
            self.fetch = None;
        }
        self.kept.retain(|&kept| kept != release);
        for track in &mut self.releases[release].tracks {
            track.held = false;
        }
    }

    fn advance_fetch(&mut self, ms: u64) {
        let Some(fetch) = &mut self.fetch else {
            return;
        };
        let release = &mut self.releases[fetch.release];
        let total = release.tracks[fetch.track].duration_ms * BYTES_PER_MS;
        // About 4 Mbit/s from peers, 8 from a server.
        let rate = if release.source == Source::Origin {
            1000
        } else {
            500
        };
        fetch.done = (fetch.done + rate * ms).min(total);
        let finished = fetch.done >= total;
        self.events.push(NodeEvent::Fetch(FetchProgress {
            release_id: release.id.clone(),
            track_index: fetch.track as u32,
            bytes_done: fetch.done,
            bytes_total: total,
            source: release.source,
            peers: if release.source == Source::Peer { 3 } else { 0 },
        }));
        if finished {
            release.tracks[fetch.track].held = true;
            self.fetch = None;
            self.events.push(NodeEvent::LibraryChanged);
        }
    }

    fn advance_playback(&mut self, ms: u64) {
        let Some((release, track)) = self.playing else {
            return;
        };
        match self.status {
            PlaybackStatus::Loading => {
                // The first audio arrives after a moment.
                self.loading_ms += ms;
                if self.loading_ms >= 600 {
                    self.status = PlaybackStatus::Playing;
                    self.report_playback();
                }
            }
            PlaybackStatus::Playing => {
                let duration = self.releases[release].tracks[track].duration_ms;
                self.position_ms = self.position_ms.saturating_add(ms);
                self.since_report_ms += ms;
                if self.position_ms >= duration {
                    if track + 1 < self.releases[release].tracks.len() {
                        self.start_track(release, track + 1);
                    } else {
                        self.playing = None;
                        self.status = PlaybackStatus::Stopped;
                        self.position_ms = 0;
                    }
                    self.report_playback();
                } else if self.since_report_ms >= 1000 {
                    self.since_report_ms = 0;
                    self.report_playback();
                }
            }
            PlaybackStatus::Paused | PlaybackStatus::Stopped => {}
        }
    }

    fn advance_publish(&mut self, ms: u64) {
        let online = self.origin_online();
        let Some(publishing) = &mut self.publishing else {
            return;
        };
        let (stage, length) = STAGES[publishing.stage];
        if stage == PublishStage::Pushing && !online {
            let draft_id = publishing.draft.clone();
            self.publishing = None;
            self.events.push(NodeEvent::PublishFailed(PublishFailed {
                draft_id,
                stage,
                error: NodeError::OriginOffline,
            }));
            return;
        }
        publishing.in_stage_ms += ms;
        let percent = (publishing.in_stage_ms * 100 / length).min(100) as u8;
        let draft_id = publishing.draft.clone();
        self.events
            .push(NodeEvent::PublishProgress(PublishProgress {
                draft_id: draft_id.clone(),
                stage,
                percent,
                release_id: None,
            }));
        if publishing.in_stage_ms < length {
            return;
        }
        publishing.stage += 1;
        publishing.in_stage_ms = 0;
        if publishing.stage < STAGES.len() {
            return;
        }
        // Done: the draft becomes a release of the user's own.
        self.publishing = None;
        let Ok(index) = self.find_draft(&draft_id) else {
            return;
        };
        let draft = self.drafts.remove(index);
        let name = self
            .identity
            .as_ref()
            .map_or("", |(name, _)| name)
            .to_string();
        let artist = match self.artists.iter().position(|a| a.id == "artist-me") {
            Some(artist) => artist,
            None => {
                self.artists.push(Artist {
                    id: "artist-me".into(),
                    name,
                    pinned: false,
                    bio: "",
                    links: &[],
                });
                self.artists.len() - 1
            }
        };
        let release_id = format!("me-{}", draft.id);
        self.releases.push(Release {
            id: release_id.clone(),
            artist,
            title: draft.input.title.clone(),
            kind: draft.input.kind,
            release_at: draft.input.release_at.unwrap_or(self.now_secs()),
            colour: "8a3f7c",
            own: true,
            source: Source::Device,
            credits: draft.input.credits.clone(),
            description: "",
            liner_notes: draft.input.note.trim().to_owned(),
            tracks: draft
                .input
                .tracks
                .iter()
                .map(|track| Track {
                    title: track.title.clone(),
                    duration_ms: 210_000,
                    held: true,
                })
                .collect(),
        });
        self.events
            .push(NodeEvent::PublishProgress(PublishProgress {
                draft_id,
                stage: PublishStage::Done,
                percent: 100,
                release_id: Some(release_id),
            }));
        self.events.push(NodeEvent::LibraryChanged);
    }

    fn advance_sharing(&mut self, ms: u64) {
        self.since_sharing_ms += ms;
        if self.since_sharing_ms < 2000 {
            return;
        }
        self.since_sharing_ms = 0;
        if self.pause_reason().is_none() {
            // About 1.5 Mbit/s going out.
            self.uploaded += 400_000;
        }
        if self.origin_online() {
            self.traffic += 900_000;
        }
        let usage = self.sharing_usage();
        self.events.push(NodeEvent::Sharing(usage));
    }

    fn check_draft(&self, input: &DraftInput) -> Vec<Problem> {
        let mut problems = check_input(input, self.now_secs());
        if !self.paired {
            problems.push(problem(
                "origin",
                "Pair your server first: it is what serves your music when nobody else can.",
                Severity::Error,
            ));
        } else if !self.origin_online() {
            problems.push(problem(
                "origin",
                "Your server is not answering. Publishing will fail until it is back.",
                Severity::Warning,
            ));
        }
        problems
    }

    fn may_publish(&self) -> Result<(), NodeError> {
        match &self.identity {
            None => Err(NodeError::NoIdentity),
            Some((_, false)) => Err(NodeError::BackupRequired),
            Some((_, true)) => Ok(()),
        }
    }
}

impl Node for Mock {
    fn tick(&mut self, ms: u64) {
        self.now_ms += ms;
        self.advance_origin();
        self.advance_fetch(ms);
        self.advance_playback(ms);
        self.advance_publish(ms);
        self.advance_sharing(ms);
    }

    fn take_events(&mut self) -> Vec<NodeEvent> {
        std::mem::take(&mut self.events)
    }

    fn library(&self) -> Library {
        let all = 0..self.releases.len();
        Library {
            own_releases: all
                .clone()
                .filter(|&index| self.releases[index].own)
                .map(|index| self.summary(index))
                .collect(),
            pinned_artists: (0..self.artists.len())
                .filter(|&index| self.artists[index].pinned)
                .map(|index| self.artist_summary(index))
                .collect(),
            held_releases: all
                .filter(|&index| !self.releases[index].own)
                .map(|index| self.summary(index))
                .filter(|summary| {
                    summary.held != Held::None
                        || self
                            .find_artist(&summary.artist_id)
                            .is_ok_and(|artist| self.artists[artist].pinned)
                })
                .collect(),
            artists: {
                let mut artists: Vec<ArtistSummary> = (0..self.artists.len())
                    .map(|index| self.artist_summary(index))
                    .collect();
                artists.sort_by(|a, b| a.name.cmp(&b.name));
                artists
            },
            servers: (0..self.servers.len())
                .filter(|&index| self.servers[index].added)
                .map(|index| self.server_summary(index))
                .collect(),
            kept_releases: self.kept.iter().map(|&index| self.summary(index)).collect(),
            recent_releases: self
                .recent
                .iter()
                .rev()
                .map(|&index| self.summary(index))
                .filter(|release| release.held != Held::None && !release.own)
                .take(24)
                .collect(),
            listed_releases: {
                // Two servers may list the same release: it shows once.
                let mut listed: Vec<usize> = self
                    .servers
                    .iter()
                    .filter(|server| server.added)
                    .flat_map(|server| server.releases.iter().copied())
                    .collect();
                listed.sort_unstable();
                listed.dedup();
                self.newest_first(listed)
            },
        }
    }

    fn artist(&self, id: &str) -> Result<ArtistDetails, NodeError> {
        let index = self.find_artist(id)?;
        let text = |text: &str| (!text.is_empty()).then(|| text.to_string());
        Ok(ArtistDetails {
            summary: self.artist_summary(index),
            // What the artist has written, over what the sample says.
            bio: self
                .own(index)
                .and_then(|page| text(&page.about))
                .or_else(|| text(self.artists[index].bio)),
            support_links: self.links(index),
            gigs: self
                .own(index)
                .map(|page| upcoming(&page.gigs, &day_of(self.now_secs().saturating_sub(86_400))))
                .unwrap_or_default(),
            releases: self.releases_of(index, None),
        })
    }

    fn release(&self, id: &str) -> Result<ReleaseDetails, NodeError> {
        let index = self.find_release(id)?;
        let release = &self.releases[index];
        Ok(ReleaseDetails {
            summary: self.summary(index),
            tracks: release
                .tracks
                .iter()
                .enumerate()
                .map(|(index, track)| TrackInfo {
                    index: index as u32,
                    title: track.title.clone(),
                    duration_ms: track.duration_ms,
                    held: track.held,
                })
                .collect(),
            credits: release.credits.clone(),
            size_bytes: release
                .tracks
                .iter()
                .map(|track| track.duration_ms * BYTES_PER_MS)
                .sum(),
            artist_pinned: self.artists[release.artist].pinned,
            description: (!release.description.is_empty()).then(|| release.description.into()),
            liner_notes: (!release.liner_notes.is_empty()).then(|| release.liner_notes.clone()),
            support_links: self.links(release.artist),
            more_from_artist: self.releases_of(release.artist, Some(index)),
        })
    }

    fn play(&mut self, release_id: &str, track_index: u32) -> Result<PlaybackState, NodeError> {
        let release = self.find_release(release_id)?;
        let track = track_index as usize;
        if track >= self.releases[release].tracks.len() {
            return Err(NodeError::NotFound {
                what: format!("track {track_index} of {release_id}"),
            });
        }
        if self.releases[release].release_at > self.now_secs() && !self.releases[release].own {
            return Err(NodeError::Unavailable);
        }
        self.recent.retain(|&played| played != release);
        self.recent.push(release);
        self.start_track(release, track);
        self.report_playback();
        Ok(self.playback())
    }

    fn pause(&mut self) -> PlaybackState {
        if self.status == PlaybackStatus::Playing {
            self.status = PlaybackStatus::Paused;
            self.report_playback();
        }
        self.playback()
    }

    fn resume(&mut self) -> PlaybackState {
        if self.status == PlaybackStatus::Paused {
            self.status = PlaybackStatus::Playing;
            self.report_playback();
        }
        self.playback()
    }

    fn seek(&mut self, position_ms: u64) -> PlaybackState {
        if let Some((release, track)) = self.playing {
            self.position_ms = position_ms.min(self.releases[release].tracks[track].duration_ms);
            self.report_playback();
        }
        self.playback()
    }

    fn next(&mut self) -> PlaybackState {
        if let Some((release, track)) = self.playing {
            if track + 1 < self.releases[release].tracks.len() {
                self.start_track(release, track + 1);
                self.report_playback();
            }
        }
        self.playback()
    }

    fn previous(&mut self) -> PlaybackState {
        if let Some((release, track)) = self.playing {
            // Like every player: back to the start first, then a track
            // back.
            if self.position_ms > 3000 || track == 0 {
                self.position_ms = 0;
            } else {
                self.start_track(release, track - 1);
            }
            self.report_playback();
        }
        self.playback()
    }

    fn set_volume(&mut self, volume: u8) -> PlaybackState {
        self.volume = volume.min(100);
        self.report_playback();
        self.playback()
    }

    fn playback(&self) -> PlaybackState {
        let track = self.playing.map(|(release, track)| {
            let of = &self.releases[release];
            NowPlaying {
                release_id: of.id.clone(),
                track_index: track as u32,
                title: of.tracks[track].title.clone(),
                artist_name: self.artists[of.artist].name.clone(),
                release_title: of.title.clone(),
                duration_ms: of.tracks[track].duration_ms,
                artwork: Some(artwork(of.colour, &of.title)),
            }
        });
        let source = self.playing.map(|(release, track)| {
            let fetching = self
                .fetch
                .as_ref()
                .is_some_and(|fetch| (fetch.release, fetch.track) == (release, track));
            if fetching {
                self.releases[release].source
            } else {
                Source::Device
            }
        });
        PlaybackState {
            status: self.status,
            position_ms: self.position_ms,
            volume: self.volume,
            source,
            has_next: self
                .playing
                .is_some_and(|(release, track)| track + 1 < self.releases[release].tracks.len()),
            has_previous: self.playing.is_some_and(|(_, track)| track > 0),
            track,
        }
    }

    fn pin_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError> {
        let index = self.find_artist(artist_id)?;
        self.artists[index].pinned = true;
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.artist_summary(index))
    }

    fn unpin_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError> {
        let index = self.find_artist(artist_id)?;
        self.artists[index].pinned = false;
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.artist_summary(index))
    }

    fn follow_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError> {
        let index = self.find_artist(artist_id)?;
        if !self.followed.contains(&index) {
            self.followed.push(index);
        }
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.artist_summary(index))
    }

    fn unfollow_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError> {
        let index = self.find_artist(artist_id)?;
        self.followed.retain(|&followed| followed != index);
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.artist_summary(index))
    }

    fn front_page(&self) -> FrontPage {
        let theirs = |release: &Release| {
            self.followed.contains(&release.artist) || self.artists[release.artist].pinned
        };
        let listed: Vec<usize> = self
            .servers
            .iter()
            .filter(|server| server.added)
            .flat_map(|server| server.releases.iter().copied())
            .collect();
        let mut all: Vec<usize> = (0..self.releases.len())
            .filter(|&index| !self.releases[index].own)
            .collect();
        all.sort_by_key(|&index| std::cmp::Reverse(self.releases[index].release_at));
        let out = |index: &usize| self.releases[*index].release_at <= self.now_secs();
        let pick = |keep: &dyn Fn(usize) -> bool| -> Vec<ReleaseSummary> {
            all.iter()
                .filter(|index| out(index) && keep(**index))
                .take(FRONT_PAGE_LIMIT)
                .map(|&index| self.summary(index))
                .collect()
        };
        let mut out_soon: Vec<ReleaseSummary> = all
            .iter()
            .filter(|index| !out(index))
            .map(|&index| self.summary(index))
            .collect();
        out_soon.reverse();
        out_soon.truncate(FRONT_PAGE_LIMIT);
        FrontPage {
            from_artists: pick(&|index| theirs(&self.releases[index])),
            from_servers: pick(&|index| listed.contains(&index) && !theirs(&self.releases[index])),
            out_soon,
        }
    }

    fn keep_release(&mut self, release_id: &str) -> Result<ReleaseSummary, NodeError> {
        let index = self.find_release(release_id)?;
        if !self.kept.contains(&index) {
            self.kept.push(index);
        }
        // Kept is fetched whole; here, at once.
        for track in &mut self.releases[index].tracks {
            track.held = true;
        }
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.summary(index))
    }

    fn unkeep_release(&mut self, release_id: &str) -> Result<ReleaseSummary, NodeError> {
        let index = self.find_release(release_id)?;
        self.kept.retain(|&kept| kept != index);
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.summary(index))
    }

    fn search(&self, query: &str) -> SearchResults {
        let mut found = SearchResults {
            artists: (0..self.artists.len())
                .filter(|&index| matches_query(&self.artists[index].name, query))
                .map(|index| self.artist_summary(index))
                .take(SEARCH_LIMIT)
                .collect(),
            servers: (0..self.servers.len())
                .filter(|&index| matches_query(self.servers[index].host, query))
                .map(|index| self.server_summary(index))
                .take(SEARCH_LIMIT)
                .collect(),
            ..SearchResults::default()
        };
        for (index, release) in self.releases.iter().enumerate() {
            let credited = release
                .credits
                .iter()
                .any(|credit| matches_query(&credit.name, query));
            if (credited || matches_query(&release.title, query))
                && found.releases.len() < SEARCH_LIMIT
            {
                found.releases.push(self.summary(index));
            }
            for (track_index, track) in release.tracks.iter().enumerate() {
                if found.tracks.len() < SEARCH_LIMIT && matches_query(&track.title, query) {
                    found.tracks.push(TrackHit {
                        release: self.summary(index),
                        track_index: track_index as u32,
                        title: track.title.clone(),
                        duration_ms: track.duration_ms,
                    });
                }
            }
        }
        found
    }

    fn remove_release(&mut self, release_id: &str) -> Result<ReleaseSummary, NodeError> {
        let index = self.find_release(release_id)?;
        let release = &self.releases[index];
        if release.own {
            return Err(NodeError::Busy {
                what: "this computer is where that release comes from, so it stays".to_owned(),
            });
        }
        if self.artists[release.artist].pinned {
            return Err(NodeError::Busy {
                what: "this artist is backed up; stop backing them up first".to_owned(),
            });
        }
        self.forget(index);
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.summary(index))
    }

    fn remove_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError> {
        let artist = self.find_artist(artist_id)?;
        self.artists[artist].pinned = false;
        for index in 0..self.releases.len() {
            if self.releases[index].artist == artist && !self.releases[index].own {
                self.forget(index);
            }
        }
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.artist_summary(artist))
    }

    /// The mock's one folder: whatever the path, an EP called after it.
    fn read_folder(&self, path: &str) -> Result<FolderDraft, NodeError> {
        if path.trim().is_empty() {
            return Err(NodeError::NotFound {
                what: "that folder".into(),
            });
        }
        let name = path.trim_end_matches(['/', '\\']);
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let track = |file: &str, title: &str| DraftTrack {
            path: format!("{path}/{file}"),
            title: title.into(),
        };
        Ok(FolderDraft {
            input: DraftInput {
                note: String::new(),
                title: name.into(),
                kind: ReleaseKind::Ep,
                credits: Vec::new(),
                release_at: None,
                artwork_path: Some(format!("{path}/cover.png")),
                tracks: vec![
                    track("01 Harbour.flac", "Harbour"),
                    track("02 Breakwater.flac", "Breakwater"),
                    track("03 Low Water.flac", "Low Water"),
                    track("04 Slack Tide.flac", "Slack Tide"),
                ],
            },
            lossy: vec![format!("{path}/demo.mp3")],
        })
    }

    fn create_draft(&mut self, input: DraftInput) -> Result<Draft, NodeError> {
        self.may_publish()?;
        let draft = Draft {
            id: format!("draft-{}", self.next_draft),
            input,
        };
        self.next_draft += 1;
        self.drafts.push(draft.clone());
        Ok(draft)
    }

    fn update_draft(&mut self, id: &str, input: DraftInput) -> Result<Draft, NodeError> {
        let index = self.find_draft(id)?;
        if self.publishing.as_ref().is_some_and(|p| p.draft == id) {
            return Err(NodeError::Busy {
                what: "this draft is being published".into(),
            });
        }
        self.drafts[index].input = input;
        Ok(self.drafts[index].clone())
    }

    fn validate_draft(&self, id: &str) -> Result<Validation, NodeError> {
        let problems = self.check_draft(&self.drafts[self.find_draft(id)?].input);
        Ok(Validation {
            ok: problems.iter().all(|p| p.severity != Severity::Error),
            problems,
        })
    }

    fn publish_draft(&mut self, id: &str) -> Result<(), NodeError> {
        self.may_publish()?;
        let index = self.find_draft(id)?;
        if self.publishing.is_some() {
            return Err(NodeError::Busy {
                what: "another release is being published".into(),
            });
        }
        let problems = self.check_draft(&self.drafts[index].input);
        if problems.iter().any(|p| p.severity == Severity::Error) {
            return Err(NodeError::Invalid { problems });
        }
        self.publishing = Some(Publishing {
            draft: id.into(),
            stage: 0,
            in_stage_ms: 0,
        });
        self.events
            .push(NodeEvent::PublishProgress(PublishProgress {
                draft_id: id.into(),
                stage: PublishStage::Encoding,
                percent: 0,
                release_id: None,
            }));
        Ok(())
    }

    fn discard_draft(&mut self, id: &str) -> Result<(), NodeError> {
        let index = self.find_draft(id)?;
        if self.publishing.as_ref().is_some_and(|p| p.draft == id) {
            return Err(NodeError::Busy {
                what: "this draft is being published".into(),
            });
        }
        self.drafts.remove(index);
        Ok(())
    }

    fn pair_origin(&mut self, code: &str) -> Result<OriginStatus, NodeError> {
        // A code is two groups of four letters or digits.
        let code = code.trim().to_ascii_uppercase();
        let well_formed = code.len() == 9
            && code.chars().enumerate().all(|(position, c)| {
                if position == 4 {
                    c == '-'
                } else {
                    c.is_ascii_alphanumeric()
                }
            });
        if !well_formed {
            return Err(NodeError::Invalid {
                problems: vec![problem(
                    "code",
                    "A pairing code looks like ABCD-1234.",
                    Severity::Error,
                )],
            });
        }
        if code == "0000-0000" {
            return Err(NodeError::PairingRejected);
        }
        self.paired = true;
        self.was_online = self.origin_online();
        if self.was_online {
            self.last_seen = Some(self.now_secs());
        }
        let status = self.origin_status();
        self.events.push(NodeEvent::Origin(status.clone()));
        Ok(status)
    }

    fn join_server(&mut self, invite: &str) -> Result<OriginStatus, NodeError> {
        if self.identity.is_none() {
            return Err(NodeError::NoIdentity);
        }
        let invite: supersonic_core::link::InviteLink =
            invite.parse().map_err(|_| NodeError::NotALink {
                message: "this is not an invite link".to_owned(),
            })?;
        // The mock's used-up invite.
        if invite.token == [0; 32] {
            return Err(NodeError::BadInvite);
        }
        self.paired = true;
        self.was_online = self.origin_online();
        if self.was_online {
            self.last_seen = Some(self.now_secs());
        }
        let status = self.origin_status();
        self.events.push(NodeEvent::Origin(status.clone()));
        Ok(status)
    }

    fn unpair_origin(&mut self) -> OriginStatus {
        self.paired = false;
        self.last_seen = None;
        let status = self.origin_status();
        self.events.push(NodeEvent::Origin(status.clone()));
        status
    }

    fn origin_status(&self) -> OriginStatus {
        OriginStatus {
            paired: self.paired,
            name: self.paired.then(|| "origin.example.net".to_string()),
            online: self.origin_online(),
            last_seen: self.last_seen,
            releases_served: if self.paired {
                self.releases.iter().filter(|r| r.own).count() as u32
            } else {
                0
            },
            traffic_bytes_this_month: if self.paired { self.traffic } else { 0 },
        }
    }

    fn sharing_limits(&self) -> SharingLimits {
        self.limits.clone()
    }

    fn set_sharing_limits(&mut self, limits: SharingLimits) -> Result<SharingLimits, NodeError> {
        let mut problems = Vec::new();
        if limits.storage_cap_bytes < GB {
            problems.push(problem(
                "storageCapBytes",
                "Allow at least 1 GB of storage.",
                Severity::Error,
            ));
        }
        if let Some(hours) = limits.quiet_hours {
            if hours.start_minute >= 1440 || hours.end_minute >= 1440 {
                problems.push(problem(
                    "quietHours",
                    "Quiet hours are times of day.",
                    Severity::Error,
                ));
            } else if hours.start_minute == hours.end_minute {
                problems.push(problem(
                    "quietHours",
                    "Quiet hours need a start and a different end.",
                    Severity::Error,
                ));
            }
        }
        if !problems.is_empty() {
            return Err(NodeError::Invalid { problems });
        }
        self.limits = limits;
        let usage = self.sharing_usage();
        self.events.push(NodeEvent::Sharing(usage));
        Ok(self.limits.clone())
    }

    fn sharing_usage(&self) -> SharingUsage {
        let paused = self.pause_reason();
        SharingUsage {
            storage_used_bytes: self.storage_used(),
            uploaded_bytes_this_month: self.uploaded,
            peers_connected: if paused.is_some() {
                0
            } else {
                4 + (self.now_ms / 8000 % 4) as u32
            },
            paused,
        }
    }

    fn open_link(&mut self, link: &str) -> Result<Opened, NodeError> {
        let link: Link = link
            .parse()
            .map_err(|error: LinkError| NodeError::NotALink {
                message: error.to_string(),
            })?;
        let server = self.reach(link.origin())?;
        match link {
            Link::Origin(_) => Ok(Opened::Server(self.server_details(server))),
            Link::Release {
                artist, release, ..
            } => {
                let (artist, release) = (artist.to_string(), release.to_string());
                self.servers[server]
                    .releases
                    .iter()
                    .copied()
                    .find(|&index| {
                        Mock::link_release_id(index) == release
                            && Mock::link_artist_id(self.releases[index].artist) == artist
                    })
                    .map(|index| Opened::Release(self.releases[index].id.clone()))
                    .ok_or_else(|| NodeError::NotFound {
                        what: format!("that release on {}", self.servers[server].host),
                    })
            }
        }
    }

    fn add_server(&mut self, link: &str) -> Result<ServerDetails, NodeError> {
        let link: Link = link
            .parse()
            .map_err(|error: LinkError| NodeError::NotALink {
                message: error.to_string(),
            })?;
        // A link to a release names its server too: that one is added.
        let server = self.reach(link.origin())?;
        if !self.servers[server].added {
            self.servers[server].added = true;
            self.events.push(NodeEvent::LibraryChanged);
        }
        Ok(self.server_details(server))
    }

    fn servers(&self) -> Vec<ServerSummary> {
        self.library().servers
    }

    fn server(&self, id: &str) -> Result<ServerDetails, NodeError> {
        Ok(self.server_details(self.find_server(id)?))
    }

    fn remove_server(&mut self, id: &str) -> Result<(), NodeError> {
        let server = self.find_server(id)?;
        self.servers[server].added = false;
        self.events.push(NodeEvent::LibraryChanged);
        Ok(())
    }

    fn operated_servers(&self) -> Vec<OperatedServer> {
        self.operated
            .iter()
            .map(|operated| self.operated_server(operated))
            .collect()
    }

    fn pair_operator(&mut self, address: &str, code: &str) -> Result<OperatedServer, NodeError> {
        let link: Link =
            address
                .trim()
                .parse()
                .map_err(|error: LinkError| NodeError::NotALink {
                    message: error.to_string(),
                })?;
        if code.trim().is_empty() || code.trim().starts_with("0000") {
            return Err(NodeError::PairingRejected);
        }
        let operated = Operated {
            link: link.origin().clone(),
            paired_at_ms: self.now_ms,
            profile: ServerProfileInput {
                name: String::new(),
                description: String::new(),
                contact: String::new(),
            },
            invites: Vec::new(),
            next_invite: 1,
        };
        let server = self.operated_server(&operated);
        self.operated = Some(operated);
        Ok(server)
    }

    fn operator_overview(&self, server_id: &str) -> Result<OperatorOverview, NodeError> {
        let operated = self
            .operated
            .as_ref()
            .filter(|operated| operated.link.key.to_string() == server_id)
            .ok_or(NodeError::NotOperator)?;
        let now = self.now_secs();
        let mut invites = operated.invites.clone();
        for invite in &mut invites {
            invite.lapsed = invite.used_by.is_none() && invite.expires_at <= now;
        }
        Ok(OperatorOverview {
            server: self.operated_server(operated),
            name: operated.profile.name.clone(),
            description: operated.profile.description.clone(),
            contact: operated.profile.contact.clone(),
            version: "0.0.0".to_owned(),
            up_secs: (self.now_ms - operated.paired_at_ms) / 1000 + 3600,
            // The mock's server hosts the first artist of the catalogue.
            artists: self
                .artists
                .first()
                .map(|artist| HostedArtist {
                    artist_id: artist.id.clone(),
                    name: artist.name.clone(),
                    release_count: 2,
                    complete_count: 2,
                    bytes: 412_000_000,
                })
                .into_iter()
                .collect(),
            invites,
        })
    }

    fn set_server_profile(
        &mut self,
        server_id: &str,
        profile: ServerProfileInput,
    ) -> Result<OperatorOverview, NodeError> {
        self.operator_overview(server_id)?;
        let mut problems = Vec::new();
        if profile.name.trim().is_empty() || profile.name.contains('\n') {
            problems.push(problem("name", "A name of one line.", Severity::Error));
        }
        let contact = supersonic_core::feed::contact_from(&profile.contact);
        if contact.is_none() {
            problems.push(problem(
                "contact",
                "An email address, or a web address that begins with https://.",
                Severity::Error,
            ));
        }
        if !problems.is_empty() {
            return Err(NodeError::Invalid { problems });
        }
        if let Some(operated) = &mut self.operated {
            operated.profile = ServerProfileInput {
                name: profile.name.trim().to_owned(),
                description: profile.description.trim().to_owned(),
                contact: profile.contact.trim().to_owned(),
            };
        }
        self.operator_overview(server_id)
    }

    fn create_invite(
        &mut self,
        server_id: &str,
        note: &str,
        days: u32,
    ) -> Result<NewInvite, NodeError> {
        self.operator_overview(server_id)?;
        let expires_at = self.now_secs() + u64::from(days.clamp(1, 90)) * 24 * 60 * 60;
        let operated = self.operated.as_mut().ok_or(NodeError::NotOperator)?;
        let n = operated.next_invite;
        operated.next_invite = n.wrapping_add(1);
        let id = format!("{n:02x}").repeat(8);
        operated.invites.push(ServerInvite {
            id: id.clone(),
            note: note.trim().to_owned(),
            expires_at,
            lapsed: false,
            used_by: None,
        });
        let link = supersonic_core::link::InviteLink {
            origin: operated.link.clone(),
            // Not a secret: the mock has none.
            token: [n; 32],
        };
        Ok(NewInvite {
            id,
            link: link.to_string(),
            expires_at,
        })
    }

    fn revoke_invite(
        &mut self,
        server_id: &str,
        invite_id: &str,
    ) -> Result<OperatorOverview, NodeError> {
        self.operator_overview(server_id)?;
        let operated = self.operated.as_mut().ok_or(NodeError::NotOperator)?;
        let before = operated.invites.len();
        operated
            .invites
            .retain(|invite| invite.id != invite_id || invite.used_by.is_some());
        if operated.invites.len() == before {
            return Err(NodeError::BadInvite);
        }
        self.operator_overview(server_id)
    }

    fn quality(&self) -> Quality {
        self.quality
    }

    fn set_quality(&mut self, quality: Quality) -> Quality {
        self.quality = quality;
        quality
    }

    fn artist_page(&self) -> Result<ArtistPage, NodeError> {
        if self.identity.is_none() {
            return Err(NodeError::NoIdentity);
        }
        Ok(self.page.clone())
    }

    fn set_artist_page(&mut self, page: ArtistPage) -> Result<ArtistPage, NodeError> {
        if self.identity.is_none() {
            return Err(NodeError::NoIdentity);
        }
        let page = tidy_page(page);
        let problems = check_page(&page);
        if !problems.is_empty() {
            return Err(NodeError::Invalid { problems });
        }
        self.page = page;
        Ok(self.page.clone())
    }

    fn identity(&self) -> IdentityStatus {
        IdentityStatus {
            exists: self.identity.is_some(),
            artist_id: self.identity.as_ref().map(|_| "artist-me".to_string()),
            name: self.identity.as_ref().map(|(name, _)| name.clone()),
            backup_confirmed: self
                .identity
                .as_ref()
                .is_some_and(|(_, confirmed)| *confirmed),
        }
    }

    fn create_identity(&mut self, name: &str) -> Result<IdentityStatus, NodeError> {
        if self.identity.is_some() {
            return Err(NodeError::IdentityExists);
        }
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            return Err(NodeError::Invalid {
                problems: vec![problem(
                    "name",
                    "An artist name has 1 to 80 characters.",
                    Severity::Error,
                )],
            });
        }
        self.identity = Some((name.to_string(), false));
        Ok(self.identity())
    }

    fn export_recovery_backup(&self) -> Result<RecoveryBackup, NodeError> {
        match &self.identity {
            None => Err(NodeError::NoIdentity),
            // Shown until it has been backed up, and never again.
            Some((_, true)) => Err(NodeError::Busy {
                what: "the recovery key has been backed up and is not shown again".into(),
            }),
            Some((name, false)) => Ok(RecoveryBackup {
                artist_id: "artist-me".into(),
                name: name.clone(),
                created_at: START_SECS,
                words: WORDS.iter().map(|word| word.to_string()).collect(),
                qr_payload: format!("supersonic-recovery:v0:MOCK:{}", WORDS.join("-")),
                check_positions: CHECK_POSITIONS.to_vec(),
            }),
        }
    }

    fn confirm_recovery_backup(&mut self, words: &[String]) -> Result<IdentityStatus, NodeError> {
        let Some((_, confirmed)) = &mut self.identity else {
            return Err(NodeError::NoIdentity);
        };
        let right = words.len() == CHECK_POSITIONS.len()
            && words.iter().zip(CHECK_POSITIONS).all(|(word, position)| {
                word.trim()
                    .eq_ignore_ascii_case(WORDS[position as usize - 1])
            });
        if !right {
            return Err(NodeError::BackupCheckFailed);
        }
        *confirmed = true;
        Ok(self.identity())
    }
}
