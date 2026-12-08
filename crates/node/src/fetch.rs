//! Fetching a release from other peers.
//!
//! The order in which sources are tried is given by the caller (taste
//! neighbours, then others, then the origin: that selection arrives with
//! the mesh in M4). Here each blob is taken from the first source that can
//! supply it. Bytes are verified as they arrive; verified bytes are kept, so
//! when a source fails the next one continues where it stopped. A source
//! that sends data not matching the hash is rejected for the rest of the
//! fetch.
//!
//! Nothing is asked for without a size limit. A manifest is at most
//! `MAX_MANIFEST_BYTES`; everything else has its exact size stated in the
//! manifest, which core has already capped. The transport establishes a
//! blob's real size before requesting its content and refuses a mismatch.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::task::Poll;
use std::time::{Duration, Instant};

use supersonic_core::copy::{CopyState, LocalCopy};
use supersonic_core::holders::{self, Request, MAX_HOLDERS_IN_ANSWER, MAX_ROOTS_PER_REQUEST};
use supersonic_core::identity::{ArtistRecord, EndorsementList};
use supersonic_core::manifest::{SignedManifest, MAX_MANIFEST_BYTES};
use supersonic_core::playback::{Timeline, PREFETCH_BYTES};
use supersonic_core::release::Anomaly;
use supersonic_core::revocation::SignedRevocation;
use supersonic_core::types::{ArtistId, Blake3Hash, PublicKey, ReleaseKey, Timestamp};
use supersonic_net::{BlobTransport, FetchError, PeerAddr, RevocationAnswer, SizeLimit};

use crate::state::Tell;
use crate::{Node, NodeError};

/// What happened with one source during a fetch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceOutcome {
    /// Never needed.
    Unused,
    /// Supplied data and never failed.
    Ok,
    /// Sent data that did not match its hash. Rejected; not asked again.
    Rejected(String),
    /// Failed at least once for another reason (unreachable, stalled,
    /// refused, did not have the blob).
    Failed(String),
}

/// Per-source accounting of a fetch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceReport {
    /// The source.
    pub peer: PeerAddr,
    /// Verified bytes this source supplied.
    pub bytes: u64,
    /// How it behaved.
    pub outcome: SourceOutcome,
}

/// The result of fetching a release.
#[derive(Clone, Debug)]
pub struct FetchReport {
    /// The verified manifest.
    pub manifest: SignedManifest,
    /// Time from the start of the fetch until the manifest was verified.
    pub time_to_manifest: Duration,
    /// Time from the start of the fetch until the first verified audio
    /// bytes, if any audio had to be fetched.
    pub time_to_first_audio: Option<Duration>,
    /// Total time.
    pub elapsed: Duration,
    /// One entry per source, in the order given.
    pub sources: Vec<SourceReport>,
    /// How many times a source's data failed hash verification.
    pub hash_failures: u32,
    /// Whether a source answered, in this fetch, that it knows of no
    /// revocation of the release. Only that counts as a revocation check.
    pub revocation_checked: bool,
    /// Anomalies this manifest brought to light (see [`Anomaly`]).
    pub anomalies: Vec<Anomaly>,
    /// The state of the local copy afterwards.
    pub state: CopyState,
}

/// Which part of a track a player wants fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The track is playing: what core's fetch rule
    /// (`supersonic_core::playback`) asks for at this point.
    Playing {
        /// Where the playhead is in the track, in milliseconds.
        playhead_ms: u64,
        /// How much of the track the listener has listened to in this
        /// play, in milliseconds.
        listened_ms: u64,
    },
    /// The track is next in the queue: its start, so that it begins at
    /// once.
    Next,
}

/// The result of fetching part of a track for playback.
#[derive(Clone, Debug)]
pub struct PlayReport {
    /// The bytes of the track's file that were wanted. After a successful
    /// fetch they are here, and can be read with `Node::read_track`.
    pub wanted: Range<u64>,
    /// Time until the first verified audio bytes arrived, if any had to
    /// be fetched.
    pub time_to_first_audio: Option<Duration>,
    /// Total time.
    pub elapsed: Duration,
    /// One entry per source, in the order given.
    pub sources: Vec<SourceReport>,
    /// How many times a source's data failed hash verification.
    pub hash_failures: u32,
    /// Whether the whole copy is now complete.
    pub state: CopyState,
    /// What asking for holders came to.
    pub lookup: Lookup,
    /// How many holders a lookup named that then gave nothing. The
    /// origins are told, by [`Node::tell_trackers`].
    pub reported: usize,
}

/// What [`Node::tell_trackers`] got done.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// How many times an origin took this node's announcement that it
    /// holds some of a track. An origin lists the node once it has
    /// checked it.
    pub announced: usize,
    /// How many reports of a holder that gave nothing were sent.
    pub reported: usize,
}

/// How long a source is given to answer before the next one is tried as
/// well. An origin that is away then costs a listener this long, not a
/// connection timeout.
pub const SOURCE_STAGGER: Duration = Duration::from_millis(300);

/// What a fetch has found out about reaching a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    /// It answered.
    Reached,
    /// Another source answered while this one had not yet.
    Slow,
    /// It could not be reached; it is not tried again in this fetch.
    Unreachable,
}

type Asking<'a, A> = Pin<Box<dyn Future<Output = (usize, Result<A, FetchError>)> + Send + 'a>>;
type Reaching<'a> = Asking<'a, ()>;

/// Waits for the first of `pending` to finish, and takes it out.
async fn first_done<A>(pending: &mut Vec<Asking<'_, A>>) -> (usize, Result<A, FetchError>) {
    std::future::poll_fn(|context| {
        for index in 0..pending.len() {
            if let Poll::Ready(done) = pending[index].as_mut().poll(context) {
                drop(pending.swap_remove(index));
                return Poll::Ready(done);
            }
        }
        Poll::Pending
    })
    .await
}

