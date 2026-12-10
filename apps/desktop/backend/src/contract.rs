//! The contract between the desktop UI and the node behind it.
//!
//! Every type here crosses the boundary as JSON and has a generated
//! TypeScript twin (`packages/client-core/src/generated/bindings.ts`). This is not
//! the protocol: it may change whenever the app needs it to. It is
//! described in `docs/spec/desktop-contract.md`.
//!
//! Byte counts and times are whole numbers (`u64`) and cross as JSON
//! numbers, which are exact up to 2^53: about 9,000 terabytes, and
//! dates far beyond any that matter.

use serde::{Deserialize, Serialize};
use specta::Type;

/// An artist's identifier, as text.
pub type ArtistId = String;
/// A release's identifier, as text: unique across artists.
pub type ReleaseId = String;
/// A draft's identifier.
pub type DraftId = String;

/// What kind of release it is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ReleaseKind {
    /// One to three tracks.
    Single,
    /// A short release.
    Ep,
    /// A long one.
    Album,
}

/// Where a release stands.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ReleaseState {
    /// Published, with a release date still ahead.
    Scheduled,
    /// Out.
    Live,
    /// Taken down by the artist.
    Revoked,
}

/// How much of a release this device holds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Held {
    /// Nothing.
    None,
    /// Some tracks.
    Partial,
    /// All of it.
    Complete,
}

/// A release, as a list shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseSummary {
    /// Its identifier.
    pub id: ReleaseId,
    /// Whose it is.
    pub artist_id: ArtistId,
    /// The artist's name.
    pub artist_name: String,
    /// Its title.
    pub title: String,
    /// Its kind.
    pub kind: ReleaseKind,
    /// The release date, in seconds since 1970.
    pub release_at: u64,
    /// Something an `<img>` can show, if there is artwork.
    pub artwork: Option<String>,
    /// How many tracks it has.
    pub track_count: u32,
    /// Whether the user published it from this device.
    pub own: bool,
    /// Where it stands.
    pub state: ReleaseState,
    /// How much of it is on this device.
    pub held: Held,
    /// On the shelf: the user keeps it. Fetched whole, never removed
    /// to make room.
    pub kept: bool,
}

/// One track of a release.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackInfo {
    /// Its place in the release, from 0.
    pub index: u32,
    /// Its title.
    pub title: String,
    /// Its length.
    pub duration_ms: u64,
    /// Whether all of it is on this device.
    pub held: bool,
}

/// A name and what the person did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Credit {
    /// Who.
    pub name: String,
    /// Did what.
    pub role: String,
}

/// A release, as its own page shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseDetails {
    /// What a list shows.
    pub summary: ReleaseSummary,
    /// Its tracks, in order.
    pub tracks: Vec<TrackInfo>,
    /// Its credits.
    pub credits: Vec<Credit>,
    /// Its size on disk when held completely, in bytes.
    pub size_bytes: u64,
    /// Whether its artist is pinned.
    pub artist_pinned: bool,
    /// A line or two about it, in the artist's words.
    pub description: Option<String>,
    /// Liner notes, in the artist's words.
    pub liner_notes: Option<String>,
    /// Ways to support the artist, as the artist lists them.
    pub support_links: Vec<SupportLink>,
    /// The artist's other releases.
    pub more_from_artist: Vec<ReleaseSummary>,
}

/// What a link of an artist's is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    /// Somewhere to support the artist: a shop, a tip jar.
    #[default]
    Support,
    /// Where else the artist is: a website, a newsletter, an account.
    Social,
    /// Anything else.
    Other,
}

/// A link an artist shows: a shop, a tip jar, a website. Chosen by the
/// artist, so the address is untrusted: the UI opens only `https` ones,
/// and only when asked. (The name is from when all of them were ways to
/// support the artist.)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SupportLink {
    /// What to call it.
    pub label: String,
    /// Where it leads.
    pub url: String,
    /// What it is for.
    #[serde(default)]
    pub kind: LinkKind,
}

/// Somewhere an artist plays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Gig {
    /// The day, `YYYY-MM-DD`, as it is where the gig is.
    pub date: String,
    /// The venue, or the event's name.
    pub venue: String,
    /// The city or place. Empty if not given.
    pub city: String,
    /// Tickets or more: untrusted, as a link's address is. Empty if
    /// not given.
    pub url: String,
}

