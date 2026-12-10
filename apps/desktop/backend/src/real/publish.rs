//! Publishing from the app, on the real node: a folder read as a draft,
//! drafts kept across restarts, and the job that encodes, signs and
//! sends a release to the artist's server.
//!
//! The job runs beside the app's commands and says how far it is
//! through events. It signs with the artist's key, held by the node on
//! this computer; nothing but the finished, signed release leaves it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use supersonic_core::extensions::Extensions;
use supersonic_core::manifest::{Artwork, Credit as SignedCredit, Manifest, Track};
use supersonic_core::pairing::PushState;
use supersonic_core::types::{
    ArtistId, Blake3Hash, ReleaseId as SignedReleaseId, ReleaseKey, Timestamp, TrackId,
};

use super::{locked, now, release_id, Common, RealNode};
use crate::contract::*;

/// How long the artist's server is given to fetch a release before the
/// app stops waiting. It goes on fetching; publishing again resumes.
const PUSH_PATIENCE: Duration = Duration::from_secs(30 * 60);
/// How often the server is asked how far it is.
const PUSH_POLL: Duration = Duration::from_secs(2);

/// A draft as kept on disk.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Kept {
    draft: Draft,
    /// The manifest signed from this draft as it stands, if publishing
    /// got that far and no further: publishing again sends that one
    /// instead of signing another version.
    signed: Option<String>,
}

/// What the publishing job leaves for the app to pick up.
#[derive(Default)]
pub(super) struct Job {
    /// The draft being published.
    running: Option<DraftId>,
    events: Vec<NodeEvent>,
    /// Drafts that became releases.
    done: Vec<DraftId>,
    /// Drafts signed and not yet on the server, with their manifest.
    signed: Vec<(DraftId, String)>,
}

fn problem(field: &str, message: &str, severity: Severity) -> Problem {
    Problem {
        field: field.to_owned(),
        message: message.to_owned(),
        severity,
    }
}

fn busy(what: impl Into<String>) -> NodeError {
    NodeError::Busy { what: what.into() }
}

/// As the command line derives them: publishing a title again, from
/// either, addresses the same release.
fn derive_id(artist: &ArtistId, kind: &str, name: &str) -> [u8; 16] {
    let mut input = artist.as_bytes().to_vec();
    input.extend_from_slice(kind.as_bytes());
    input.push(0);
    input.extend_from_slice(name.as_bytes());
    let hash = Blake3Hash::of(&input);
    hash.as_bytes()[..16].try_into().expect("16 of 32 bytes")
}

impl RealNode {
    fn drafts_file(&self) -> PathBuf {
        self.common.data_dir.join("drafts.json")
    }