/// What asking an artist's origins for holders of a track came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// Nobody was asked: the fetch was from given sources only, or what
    /// was wanted was here already.
    NotAsked,
    /// An origin answered, naming this many holders.
    Answered(usize),
    /// No origin answered; this many holders remembered from earlier
    /// lookups were tried instead.
    Remembered(usize),
    /// No origin answered, and nothing was remembered.
    Unanswered,
}

/// How many holders a lookup asks for.
const LOOKUP_HOLDERS: u8 = 3;

/// What is settled about a release before any of its audio is fetched.
struct Begun {
    manifest: SignedManifest,
    anomalies: Vec<Anomaly>,
    copy: LocalCopy,
    revocation_checked: bool,
    time_to_manifest: Duration,
}

/// Whether `range` lies inside one of the verified ranges held.
fn covered(held: &[Range<u64>], range: &Range<u64>) -> bool {
    range.start >= range.end
        || held
            .iter()
            .any(|have| have.start <= range.start && range.end <= have.end)
}

/// Progress of a fetch, for display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchEvent {
    /// The manifest was fetched and verified.
    Manifest {
        /// Release title.
        title: String,
        /// Number of tracks.
        tracks: usize,
    },
    /// The first verified audio bytes arrived.
    FirstAudio,
    /// A source was rejected for sending data that failed verification.
    SourceRejected {
        /// The source.
        peer: String,
        /// What it was sending.
        what: String,
    },
    /// A blob is complete.
    BlobDone {
        /// Which blob.
        what: String,
    },
    /// The release date has not passed: audio is neither served nor played.
    NotYetReleased,
}

struct Session<'a, T: BlobTransport> {
    transport: &'a T,
    sources: Vec<SourceReport>,
    /// What is known about reaching each source, by its key.
    standing: HashMap<PublicKey, Standing>,
    hash_failures: u32,
    started: Instant,
    first_audio: Option<Duration>,
    on_event: &'a mut (dyn FnMut(FetchEvent) + Send),
}