/// What an artist says of themselves, as the artist edits it. All of it
/// is optional, and all of it is public once saved: it is signed and
/// sent to the artist's server.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ArtistPage {
    /// About them, in their own words. Empty if nothing.
    pub about: String,
    /// Their links, in the order shown.
    pub links: Vec<SupportLink>,
    /// Where they play, past days included: the artist removes them.
    pub gigs: Vec<Gig>,
}

/// Whether `text` is a day written `YYYY-MM-DD`.
pub fn is_day(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(n, c)| n == 4 || n == 7 || c.is_ascii_digit())
        && (1..=12).contains(&text[5..7].parse::<u32>().unwrap_or(0))
        && (1..=31).contains(&text[8..10].parse::<u32>().unwrap_or(0))
}

/// What is wrong with an artist's page as entered, if anything. The same
/// for every node, so that the form reads the same everywhere. Lengths
/// are in bytes, as the signed profile counts them.
pub fn check_page(page: &ArtistPage) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut problem = |field: String, message: &str| {
        problems.push(Problem {
            field,
            message: message.into(),
            severity: Severity::Error,
        });
    };
    let line = |text: &str, max: usize| {
        !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control)
    };
    if page.about.len() > 4096 || page.about.chars().any(|c| c.is_control() && c != '\n') {
        problem(
            "about".into(),
            "The text is too long (about 4,000 characters at most).",
        );
    }
    if page.links.len() > 16 {
        problem("links".into(), "Sixteen links at most.");
    }
    for (n, link) in page.links.iter().enumerate() {
        if !line(&link.label, 64) {
            problem(
                format!("links.{n}.label"),
                "Give the link a short name (64 characters at most).",
            );
        }
        if !link.url.starts_with("https://") || !line(&link.url, 512) || link.url.len() < 12 {
            problem(
                format!("links.{n}.url"),
                "A web address that begins with https://.",
            );
        }
    }
    if page.gigs.len() > 24 {
        problem("gigs".into(), "Twenty-four gigs at most.");
    }
    for (n, gig) in page.gigs.iter().enumerate() {
        if !is_day(&gig.date) {
            problem(format!("gigs.{n}.date"), "Give the day.");
        }
        if !line(&gig.venue, 96) {
            problem(
                format!("gigs.{n}.venue"),
                "Say where (96 characters at most).",
            );
        }
        if !gig.city.is_empty() && !line(&gig.city, 64) {
            problem(
                format!("gigs.{n}.city"),
                "The place is too long (64 characters at most).",
            );
        }
        if !gig.url.is_empty()
            && (!gig.url.starts_with("https://") || !line(&gig.url, 512) || gig.url.len() < 12)
        {
            problem(
                format!("gigs.{n}.url"),
                "A web address that begins with https://, or nothing.",
            );
        }
    }
    problems
}

/// A page as it is kept: without space around its texts, and with one
/// kind of line break.
pub fn tidy_page(mut page: ArtistPage) -> ArtistPage {
    page.about = page
        .about
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_owned();
    for link in &mut page.links {
        link.label = link.label.trim().to_owned();
        link.url = link.url.trim().to_owned();
    }
    for gig in &mut page.gigs {
        gig.date = gig.date.trim().to_owned();
        gig.venue = gig.venue.trim().to_owned();
        gig.city = gig.city.trim().to_owned();
        gig.url = gig.url.trim().to_owned();
    }
    page
}

/// The gigs of `gigs` that are not over on the day `today`
/// (`YYYY-MM-DD`), soonest first. Yesterday's is kept: somewhere it is
/// still that day.
pub fn upcoming(gigs: &[Gig], today: &str) -> Vec<Gig> {
    let mut coming: Vec<Gig> = gigs
        .iter()
        .filter(|gig| gig.date.as_str() >= today)
        .cloned()
        .collect();
    coming.sort_by(|a, b| a.date.cmp(&b.date));
    coming
}

/// The day `secs` seconds after 1970 falls on, in UTC, as `YYYY-MM-DD`.
pub fn day_of(secs: u64) -> String {
    // Days to a civil date (Howard Hinnant's algorithm).
    let days = (secs / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// An artist, as their own page shows them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ArtistDetails {
    /// What a list shows.
    pub summary: ArtistSummary,
    /// About them, in their own words.
    pub bio: Option<String>,
    /// Their links: ways to support them, and where else they are.
    pub support_links: Vec<SupportLink>,
    /// Where they play, soonest first; what is over is left out.
    pub gigs: Vec<Gig>,
    /// Everything of theirs that is known, newest first.
    pub releases: Vec<ReleaseSummary>,
}

/// An artist, as a list shows them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ArtistSummary {
    /// Their identifier.
    pub id: ArtistId,
    /// Their name.
    pub name: String,
    /// Whether this device backs them up.
    pub pinned: bool,
    /// How many releases of theirs are known.
    pub release_count: u32,
    /// Bytes of their music on this device.
    pub held_bytes: u64,
    /// The user follows them: what they release shows on the front
    /// page. Backing an artist up counts as following too.
    pub followed: bool,
}