    pub(super) fn load_drafts(data_dir: &Path) -> Vec<Kept> {
        std::fs::read(data_dir.join("drafts.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn store_drafts(&self) -> Result<(), NodeError> {
        let bytes = serde_json::to_vec(&self.drafts)
            .map_err(|error| busy(format!("the drafts could not be written: {error}")))?;
        let temporary = self.common.data_dir.join("drafts.json.new");
        std::fs::write(&temporary, bytes)
            .and_then(|()| std::fs::rename(&temporary, self.drafts_file()))
            .map_err(|error| busy(format!("the drafts could not be written: {error}")))
    }

    fn may_publish(&self) -> Result<ArtistId, NodeError> {
        let identity = self.identity_status();
        let artist = self.own_artist().ok_or(NodeError::NoIdentity)?;
        if !identity.backup_confirmed {
            return Err(NodeError::BackupRequired);
        }
        Ok(artist)
    }

    fn find_draft(&self, id: &str) -> Result<usize, NodeError> {
        self.drafts
            .iter()
            .position(|kept| kept.draft.id == id)
            .ok_or_else(|| NodeError::NotFound {
                what: format!("draft {id}"),
            })
    }

    fn being_published(&self, id: &str) -> bool {
        locked(&self.common.publish).running.as_deref() == Some(id)
    }

    /// What is wrong with a draft, or worth knowing, here and now.
    fn check(&self, input: &DraftInput) -> Vec<Problem> {
        let mut problems = check_input(input, now());
        if let Some(path) = &input.artwork_path {
            if !Path::new(path).is_file() {
                problems.push(problem(
                    "artwork",
                    "The cover art file is not there any more.",
                    Severity::Error,
                ));
            }
        }
        for (index, track) in input.tracks.iter().enumerate() {
            if !Path::new(&track.path).is_file() {
                problems.push(problem(
                    &format!("tracks.{index}"),
                    "This file is not there any more.",
                    Severity::Error,
                ));
            }
        }
        if let Err(error) = supersonic_ingest::check_tools() {
            // Says which tool, and how to get it.
            problems.push(problem("tracks", &error.to_string(), Severity::Error));
        }
        let origin = self.origin();
        if !origin.paired {
            problems.push(problem(
                "origin",
                "Join a server first: it is what serves your music when nobody else can.",
                Severity::Error,
            ));
        } else if !origin.online {
            problems.push(problem(
                "origin",
                "Your server is not answering. Publishing will fail until it is back.",
                Severity::Warning,
            ));
        }
        problems
    }

    pub(super) fn folder(&self, path: &str) -> Result<FolderDraft, NodeError> {
        let dir = Path::new(path);
        if !dir.is_dir() {
            return Err(NodeError::NotFound {
                what: "that folder".to_owned(),
            });
        }
        let work = self.common.data_dir.join("ingest-work").join("covers");
        let folder = supersonic_ingest::folder::read_folder(dir, &work)
            .map_err(|error| busy(error.to_string()))?;
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let title = folder.album.clone().unwrap_or_else(|| {
            dir.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        Ok(FolderDraft {
            input: DraftInput {
                note: String::new(),
                title,
                kind: match folder.tracks.len() {
                    0..=3 => ReleaseKind::Single,
                    4..=6 => ReleaseKind::Ep,
                    _ => ReleaseKind::Album,
                },
                credits: Vec::new(),
                release_at: None,
                artwork_path: folder.artwork.as_deref().map(text),
                tracks: folder
                    .tracks
                    .iter()
                    .map(|track| DraftTrack {
                        path: text(&track.path),
                        title: track.title.clone(),
                    })
                    .collect(),
            },
            lossy: folder.lossy.iter().map(|path| text(path)).collect(),
        })
    }

    pub(super) fn new_draft(&mut self, input: DraftInput) -> Result<Draft, NodeError> {
        self.may_publish()?;
        // One more than the highest there has been in this file.
        let next = self
            .drafts
            .iter()
            .filter_map(|kept| kept.draft.id.strip_prefix("draft-")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0)
            + 1;
        let draft = Draft {
            id: format!("draft-{next}"),
            input,
        };
        self.drafts.push(Kept {
            draft: draft.clone(),
            signed: None,
        });
        self.store_drafts()?;
        Ok(draft)
    }

    pub(super) fn change_draft(&mut self, id: &str, input: DraftInput) -> Result<Draft, NodeError> {
        let index = self.find_draft(id)?;
        if self.being_published(id) {
            return Err(busy("this draft is being published"));
        }
        if self.drafts[index].draft.input != input {
            // What was signed is not this any more.
            self.drafts[index].signed = None;
            self.drafts[index].draft.input = input;
            self.store_drafts()?;
        }
        Ok(self.drafts[index].draft.clone())
    }

    pub(super) fn validate(&self, id: &str) -> Result<Validation, NodeError> {
        let problems = self.check(&self.drafts[self.find_draft(id)?].draft.input);
        Ok(Validation {
            ok: problems.iter().all(|p| p.severity != Severity::Error),
            problems,
        })
    }

    pub(super) fn drop_draft(&mut self, id: &str) -> Result<(), NodeError> {
        let index = self.find_draft(id)?;
        if self.being_published(id) {
            return Err(busy("this draft is being published"));
        }
        self.drafts.remove(index);
        self.store_drafts()
    }

    pub(super) fn start_publish(&mut self, id: &str) -> Result<(), NodeError> {
        let artist = self.may_publish()?;
        let index = self.find_draft(id)?;
        let kept = self.drafts[index].clone();
        let problems = self.check(&kept.draft.input);
        if problems.iter().any(|p| p.severity == Severity::Error) {
            return Err(NodeError::Invalid { problems });
        }
        {
            let mut job = locked(&self.common.publish);
            if job.running.is_some() {
                return Err(busy("another release is being published"));
            }
            job.running = Some(id.to_owned());
            job.events.push(progress(id, PublishStage::Encoding, 0));
        }
        let common = self.common.clone();
        self.runtime.spawn(async move {
            let id = kept.draft.id.clone();
            let outcome = run(&common, artist, &kept).await;
            let mut job = locked(&common.publish);
            job.running = None;
            match outcome {
                Ok(release) => {
                    job.done.push(id.clone());
                    job.events.push(NodeEvent::PublishProgress(PublishProgress {
                        draft_id: id,
                        stage: PublishStage::Done,
                        percent: 100,
                        release_id: Some(release),
                    }));
                    job.events.push(NodeEvent::LibraryChanged);
                }
                Err((stage, error, signed)) => {
                    if let Some(hash) = signed {
                        job.signed.push((id.clone(), hash));
                    }
                    job.events.push(NodeEvent::PublishFailed(PublishFailed {
                        draft_id: id,
                        stage,
                        error,
                    }));
                }
            }
        });
        Ok(())
    }

    /// Takes up what the job left: its events, and what became of the
    /// drafts.
    pub(super) fn collect_publish(&mut self) {
        let (events, done, signed) = {
            let mut job = locked(&self.common.publish);
            (
                std::mem::take(&mut job.events),
                std::mem::take(&mut job.done),
                std::mem::take(&mut job.signed),
            )
        };
        if !done.is_empty() || !signed.is_empty() {
            self.drafts.retain(|kept| !done.contains(&kept.draft.id));
            for (id, hash) in signed {
                if let Some(kept) = self.drafts.iter_mut().find(|kept| kept.draft.id == id) {
                    kept.signed = Some(hash);
                }
            }
            self.store_drafts().ok();
        }
        self.events.extend(events);
    }
}

fn progress(id: &str, stage: PublishStage, percent: u8) -> NodeEvent {
    NodeEvent::PublishProgress(PublishProgress {
        draft_id: id.to_owned(),
        stage,
        percent,
        release_id: None,
    })
}

/// Why a publish stopped: at which stage, why, and the manifest if one
/// was signed before it did.
type Stopped = (PublishStage, NodeError, Option<String>);

/// Encodes, signs and sends. Returns the release's id.
async fn run(common: &Arc<Common>, artist: ArtistId, kept: &Kept) -> Result<ReleaseId, Stopped> {
    let id = kept.draft.id.as_str();
    let say = |stage, percent| {
        locked(&common.publish)
            .events
            .push(progress(id, stage, percent))
    };
    // A draft signed before, and unchanged since, is only sent.
    let already = kept
        .signed
        .as_ref()
        .and_then(|hash| hash.parse::<Blake3Hash>().ok())
        .and_then(|hash| common.peer.manifest(hash));
    let manifest = match already {
        Some(manifest) => manifest,
        None => sign(common, artist, kept, &say).await?,
    };
    let hash = manifest.hash();
    let signed = Some(hash.to_string());
    let stop = |error: NodeError| (PublishStage::Pushing, error, signed.clone());

    say(PublishStage::Pushing, 0);
    let asked = common
        .peer
        .push(hash)
        .await
        .map_err(|error| stop(busy(error.to_string())))?;
    if asked.is_empty() {
        return Err(stop(NodeError::NoOrigin));
    }
    if asked.iter().all(|(_, result)| result.is_err()) {
        return Err(stop(NodeError::OriginOffline));
    }
    // The server fetches from this computer: stay until it has it.
    let started = std::time::Instant::now();
    let mut silent = 0;
    loop {
        let states = common
            .peer
            .push_status(hash)
            .await
            .map_err(|error| stop(busy(error.to_string())))?;
        if states
            .iter()
            .any(|(_, state)| *state == Some(PushState::Held))
        {
            break;
        }
        // A server that stops answering for a while has gone away.
        silent = if states.iter().all(|(_, state)| state.is_none()) {
            silent + 1
        } else {
            0
        };
        if silent >= 10 || started.elapsed() >= PUSH_PATIENCE {
            return Err(stop(NodeError::OriginOffline));
        }
        let failed = states.iter().find_map(|(_, state)| match state {
            Some(PushState::Failed(why)) => Some(why.clone()),
            _ => None,
        });
        let fetching = states
            .iter()
            .any(|(_, state)| *state == Some(PushState::Fetching));
        if let (Some(why), false) = (failed, fetching) {
            return Err(stop(busy(format!(
                "the server could not fetch the release: {why}"
            ))));
        }
        say(PublishStage::Pushing, 50);
        tokio::time::sleep(PUSH_POLL).await;
    }
    say(PublishStage::Pushing, 100);
    if let Some(artist) = common.own_artist() {
        common.check_origin(artist).await;
    }
    std::fs::remove_dir_all(common.data_dir.join("ingest-work").join(id)).ok();
    Ok(release_id(&manifest.key()))
}

/// Encodes the tracks, builds the manifest, signs it and stores the
/// release on this computer.
async fn sign(
    common: &Arc<Common>,
    artist: ArtistId,
    kept: &Kept,
    say: &impl Fn(PublishStage, u8),
) -> Result<supersonic_core::manifest::SignedManifest, Stopped> {
    let input = &kept.draft.input;
    let stop = |stage, what: String| (stage, busy(what), None);
    let encoding = |what: String| stop(PublishStage::Encoding, what);
    let work = common.data_dir.join("ingest-work").join(&kept.draft.id);
    std::fs::remove_dir_all(&work).ok();
    let title = input.title.trim().to_owned();

    let mut files = HashMap::new();
    let mut tracks = Vec::new();
    let count = input.tracks.len().max(1);
    for (number, track) in input.tracks.iter().enumerate() {
        let (path, out) = (PathBuf::from(&track.path), work.clone());
        let name = format!("{:02}", number + 1);
        let ingested = tokio::task::spawn_blocking(move || {
            supersonic_ingest::ingest_track(&path, &out, &name)
        })
        .await
        .map_err(|error| encoding(error.to_string()))?
        .map_err(|error| encoding(format!("\"{}\": {error}", track.title.trim())))?;
        let track_title = track.title.trim().to_owned();
        let mut renditions = Vec::new();
        for encoded in ingested.renditions {
            files.insert(encoded.rendition.blake3_root, encoded.path);
            renditions.push(encoded.rendition);
        }
        tracks.push(Track {
            track_id: TrackId::from_bytes(derive_id(
                &artist,
                "track",
                &format!("{title}\0{track_title}"),
            )),
            title: track_title,
            duration_ms: ingested.duration_ms,
            gain_centi_db: ingested.gain_centi_db,
            true_peak_centi_db: ingested.true_peak_centi_db,
            renditions,
            unknown_renditions: Vec::new(),
            extensions: Extensions::new(),
        });
        // The album's loudness is the last tenth.
        say(
            PublishStage::Encoding,
            ((number + 1) * 90 / count).min(90) as u8,
        );
    }
    let album_gain_centi_db = match tracks.as_slice() {
        [only] => only.gain_centi_db,
        _ => {
            let masters: Vec<PathBuf> = input
                .tracks
                .iter()
                .map(|t| PathBuf::from(&t.path))
                .collect();
            let loudness = tokio::task::spawn_blocking(move || {
                let masters: Vec<&Path> = masters.iter().map(PathBuf::as_path).collect();
                supersonic_ingest::measure_album_loudness(&masters)
            })
            .await
            .map_err(|error| encoding(error.to_string()))?
            .map_err(|error| encoding(error.to_string()))?;
            supersonic_ingest::gain_for(loudness)
        }
    };
    let album_true_peak_centi_db = tracks
        .iter()
        .map(|track| track.true_peak_centi_db)
        .max()
        .ok_or_else(|| encoding("a release has at least one track".to_owned()))?;
    say(PublishStage::Encoding, 100);

    say(PublishStage::Hashing, 0);
    let hashing = |what: String| stop(PublishStage::Hashing, what);
    let artwork = PathBuf::from(input.artwork_path.clone().unwrap_or_default());
    let artwork_bytes = std::fs::read(&artwork)
        .map_err(|error| hashing(format!("the cover art could not be read: {error}")))?;
    say(PublishStage::Hashing, 100);

    say(PublishStage::Signing, 0);
    let signing = |what: String| stop(PublishStage::Signing, what);
    let release = ReleaseKey {
        artist_id: artist,
        release_id: SignedReleaseId::from_bytes(derive_id(&artist, "release", &title)),
    };
    // A title published before is a new version of that release.
    let previous = common.peer.latest_manifest(&release);
    let (version, supersedes) = match &previous {
        Some(previous) => (
            previous
                .version()
                .checked_add(1)
                .ok_or_else(|| signing("the release has no versions left".to_owned()))?,
            Some(previous.hash()),
        ),
        None => (1, None),
    };
    let record = common
        .peer
        .artist(&artist)
        .ok_or_else(|| signing("the artist is not known here".to_owned()))?;
    let key = common
        .peer
        .artist_keys()
        .map_err(|error| signing(error.to_string()))?
        .into_iter()
        .find(|key| key.public() == record.signing_key())
        .ok_or_else(|| signing("the signing key is not on this computer".to_owned()))?;
    let manifest = Manifest {
        artist_id: artist,
        release_id: release.release_id,
        version,
        kind: match input.kind {
            ReleaseKind::Single => supersonic_core::manifest::ReleaseKind::Single,
            ReleaseKind::Ep => supersonic_core::manifest::ReleaseKind::Ep,
            ReleaseKind::Album => supersonic_core::manifest::ReleaseKind::Album,
        },
        title,
        // "Now" is when it is signed.
        release_at: Timestamp(input.release_at.unwrap_or(common.peer.now().0)),
        artwork: Artwork {
            blake3_root: Blake3Hash::of(&artwork_bytes),
            size: artwork_bytes.len() as u64,
        },
        credits: input
            .credits
            .iter()
            .map(|credit| SignedCredit {
                name: credit.name.trim().to_owned(),
                role: credit.role.trim().to_owned(),
            })
            .collect(),
        tracks,
        supersedes,
        album_gain_centi_db,
        album_true_peak_centi_db,
        note: input
            .note
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .trim()
            .to_owned(),
        extensions: Extensions::new(),
    }
    .sign(&key)
    .map_err(|error| signing(format!("the release cannot be signed as it is: {error}")))?;
    common
        .peer
        .publish(&manifest, &files, &artwork)
        .await
        .map_err(|error| signing(error.to_string()))?;
    say(PublishStage::Signing, 100);
    common
        .library_changed
        .store(true, std::sync::atomic::Ordering::Release);
    Ok(manifest)
}