impl<T: BlobTransport> Session<'_, T> {
    /// Fetches one blob from the first source able to supply it. Returns
    /// whether a source actually supplied any of it (`false`: it was all
    /// here already, and nobody was asked).
    async fn blob(
        &mut self,
        root: Blake3Hash,
        limit: SizeLimit,
        what: &str,
        is_audio: bool,
    ) -> Result<bool, NodeError> {
        self.part(root, limit, None, what, is_audio).await
    }

    /// Like [`Session::blob`], for the bytes in `range` only, if one is
    /// given. A source that holds part of a blob can supply the ranges it
    /// has; one that lacks the range fails, and the next is asked.
    async fn part(
        &mut self,
        root: Blake3Hash,
        limit: SizeLimit,
        range: Option<Range<u64>>,
        what: &str,
        is_audio: bool,
    ) -> Result<bool, NodeError> {
        let wrong_size = |actual| NodeError::SizeMismatch {
            what: what.to_owned(),
            expected: limit.max(),
            actual,
        };
        let held = self.transport.local(root).await?;
        let mut supplied = false;
        let here = range.as_ref().is_some_and(|range| {
            held.size.is_some_and(|size| limit.allows(size)) && covered(&held.verified, range)
        });
        if held.complete {
            let size = held.size.unwrap_or_default();
            if !limit.allows(size) {
                return Err(wrong_size(size));
            }
        } else if here {
            // The part wanted is here already: nobody is asked.
        } else {
            let mut tried = HashSet::new();
            let mut why: Vec<String> = Vec::new();
            while let Some(index) = self.pick(&tried).await {
                let peer = self.sources[index].peer.clone();
                tried.insert(peer.id());
                let mut received = 0;
                let mut first_bytes_at = None;
                let started = self.started;
                let mut progress = |bytes| {
                    if bytes > 0 && first_bytes_at.is_none() {
                        first_bytes_at = Some(started.elapsed());
                    }
                    received = bytes;
                };
                let result = match range.clone() {
                    None => {
                        self.transport
                            .fetch(&peer, root, limit, &mut progress)
                            .await
                    }
                    Some(range) => {
                        self.transport
                            .fetch_range(&peer, root, limit, range, &mut progress)
                            .await
                    }
                };
                let source = &mut self.sources[index];
                source.bytes += received;
                if is_audio && self.first_audio.is_none() {
                    if let Some(at) = first_bytes_at {
                        self.first_audio = Some(at);
                        (self.on_event)(FetchEvent::FirstAudio);
                    }
                }
                match result {
                    Ok(_) => {
                        // Also one that was slow to answer before, or
                        // lacked an earlier part.
                        if !matches!(source.outcome, SourceOutcome::Rejected(_)) {
                            source.outcome = SourceOutcome::Ok;
                        }
                        self.standing.insert(peer.id(), Standing::Reached);
                        supplied = true;
                        break;
                    }
                    Err(FetchError::Tampered(reason)) => {
                        why.push(format!("{}: {reason}", peer.short_id()));
                        source.outcome = SourceOutcome::Rejected(reason);
                        self.hash_failures += 1;
                        (self.on_event)(FetchEvent::SourceRejected {
                            peer: peer.short_id(),
                            what: what.to_owned(),
                        });
                    }
                    // A fact about the blob, proven against its hash: no
                    // other source can do better. The peer did nothing
                    // wrong by having it.
                    Err(FetchError::WrongSize { actual }) => return Err(wrong_size(actual)),
                    Err(error) => {
                        why.push(format!("{}: {error}", peer.short_id()));
                        if matches!(error, FetchError::Unreachable(_)) {
                            self.standing.insert(peer.id(), Standing::Unreachable);
                        }
                        source.outcome = SourceOutcome::Failed(error.to_string());
                    }
                }
            }
            if !supplied {
                return Err(NodeError::NoSource {
                    what: what.to_owned(),
                    why: why.join("; "),
                });
            }
        }
        (self.on_event)(FetchEvent::BlobDone {
            what: what.to_owned(),
        });
        Ok(supplied)
    }

    /// The sources worth asking, as indices: not rejected, not found
    /// unreachable; first those that have answered, last those that
    /// were slow, each group in the order given.
    fn worth_asking(&self) -> Vec<usize> {
        let standing = |index: &usize| self.standing.get(&self.sources[*index].peer.id());
        let fit: Vec<usize> = (0..self.sources.len())
            .filter(|index| !matches!(self.sources[*index].outcome, SourceOutcome::Rejected(_)))
            .filter(|index| standing(index) != Some(&Standing::Unreachable))
            .collect();
        let rank = |index: &usize| match standing(index) {
            Some(Standing::Reached) => 0,
            Some(Standing::Slow) => 2,
            _ => 1,
        };
        let mut order = fit;
        order.sort_by_key(rank);
        order
    }

    /// The next source to ask for data, leaving out those in `tried`.
    ///
    /// Sources are preferred in the order given, but none is waited for:
    /// the first is asked to connect, the next [`SOURCE_STAGGER`] later
    /// or as soon as the one before it fails, and so on, and whichever
    /// answers first is the one. So an origin that is away costs a
    /// fraction of a second before a mirror is used, not a connection
    /// timeout. Only connections are raced, never transfers: nothing is
    /// fetched twice.
    async fn pick(&mut self, tried: &HashSet<PublicKey>) -> Option<usize> {
        let standing = |session: &Self, index: usize| {
            session
                .standing
                .get(&session.sources[index].peer.id())
                .copied()
        };
        // In the order given, the slow ones last.
        let mut order: Vec<usize> = (0..self.sources.len())
            .filter(|index| !matches!(self.sources[*index].outcome, SourceOutcome::Rejected(_)))
            .filter(|index| !tried.contains(&self.sources[*index].peer.id()))
            .filter(|index| standing(self, *index) != Some(Standing::Unreachable))
            .collect();
        order.sort_by_key(|index| standing(self, *index) == Some(Standing::Slow));
        let first = *order.first()?;
        if order.len() == 1 || standing(self, first) == Some(Standing::Reached) {
            return Some(first);
        }
        let transport = self.transport;
        let mut pending: Vec<Reaching<'_>> = Vec::new();
        let mut started = 0;
        let mut next_at = tokio::time::Instant::now();
        let winner = loop {
            // Every turn starts one more: the one before it has failed,
            // or has had its time.
            if started < order.len() {
                let index = order[started];
                let peer = self.sources[index].peer.clone();
                pending.push(Box::pin(
                    async move { (index, transport.reach(&peer).await) },
                ));
                started += 1;
                next_at = tokio::time::Instant::now() + SOURCE_STAGGER;
            }
            if pending.is_empty() {
                break None;
            }
            tokio::select! {
                (index, reached) = first_done(&mut pending) => match reached {
                    Ok(()) => break Some(index),
                    Err(error) => {
                        let source = &mut self.sources[index];
                        self.standing.insert(source.peer.id(), Standing::Unreachable);
                        if source.outcome == SourceOutcome::Unused {
                            source.outcome = SourceOutcome::Failed(error.to_string());
                        }
                    }
                },
                () = tokio::time::sleep_until(next_at), if started < order.len() => {}
            }
        };
        // Those asked that have not answered yet are not waited for, now
        // or for the rest of this fetch.
        let answered = winner?;
        for index in &order[..started] {
            let id = self.sources[*index].peer.id();
            if *index != answered && !self.standing.contains_key(&id) {
                self.standing.insert(id, Standing::Slow);
                // If it supplies nothing later either, this is what
                // came of it.
                let source = &mut self.sources[*index];
                if source.outcome == SourceOutcome::Unused {
                    source.outcome = SourceOutcome::Failed(format!(
                        "no answer within {SOURCE_STAGGER:?}; another source was used"
                    ));
                }
            }
        }
        let id = self.sources[answered].peer.id();
        self.standing.insert(id, Standing::Reached);
        Some(answered)
    }

    /// Asks the sources, in order, what they hold of an artist's identity,
    /// until one hands over a chain that checks out, link by link from the
    /// genesis document whose hash is the artist's id. A source that
    /// answers with anything else is not asked again.
    async fn artist(&mut self, artist: ArtistId) -> Option<ArtistRecord> {
        for index in self.worth_asking() {
            let peer = self.sources[index].peer.clone();
            let source = &mut self.sources[index];
            match self.transport.artist(&peer, artist).await {
                Ok(Some(message)) => match ArtistRecord::from_message(&message) {
                    Ok(record) if record.artist_id() == artist => {
                        if source.outcome == SourceOutcome::Unused {
                            source.outcome = SourceOutcome::Ok;
                        }
                        return Some(record);
                    }
                    _ => {
                        source.outcome = SourceOutcome::Rejected(
                            "answered with something that is not the artist's profile chain".into(),
                        );
                        (self.on_event)(FetchEvent::SourceRejected {
                            peer: peer.short_id(),
                            what: "the artist's profile".into(),
                        });
                    }
                },
                Ok(None) => {}
                // Not being able to ask this says nothing about fetching
                // from the peer: it may not answer the question at all.
                Err(error) => {
                    if source.outcome == SourceOutcome::Unused {
                        source.outcome = SourceOutcome::Failed(error.to_string());
                    }
                }
            }
        }
        None
    }

    /// Asks the sources, in order, what they know about a revocation of
    /// `release`, until one answers. `Ok(Ok(as_of))`: a source said none
    /// was known as of then. `Ok(Err(_))`: a source handed over a valid
    /// revocation of this very release, and `counts` says its signature
    /// counts for the artist. `Err(())`: nobody could say, which is not an
    /// answer.
    ///
    /// A revocation whose signature does not count is no answer either,
    /// and the next source is asked. The source is not rejected for it: an
    /// honest node that has not heard of a recovery still holds, and hands
    /// out, what the stolen key signed.
    async fn revocation_status(
        &mut self,
        release: ReleaseKey,
        counts: impl Fn(&SignedRevocation) -> bool,
    ) -> Result<Result<Timestamp, SignedRevocation>, ()> {
        for index in self.worth_asking() {
            let peer = self.sources[index].peer.clone();
            let source = &mut self.sources[index];
            match self.transport.revocation(&peer, release).await {
                Ok(RevocationAnswer::NoneKnown(as_of)) => {
                    if source.outcome == SourceOutcome::Unused {
                        source.outcome = SourceOutcome::Ok;
                    }
                    return Ok(Ok(as_of));
                }
                Ok(RevocationAnswer::CannotSay) => {}
                Ok(RevocationAnswer::Revoked(bytes)) => match SignedRevocation::decode(&bytes) {
                    Ok(revocation) if revocation.key() == release => {
                        if counts(&revocation) {
                            return Ok(Err(revocation));
                        }
                        if source.outcome == SourceOutcome::Unused {
                            source.outcome = SourceOutcome::Failed(
                                "answered with a revocation whose signer may not revoke".into(),
                            );
                        }
                    }
                    // Not a revocation, or one of something else: a peer
                    // answering with that is not asked again.
                    _ => {
                        source.outcome = SourceOutcome::Rejected(
                            "answered with something that is not a revocation of the release"
                                .into(),
                        );
                        (self.on_event)(FetchEvent::SourceRejected {
                            peer: peer.short_id(),
                            what: "the revocation status".into(),
                        });
                    }
                },
                // Not being able to ask this says nothing about fetching
                // from the peer: it may not answer the question at all.
                Err(error) => {
                    if source.outcome == SourceOutcome::Unused {
                        source.outcome = SourceOutcome::Failed(error.to_string());
                    }
                }
            }
        }
        Err(())
    }
}