/// What is new, for the first screen: at most 24 of each.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FrontPage {
    /// Out, by artists followed or backed up, newest first.
    pub from_artists: Vec<ReleaseSummary>,
    /// Out, listed by servers followed, by anybody else, newest first.
    pub from_servers: Vec<ReleaseSummary>,
    /// Announced and not out yet, soonest first.
    pub out_soon: Vec<ReleaseSummary>,
}

/// How many releases a section of the front page shows.
pub const FRONT_PAGE_LIMIT: usize = 24;

/// What the library screen shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    /// Releases the user published from this device.
    pub own_releases: Vec<ReleaseSummary>,
    /// Artists this device backs up.
    pub pinned_artists: Vec<ArtistSummary>,
    /// Other people's releases of which something is on this device.
    pub held_releases: Vec<ReleaseSummary>,
    /// Every artist this device knows of, by name.
    pub artists: Vec<ArtistSummary>,
    /// The servers this device follows (`docs/spec/links.md`).
    pub servers: Vec<ServerSummary>,
    /// What those servers list, newest first, whether or not anything
    /// of it is on this device.
    pub listed_releases: Vec<ReleaseSummary>,
    /// What the user keeps, by title.
    pub kept_releases: Vec<ReleaseSummary>,
    /// What was played lately and is here, last played first, at most
    /// 24. Cache: it goes when the space is needed.
    pub recent_releases: Vec<ReleaseSummary>,
}

/// A track found by a search.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackHit {
    /// The release it is on.
    pub release: ReleaseSummary,
    /// Which track.
    pub track_index: u32,
    /// Its title.
    pub title: String,
    /// Its length.
    pub duration_ms: u64,
}

/// What a search found among everything this device knows: at most 20
/// of each.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    /// By name.
    pub artists: Vec<ArtistSummary>,
    /// By title, or by somebody credited on them.
    pub releases: Vec<ReleaseSummary>,
    /// By title.
    pub tracks: Vec<TrackHit>,
    /// By name.
    pub servers: Vec<ServerSummary>,
}

/// How many results of each kind a search gives.
pub const SEARCH_LIMIT: usize = 20;

/// Whether `text` matches a search: every word of the query is in it,
/// whatever the case.
pub fn matches_query(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    let mut words = query.split_whitespace().peekable();
    words.peek().is_some() && words.all(|word| text.contains(&word.to_lowercase()))
}

/// How much data listening uses.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    /// 128 kbit/s: what most people cannot tell from the original.
    Standard,
    /// 64 kbit/s: half the data.
    DataSaver,
}

/// A server's id: its network key, 64 hex digits.
pub type ServerId = String;

/// A server (an origin) and what it lists, in short.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerSummary {
    /// Its network key.
    pub id: ServerId,
    /// What to call it: the host its link names.
    pub name: String,
    /// Its link, in canonical form: what a person copies to share it.
    pub link: String,
    /// Whether this device follows it ("add this server").
    pub added: bool,
    /// How many artists it lists.
    pub artist_count: u32,
    /// How many releases it lists.
    pub release_count: u32,
    /// When it last answered, in seconds since 1970. `None`: never yet.
    pub last_answered: Option<u64>,
}

/// A server's page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerDetails {
    /// The server.
    pub summary: ServerSummary,
    /// What it lists, newest first. Each is verified against its
    /// artist's signature before it is shown.
    pub releases: Vec<ReleaseSummary>,
    /// Where it is: the host of its link. The name is the server's own
    /// word; this is not.
    pub address: String,
    /// What it says of itself. Empty if nothing.
    pub description: String,
    /// Where its operator receives notices: a `mailto:` address or an
    /// `https://` URL, as text. `None` if it gives none.
    pub contact: Option<String>,
}

/// A server this app runs, as its operator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OperatedServer {
    /// Its network key.
    pub id: ServerId,
    /// Where it is: the host or address it was paired at.
    pub address: String,
    /// Its link: what listeners are given.
    pub link: String,
}

