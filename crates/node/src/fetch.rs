//! Fetching a release from other peers.
//!
//! The order in which sources are tried is given by the caller (taste
//! neighbours, then others, then the origin: that selection arrives with
//! the mesh in M4). Here each blob is taken from the first source that can
//! supply it. Bytes are verified as they arrive; verified bytes are kept, so
//! when a source fails the next one continues where it stopped. A source
//! that sends data not matching the hash is rejected for the rest of the
//! fetch.

use std::time::{Duration, Instant};

use supersonic_core::copy::{CopyState, LocalCopy};
use supersonic_core::manifest::{SignedManifest, MAX_MANIFEST_BYTES};
use supersonic_core::types::Blake3Hash;
use supersonic_net::{BlobTransport, FetchError, PeerAddr};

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
    /// Failed at least once for another reason (unreachable, refused, did
    /// not have the blob).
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
    /// The state of the local copy afterwards.
    pub state: CopyState,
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
    hash_failures: u32,
    started: Instant,
    first_audio: Option<Duration>,
    on_event: &'a mut (dyn FnMut(FetchEvent) + Send),
}

impl<T: BlobTransport> Session<'_, T> {
    /// Fetches one blob from the first source able to supply it.
    async fn blob(
        &mut self,
        root: Blake3Hash,
        what: &str,
        is_audio: bool,
    ) -> Result<(), NodeError> {
        if !self.transport.local(root).await?.complete {
            let mut done = false;
            for index in 0..self.sources.len() {
                if matches!(self.sources[index].outcome, SourceOutcome::Rejected(_)) {
                    continue;
                }
                let peer = self.sources[index].peer.clone();
                let mut received = 0;
                let mut first_bytes_at = None;
                let started = self.started;
                let result = self
                    .transport
                    .fetch(&peer, root, &mut |bytes| {
                        if bytes > 0 && first_bytes_at.is_none() {
                            first_bytes_at = Some(started.elapsed());
                        }
                        received = bytes;
                    })
                    .await;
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
                        if source.outcome == SourceOutcome::Unused {
                            source.outcome = SourceOutcome::Ok;
                        }
                        done = true;
                        break;
                    }
                    Err(FetchError::Tampered(reason)) => {
                        source.outcome = SourceOutcome::Rejected(reason);
                        self.hash_failures += 1;
                        (self.on_event)(FetchEvent::SourceRejected {
                            peer: peer.short_id(),
                            what: what.to_owned(),
                        });
                    }
                    Err(error) => source.outcome = SourceOutcome::Failed(error.to_string()),
                }
            }
            if !done {
                return Err(NodeError::NoSource {
                    what: what.to_owned(),
                });
            }
        }
        (self.on_event)(FetchEvent::BlobDone {
            what: what.to_owned(),
        });
        Ok(())
    }
}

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
        let mut session = Session {
            transport: &self.transport,
            sources: sources
                .iter()
                .map(|peer| SourceReport {
                    peer: peer.clone(),
                    bytes: 0,
                    outcome: SourceOutcome::Unused,
                })
                .collect(),
            hash_failures: 0,
            started: Instant::now(),
            first_audio: None,
            on_event,
        };

        // 1. The manifest: content-addressed by its hash, then fully
        //    verified (encoding, well-formedness, artist signature).
        session.blob(manifest_hash, "the manifest", false).await?;
        let local = self.transport.local(manifest_hash).await?;
        if local
            .size
            .is_none_or(|size| size > MAX_MANIFEST_BYTES as u64)
        {
            return Err(supersonic_core::manifest::ManifestError::TooLarge.into());
        }
        let manifest = SignedManifest::decode(&self.transport.read(manifest_hash).await?)?;
        self.accept_manifest(&manifest).await?;
        // Reaching a peer that holds the release is this node's revocation
        // check until revocations travel by gossip (M4).
        self.state.lock().unwrap().note_revocation_check(self.now());
        let time_to_manifest = session.started.elapsed();
        (session.on_event)(FetchEvent::Manifest {
            title: manifest.manifest().title.clone(),
            tracks: manifest.manifest().tracks.len(),
        });

        // 2. The copy, carrying over anything already held of this release.
        let mut copy =
            LocalCopy::new(&manifest, bitrate).map_err(|_| NodeError::NoSuchBitrate(bitrate))?;
        let existing = self.state.lock().unwrap().copies_of(manifest.key());
        for other in &existing {
            copy.carry_over_from(other);
        }

        // 3. Artwork may travel before the release date.
        session
            .blob(
                manifest.manifest().artwork.blake3_root,
                "the artwork",
                false,
            )
            .await?;

        // 4. Audio, only once the release date has passed. Before it no
        //    honest peer serves audio, so there is no point in asking.
        if self.now() < manifest.release_at() {
            (session.on_event)(FetchEvent::NotYetReleased);
        } else {
            let blobs: Vec<(Blake3Hash, u64)> = copy.blobs().collect();
            for (index, (root, _)) in blobs.into_iter().enumerate() {
                let title = &manifest.manifest().tracks[index].title;
                let what = format!("track {} \"{title}\"", index + 1);
                let fetched = session.blob(root, &what, true).await;
                if fetched.is_err() {
                    // Keep what was verified so a later fetch resumes.
                    self.sync_copy(&mut copy).await?;
                    self.state.lock().unwrap().put_copy(copy);
                    return fetched.map(|()| unreachable!());
                }
            }
        }

        // 5. Record what the store now verifiably holds.
        self.sync_copy(&mut copy).await?;
        self.state.lock().unwrap().put_copy(copy);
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
            state,
        })
    }
}