/// What a [`Node::refresh_revocation_checks`] pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RefreshReport {
    /// Releases for which a source said no revocation was known.
    pub refreshed: usize,
    /// Releases a source handed a valid revocation for; now revoked here.
    pub revoked: usize,
    /// Releases nobody could say anything about.
    pub unanswered: usize,
}

impl<T: BlobTransport> Node<T> {
    fn session<'a>(
        &'a self,
        sources: &[PeerAddr],
        on_event: &'a mut (dyn FnMut(FetchEvent) + Send),
    ) -> Session<'a, T> {
        Session {
            transport: &self.transport,
            sources: sources
                .iter()
                .map(|peer| SourceReport {
                    peer: peer.clone(),
                    bytes: 0,
                    outcome: SourceOutcome::Unused,
                })
                .collect(),
            standing: HashMap::new(),
            hash_failures: 0,
            started: Instant::now(),
            first_audio: None,
            on_event,
        }
    }

    /// Brings what this node holds of an artist up to date from the
    /// session's sources: the profile chain, and the endorsement list if
    /// the profile then held names one that is not here. Until profiles
    /// are pushed between nodes (M4) this is how a rotation or a recovery
    /// reaches a node. Sources that know nothing change nothing; whether
    /// that leaves a manifest unverifiable is for the caller to find out.
    async fn learn_artist(
        &self,
        session: &mut Session<'_, T>,
        artist: ArtistId,
    ) -> Result<(), NodeError> {
        if let Some(record) = session.artist(artist).await {
            self.adopt_artist(&record).await?;
        }
        let wanted = self
            .artist(&artist)
            .and_then(|record| record.wanted_endorsements());
        let Some(named) = wanted else {
            return Ok(());
        };
        // The empty list is what it is; there is nothing to fetch.
        if let Ok(empty) = EndorsementList::build([]) {
            if empty.named() == named {
                self.state()
                    .set_endorsements(artist, empty, self.now())
                    .ok();
                return Ok(());
            }
        }
        let limit = SizeLimit::Exactly(named.size);
        match session
            .blob(named.hash, limit, "the endorsement list", false)
            .await
        {
            Ok(_) => {}
            // Nobody has it: what needs it stays unverifiable for now.
            Err(NodeError::NoSource { .. }) => return Ok(()),
            Err(error) => return Err(error),
        }
        let list = EndorsementList::decode(&self.transport.read(named.hash).await?);
        let adopted = match list {
            Ok(list) => self.set_endorsements(artist, list).await.is_ok(),
            Err(_) => false,
        };
        if !adopted {
            self.discard(&[named.hash]).await?;
        }
        Ok(())
    }

    /// Asks the sources, in order, about a revocation of every release
    /// this node holds, without fetching anything. A node serves a release
    /// only for one grace period after the origin's word last reached it,
    /// so a node that seeds must do this on a schedule well inside the
    /// grace period (every [`DEFAULT_REFRESH_INTERVAL_SECS`], with some
    /// jitter), not only when it happens to fetch.
    ///
    /// Before that, the sources are asked for the profile of every artist
    /// this node holds something of, so that a rotation or a recovery takes
    /// effect here: what a stolen key signed stops being served.
    pub async fn refresh_revocation_checks(
        &self,
        sources: &[PeerAddr],
    ) -> Result<RefreshReport, NodeError> {
        let mut report = RefreshReport::default();
        let mut artists: Vec<ArtistId> = self
            .state()
            .standing_releases()
            .iter()
            .map(|release| release.artist_id)
            .collect();
        artists.sort_unstable();
        artists.dedup();
        for artist in artists {
            let mut ignore = |_: FetchEvent| {};
            let mut session = self.session(sources, &mut ignore);
            self.learn_artist(&mut session, artist).await?;
        }
        let releases = self.state().standing_releases();
        for release in releases {
            let mut ignore = |_: FetchEvent| {};
            let mut session = self.session(sources, &mut ignore);
            let counts = |revocation: &SignedRevocation| {
                self.state().revocation_standing(revocation).is_ok()
            };
            match session.revocation_status(release, counts).await {
                Ok(Ok(as_of)) => {
                    self.state()
                        .note_revocation_check(release, as_of, self.now());
                    report.refreshed += 1;
                }
                Ok(Err(revocation)) => {
                    self.apply_revocation(&revocation).await?;
                    report.revoked += 1;
                }
                Err(()) => report.unanswered += 1,
            }
        }
        Ok(report)
    }
}