/// An invite to publish on a server, as its operator sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerInvite {
    /// What names it: 16 hex digits. Not the secret.
    pub id: String,
    /// The operator's note: whom it is for.
    pub note: String,
    /// Until when it can be used, in seconds since 1970.
    pub expires_at: u64,
    /// Whether its time is up, by the server's clock.
    pub lapsed: bool,
    /// The artist who used it, once somebody has.
    pub used_by: Option<ArtistId>,
}

/// An artist a server hosts, as its operator sees them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HostedArtist {
    /// Who.
    pub artist_id: ArtistId,
    /// Their name; empty if the server holds no profile of theirs yet.
    pub name: String,
    /// How many releases of theirs the server knows.
    pub release_count: u32,
    /// How many of those it holds whole.
    pub complete_count: u32,
    /// The bytes those whole ones come to.
    pub bytes: u64,
}

/// A server, as it answers its operator. Asked of the server each time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OperatorOverview {
    /// Which server.
    pub server: OperatedServer,
    /// What it calls itself. Empty until set.
    pub name: String,
    /// What it says of itself.
    pub description: String,
    /// Its contact for notices as text, without `mailto:`. Empty until
    /// set: no index lists the server until then.
    pub contact: String,
    /// The version of its software.
    pub version: String,
    /// How long it has been up, in seconds.
    pub up_secs: u64,
    /// Whom it hosts.
    pub artists: Vec<HostedArtist>,
    /// Its invites, open ones first.
    pub invites: Vec<ServerInvite>,
}

/// What an operator says the server is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerProfileInput {
    /// What it is called.
    pub name: String,
    /// A few words about it. May be empty.
    pub description: String,
    /// Where notices go: an email address or an `https://` URL. PUBLIC.
    pub contact: String,
}

/// An invite just made. The link is a secret until used, and is told
/// once: the server keeps no copy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NewInvite {
    /// What names it in the list.
    pub id: String,
    /// The link to hand to the artist.
    pub link: String,
    /// Until when it can be used, in seconds since 1970.
    pub expires_at: u64,
}

/// How many days an invite is good for unless the operator says.
pub const INVITE_DAYS: u32 = 14;

/// What a link led to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum Opened {
    /// One release: show its page (`release`).
    Release(ReleaseId),
    /// A server and what it lists. Nothing is kept until `add_server`.
    Server(ServerDetails),
}

/// Whether anything is playing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackStatus {
    /// Nothing is loaded.
    Stopped,
    /// Waiting for the first audio.
    Loading,
    /// Playing.
    Playing,
    /// Paused.
    Paused,
}

/// Where audio comes from.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// It was on this device already.
    Device,
    /// Other listeners' devices.
    Peer,
    /// The artist's own server.
    Origin,
}

/// The track that is loaded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    /// Its release.
    pub release_id: ReleaseId,
    /// Its place in the release.
    pub track_index: u32,
    /// Its title.
    pub title: String,
    /// The artist's name.
    pub artist_name: String,
    /// The release's title.
    pub release_title: String,
    /// Its length.
    pub duration_ms: u64,
    /// The release's artwork.
    pub artwork: Option<String>,
}

/// The player, whole: sent on every change and about once a second while
/// playing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackState {
    /// Whether anything is playing.
    pub status: PlaybackStatus,
    /// What is loaded.
    pub track: Option<NowPlaying>,
    /// How far into it.
    pub position_ms: u64,
    /// From 0 to 100.
    pub volume: u8,
    /// Where its audio comes from.
    pub source: Option<Source>,
    /// Whether there is a track after this one.
    pub has_next: bool,
    /// Whether there is one before it.
    pub has_previous: bool,
}

/// A track of a draft: a file and what to call it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DraftTrack {
    /// The audio file on this machine.
    pub path: String,
    /// The track's title.
    pub title: String,
}

/// Everything the artist enters for a release. The order of `tracks` is
/// the track order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DraftInput {
    /// The release's title.
    pub title: String,
    /// Its kind.
    pub kind: ReleaseKind,
    /// Its credits.
    pub credits: Vec<Credit>,
    /// The release date in seconds since 1970, or none for "now".
    pub release_at: Option<u64>,
    /// The artwork file on this machine.
    pub artwork_path: Option<String>,
    /// The audio files, in track order.
    pub tracks: Vec<DraftTrack>,
    /// What the artist says about the release. Empty if nothing.
    #[serde(default)]
    pub note: String,
}

