//! Blobs as plain files (ADR 0025, step 1).
//!
//! **Not yet used by the node:** `IrohBlobs` is still the transport. This
//! module is the store that will replace iroh-blobs' own, built and
//! tested by itself first.
//!
//! ```text
//! <dir>/v1/<first two hex digits>/<hash>.data   the blob's bytes, at their offsets
//!                                 <hash>.obao   the hash tree above the 16 KiB groups
//!                                 <hash>.part   only for a partial copy: size and bitfield
//! <dir>/v1/tmp/                                 files being made or unmade
//! ```
//!
//! Rules the rest follows from:
//!
//! - A blob is held if and only if its `.data` file is at its final path.
//! - No `.part` file means the copy is complete.
//! - **The bitfield never says more than the disk holds.** A group's bit
//!   is set only after the group was verified against the root, written,
//!   and the data and hash files were synced.
//! - Deleting renames `.data` away first, so the blob is gone at once.
//!
//! Everything here blocks: callers on an async runtime use a blocking
//! task.

// Lists of group ranges often have one range in them, and mean it.
#![allow(clippy::single_range_in_vec_init)]

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bao_tree::io::outboard::PreOrderOutboard;
use bao_tree::io::sync::{encode_ranges_validated, outboard, DecodeResponseIter, ReadAt, WriteAt};
use bao_tree::io::{BaoContentItem, DecodeError, EncodeError};
use bao_tree::{blake3, BaoTree, BlockSize, ChunkNum, ChunkRanges};
use supersonic_core::chunk::CHUNK_SIZE;
use supersonic_core::types::Blake3Hash;

/// A group: the smallest piece that can be verified, 16 KiB (ADR 0007).
pub const GROUP: u64 = CHUNK_SIZE;
const BLOCK_SIZE: BlockSize = BlockSize::from_chunk_log(4);
const _: () = assert!(GROUP == 16 * 1024);

/// Data and hashes are synced, and the bitfield brought up to date, at
/// least this often while a blob is received.
const SYNC_EVERY: u64 = 1024 * 1024;

const PART_MAGIC: &[u8; 8] = b"SSPART1\n";

/// What a store holds of a blob.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Held {
    /// The blob's size, if anything of it is held. Proven: by the whole
    /// blob, or by its last group.
    pub size: Option<u64>,
    /// The verified byte ranges, ascending, not touching.
    pub verified: Vec<Range<u64>>,
    /// Whether all of it is here.
    pub complete: bool,
}