/// How often a seeding node should refresh its revocation checks: a
/// quarter of the default grace period.
pub const DEFAULT_REFRESH_INTERVAL_SECS: u64 = 6 * 60 * 60;

impl<T: BlobTransport> Node<T> {
    /// Fetches the release with the given signed-manifest hash at `bitrate`
    /// from `sources`, tried in the order given.
    ///
    /// The manifest is verified before anything else is asked for. If its
    /// release date has not passed, only the manifest and artwork are
    /// fetched. Whatever the outcome, only what core calls playable can
    /// later be exported.
    pub async fn fetch(
        &self,
        manifest_hash: Blake3Hash,
        sources: &[PeerAddr],
        bitrate: u32,
        on_event: &mut (dyn FnMut(FetchEvent) + Send),
    ) -> Result<FetchReport, NodeError> {
        self.fetch_release(manifest_hash, sources, &[bitrate], false, on_event)
            .await
    }

    /// [`Node::fetch`] for an origin fetching from the artist's device it
    /// is paired with: the audio is fetched whether or not the release
    /// date has passed, in every bitrate given (at least one). Nobody
    /// else serves audio early, so against any other source this only
    /// fails sooner.
    pub(crate) async fn fetch_early(
        &self,
        manifest_hash: Blake3Hash,
        sources: &[PeerAddr],
        bitrates: &[u32],
    ) -> Result<FetchReport, NodeError> {
        self.fetch_release(manifest_hash, sources, bitrates, true, &mut |_| {})
            .await
    }

    async fn fetch_release(
        &self,
        manifest_hash: Blake3Hash,
        sources: &[PeerAddr],
        bitrates: &[u32],
        early: bool,
        on_event: &mut (dyn FnMut(FetchEvent) + Send),
    ) -> Result<FetchReport, NodeError> {
        let mut session = self.session(sources, on_event);
        let bitrate = *bitrates.first().ok_or(NodeError::NoSuchBitrate(0))?;
        let Begun {
            manifest,
            anomalies,
            copy,
            revocation_checked,
            time_to_manifest,
        } = self.begin(&mut session, manifest_hash, bitrate).await?;
        // The manifest, its artist and its revocation are settled once,
        // whatever the number of bitrates.
        let mut copies = vec![copy];
        for other in &bitrates[1..] {
            copies.push(self.copy_for(&manifest, *other).await?);
        }

        // 4. Artwork, at exactly the size the manifest states. It may travel
        //    before the release date. Then audio, only once the release
        //    date has passed: before it no honest peer serves audio, so
        //    there is no point in asking.
        let artwork = manifest.manifest().artwork;
        let fetched = async {
            let limit = SizeLimit::Exactly(artwork.size);
            session
                .blob(artwork.blake3_root, limit, "the artwork", false)
                .await?;
            if !early && self.now() < manifest.release_at() {
                (session.on_event)(FetchEvent::NotYetReleased);
                return Ok(());
            }
            for copy in &copies {
                let blobs: Vec<(Blake3Hash, u64)> = copy.blobs().collect();
                for (index, (root, size)) in blobs.into_iter().enumerate() {
                    let title = &manifest.manifest().tracks[index].title;
                    let what = format!("track {} \"{title}\"", index + 1);
                    session
                        .blob(root, SizeLimit::Exactly(size), &what, true)
                        .await?;
                }
            }
            Ok::<(), NodeError>(())
        }
        .await;

        // 5. Record what the store now verifiably holds, also when the
        //    fetch failed part-way, so that a later fetch resumes.
        for mut copy in copies {
            self.sync_copy(&mut copy).await?;
            self.state().put_copy(copy);
        }
        fetched?;
        let state = self
            .copy_state(manifest_hash, bitrate)
            .expect("the copy was just stored");

        Ok(FetchReport {
            manifest,
            time_to_manifest,
            time_to_first_audio: session.first_audio,
            elapsed: session.started.elapsed(),
            sources: session.sources,
            hash_failures: session.hash_failures,
            revocation_checked,
            anomalies,
            state,
        })
    }

    /// Fetches the part of one track that a player wants now (see
    /// [`Part`]), from `sources` in the order given. A source need not
    /// hold the whole track: one that holds the part wanted can supply it,
    /// and what is fetched here can in turn be served to others at once.
    ///
    /// The first call for a release settles what [`Node::fetch`] settles
    /// (manifest, artist, revocation) before any audio is asked for; calls
    /// after that, while the revocation check is fresh, ask only for
    /// audio. A release whose date has not passed has no audio to fetch.
    pub async fn fetch_for_playback(
        &self,
        manifest_hash: Blake3Hash,
        sources: &[PeerAddr],
        bitrate: u32,
        track: usize,
        part: Part,
        on_event: &mut (dyn FnMut(FetchEvent) + Send),
    ) -> Result<PlayReport, NodeError> {
        self.playback(
            manifest_hash,
            sources,
            false,
            bitrate,
            track,
            part,
            on_event,
        )
        .await
    }

    /// Like [`Node::fetch_for_playback`], finding the sources itself: the
    /// artist's origins are asked who holds the track, and the track is
    /// fetched from the holders they name, with the origins as the last
    /// resort (ADR 0020).
    ///
    /// `origins` are tried first, then the origins the artist's profile
    /// lists. While the lookup runs, the start of what is wanted is
    /// fetched from an origin, so that playback does not wait for it.
    /// If no origin answers the lookup, holders remembered from earlier
    /// lookups are tried. Afterwards the origins are told that this node
    /// now holds some of the track.
    pub async fn play(
        &self,
        manifest_hash: Blake3Hash,
        origins: &[PeerAddr],
        bitrate: u32,
        track: usize,
        part: Part,
        on_event: &mut (dyn FnMut(FetchEvent) + Send),
    ) -> Result<PlayReport, NodeError> {
        self.playback(manifest_hash, origins, true, bitrate, track, part, on_event)
            .await
    }