/// A folder read as a release to be: a suggestion to correct.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FolderDraft {
    /// What the folder suggests: the title from the tracks' album tag
    /// or the folder's name, the tracks in tag order with their titles,
    /// a cover from the folder or from a track's embedded picture.
    pub input: DraftInput,
    /// Audio files left out because they are not lossless.
    pub lossy: Vec<String>,
}

fn has_extension(path: &str, allowed: &[&str]) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| allowed.contains(&ext.to_ascii_lowercase().as_str()))
}

/// What is wrong with what was entered for a release, whatever node it
/// is entered on. `now` in seconds since 1970.
pub fn check_input(input: &DraftInput, now: u64) -> Vec<Problem> {
    let problem = |field: &str, message: &str, severity| Problem {
        field: field.into(),
        message: message.into(),
        severity,
    };
    let mut problems = Vec::new();
    let title = input.title.trim();
    if title.is_empty() {
        problems.push(problem(
            "title",
            "Give the release a title.",
            Severity::Error,
        ));
    } else if title.chars().count() > 200 {
        problems.push(problem(
            "title",
            "The title is too long (200 characters at most).",
            Severity::Error,
        ));
    }
    if input.note.len() > 2048
        || input
            .note
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\r')
    {
        problems.push(problem(
            "note",
            "The note is too long (about 2,000 characters at most).",
            Severity::Error,
        ));
    }
    match &input.artwork_path {
        None => problems.push(problem(
            "artwork",
            "Add cover art (PNG or JPEG).",
            Severity::Error,
        )),
        Some(path) if !has_extension(path, &["png", "jpg", "jpeg"]) => problems.push(problem(
            "artwork",
            "Cover art has to be a PNG or JPEG file.",
            Severity::Error,
        )),
        Some(_) => {}
    }
    if input.tracks.is_empty() {
        problems.push(problem(
            "tracks",
            "Add at least one track.",
            Severity::Error,
        ));
    }
    for (index, track) in input.tracks.iter().enumerate() {
        let field = format!("tracks.{index}");
        if track.title.trim().is_empty() {
            problems.push(problem(&field, "Give the track a title.", Severity::Error));
        }
        if !has_extension(&track.path, &["wav", "flac", "aif", "aiff"]) {
            problems.push(problem(
                &field,
                "Tracks have to be lossless audio: WAV, FLAC or AIFF.",
                Severity::Error,
            ));
        }
        if input.tracks[..index]
            .iter()
            .any(|other| other.path == track.path)
        {
            problems.push(problem(
                &field,
                "This file is in the release twice.",
                Severity::Error,
            ));
        }
    }
    if input.kind == ReleaseKind::Single && input.tracks.len() > 3 {
        problems.push(problem(
            "tracks",
            "A single has three tracks at most. Is this an EP?",
            Severity::Warning,
        ));
    }
    if input.release_at.is_some_and(|at| at < now) {
        problems.push(problem(
            "releaseAt",
            "That date has passed: the release will be out as soon as it is published.",
            Severity::Warning,
        ));
    }
    problems
}

/// A release being prepared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    /// Its identifier.
    pub id: DraftId,
    /// What was entered.
    pub input: DraftInput,
}

/// How bad a problem is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    /// Publishing is refused.
    Error,
    /// Publishing is allowed; the artist should know.
    Warning,
}

/// Something wrong with a draft.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    /// Which part: `title`, `artwork`, `releaseAt`, `origin`, `tracks`, or
    /// `tracks.N` for the track at place N.
    pub field: String,
    /// What is wrong, for the artist to read.
    pub message: String,
    /// How bad.
    pub severity: Severity,
}

/// The result of checking a draft.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Validation {
    /// Whether it may be published.
    pub ok: bool,
    /// What is wrong or worth knowing.
    pub problems: Vec<Problem>,
}

/// The stages of publishing, in order.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PublishStage {
    /// Making the renditions.
    Encoding,
    /// Hashing them.
    Hashing,
    /// Signing the manifest, on this machine.
    Signing,
    /// Sending everything to the artist's server.
    Pushing,
    /// Finished.
    Done,
}