/// Why a store could not do what was asked.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The store holds nothing of the blob.
    #[error("the blob is not held")]
    NotHeld,
    /// The store holds the blob, but not all of the part asked for.
    #[error("that part of the blob is not held")]
    PartNotHeld,
    /// The data received does not match the blob's root: the sender lied
    /// or the data was damaged on the way.
    #[error("the data does not match the blob's hash: {0}")]
    Tampered(String),
    /// The blob is not the size that was said.
    #[error("the blob is {actual} bytes, not the size given")]
    WrongSize {
        /// The size this store has proof of.
        actual: u64,
    },
    /// The request makes no sense for this blob.
    #[error("invalid request: {0}")]
    Invalid(&'static str),
    /// What is on disk no longer matches the blob's root. The store has
    /// dropped its claim to the damaged part.
    #[error("the stored copy is damaged")]
    Damaged,
    /// The incoming stream ended or failed before everything asked for
    /// had arrived. What arrived and verified was kept.
    #[error("the stream ended early: {0}")]
    Incomplete(String),
    /// The disk.
    #[error("store: {0}")]
    Io(#[from] io::Error),
}

/// A store of blobs in a directory. Cheap to clone.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

struct Inner {
    root: PathBuf,
    /// One writer per blob at a time. Readers take no lock.
    writers: Mutex<HashMap<Blake3Hash, Arc<Mutex<()>>>>,
    next_tmp: AtomicU64,
}

/// The state of one blob on disk.
enum State {
    Absent,
    Complete { size: u64 },
    Partial { size: u64, bits: Vec<u8> },
}

fn hex(hash: &Blake3Hash) -> String {
    hash.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

fn groups_of(size: u64) -> u64 {
    size.div_ceil(GROUP)
}

fn tree(size: u64) -> BaoTree {
    BaoTree::new(size, BLOCK_SIZE)
}

fn bit(bits: &[u8], group: u64) -> bool {
    let (byte, mask) = ((group / 8) as usize, 1u8 << (group % 8));
    bits.get(byte).is_some_and(|b| b & mask != 0)
}

fn set_bit(bits: &mut [u8], group: u64) {
    if let Some(byte) = bits.get_mut((group / 8) as usize) {
        *byte |= 1 << (group % 8);
    }
}

fn clear_bit(bits: &mut [u8], group: u64) {
    if let Some(byte) = bits.get_mut((group / 8) as usize) {
        *byte &= !(1 << (group % 8));
    }
}

/// Group ranges as the chunk ranges bao-tree speaks.
fn chunk_ranges(groups: &[Range<u64>]) -> ChunkRanges {
    let per_group = GROUP / 1024;
    groups.iter().fold(ChunkRanges::empty(), |all, range| {
        all | ChunkRanges::from(
            ChunkNum(range.start.saturating_mul(per_group))
                ..ChunkNum(range.end.saturating_mul(per_group)),
        )
    })
}

/// Checks a request's ranges against a blob of `groups` groups: not
/// empty, ascending, not overlapping, inside the blob.
fn check_ranges(ranges: &[Range<u64>], groups: u64) -> Result<(), StoreError> {
    if ranges.is_empty() {
        return Err(StoreError::Invalid("no ranges"));
    }
    let mut end = 0;
    for (index, range) in ranges.iter().enumerate() {
        if range.start >= range.end || range.end > groups || (index > 0 && range.start < end) {
            return Err(StoreError::Invalid(
                "ranges out of order or out of the blob",
            ));
        }
        end = range.end;
    }
    Ok(())
}

fn sync_dir(dir: &Path) {
    // Best effort: not every platform can sync a directory.
    if let Ok(dir) = File::open(dir) {
        let _ = dir.sync_all();
    }
}

impl Store {
    /// Opens the store in `dir`, creating it if need be, and clears up
    /// what a crash may have left: unfinished files, and hash or part
    /// files whose data file is gone.
    pub fn open(dir: &Path) -> Result<Self, StoreError> {
        let root = dir.join("v1");
        fs::create_dir_all(root.join("tmp"))?;
        for entry in fs::read_dir(root.join("tmp"))? {
            let _ = fs::remove_file(entry?.path());
        }
        let store = Self {
            inner: Arc::new(Inner {
                root,
                writers: Mutex::new(HashMap::new()),
                next_tmp: AtomicU64::new(0),
            }),
        };
        for shard in store.shards()? {
            for entry in fs::read_dir(&shard)? {
                let path = entry?.path();
                let orphan = matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("obao" | "part")
                ) && !path.with_extension("data").exists();
                if orphan {
                    let _ = fs::remove_file(&path);
                }
            }
        }
        Ok(store)
    }

    fn shards(&self) -> Result<Vec<PathBuf>, StoreError> {
        let mut shards = Vec::new();
        for entry in fs::read_dir(&self.inner.root)? {
            let path = entry?.path();
            if path.is_dir() && path.file_name().is_some_and(|name| name != "tmp") {
                shards.push(path);
            }
        }
        Ok(shards)
    }

    fn path(&self, hash: &Blake3Hash, extension: &str) -> PathBuf {
        let name = hex(hash);
        self.inner
            .root
            .join(&name[..2])
            .join(format!("{name}.{extension}"))
    }

    fn tmp(&self) -> PathBuf {
        let n = self.inner.next_tmp.fetch_add(1, Ordering::Relaxed);
        self.inner
            .root
            .join("tmp")
            .join(format!("{}-{n}", std::process::id()))
    }

    fn writer(&self, hash: &Blake3Hash) -> Arc<Mutex<()>> {
        let mut writers = self.inner.writers.lock().unwrap_or_else(|e| e.into_inner());
        // Locks nobody holds or waits for are dropped as the map grows.
        if writers.len() > 1024 {
            writers.retain(|_, lock| Arc::strong_count(lock) > 1);
        }
        writers.entry(*hash).or_default().clone()
    }

    fn state(&self, hash: &Blake3Hash) -> Result<State, StoreError> {
        let size = match fs::metadata(self.path(hash, "data")) {
            Ok(meta) => meta.len(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(State::Absent),
            Err(error) => return Err(error.into()),
        };
        let part = match fs::read(self.path(hash, "part")) {
            Ok(part) => part,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(State::Complete { size })
            }
            Err(error) => return Err(error.into()),
        };
        // A part file that cannot be read as one claims nothing: the copy
        // is partial with no group verified, and is fetched again.
        let recorded = (part.len() >= 16 && &part[..8] == PART_MAGIC)
            .then(|| u64::from_le_bytes(part[8..16].try_into().unwrap_or([0; 8])));
        let bytes = groups_of(size).div_ceil(8) as usize;
        let bits = match recorded {
            Some(recorded) if recorded == size && part.len() == 16 + bytes => part[16..].to_vec(),
            _ => vec![0; bytes],
        };
        Ok(State::Partial { size, bits })
    }

    /// Writes the part file for a blob, atomically and durably.
    fn write_part(&self, hash: &Blake3Hash, size: u64, bits: &[u8]) -> Result<(), StoreError> {
        let tmp = self.tmp();
        let mut file = File::create(&tmp)?;
        file.write_all(PART_MAGIC)?;
        file.write_all(&size.to_le_bytes())?;
        file.write_all(bits)?;
        file.sync_all()?;
        let target = self.path(hash, "part");
        fs::rename(&tmp, &target)?;
        if let Some(dir) = target.parent() {
            sync_dir(dir);
        }
        Ok(())
    }

    /// What the store holds of a blob.
    pub fn held(&self, hash: &Blake3Hash) -> Result<Held, StoreError> {
        Ok(match self.state(hash)? {
            State::Absent => Held::default(),
            State::Complete { size } => Held {
                size: Some(size),
                verified: if size == 0 { Vec::new() } else { vec![0..size] },
                complete: true,
            },
            State::Partial { size, bits } => {
                let mut verified: Vec<Range<u64>> = Vec::new();
                for group in (0..groups_of(size)).filter(|group| bit(&bits, *group)) {
                    let (start, end) = (group * GROUP, ((group + 1) * GROUP).min(size));
                    match verified.last_mut() {
                        Some(last) if last.end == start => last.end = end,
                        _ => verified.push(start..end),
                    }
                }
                Held {
                    // Proven only once the last group is here.
                    size: (!verified.is_empty()).then_some(size),
                    verified,
                    complete: false,
                }
            }
        })
    }

    /// Every blob the store holds anything of.
    pub fn list(&self) -> Result<Vec<Blake3Hash>, StoreError> {
        let mut found = Vec::new();
        for shard in self.shards()? {
            for entry in fs::read_dir(&shard)? {
                let path = entry?.path();
                if path.extension().and_then(|e| e.to_str()) != Some("data") {
                    continue;
                }
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                let mut bytes = [0u8; 32];
                let valid = name.len() == 64
                    && (0..32).all(|i| {
                        u8::from_str_radix(&name[2 * i..2 * i + 2], 16)
                            .map(|byte| bytes[i] = byte)
                            .is_ok()
                    });
                if valid {
                    found.push(Blake3Hash::from_bytes(bytes));
                }
            }
        }
        Ok(found)
    }

    /// Adds a whole blob from memory.
    pub fn import_bytes(&self, data: &[u8]) -> Result<Blake3Hash, StoreError> {
        let tmp = self.tmp();
        let mut file = File::create(&tmp)?;
        file.write_all(data)?;
        drop(file);
        Ok(self.adopt(tmp)?.0)
    }

    /// Adds a whole blob by copying a file. The file is not changed.
    pub fn import_file(&self, source: &Path) -> Result<(Blake3Hash, u64), StoreError> {
        let tmp = self.tmp();
        fs::copy(source, &tmp)?;
        self.adopt(tmp)
    }

    /// Takes a finished file in `tmp/` into the store: hashes it, writes
    /// the hash tree, and moves both into place, the data last.
    fn adopt(&self, tmp_data: PathBuf) -> Result<(Blake3Hash, u64), StoreError> {
        let adopted = (|| {
            let data = File::open(&tmp_data)?;
            let size = data.metadata()?.len();
            let tmp_obao = self.tmp();
            let mut hashes = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&tmp_obao)?;
            let mut out = PreOrderOutboard {
                root: blake3::hash(&[]),
                tree: tree(size),
                data: &mut hashes,
            };
            let root = outboard(io::BufReader::new(&data), tree(size), &mut out)?;
            let hash = Blake3Hash::from_bytes(*root.as_bytes());
            data.sync_all()?;
            hashes.sync_all()?;

            let lock = self.writer(&hash);
            let _writing = lock.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(self.state(&hash)?, State::Complete { .. }) {
                let _ = fs::remove_file(&tmp_obao);
                let _ = fs::remove_file(&tmp_data);
                return Ok((hash, size));
            }
            let target = self.path(&hash, "data");
            let dir = target.parent().unwrap_or(&self.inner.root).to_path_buf();
            fs::create_dir_all(&dir)?;
            // Over a partial copy, if there is one: the whole blob wins.
            fs::rename(&tmp_obao, self.path(&hash, "obao"))?;
            fs::rename(&tmp_data, &target)?;
            match fs::remove_file(self.path(&hash, "part")) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
            sync_dir(&dir);
            Ok((hash, size))
        })();
        if adopted.is_err() {
            let _ = fs::remove_file(&tmp_data);
        }
        adopted
    }

    /// Reads bytes of a blob. All of `range` must be verified and here;
    /// the range is cut off at the blob's end.
    pub fn read_range(&self, hash: &Blake3Hash, range: Range<u64>) -> Result<Vec<u8>, StoreError> {
        let (size, bits) = match self.state(hash)? {
            State::Absent => return Err(StoreError::NotHeld),
            State::Complete { size } => (size, None),
            State::Partial { size, bits } => (size, Some(bits)),
        };
        let range = range.start.min(size)..range.end.min(size);
        if range.start >= range.end {
            return Ok(Vec::new());
        }
        if let Some(bits) = bits {
            let groups = range.start / GROUP..range.end.div_ceil(GROUP);
            if !groups.clone().all(|group| bit(&bits, group)) {
                return Err(StoreError::PartNotHeld);
            }
        }
        let length = usize::try_from(range.end - range.start)
            .map_err(|_| StoreError::Invalid("range too large to read into memory"))?;
        let mut bytes = vec![0u8; length];
        let file = match File::open(self.path(hash, "data")) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(StoreError::NotHeld)
            }
            Err(error) => return Err(error.into()),
        };
        file.read_exact_at(range.start, &mut bytes)?;
        Ok(bytes)
    }

    /// Reads a whole, complete blob.
    pub fn read(&self, hash: &Blake3Hash) -> Result<Vec<u8>, StoreError> {
        match self.state(hash)? {
            State::Absent => Err(StoreError::NotHeld),
            State::Partial { .. } => Err(StoreError::PartNotHeld),
            State::Complete { size } => self.read_range(hash, 0..size),
        }
    }

    /// Copies a whole, complete blob to `target`. Returns its size.
    pub fn export(&self, hash: &Blake3Hash, target: &Path) -> Result<u64, StoreError> {
        match self.state(hash)? {
            State::Absent => Err(StoreError::NotHeld),
            State::Partial { .. } => Err(StoreError::PartNotHeld),
            State::Complete { .. } => Ok(fs::copy(self.path(hash, "data"), target)?),
        }
    }

    /// Writes the answer to a request for `groups` of a blob: its size (8
    /// bytes, little-endian), then the hashes and groups in pre-order,
    /// each read back and checked against the root before it is sent.
    ///
    /// Nothing is written unless every group asked for is held.
    pub fn encode(
        &self,
        hash: &Blake3Hash,
        groups: &[Range<u64>],
        mut to: impl Write,
    ) -> Result<(), StoreError> {
        let (size, bits) = match self.state(hash)? {
            State::Absent => return Err(StoreError::NotHeld),
            State::Complete { size } => (size, None),
            State::Partial { size, bits } => (size, Some(bits)),
        };
        check_ranges(groups, groups_of(size).max(1))?;
        if let Some(bits) = &bits {
            let all = groups
                .iter()
                .all(|range| range.clone().all(|group| bit(bits, group)));
            if !all {
                return Err(StoreError::PartNotHeld);
            }
        }
        let open = |extension| match File::open(self.path(hash, extension)) {
            Ok(file) => Ok(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Err(StoreError::NotHeld),
            Err(error) => Err(StoreError::Io(error)),
        };
        let (data, hashes) = (open("data")?, open("obao")?);
        let out = PreOrderOutboard {
            root: blake3::Hash::from_bytes(*hash.as_bytes()),
            tree: tree(size),
            data: &hashes,
        };
        to.write_all(&size.to_le_bytes())?;
        match encode_ranges_validated(&data, out, &chunk_ranges(groups), &mut to) {
            Ok(()) => Ok(()),
            Err(EncodeError::Io(error)) => Err(StoreError::Io(error)),
            Err(EncodeError::ParentWrite(_) | EncodeError::LeafWrite(_)) => {
                Err(StoreError::Io(io::Error::new(
                    io::ErrorKind::ConnectionReset,
                    "the receiver stopped listening",
                )))
            }
            // What is on disk does not hash to the root any more.
            Err(_) => {
                self.disown(hash, groups)?;
                Err(StoreError::Damaged)
            }
        }
    }

    /// Withdraws the store's claim to groups that turned out damaged.
    fn disown(&self, hash: &Blake3Hash, groups: &[Range<u64>]) -> Result<(), StoreError> {
        let lock = self.writer(hash);
        let _writing = lock.lock().unwrap_or_else(|e| e.into_inner());
        let (size, mut bits) = match self.state(hash)? {
            State::Absent => return Ok(()),
            State::Complete { size } => (size, vec![0xff; groups_of(size).div_ceil(8) as usize]),
            State::Partial { size, bits } => (size, bits),
        };
        for group in groups.iter().flat_map(Clone::clone) {
            clear_bit(&mut bits, group);
        }
        self.write_part(hash, size, &bits)
    }

    /// Takes in the answer to a request for `groups` of a blob of `size`
    /// bytes, as [`Store::encode`] writes it after the size: verifies
    /// each group against `hash` and keeps it. Returns the bytes of
    /// content kept.
    ///
    /// A blob the store holds nothing of is begun only by its **last
    /// group, alone**: that is what proves its size, and nothing is put
    /// on disk under a size that is not proven. `size` is otherwise
    /// checked against the size the store has proof of.
    ///
    /// Groups already here are taken again without harm. If the stream
    /// fails or lies part of the way, what verified before that is kept
    /// and the error says which it was.
    pub fn apply(
        &self,
        hash: &Blake3Hash,
        size: u64,
        groups: &[Range<u64>],
        from: impl Read,
        on_bytes: &mut dyn FnMut(u64),
    ) -> Result<u64, StoreError> {
        let total = groups_of(size);
        check_ranges(groups, total.max(1))?;
        let lock = self.writer(hash);
        let _writing = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut bits = match self.state(hash)? {
            State::Complete { size: actual } | State::Partial { size: actual, .. }
                if actual != size =>
            {
                return Err(StoreError::WrongSize { actual })
            }
            State::Complete { .. } => return Ok(0),
            State::Partial { bits, .. } => bits,
            State::Absent => {
                let last = total.saturating_sub(1);
                if groups != [last..last + 1] {
                    return Err(StoreError::Invalid(
                        "a blob is begun by its last group alone",
                    ));
                }
                return self.begin(hash, size, from, on_bytes);
            }
        };

        let open = |extension| {
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(self.path(hash, extension))
        };
        let (mut data, mut hashes) = (open("data")?, open("obao")?);
        let shape = tree(size);
        let root = blake3::Hash::from_bytes(*hash.as_bytes());
        let ranges = chunk_ranges(groups);
        let mut kept = 0u64;
        let mut pending: Vec<u64> = Vec::new();
        let mut unsynced = 0u64;
        let mut failure = None;
        for item in DecodeResponseIter::new(root, shape, from, &ranges) {
            match item {
                Ok(BaoContentItem::Parent(parent)) => {
                    if let Some(offset) = shape.pre_order_offset(parent.node) {
                        let mut pair = [0u8; 64];
                        pair[..32].copy_from_slice(parent.pair.0.as_bytes());
                        pair[32..].copy_from_slice(parent.pair.1.as_bytes());
                        hashes.write_all_at(offset * 64, &pair)?;
                    }
                }
                Ok(BaoContentItem::Leaf(leaf)) => {
                    data.write_all_at(leaf.offset, &leaf.data)?;
                    pending.push(leaf.offset / GROUP);
                    let length = leaf.data.len() as u64;
                    kept += length;
                    unsynced += length;
                    on_bytes(kept);
                    if unsynced >= SYNC_EVERY {
                        self.settle(hash, size, &data, &hashes, &mut bits, &mut pending)?;
                        unsynced = 0;
                    }
                }
                Err(error) => {
                    failure = Some(match error {
                        DecodeError::ParentHashMismatch(_) | DecodeError::LeafHashMismatch(_) => {
                            StoreError::Tampered(error.to_string())
                        }
                        other => StoreError::Incomplete(other.to_string()),
                    });
                    break;
                }
            }
        }
        self.settle(hash, size, &data, &hashes, &mut bits, &mut pending)?;
        if (0..total).all(|group| bit(&bits, group)) {
            fs::remove_file(self.path(hash, "part"))?;
            if let Some(dir) = self.path(hash, "part").parent() {
                sync_dir(dir);
            }
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(kept),
        }
    }

    /// Makes what was written durable, and only then says so in the
    /// bitfield.
    fn settle(
        &self,
        hash: &Blake3Hash,
        size: u64,
        data: &File,
        hashes: &File,
        bits: &mut [u8],
        pending: &mut Vec<u64>,
    ) -> Result<(), StoreError> {
        if pending.is_empty() {
            return Ok(());
        }
        data.sync_data()?;
        hashes.sync_data()?;
        for group in pending.drain(..) {
            set_bit(bits, group);
        }
        self.write_part(hash, size, bits)
    }

    /// Begins a blob with its last group, which proves its size.
    fn begin(
        &self,
        hash: &Blake3Hash,
        size: u64,
        from: impl Read,
        on_bytes: &mut dyn FnMut(u64),
    ) -> Result<u64, StoreError> {
        let shape = tree(size);
        let total = groups_of(size);
        let last = total.saturating_sub(1);
        let root = blake3::Hash::from_bytes(*hash.as_bytes());
        // In memory first: at most one group and the hashes above it.
        let mut parents = Vec::new();
        let mut leaves: Vec<(u64, Vec<u8>)> = Vec::new();
        for item in DecodeResponseIter::new(root, shape, from, &chunk_ranges(&[last..last + 1])) {
            match item {
                Ok(BaoContentItem::Parent(parent)) => parents.push(parent),
                Ok(BaoContentItem::Leaf(leaf)) => leaves.push((leaf.offset, leaf.data.to_vec())),
                Err(
                    error @ (DecodeError::ParentHashMismatch(_) | DecodeError::LeafHashMismatch(_)),
                ) => return Err(StoreError::Tampered(error.to_string())),
                Err(error) => return Err(StoreError::Incomplete(error.to_string())),
            }
        }
        let got: u64 = leaves.iter().map(|(_, data)| data.len() as u64).sum();
        if got != size - last * GROUP {
            return Err(StoreError::Tampered(
                "the last group is not whole".to_owned(),
            ));
        }

        let target = self.path(hash, "data");
        let dir = target.parent().unwrap_or(&self.inner.root).to_path_buf();
        fs::create_dir_all(&dir)?;
        // The hash file and an empty bitfield first; the data file last,
        // since it is what makes the blob held.
        let mut hashes = File::create(self.path(hash, "obao"))?;
        hashes.set_len(shape.outboard_size())?;
        for parent in &parents {
            if let Some(offset) = shape.pre_order_offset(parent.node) {
                let mut pair = [0u8; 64];
                pair[..32].copy_from_slice(parent.pair.0.as_bytes());
                pair[32..].copy_from_slice(parent.pair.1.as_bytes());
                hashes.write_all_at(offset * 64, &pair)?;
            }
        }
        hashes.sync_all()?;
        let mut bits = vec![0u8; total.div_ceil(8) as usize];
        self.write_part(hash, size, &bits)?;
        let tmp = self.tmp();
        let mut data = File::create(&tmp)?;
        data.set_len(size)?;
        for (offset, bytes) in &leaves {
            data.write_all_at(*offset, bytes)?;
        }
        data.sync_all()?;
        fs::rename(&tmp, &target)?;
        sync_dir(&dir);
        on_bytes(got);
        if total <= 1 {
            // One group is the whole blob.
            fs::remove_file(self.path(hash, "part"))?;
        } else {
            set_bit(&mut bits, last);
            self.write_part(hash, size, &bits)?;
        }
        Ok(got)
    }

    /// Removes a blob. It is gone for every request that begins after
    /// this returns; a transfer already reading it finishes or fails.
    /// Removing a blob that is not held is not an error.
    pub fn delete(&self, hash: &Blake3Hash) -> Result<(), StoreError> {
        let lock = self.writer(hash);
        let _writing = lock.lock().unwrap_or_else(|e| e.into_inner());
        let data = self.path(hash, "data");
        let tmp = self.tmp();
        let renamed = match fs::rename(&data, &tmp) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        for extension in ["obao", "part"] {
            match fs::remove_file(self.path(hash, extension)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        if renamed {
            fs::remove_file(&tmp)?;
        }
        if let Some(dir) = data.parent() {
            sync_dir(dir);
        }
        Ok(())
    }

    /// Removes every blob that is not in `keep`. Returns how many went.
    pub fn retain(&self, keep: &HashSet<Blake3Hash>) -> Result<usize, StoreError> {
        let mut removed = 0;
        for hash in self.list()? {
            if !keep.contains(&hash) {
                self.delete(&hash)?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn blob(size: usize, salt: u8) -> Vec<u8> {
        (0..size).map(|i| (i * 31 % 251) as u8 ^ salt).collect()
    }

    fn open(dir: &tempfile::TempDir) -> Store {
        Store::open(dir.path()).unwrap()
    }

    /// The answer `from` gives for `groups`, without the size.
    fn answer(from: &Store, hash: &Blake3Hash, groups: &[Range<u64>]) -> Vec<u8> {
        let mut encoded = Vec::new();
        from.encode(hash, groups, &mut encoded).unwrap();
        encoded.split_off(8)
    }

    fn last(size: u64) -> Range<u64> {
        let last = groups_of(size).saturating_sub(1);
        last..last + 1
    }

    /// Moves `groups` of a blob from one store to another.
    fn pass(from: &Store, to: &Store, hash: &Blake3Hash, size: u64, groups: &[Range<u64>]) {
        if to.held(hash).unwrap().size.is_none() {
            let begin = [last(size)];
            to.apply(
                hash,
                size,
                &begin,
                &answer(from, hash, &begin)[..],
                &mut |_| {},
            )
            .unwrap();
        }
        to.apply(
            hash,
            size,
            groups,
            &answer(from, hash, groups)[..],
            &mut |_| {},
        )
        .unwrap();
    }

    /// Every group a store says it holds really hashes to the root.
    fn assert_honest(store: &Store, hash: &Blake3Hash, data: &[u8]) {
        let held = store.held(hash).unwrap();
        for range in &held.verified {
            assert_eq!(
                store.read_range(hash, range.clone()).unwrap(),
                &data[range.start as usize..range.end as usize]
            );
            let groups = [range.start / GROUP..range.end.div_ceil(GROUP)];
            store.encode(hash, &groups, io::sink()).unwrap();
        }
    }

    #[test]
    fn a_blob_goes_in_and_comes_out() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        for size in [0, 1, 1000, 16_384, 16_385, 100_000, 1_048_576 + 7] {
            let data = blob(size, 1);
            let hash = store.import_bytes(&data).unwrap();
            assert_eq!(hash, Blake3Hash::of(&data), "size {size}");
            let held = store.held(&hash).unwrap();
            assert!(held.complete);
            assert_eq!(held.size, Some(size as u64));
            assert_eq!(store.read(&hash).unwrap(), data);
        }
        // From a file, and out to one.
        let data = blob(70_000, 2);
        let path = dir.path().join("in.bin");
        fs::write(&path, &data).unwrap();
        let (hash, size) = store.import_file(&path).unwrap();
        assert_eq!((hash, size), (Blake3Hash::of(&data), 70_000));
        let out = dir.path().join("out.bin");
        assert_eq!(store.export(&hash, &out).unwrap(), 70_000);
        assert_eq!(fs::read(&out).unwrap(), data);
        assert_eq!(
            store.read_range(&hash, 69_990..80_000).unwrap(),
            &data[69_990..]
        );
        // Importing again changes nothing.
        store.import_bytes(&data).unwrap();
        assert_eq!(store.list().unwrap().len(), 8);
        // The store reopens with everything in it.
        let store = open(&dir);
        assert_eq!(store.read(&hash).unwrap(), data);
        assert!(matches!(
            store.read(&Blake3Hash::of(b"never had it")),
            Err(StoreError::NotHeld)
        ));
    }

    #[test]
    fn parts_move_between_stores_and_only_what_is_held_is_served() {
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let (a, b) = (open(&dirs[0]), open(&dirs[1]));
        let data = blob(1_000_000, 3);
        let size = data.len() as u64;
        let hash = a.import_bytes(&data).unwrap();

        // A blob is begun by its last group and by nothing else.
        let first = answer(&a, &hash, &[0..2]);
        assert!(matches!(
            b.apply(&hash, size, &[0..2], &first[..], &mut |_| {}),
            Err(StoreError::Invalid(_))
        ));
        assert_eq!(b.held(&hash).unwrap(), Held::default());

        pass(&a, &b, &hash, size, &[0..6]);
        let held = b.held(&hash).unwrap();
        assert_eq!(held.size, Some(size));
        assert!(!held.complete);
        assert_eq!(held.verified, vec![0..6 * GROUP, 61 * GROUP..size]);
        assert_eq!(
            b.read_range(&hash, 100..90_000).unwrap(),
            &data[100..90_000]
        );
        assert!(matches!(
            b.read_range(&hash, 90_000..100_000),
            Err(StoreError::PartNotHeld)
        ));
        assert!(matches!(b.read(&hash), Err(StoreError::PartNotHeld)));

        // It passes on what it has, and refuses the rest before a byte.
        let mut sent = Vec::new();
        assert!(matches!(
            b.encode(&hash, &[5..7], &mut sent),
            Err(StoreError::PartNotHeld)
        ));
        assert!(sent.is_empty());
        let c_dir = tempfile::tempdir().unwrap();
        let c = open(&c_dir);
        pass(&b, &c, &hash, size, &[2..4]);
        assert_eq!(
            c.read_range(&hash, 2 * GROUP..4 * GROUP).unwrap(),
            &data[32_768..65_536]
        );

        // The wrong size is refused, whatever the stream says.
        assert!(matches!(
            b.apply(&hash, size + 1, &[0..1], &[][..], &mut |_| {}),
            Err(StoreError::WrongSize { actual }) if actual == size
        ));

        // The rest arrives, in two overlapping requests: complete, and no
        // part file is left.
        pass(&a, &b, &hash, size, &[4..40]);
        pass(&a, &b, &hash, size, &[30..62]);
        assert!(b.held(&hash).unwrap().complete);
        assert!(!b.path(&hash, "part").exists());
        assert_eq!(b.read(&hash).unwrap(), data);
        // And it reopens complete.
        assert_eq!(open(&dirs[1]).read(&hash).unwrap(), data);
    }

    #[test]
    fn a_stream_that_lies_or_stops_leaves_only_what_verified() {
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let (a, b) = (open(&dirs[0]), open(&dirs[1]));
        let data = blob(400_000, 4);
        let size = data.len() as u64;
        let hash = a.import_bytes(&data).unwrap();

        // A lie in the very first answer: nothing is created.
        let mut begin = answer(&a, &hash, &[last(size)]);
        let end = begin.len() - 1;
        begin[end] ^= 1;
        assert!(matches!(
            b.apply(&hash, size, &[last(size)], &begin[..], &mut |_| {}),
            Err(StoreError::Tampered(_))
        ));
        assert_eq!(b.held(&hash).unwrap(), Held::default());
        assert!(b.list().unwrap().is_empty());
        // A wrong size claimed with honest bytes is a lie too.
        let honest = answer(&a, &hash, &[last(size)]);
        assert!(b
            .apply(
                &hash,
                size + GROUP,
                &[last(size + GROUP)],
                &honest[..],
                &mut |_| {}
            )
            .is_err());
        assert!(b.list().unwrap().is_empty());

        pass(&a, &b, &hash, size, &[0..1]);
        // Groups 1..10, with a bit flipped inside group 5.
        let mut bad = answer(&a, &hash, &[1..10]);
        let at = bad.len() - 5 * GROUP as usize + 100;
        bad[at] ^= 1;
        let mut seen = 0;
        let result = b.apply(&hash, size, &[1..10], &bad[..], &mut |n| seen = n);
        assert!(matches!(result, Err(StoreError::Tampered(_))), "{result:?}");
        assert_eq!(seen, 4 * GROUP);
        let held = b.held(&hash).unwrap();
        assert_eq!(held.verified[0], 0..5 * GROUP);
        assert_honest(&b, &hash, &data);

        // A stream cut short: what came before the cut is kept.
        let whole = answer(&a, &hash, &[5..20]);
        let cut = &whole[..whole.len() / 2];
        let result = b.apply(&hash, size, &[5..20], cut, &mut |_| {});
        assert!(
            matches!(result, Err(StoreError::Incomplete(_))),
            "{result:?}"
        );
        let held = open(&dirs[1]).held(&hash).unwrap();
        assert!(held.verified[0].end > 5 * GROUP && held.verified[0].end < 20 * GROUP);
        assert_honest(&b, &hash, &data);
    }

    #[test]
    fn deleting_is_at_once_and_a_crash_leaves_nothing_half_there() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        let (one, two) = (blob(50_000, 5), blob(60_000, 6));
        let (h1, h2) = (
            store.import_bytes(&one).unwrap(),
            store.import_bytes(&two).unwrap(),
        );
        store.delete(&h1).unwrap();
        store.delete(&h1).unwrap();
        assert!(matches!(store.read(&h1), Err(StoreError::NotHeld)));
        assert!(matches!(
            store.encode(&h1, &[0..1], io::sink()),
            Err(StoreError::NotHeld)
        ));
        assert_eq!(store.list().unwrap(), vec![h2]);
        // It can come back.
        assert_eq!(store.import_bytes(&one).unwrap(), h1);
        assert_eq!(store.read(&h1).unwrap(), one);
        assert_eq!(store.retain(&HashSet::from([h2])).unwrap(), 1);
        assert_eq!(store.list().unwrap(), vec![h2]);

        // What a crash can leave: a file being made, and hash and part
        // files whose data never arrived or was already renamed away.
        fs::write(dir.path().join("v1/tmp/123-9"), b"half").unwrap();
        fs::write(store.path(&h1, "obao"), b"hashes").unwrap();
        fs::write(store.path(&h1, "part"), b"part").unwrap();
        let store = open(&dir);
        assert_eq!(fs::read_dir(dir.path().join("v1/tmp")).unwrap().count(), 0);
        assert!(!store.path(&h1, "obao").exists() && !store.path(&h1, "part").exists());
        assert_eq!(store.read(&h2).unwrap(), two);

        // A part file that is not one claims nothing.
        let other = tempfile::tempdir().unwrap();
        let b = open(&other);
        let data = blob(200_000, 7);
        let hash = store.import_bytes(&data).unwrap();
        pass(&store, &b, &hash, 200_000, &[0..3]);
        fs::write(b.path(&hash, "part"), b"garbage").unwrap();
        let held = b.held(&hash).unwrap();
        assert!(held.verified.is_empty() && !held.complete);
        pass(&store, &b, &hash, 200_000, &[0..13]);
        assert_eq!(b.read(&hash).unwrap(), data);
    }

    #[test]
    fn damage_on_disk_is_found_when_serving_and_disowned() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        let data = blob(100_000, 8);
        let hash = store.import_bytes(&data).unwrap();
        let file = OpenOptions::new()
            .write(true)
            .open(store.path(&hash, "data"))
            .unwrap();
        let mut file = file;
        file.write_all_at(40_000, b"rot").unwrap();
        assert!(matches!(
            store.encode(&hash, &[2..3], io::sink()),
            Err(StoreError::Damaged)
        ));
        let held = store.held(&hash).unwrap();
        assert!(!held.complete);
        assert_eq!(held.verified, vec![0..2 * GROUP, 3 * GROUP..100_000]);
        // The rest is still served.
        store.encode(&hash, &[0..2], io::sink()).unwrap();
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        /// Whatever is asked for in whatever order, whole or cut short:
        /// the store never claims a byte that is not right, and ends up
        /// with exactly the groups that arrived.
        #[test]
        fn a_store_claims_exactly_what_arrived(
            size in 1u64..600_000,
            steps in proptest::collection::vec((0u64..40, 1u64..12, 0u8..4), 1..12),
        ) {
            let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
            let (a, b) = (open(&dirs[0]), open(&dirs[1]));
            let data = blob(size as usize, 9);
            let hash = a.import_bytes(&data).unwrap();
            let total = groups_of(size);
            let begin = [last(size)];
            b.apply(&hash, size, &begin, &answer(&a, &hash, &begin)[..], &mut |_| {}).unwrap();
            let mut model: HashSet<u64> = HashSet::from([total - 1]);
            for (start, length, cut) in steps {
                let start = start % total;
                let groups = [start..(start + length).min(total)];
                let whole = answer(&a, &hash, &groups);
                // One time in four the stream stops part of the way.
                let stream = if cut == 0 { &whole[..whole.len() * 2 / 3] } else { &whole[..] };
                let mut kept = 0;
                let result = b.apply(&hash, size, &groups, stream, &mut |n| kept = n);
                prop_assert_eq!(result.is_ok(), cut != 0 || b.held(&hash).unwrap().complete && kept == 0);
                // Groups arrive in order, so the bytes kept say which.
                let full = kept / GROUP + u64::from(kept % GROUP != 0);
                model.extend(groups[0].start..groups[0].start + full);
                let held = b.held(&hash).unwrap();
                let claimed: HashSet<u64> = held.verified.iter()
                    .flat_map(|range| range.start / GROUP..range.end.div_ceil(GROUP))
                    .collect();
                prop_assert_eq!(&claimed, &model);
                prop_assert_eq!(held.complete, model.len() as u64 == total);
            }
            assert_honest(&b, &hash, &data);
            assert_honest(&open(&dirs[1]), &hash, &data);
        }
    }
}