    /// Asks the trackers who holds `root`, until one answers. `None`:
    /// none did. They are preferred in the order given but not waited
    /// for: the next is asked [`SOURCE_STAGGER`] after the one before
    /// it, or as soon as that one fails, and the first answer counts.
    /// An answer is only a list of claims: each address is parsed, this
    /// node itself and repeats are left out, and what remains is tried
    /// like any untrusted source.
    async fn look_up(&self, root: Blake3Hash, trackers: &[PeerAddr]) -> Option<Vec<PeerAddr>> {
        let me = self.transport.addr().id();
        let request = Request::Lookup {
            root,
            max: LOOKUP_HOLDERS,
        }
        .encode()?;
        let trackers: Vec<&PeerAddr> = trackers.iter().filter(|t| t.id() != me).collect();
        let transport = &self.transport;
        let mut pending: Vec<Asking<'_, Vec<u8>>> = Vec::new();
        let mut started = 0;
        let mut next_at = tokio::time::Instant::now();
        let addresses = loop {
            if started < trackers.len() {
                let tracker = trackers[started];
                let request = request.clone();
                pending.push(Box::pin(async move {
                    (started, transport.holders(tracker, request).await)
                }));
                started += 1;
                next_at = tokio::time::Instant::now() + SOURCE_STAGGER;
            }
            if pending.is_empty() {
                return None;
            }
            tokio::select! {
                (_, answer) = first_done(&mut pending) => {
                    let decoded = answer.ok().and_then(|bytes| holders::decode_holders(&bytes).ok());
                    if let Some(addresses) = decoded {
                        break addresses;
                    }
                }
                () = tokio::time::sleep_until(next_at), if started < trackers.len() => {}
            }
        };
        let mut found: Vec<PeerAddr> = Vec::new();
        for address in addresses.iter().take(MAX_HOLDERS_IN_ANSWER) {
            let Ok(holder) = address.parse::<PeerAddr>() else {
                continue;
            };
            if holder.id() != me && found.iter().all(|other| other.id() != holder.id()) {
                found.push(holder);
            }
        }
        Some(found)
    }

    /// Tells the origins what playing has left to tell them: that this
    /// node now holds some of a track, and which holders they named gave
    /// nothing. [`Node::play`] only notes these; a player calls this
    /// beside it, in the background, so that nothing a listener waits
    /// for waits for an origin. Origins are told several at once; one
    /// that is away is skipped. Best effort: announcing again later
    /// renews.
    pub async fn tell_trackers(&self) -> Told {
        let me = self.transport.addr().id();
        // What to send to whom. An announcement is put together now, from
        // what is held now.
        let mut messages: Vec<(PeerAddr, Vec<u8>, bool)> = Vec::new();
        loop {
            let next = self.state().take_tell();
            let Some(tell) = next else {
                break;
            };
            match tell {
                Tell::Announce {
                    manifest,
                    bitrate,
                    trackers,
                } => {
                    let Ok(Some(request)) = self.announcement(manifest, bitrate).await else {
                        continue;
                    };
                    for tracker in trackers {
                        if tracker.id() != me {
                            messages.push((tracker, request.clone(), true));
                        }
                    }
                }
                Tell::Report {
                    root,
                    holder,
                    trackers,
                } => {
                    let Some(request) = (Request::Report { root, holder }).encode() else {
                        continue;
                    };
                    for tracker in trackers {
                        if tracker.id() != me && tracker.id() != holder {
                            messages.push((tracker, request.clone(), false));
                        }
                    }
                }
            }
        }
        let messages = std::sync::Mutex::new(messages);
        let lane = || async {
            let mut told = Told::default();
            loop {
                let next = messages.lock().unwrap_or_else(|e| e.into_inner()).pop();
                let Some((tracker, request, announcement)) = next else {
                    return told;
                };
                let answer = self.transport.holders(&tracker, request).await;
                if announcement {
                    let count = answer
                        .ok()
                        .and_then(|bytes| holders::decode_count(&bytes).ok());
                    told.announced += usize::from(count.is_some_and(|count| count > 0));
                } else {
                    told.reported += usize::from(answer.is_ok());
                }
            }
        };
        let (a, b, c, d) = tokio::join!(lane(), lane(), lane(), lane());
        Told {
            announced: a.announced + b.announced + c.announced + d.announced,
            reported: a.reported + b.reported + c.reported + d.reported,
        }
    }

    /// The announcement of what this node holds of a copy, encoded.
    /// `None`: there is nothing to announce.
    async fn announcement(
        &self,
        manifest_hash: Blake3Hash,
        bitrate: u32,
    ) -> Result<Option<Vec<u8>>, NodeError> {
        let copy = self
            .state()
            .copy(manifest_hash, bitrate)
            .ok_or(NodeError::NoSuchBitrate(bitrate))?;
        let mut roots = Vec::new();
        for (root, _) in copy.blobs() {
            if !self.transport.local(root).await?.verified.is_empty() {
                roots.push(root);
            }
        }
        if roots.is_empty() {
            return Ok(None);
        }
        roots.sort_by_key(|root| *root.as_bytes());
        roots.dedup();
        roots.truncate(MAX_ROOTS_PER_REQUEST);
        Ok(Request::Announce {
            address: self.transport.addr().to_string(),
            roots,
        }
        .encode())
    }

    /// Tells `trackers` which tracks of a copy this node holds some of.
    /// Returns how many of them list this node for at least one blob
    /// afterwards. A tracker that is away or does not answer for the
    /// artist is skipped; announcing again later renews.
    pub async fn announce(
        &self,
        manifest_hash: Blake3Hash,
        bitrate: u32,
        trackers: &[PeerAddr],
    ) -> Result<usize, NodeError> {
        let me = self.transport.addr();
        let Some(request) = self.announcement(manifest_hash, bitrate).await? else {
            return Ok(0);
        };
        let mut listed = 0;
        for tracker in trackers {
            if tracker.id() == me.id() {
                continue;
            }
            let answer = self.transport.holders(tracker, request.clone()).await;
            let count = answer
                .ok()
                .and_then(|bytes| holders::decode_count(&bytes).ok());
            listed += usize::from(count.is_some_and(|count| count > 0));
        }
        Ok(listed)
    }