/// The artist's own server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OriginStatus {
    /// Whether one is paired.
    pub paired: bool,
    /// What it calls itself.
    pub name: Option<String>,
    /// Whether it answers.
    pub online: bool,
    /// When it last answered, in seconds since 1970.
    pub last_seen: Option<u64>,
    /// How many releases it serves.
    pub releases_served: u32,
    /// Bytes it has sent this month.
    pub traffic_bytes_this_month: u64,
}

/// A stretch of the day, in minutes after midnight, local time. It may
/// cross midnight.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuietHours {
    /// From.
    pub start_minute: u16,
    /// To.
    pub end_minute: u16,
}

/// What the user allows this device to give.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SharingLimits {
    /// Most disk space to use, in bytes.
    pub storage_cap_bytes: u64,
    /// Most to upload in a month, in bytes.
    pub monthly_upload_cap_bytes: u64,
    /// Whether to share only on Wi-Fi or a wire.
    pub wifi_only: bool,
    /// When not to share at all.
    pub quiet_hours: Option<QuietHours>,
}

/// Why this device is not sharing right now.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SharingPause {
    /// It is quiet hours.
    QuietHours,
    /// It is not on Wi-Fi or a wire.
    NotOnWifi,
    /// This month's upload cap is used up.
    UploadCapReached,
}

/// What this device is giving.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SharingUsage {
    /// Disk space in use, in bytes.
    pub storage_used_bytes: u64,
    /// Uploaded this month, in bytes.
    pub uploaded_bytes_this_month: u64,
    /// Devices connected.
    pub peers_connected: u32,
    /// If sharing is paused, why.
    pub paused: Option<SharingPause>,
}

/// The user's artist identity, if there is one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IdentityStatus {
    /// Whether one has been created.
    pub exists: bool,
    /// Its identifier.
    pub artist_id: Option<ArtistId>,
    /// The artist's name.
    pub name: Option<String>,
    /// Whether the recovery key has been backed up. Nothing can be
    /// published until it has.
    pub backup_confirmed: bool,
}

/// The recovery key, to print and keep. Shown once on purpose; never
/// stored by the UI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryBackup {
    /// Whose it is.
    pub artist_id: ArtistId,
    /// The artist's name.
    pub name: String,
    /// When the identity was created, in seconds since 1970.
    pub created_at: u64,
    /// The recovery key as words, in order.
    pub words: Vec<String>,
    /// The same, as the text a QR code carries.
    pub qr_payload: String,
    /// Which words `confirm_recovery_backup` will ask for, counted
    /// from 1.
    pub check_positions: Vec<u32>,
}

/// Why a command failed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, thiserror::Error)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NodeError {
    /// There is no such release, artist or draft.
    #[error("not found: {what}")]
    NotFound {
        /// What was looked for.
        what: String,
    },
    /// What was sent is not acceptable.
    #[error("not valid")]
    Invalid {
        /// What is wrong with it.
        problems: Vec<Problem>,
    },
    /// There is no artist identity yet.
    #[error("there is no artist identity yet")]
    NoIdentity,
    /// There is one already.
    #[error("there is an artist identity already")]
    IdentityExists,
    /// The recovery key has not been backed up.
    #[error("the recovery key has not been backed up")]
    BackupRequired,
    /// The words given do not match the recovery key.
    #[error("those are not the right words")]
    BackupCheckFailed,
    /// No server is paired.
    #[error("no server is paired")]
    NoOrigin,
    /// The paired server does not answer.
    #[error("the server does not answer")]
    OriginOffline,
    /// The server did not accept the pairing code.
    #[error("the server did not accept that code")]
    PairingRejected,
    /// Something else is in the way, such as a publish in progress.
    #[error("busy: {what}")]
    Busy {
        /// With what.
        what: String,
    },
    /// The track is not on this device and nobody would send it.
    #[error("nobody has that track right now")]
    Unavailable,
    /// The server a link names was reached, and lists nothing: it is
    /// not a music server, or runs software from before catalogues.
    #[error("that server answers, and lists no music")]
    NoCatalogue,
    /// This app does not run that server: it never paired as its
    /// operator, or the operators were reset on the server.
    #[error("this app does not run that server")]
    NotOperator,
    /// The invite is unknown, used, revoked or out of time.
    #[error("that invite cannot be used")]
    BadInvite,
    /// The text is not a link to music (`docs/spec/links.md`).
    #[error("that is not a Supersonic link: {message}")]
    NotALink {
        /// Why, in words for the person who pasted it.
        message: String,
    },
}

