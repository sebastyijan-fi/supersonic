//! Supersonic peer runtime: `core` + `net` + local storage.
//!
//! A [`Node`] owns a data directory and a [`BlobTransport`]. It keeps the
//! signed manifests it has verified, tracks its local copies with the
//! `core` state machines, and decides through `core` alone what may be
//! played and what may be served. The same runtime is the artist's origin,
//! a listener's peer and the always-on supporter node.
//!
//! Core never reads the clock, so the node passes in the time. Tests can
//! supply their own clock.

mod fetch;
mod state;
mod storage;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use supersonic_core::copy::{CopyState, LocalCopy, DEFAULT_REVOCATION_GRACE_SECS};
use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::{ManifestError, SignedManifest};
use supersonic_core::release::ReleaseState;
use supersonic_core::types::{Blake3Hash, PublicKey, ReleaseKey, Timestamp};
use supersonic_net::{
    BlobTransport, IrohBlobs, IrohBlobsConfig, PeerAddr, Reachability, TransportError,
};

pub use fetch::{FetchEvent, FetchReport, SourceOutcome, SourceReport};
use state::State;
pub use storage::random_seed;

/// Supplies the current time to the node.
pub type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// The wall clock.
pub fn system_clock() -> Clock {
    Arc::new(|| {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp(since_epoch.as_secs())
    })
}

/// Configuration of a [`Node`].
pub struct NodeConfig {
    /// Directory holding the node's identity, manifests and blob store.
    pub data_dir: PathBuf,
    /// How the node makes itself reachable.
    pub reachability: Reachability,
    /// How long after the last revocation check chunks may still be served.
    pub revocation_grace_secs: u64,
    /// Source of the current time.
    pub clock: Clock,
}

impl NodeConfig {
    /// Defaults: direct connections only, the default grace period, the wall
    /// clock.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            reachability: Reachability::Direct,
            revocation_grace_secs: DEFAULT_REVOCATION_GRACE_SECS,
            clock: system_clock(),
        }
    }
}