    #[allow(clippy::too_many_arguments)]
    async fn playback(
        &self,
        manifest_hash: Blake3Hash,
        sources: &[PeerAddr],
        find_holders: bool,
        bitrate: u32,
        track: usize,
        part: Part,
        on_event: &mut (dyn FnMut(FetchEvent) + Send),
    ) -> Result<PlayReport, NodeError> {
        let mut session = self.session(sources, on_event);
        let ready = self
            .state()
            .ready_to_fetch(manifest_hash, bitrate, self.now());
        let settled = if ready {
            let state = self.state();
            state
                .manifest(&manifest_hash)
                .zip(state.copy(manifest_hash, bitrate))
        } else {
            None
        };
        let first_time = settled.is_none();
        let (manifest, mut copy) = match settled {
            Some(settled) => settled,
            None => {
                let begun = self.begin(&mut session, manifest_hash, bitrate).await?;
                (begun.manifest, begun.copy)
            }
        };
        if self.now() < manifest.release_at() {
            (session.on_event)(FetchEvent::NotYetReleased);
            let state = self
                .copy_state(manifest_hash, bitrate)
                .unwrap_or(CopyState::Unverified);
            return Err(NodeError::NotPlayable(state));
        }

        let described = manifest
            .manifest()
            .tracks
            .get(track)
            .ok_or(NodeError::NoSuchTrack(track))?;
        let rendition = described
            .renditions
            .iter()
            .find(|rendition| rendition.bitrate == bitrate)
            .ok_or(NodeError::NoSuchBitrate(bitrate))?;
        let timeline = Timeline {
            size: rendition.size,
            duration_ms: described.duration_ms,
            seek: &rendition.seek,
        };
        let wanted = match part {
            Part::Playing {
                playhead_ms,
                listened_ms,
            } => timeline.wanted(playhead_ms, listened_ms),
            Part::Next => timeline.prefetch(),
        };
        let what = format!("track {} \"{}\"", track + 1, described.title);
        let limit = SizeLimit::Exactly(rendition.size);
        let root = rendition.blake3_root;

        // Finding holders. The trackers are the origins given and those
        // the artist's profile lists. Nobody is asked if what is wanted is
        // here already.
        let mut lookup = Lookup::NotAsked;
        let mut named: Vec<PeerAddr> = Vec::new();
        let mut trackers: Vec<PeerAddr> = Vec::new();
        if find_holders {
            trackers = sources.to_vec();
            for origin in self.origins_of(&manifest.key().artist_id) {
                if trackers.iter().all(|known| known.id() != origin.id()) {
                    session.sources.push(SourceReport {
                        peer: origin.clone(),
                        bytes: 0,
                        outcome: SourceOutcome::Unused,
                    });
                    trackers.push(origin);
                }
            }
        }
        let held = self.transport.local(root).await?;
        let here = held.size == Some(rendition.size) && covered(&held.verified, &wanted);
        let mut head = Ok(false);
        if find_holders && !here {
            // The start comes from an origin while the lookup runs, so
            // that playback does not wait for the lookup.
            let start = wanted.start..wanted.end.min(wanted.start.saturating_add(PREFETCH_BYTES));
            let (fetched, found) = tokio::join!(
                session.part(root, limit, Some(start), &what, true),
                self.look_up(root, &trackers),
            );
            head = fetched;
            let holders = match found {
                Some(found) => {
                    lookup = Lookup::Answered(found.len());
                    self.state().remember_holders(root, &found);
                    named.clone_from(&found);
                    found
                }
                None => {
                    let remembered = self.state().remembered_holders(&root);
                    lookup = match remembered.len() {
                        0 => Lookup::Unanswered,
                        count => Lookup::Remembered(count),
                    };
                    remembered
                }
            };
            // Holders first, the origins after them.
            let known = |sources: &[SourceReport], peer: &PeerAddr| {
                sources.iter().any(|source| source.peer.id() == peer.id())
            };
            let mut first = Vec::new();
            for holder in holders {
                if !known(&session.sources, &holder) && !known(&first, &holder) {
                    first.push(SourceReport {
                        peer: holder,
                        bytes: 0,
                        outcome: SourceOutcome::Unused,
                    });
                }
            }
            session.sources.splice(0..0, first);
        }
        let fetched = match head {
            // The start could not be had from any origin. Holders may
            // still have all of it.
            Ok(_) | Err(NodeError::NoSource { .. }) => {
                session
                    .part(root, limit, Some(wanted.clone()), &what, true)
                    .await
            }
            Err(error) => Err(error),
        };
        // The artwork, once the audio is on its way; a player can do
        // without it, so failing to get it fails nothing.
        if first_time && fetched.is_ok() {
            let artwork = manifest.manifest().artwork;
            let limit = SizeLimit::Exactly(artwork.size);
            session
                .blob(artwork.blake3_root, limit, "the artwork", false)
                .await
                .ok();
        }

        // Record what the store now verifiably holds, also when the fetch
        // failed part-way: it is what may be played and served.
        self.sync_copy(&mut copy).await?;
        self.state().put_copy(copy);
        // Holders an origin named that were tried and gave nothing: the
        // origin is told, so that it can check them again. Told whether
        // or not the fetch succeeded in the end.
        let mut reported = 0;
        for holder in &named {
            let failed = session.sources.iter().any(|source| {
                source.peer.id() == holder.id()
                    && source.bytes == 0
                    && matches!(
                        source.outcome,
                        SourceOutcome::Failed(_) | SourceOutcome::Rejected(_)
                    )
            });
            if failed {
                self.state().tell_later(Tell::Report {
                    root,
                    holder: holder.id(),
                    trackers: trackers.clone(),
                });
                reported += 1;
            }
        }
        fetched?;
        let state = self
            .copy_state(manifest_hash, bitrate)
            .expect("the copy was just stored");
        // Whoever asks the origins next can be sent here. The origins are
        // told later, by `Node::tell_trackers`: what is being played does
        // not wait for it.
        if find_holders && lookup != Lookup::NotAsked {
            self.state().tell_later(Tell::Announce {
                manifest: manifest_hash,
                bitrate,
                trackers,
            });
        }
        Ok(PlayReport {
            lookup,
            reported,
            wanted,
            time_to_first_audio: session.first_audio,
            elapsed: session.started.elapsed(),
            sources: session.sources,
            hash_failures: session.hash_failures,
            state,
        })
    }