/// Progress of a fetch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FetchProgress {
    /// The release.
    pub release_id: ReleaseId,
    /// The track.
    pub track_index: u32,
    /// Bytes verified so far.
    pub bytes_done: u64,
    /// Bytes in all.
    pub bytes_total: u64,
    /// Where they come from.
    pub source: Source,
    /// How many devices are sending.
    pub peers: u32,
}

/// Progress of a publish.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PublishProgress {
    /// The draft.
    pub draft_id: DraftId,
    /// The stage.
    pub stage: PublishStage,
    /// How far through that stage, 0 to 100.
    pub percent: u8,
    /// The release that came of it, once the stage is `done`.
    pub release_id: Option<ReleaseId>,
}

/// A publish that failed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PublishFailed {
    /// The draft.
    pub draft_id: DraftId,
    /// The stage it failed in.
    pub stage: PublishStage,
    /// Why.
    pub error: NodeError,
}

/// Everything the node tells the UI without being asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum NodeEvent {
    /// The player changed, or moved on.
    Playback(PlaybackState),
    /// A fetch moved on.
    Fetch(FetchProgress),
    /// The artist's server came or went.
    Origin(OriginStatus),
    /// What this device gives changed.
    Sharing(SharingUsage),
    /// A publish moved on.
    PublishProgress(PublishProgress),
    /// A publish failed.
    PublishFailed(PublishFailed),
    /// The library changed: ask for it again.
    LibraryChanged,
}

/// The node, as the UI sees it. The mock implements this; the real node
/// will. Every method answers at once; what takes time reports through
/// events.
pub trait Node: Send {
    /// What the library screen shows.
    fn library(&self) -> Library;
    /// One release.
    fn release(&self, id: &str) -> Result<ReleaseDetails, NodeError>;
    /// One artist.
    fn artist(&self, id: &str) -> Result<ArtistDetails, NodeError>;

    /// Plays a track of a release, fetching it if need be.
    fn play(&mut self, release_id: &str, track_index: u32) -> Result<PlaybackState, NodeError>;
    /// Pauses.
    fn pause(&mut self) -> PlaybackState;
    /// Carries on after a pause.
    fn resume(&mut self) -> PlaybackState;
    /// Moves within the track.
    fn seek(&mut self, position_ms: u64) -> PlaybackState;
    /// The next track of the release.
    fn next(&mut self) -> PlaybackState;
    /// The track before, or the start of this one.
    fn previous(&mut self) -> PlaybackState;
    /// From 0 to 100.
    fn set_volume(&mut self, volume: u8) -> PlaybackState;
    /// The player as it is.
    fn playback(&self) -> PlaybackState;

    /// Backs an artist up: this device keeps and serves their catalogue.
    fn pin_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError>;
    /// Stops backing them up.
    fn unpin_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError>;
    /// Follows an artist.
    fn follow_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError>;
    /// Stops following. Nothing else changes.
    fn unfollow_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError>;
    /// What is new from what the user follows.
    fn front_page(&self) -> FrontPage;
    /// Puts a release on the shelf: fetched whole and kept.
    fn keep_release(&mut self, release_id: &str) -> Result<ReleaseSummary, NodeError>;
    /// Takes it off the shelf. Nothing is deleted: it becomes cache.
    fn unkeep_release(&mut self, release_id: &str) -> Result<ReleaseSummary, NodeError>;
    /// Searches everything this device knows. Nothing leaves it.
    fn search(&self, query: &str) -> SearchResults;
    /// Removes a release's audio from this device, at once. It stays
    /// known and can be played again, which fetches it again. Refused
    /// while its artist is backed up, and for the user's own releases.
    fn remove_release(&mut self, release_id: &str) -> Result<ReleaseSummary, NodeError>;
    /// Removes everything of an artist from this device, at once, and
    /// stops backing them up.
    fn remove_artist(&mut self, artist_id: &str) -> Result<ArtistSummary, NodeError>;

    /// Reads a folder on this machine as a release to be. Nothing is
    /// kept: the answer is for the form.
    fn read_folder(&self, path: &str) -> Result<FolderDraft, NodeError>;
    /// Starts a draft.
    fn create_draft(&mut self, input: DraftInput) -> Result<Draft, NodeError>;
    /// Replaces what a draft holds.
    fn update_draft(&mut self, id: &str, input: DraftInput) -> Result<Draft, NodeError>;
    /// Checks a draft.
    fn validate_draft(&self, id: &str) -> Result<Validation, NodeError>;
    /// Encodes, signs on this machine and pushes to the artist's server.
    /// Progress and the outcome come as events.
    fn publish_draft(&mut self, id: &str) -> Result<(), NodeError>;
    /// Throws a draft away.
    fn discard_draft(&mut self, id: &str) -> Result<(), NodeError>;