/// Why a node operation failed.
#[derive(Debug, thiserror::Error)]
pub enum NodeError {
    /// A filesystem error in the data directory.
    #[error("data directory: {0}")]
    Io(#[from] std::io::Error),
    /// The transport failed.
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// A manifest did not verify.
    #[error("manifest rejected: {0}")]
    Manifest(#[from] ManifestError),
    /// A file handed to `publish` is not what the manifest describes.
    #[error("{path} does not match the manifest: {reason}")]
    FileMismatch {
        /// The offending file.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// No manifest with that hash is held.
    #[error("no manifest {0} on this node")]
    UnknownManifest(Blake3Hash),
    /// The release has no rendition at that bitrate.
    #[error("the release has no {0} bit/s rendition for every track")]
    NoSuchBitrate(u32),
    /// The release is revoked.
    #[error("the release has been revoked")]
    Revoked,
    /// No source could supply something that was needed.
    #[error("could not fetch {what} from any source")]
    NoSource {
        /// What could not be fetched.
        what: String,
    },
    /// A source supplied a blob whose size contradicts the signed manifest.
    #[error("{what} has size {actual}, but the manifest says {expected}")]
    SizeMismatch {
        /// Which blob.
        what: String,
        /// The size the manifest states.
        expected: u64,
        /// The verified size of the blob with that root.
        actual: u64,
    },
    /// The copy may not be played, so it is not exported.
    #[error("the copy is not playable (state: {0:?})")]
    NotPlayable(CopyState),
    /// A stored key file is malformed.
    #[error("key file {0} is malformed")]
    BadKeyFile(PathBuf),
}

/// A summary of one manifest held by the node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// The release.
    pub key: ReleaseKey,
    /// Hash of the signed manifest.
    pub manifest_hash: Blake3Hash,
    /// Release version.
    pub version: u64,
    /// Release title.
    pub title: String,
    /// The manifest's state right now.
    pub state: ReleaseState,
    /// The local copies of this manifest: bitrate and state.
    pub copies: Vec<(u32, CopyState)>,
}

/// A Supersonic peer.
pub struct Node<T: BlobTransport = IrohBlobs> {
    transport: T,
    state: Arc<Mutex<State>>,
    data_dir: PathBuf,
    clock: Clock,
}

impl Node<IrohBlobs> {
    /// Opens (or creates) the node in `config.data_dir` and starts serving.
    pub async fn open(config: NodeConfig) -> Result<Self, NodeError> {
        std::fs::create_dir_all(&config.data_dir)?;
        let node_key_seed = storage::load_or_create_seed(&config.data_dir.join("node.key"))?;
        let state = Arc::new(Mutex::new(State::new(config.revocation_grace_secs)));

        // The serve gate: every incoming request is decided by core state.
        let gate_state = state.clone();
        let gate_clock = config.clock.clone();
        let transport = IrohBlobs::start(IrohBlobsConfig {
            store_dir: config.data_dir.join("blobs"),
            node_key_seed,
            reachability: config.reachability,
            gate: Arc::new(move |root| gate_state.lock().unwrap().may_serve(root, gate_clock())),
        })
        .await?;

        let node = Self {
            transport,
            state,
            data_dir: config.data_dir,
            clock: config.clock,
        };
        node.load().await?;
        Ok(node)
    }
}

impl<T: BlobTransport> Node<T> {
    /// Reloads manifests, keys and copy progress from the data directory.
    async fn load(&self) -> Result<(), NodeError> {
        for key in storage::load_artist_keys(&self.data_dir)? {
            self.state.lock().unwrap().add_authority(key.public());
        }
        for bytes in storage::load_manifests(&self.data_dir)? {
            // Stored manifests are verified again on every start.
            let manifest = SignedManifest::decode(&bytes)?;
            self.state.lock().unwrap().apply_manifest(manifest).ok();
        }
        let manifests = self.state.lock().unwrap().manifests();
        for manifest in manifests {
            for bitrate in state::common_bitrates(&manifest) {
                let mut copy = LocalCopy::new(&manifest, bitrate)
                    .map_err(|_| NodeError::NoSuchBitrate(bitrate))?;
                if self.sync_copy(&mut copy).await? {
                    self.state.lock().unwrap().put_copy(copy);
                }
            }
        }
        Ok(())
    }

    /// Brings a copy's verified marks in line with what the store holds.
    /// The store only ever holds bytes verified against their root. Returns
    /// whether the copy holds any audio at all.
    async fn sync_copy(&self, copy: &mut LocalCopy) -> Result<bool, NodeError> {
        let mut any = false;
        let blobs: Vec<(Blake3Hash, u64)> = copy.blobs().collect();
        for (track, (root, size)) in blobs.into_iter().enumerate() {
            let local = self.transport.local(root).await?;
            if let Some(actual) = local.size {
                if actual != size {
                    return Err(NodeError::SizeMismatch {
                        what: format!("track {}", track + 1),
                        expected: size,
                        actual,
                    });
                }
            }
            for range in local.verified {
                any = true;
                copy.mark_range_verified(track, range).ok();
            }
        }
        if self.transport.local(copy.artwork()).await?.complete {
            copy.mark_artwork_verified();
        }
        Ok(any)
    }

    /// The current time, from the node's clock.
    pub fn now(&self) -> Timestamp {
        (self.clock)()
    }

    /// This node's address, to hand to other peers.
    pub fn addr(&self) -> PeerAddr {
        self.transport.addr()
    }

    /// The transport, for callers that need direct access.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Stores an artist key in the data directory and treats this node as an
    /// authority for that artist's releases: the artist's own node learns of
    /// a revocation the moment it is made, so its revocation check is always
    /// fresh.
    pub fn add_artist_key(&self, seed: [u8; 32]) -> Result<PublicKey, NodeError> {
        let key = SecretKey::from_seed(seed);
        storage::store_artist_key(&self.data_dir, &seed, &key.public())?;
        self.state.lock().unwrap().add_authority(key.public());
        Ok(key.public())
    }

    /// The artist keys stored on this node.
    pub fn artist_keys(&self) -> Result<Vec<SecretKey>, NodeError> {
        storage::load_artist_keys(&self.data_dir)
    }

    /// Publishes a release from this node: stores the signed manifest, the
    /// artwork and every rendition, after checking each file against the
    /// manifest. `files` maps a rendition's BLAKE3 root to its file.
    pub async fn publish(
        &self,
        manifest: &SignedManifest,
        files: &HashMap<Blake3Hash, PathBuf>,
        artwork: &Path,
    ) -> Result<(), NodeError> {
        let mismatch = |path: &Path, reason: &str| NodeError::FileMismatch {
            path: path.to_owned(),
            reason: reason.to_owned(),
        };
        // Check everything before storing anything.
        for track in &manifest.manifest().tracks {
            for rendition in &track.renditions {
                if !files.contains_key(&rendition.blake3_root) {
                    return Err(NodeError::NoSource {
                        what: format!("\"{}\" at {} bit/s", track.title, rendition.bitrate),
                    });
                }
            }
        }
        let (artwork_root, _) = self.transport.add_file(artwork).await?;
        if artwork_root != manifest.manifest().artwork.blake3_root {
            return Err(mismatch(
                artwork,
                "its hash is not the manifest's artwork hash",
            ));
        }
        for track in &manifest.manifest().tracks {
            for rendition in &track.renditions {
                let path = &files[&rendition.blake3_root];
                let (root, size) = self.transport.add_file(path).await?;
                if root != rendition.blake3_root {
                    return Err(mismatch(path, "its hash is not the rendition's root"));
                }
                if size != rendition.size {
                    return Err(mismatch(path, "its size is not the rendition's size"));
                }
            }
        }
        self.accept_manifest(manifest).await?;
        for bitrate in state::common_bitrates(manifest) {
            let mut copy =
                LocalCopy::new(manifest, bitrate).map_err(|_| NodeError::NoSuchBitrate(bitrate))?;
            self.sync_copy(&mut copy).await?;
            self.state.lock().unwrap().put_copy(copy);
        }
        Ok(())
    }

    /// Records a verified manifest: in the release record, on disk, and in
    /// the blob store so other peers can fetch it by hash.
    async fn accept_manifest(&self, manifest: &SignedManifest) -> Result<(), NodeError> {
        self.state
            .lock()
            .unwrap()
            .apply_manifest(manifest.clone())
            .map_err(|_| NodeError::Revoked)?;
        storage::store_manifest(&self.data_dir, manifest)?;
        let root = self
            .transport
            .add_bytes(manifest.as_bytes().to_vec())
            .await?;
        debug_assert_eq!(root, manifest.hash());
        Ok(())
    }

    /// Every manifest held, with its state and local copies.
    pub fn releases(&self) -> Vec<ReleaseInfo> {
        self.state.lock().unwrap().releases(self.now())
    }

    /// The state of the local copy of a manifest at a bitrate, if any.
    pub fn copy_state(&self, manifest_hash: Blake3Hash, bitrate: u32) -> Option<CopyState> {
        self.state
            .lock()
            .unwrap()
            .copy_state(manifest_hash, bitrate, self.now())
    }

    /// Writes the tracks of a playable copy to `out_dir` as Ogg Opus files,
    /// and the artwork next to them. Refuses unless core says the copy is
    /// playable right now.
    pub async fn export(
        &self,
        manifest_hash: Blake3Hash,
        bitrate: u32,
        out_dir: &Path,
    ) -> Result<Vec<PathBuf>, NodeError> {
        let (manifest, copy_state) = {
            let state = self.state.lock().unwrap();
            let manifest = state
                .manifest(&manifest_hash)
                .ok_or(NodeError::UnknownManifest(manifest_hash))?;
            let copy_state = state
                .copy_state(manifest_hash, bitrate, self.now())
                .ok_or(NodeError::NoSuchBitrate(bitrate))?;
            (manifest, copy_state)
        };
        if !copy_state.is_playable() {
            return Err(NodeError::NotPlayable(copy_state));
        }
        std::fs::create_dir_all(out_dir)?;
        let mut written = Vec::new();
        for (number, track) in manifest.manifest().tracks.iter().enumerate() {
            let rendition = track
                .renditions
                .iter()
                .find(|rendition| rendition.bitrate == bitrate)
                .ok_or(NodeError::NoSuchBitrate(bitrate))?;
            let name = format!("{:02} {}.ogg", number + 1, storage::file_safe(&track.title));
            let path = out_dir.join(name);
            self.transport.export(rendition.blake3_root, &path).await?;
            written.push(path);
        }
        let artwork = out_dir.join("artwork");
        self.transport
            .export(manifest.manifest().artwork.blake3_root, &artwork)
            .await?;
        written.push(artwork);
        Ok(written)
    }

    /// Stops serving and closes the store.
    pub async fn shutdown(&self) {
        self.transport.shutdown().await;
    }
}