    /// The local copy of a release in one bitrate: the one already kept,
    /// or a new one that carries over whatever is held of other versions
    /// of the release. It is remembered from here on, however little it
    /// holds.
    async fn copy_for(
        &self,
        manifest: &SignedManifest,
        bitrate: u32,
    ) -> Result<LocalCopy, NodeError> {
        let kept = self.state().copy(manifest.hash(), bitrate);
        let copy = match kept {
            Some(copy) => copy,
            None => {
                let mut copy = LocalCopy::new(manifest, bitrate)
                    .map_err(|_| NodeError::NoSuchBitrate(bitrate))?;
                let others = self.state().copies_of(manifest.key());
                for other in &others {
                    copy.carry_over_from(other);
                }
                copy
            }
        };
        self.keep_copy(copy.clone()).await?;
        // What the store holds of it is marked by now.
        let kept = self.state().copy(manifest.hash(), bitrate);
        Ok(kept.unwrap_or(copy))
    }

    /// Fetches what a release is, and nothing of its audio: the manifest,
    /// verified; its artist's profile; whether it is revoked; and the
    /// artwork. For showing a release before anybody plays it.
    pub async fn fetch_metadata(
        &self,
        manifest_hash: Blake3Hash,
        sources: &[PeerAddr],
    ) -> Result<SignedManifest, NodeError> {
        let mut on_event = |_| {};
        let mut session = self.session(sources, &mut on_event);
        let (manifest, _, _, _) = self.settle(&mut session, manifest_hash).await?;
        let artwork = manifest.manifest().artwork;
        session
            .blob(
                artwork.blake3_root,
                SizeLimit::Exactly(artwork.size),
                "the artwork",
                false,
            )
            .await?;
        Ok(manifest)
    }

    /// What is settled before any audio of a release is fetched: the
    /// manifest, who its artist is, whether the release is revoked, and
    /// the local copy to fill.
    async fn begin(
        &self,
        session: &mut Session<'_, T>,
        manifest_hash: Blake3Hash,
        bitrate: u32,
    ) -> Result<Begun, NodeError> {
        let (manifest, anomalies, revocation_checked, time_to_manifest) =
            self.settle(session, manifest_hash).await?;
        // 3. The copy: the one already kept, or a new one that carries over
        //    whatever is held of other versions of the release. It is
        //    remembered from here on, however little it holds.
        let copy = self.copy_for(&manifest, bitrate).await?;
        Ok(Begun {
            manifest,
            anomalies,
            copy,
            revocation_checked,
            time_to_manifest,
        })
    }

    /// Steps 1 and 2 of [`Node::begin`]: the manifest and its artist,
    /// and the revocation check.
    async fn settle(
        &self,
        session: &mut Session<'_, T>,
        manifest_hash: Blake3Hash,
    ) -> Result<(SignedManifest, Vec<Anomaly>, bool, Duration), NodeError> {
        // 1. The manifest: named by its hash, at most MAX_MANIFEST_BYTES,
        //    then fully verified (encoding, limits, signature). It names
        //    its artist and says which key signed; whether that key may
        //    sign for the artist is decided by the artist's profile, so
        //    the sources are asked for the profile chain (and the
        //    endorsement list, if one is needed) before the manifest is
        //    weighed against what is already known of the release. If it
        //    fails any of that, the bytes just fetched are thrown away.
        let limit = SizeLimit::AtMost(MAX_MANIFEST_BYTES as u64);
        session
            .blob(manifest_hash, limit, "the manifest", false)
            .await?;
        let accepted = async {
            let manifest = SignedManifest::decode(&self.transport.read(manifest_hash).await?)?;
            self.learn_artist(session, manifest.key().artist_id).await?;
            let anomalies = self.accept_manifest(&manifest).await?;
            Ok::<_, NodeError>((manifest, anomalies))
        }
        .await;
        let (manifest, anomalies) = match accepted {
            Ok(accepted) => accepted,
            Err(error) => {
                self.discard(&[manifest_hash]).await?;
                return Err(error);
            }
        };
        let time_to_manifest = session.started.elapsed();
        (session.on_event)(FetchEvent::Manifest {
            title: manifest.manifest().title.clone(),
            tracks: manifest.manifest().tracks.len(),
        });

        // 2. The revocation check. A manifest is only metadata and travels
        //    freely, also for a release that has been revoked; so before
        //    anything is fetched, played or served on its account, a source
        //    is asked what it knows. A source that holds the revocation
        //    hands it over, and the takedown reaches this node along with
        //    the manifest. A source that says none was known as of some time
        //    gives this node a revocation check of that age, not a new one, until signed status statements exist
        //    (ADR 0014). No answer from anyone is not a check: the grace
        //    period keeps running. What is already on disk is never asked.
        let counts =
            |revocation: &SignedRevocation| self.state().revocation_standing(revocation).is_ok();
        let status = session.revocation_status(manifest.key(), counts).await;
        if let Ok(Err(revocation)) = &status {
            self.apply_revocation(revocation).await?;
            return Err(NodeError::Revoked);
        }
        let revocation_checked = status.is_ok();
        if let Ok(Ok(as_of)) = status {
            self.state()
                .note_revocation_check(manifest.key(), as_of, self.now());
        }
        Ok((manifest, anomalies, revocation_checked, time_to_manifest))
    }
}