    /// Pairs with the artist's server, using the code it printed.
    fn pair_origin(&mut self, code: &str) -> Result<OriginStatus, NodeError>;
    /// Joins a server as the artist, with an invite link from its
    /// operator. The link's token is sent to that server and nowhere
    /// else, and is not kept.
    fn join_server(&mut self, invite: &str) -> Result<OriginStatus, NodeError>;
    /// Forgets the server.
    fn unpair_origin(&mut self) -> OriginStatus;
    /// The server as it is.
    fn origin_status(&self) -> OriginStatus;

    /// What the user allows.
    fn sharing_limits(&self) -> SharingLimits;
    /// Changes it.
    fn set_sharing_limits(&mut self, limits: SharingLimits) -> Result<SharingLimits, NodeError>;
    /// What this device gives.
    fn sharing_usage(&self) -> SharingUsage;

    /// Reads a link a person pasted (`docs/spec/links.md`). A release
    /// link gives the release, whose page `release` then shows; a
    /// server's link gives the server and what it lists, and keeps
    /// nothing. Errors: `NotALink`; `OriginOffline` if the server does
    /// not answer; `NotFound` if it does not list that release.
    fn open_link(&mut self, link: &str) -> Result<Opened, NodeError>;
    /// Follows a server: what it lists appears in the library, and is
    /// looked at again from time to time. Adding one twice is adding it
    /// once.
    fn add_server(&mut self, link: &str) -> Result<ServerDetails, NodeError>;
    /// The servers this device follows.
    fn servers(&self) -> Vec<ServerSummary>;
    /// A followed server's page.
    fn server(&self, id: &str) -> Result<ServerDetails, NodeError>;
    /// Stops following a server. What this device holds of its music
    /// stays, like anything held.
    fn remove_server(&mut self, id: &str) -> Result<(), NodeError>;

    /// The servers this app runs.
    fn operated_servers(&self) -> Vec<OperatedServer>;
    /// Becomes the operator of the server at `address` (its link, or
    /// the address it printed) with the code it printed.
    fn pair_operator(&mut self, address: &str, code: &str) -> Result<OperatedServer, NodeError>;
    /// Asks a server this app runs how it is.
    fn operator_overview(&self, server_id: &str) -> Result<OperatorOverview, NodeError>;
    /// Sets what the server says of itself.
    fn set_server_profile(
        &mut self,
        server_id: &str,
        profile: ServerProfileInput,
    ) -> Result<OperatorOverview, NodeError>;
    /// Makes an invite for one artist, good for `days`.
    fn create_invite(
        &mut self,
        server_id: &str,
        note: &str,
        days: u32,
    ) -> Result<NewInvite, NodeError>;
    /// Voids an invite nobody used.
    fn revoke_invite(
        &mut self,
        server_id: &str,
        invite_id: &str,
    ) -> Result<OperatorOverview, NodeError>;

    /// The quality music is played and kept in.
    fn quality(&self) -> Quality;
    /// Changes it, from the next track started.
    fn set_quality(&mut self, quality: Quality) -> Quality;

    /// What the artist says of themselves, to edit.
    fn artist_page(&self) -> Result<ArtistPage, NodeError>;
    /// Replaces it. Signed here and sent to the artist's server; public
    /// from then on. Answers with what is kept.
    fn set_artist_page(&mut self, page: ArtistPage) -> Result<ArtistPage, NodeError>;

    /// The artist identity, if any.
    fn identity(&self) -> IdentityStatus;
    /// Creates one. The keys are made and stay on this machine.
    fn create_identity(&mut self, name: &str) -> Result<IdentityStatus, NodeError>;
    /// The recovery key, to print. Refused once the backup is confirmed.
    fn export_recovery_backup(&self) -> Result<RecoveryBackup, NodeError>;
    /// Confirms the backup by giving the words asked for, in order.
    fn confirm_recovery_backup(&mut self, words: &[String]) -> Result<IdentityStatus, NodeError>;

    /// Lets `ms` of time pass: whatever the node does on its own happens
    /// here.
    fn tick(&mut self, ms: u64);
    /// What has happened since this was last called.
    fn take_events(&mut self) -> Vec<NodeEvent>;
}
