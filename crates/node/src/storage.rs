//! Files in the node's data directory, other than the blob store.
//!
//! ```text
//! <data_dir>/
//!   node.key                          network identity seed (hex)
//!   artist-keys/<pubkey>.key          artist signing key seeds (hex)
//!   manifests/<hash>.manifest         signed manifests, canonical CBOR
//!   revocations/<hash>.revocation     signed revocations, canonical CBOR
//!   copies/<manifest hash>-<bitrate>.copy   marks a copy this node keeps
//!   quarantine/                       files that could not be read
//!   blobs/                            the transport's blob store
//! ```
//!
//! Every file is written whole or not at all: to a temporary file in the
//! same directory first, then moved into place. A file that cannot be read
//! or does not verify is moved to `quarantine/` and the node carries on;
//! one bad file must not keep a node from starting.
//!
//! Key files are created readable by the owner only (on Unix), are never
//! overwritten, and their contents are wiped from memory after use.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use supersonic_core::keys::SecretKey;
use supersonic_core::types::{ArtistId, Blake3Hash, PublicKey};
use zeroize::Zeroizing;

/// Whether key files are protected by file permissions on this platform.
/// Where this is `false` (anything but Unix) a key file is as readable as
/// its directory, and the user has to be told.
pub const KEY_FILES_ARE_PRIVATE: bool = cfg!(unix);

/// A 32-byte secret that is wiped when dropped.
pub(crate) type Seed = Zeroizing<[u8; 32]>;

/// Fresh key material from the operating system.
pub fn random_seed() -> [u8; 32] {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).expect("the operating system provides randomness");
    seed
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Lowercase hex of a seed, in a buffer that is wiped when dropped. Secrets
/// do not pass through `String` or the formatting machinery.
fn seed_to_hex(seed: &[u8; 32]) -> Zeroizing<[u8; 64]> {
    let mut hex = Zeroizing::new([0u8; 64]);
    for (pair, byte) in hex.as_chunks_mut::<2>().0.iter_mut().zip(seed) {
        pair[0] = HEX[usize::from(byte >> 4)];
        pair[1] = HEX[usize::from(byte & 0x0f)];
    }
    hex
}

/// The seed in a key file's contents: exactly 64 hex digits, optionally
/// followed by whitespace.
fn seed_from_hex(text: &[u8]) -> Option<Seed> {
    let end = text
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .map_or(0, |last| last + 1);
    let text = &text[..end];
    if text.len() != 64 {
        return None;
    }
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    };
    let mut seed = Zeroizing::new([0u8; 32]);
    for (byte, pair) in seed.iter_mut().zip(text.as_chunks::<2>().0) {
        *byte = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(seed)
}

fn temp_path(target: &Path) -> PathBuf {
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).expect("the operating system provides randomness");
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    target.with_file_name(format!(".{name}.{:016x}.tmp", u64::from_le_bytes(nonce)))
}

fn write_new(path: &Path, contents: &[u8], private: bool) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut file = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

/// Writes `contents` to `path`, replacing what is there, so that a reader
/// (or a crash) sees either the old file or the complete new one.
pub(crate) fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = temp_path(path);
    let written = write_new(&temp, contents, false).and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        fs::remove_file(&temp).ok();
    }
    written
}

/// Creates the private file `path` with `contents`, complete or not at all,
/// and never over an existing file. Returns `false`, leaving the existing
/// file alone, if there already is one. There is no window between checking
/// and creating: the link step fails if the name is taken.
fn create_private(path: &Path, contents: &[u8]) -> io::Result<bool> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = temp_path(path);
    let created = write_new(&temp, contents, true).and_then(|()| fs::hard_link(&temp, path));
    fs::remove_file(&temp).ok();
    match created {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

fn read_seed(path: &Path) -> io::Result<Option<Seed>> {
    let mut contents = Zeroizing::new(Vec::new());
    File::open(path)?.take(1024).read_to_end(&mut contents)?;
    Ok(seed_from_hex(&contents))
}

/// Moves a file that cannot be used out of the way, keeping it for the
/// user to look at. Returns where it went.
pub(crate) fn quarantine(data_dir: &Path, path: &Path) -> io::Result<PathBuf> {
    let dir = data_dir.join("quarantine");
    fs::create_dir_all(&dir)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unnamed".to_owned());
    let mut target = dir.join(&name);
    let mut n = 1;
    while target.exists() {
        target = dir.join(format!("{name}.{n}"));
        n += 1;
    }
    fs::rename(path, &target)?;
    Ok(target)
}

/// The node's network identity: read from `path`, or created there on first
/// start. A file that is not a seed is quarantined and replaced; a network
/// identity, unlike an artist key, is not worth refusing to start over.
pub(crate) fn load_or_create_seed(
    data_dir: &Path,
    path: &Path,
    quarantined: &mut Vec<PathBuf>,
) -> io::Result<Seed> {
    loop {
        match read_seed(path) {
            Ok(Some(seed)) => return Ok(seed),
            Ok(None) => quarantined.push(quarantine(data_dir, path)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let seed = Zeroizing::new(random_seed());
                // If another process got there first, read what it wrote.
                if create_private(path, &seed_to_hex(&seed)[..])? {
                    return Ok(seed);
                }
            }
            Err(error) => return Err(error),
        }
    }
}

/// Replaces the node's network identity with a new one, if it is older
/// than `period_secs` (ADR 0021): no peer, and no origin that lists this
/// node as a holder, then knows the node for longer than that. Returns
/// whether it was replaced.
///
/// When the identity was made is kept beside it in `node.key.since`. An
/// identity of unknown age, or made in the future, counts as made now.
pub(crate) fn rotate_seed_if_due(path: &Path, period_secs: u64, now: u64) -> io::Result<bool> {
    let since_path = path.with_extension("key.since");
    let since = fs::read_to_string(&since_path)
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .filter(|since| *since <= now);
    let Some(since) = since else {
        write_atomic(&since_path, now.to_string().as_bytes())?;
        return Ok(false);
    };
    if period_secs == 0 || now - since < period_secs {
        return Ok(false);
    }
    let seed = Zeroizing::new(random_seed());
    let temp = temp_path(path);
    let written =
        write_new(&temp, &seed_to_hex(&seed)[..], true).and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        fs::remove_file(&temp).ok();
    }
    written?;
    write_atomic(&since_path, now.to_string().as_bytes())?;
    Ok(true)
}

/// Whether the data directory records any pairing, as an origin or as an
/// artist's device.
pub(crate) fn holds_pairings(data_dir: &Path) -> io::Result<bool> {
    for kind in [Pairing::Device, Pairing::Origins] {
        if !files_in(&data_dir.join(kind.dir()), "txt")?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The role the data directory records, if any. A file that says
/// anything else is an error: starting as a listener by mistake would
/// replace a server's key.
pub(crate) fn load_role(data_dir: &Path) -> io::Result<Option<crate::Role>> {
    let text = match fs::read_to_string(data_dir.join("role")) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    match crate::Role::from_name(text.trim()) {
        Some(role) => Ok(Some(role)),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the file `role` in the data directory names no role",
        )),
    }
}

/// Records the node's role in the data directory.
pub(crate) fn store_role(data_dir: &Path, role: crate::Role) -> io::Result<()> {
    if load_role(data_dir).ok().flatten() == Some(role) {
        return Ok(());
    }
    write_atomic(
        &data_dir.join("role"),
        format!("{}\n", role.name()).as_bytes(),
    )
}

/// Whether the data directory holds any artist's key.
pub(crate) fn holds_artist_keys(data_dir: &Path) -> io::Result<bool> {
    Ok(!files_in(&data_dir.join("artist-keys"), "key")?.is_empty())
}

fn artist_key_path(data_dir: &Path, public: &PublicKey) -> PathBuf {
    data_dir.join("artist-keys").join(format!("{public}.key"))
}

/// Stores an artist key. An existing file for the same key is left alone.
pub(crate) fn store_artist_key(data_dir: &Path, seed: &[u8; 32]) -> io::Result<PublicKey> {
    let public = SecretKey::from_seed(*seed).public();
    create_private(&artist_key_path(data_dir, &public), &seed_to_hex(seed)[..])?;
    Ok(public)
}

/// Which pairing a file records.
#[derive(Clone, Copy)]
pub(crate) enum Pairing {
    /// On an origin: the device that speaks for an artist.
    Device,
    /// On an artist's device: the origins it has paired with.
    Origins,
}

impl Pairing {
    fn dir(self) -> &'static str {
        match self {
            Pairing::Device => "paired-devices",
            Pairing::Origins => "paired-origins",
        }
    }
}

/// Largest pairing file read back.
const MAX_PAIRING_FILE: u64 = 64 * 1024;

/// Records a pairing for an artist, replacing what was recorded.
pub(crate) fn store_pairing(
    data_dir: &Path,
    kind: Pairing,
    artist: &ArtistId,
    text: &str,
) -> io::Result<()> {
    let dir = data_dir.join(kind.dir());
    fs::create_dir_all(&dir)?;
    write_atomic(&dir.join(format!("{artist}.txt")), text.as_bytes())
}

/// Every pairing of a kind, as (file name without extension, contents).
/// Files that are too large or not text are skipped: a pairing that
/// cannot be read is no pairing.
pub(crate) fn load_pairings(data_dir: &Path, kind: Pairing) -> io::Result<Vec<(String, String)>> {
    let mut pairings = Vec::new();
    for path in files_in(&data_dir.join(kind.dir()), "txt")? {
        if fs::metadata(&path)?.len() > MAX_PAIRING_FILE {
            continue;
        }
        let (Some(stem), Ok(text)) = (path.file_stem(), fs::read_to_string(&path)) else {
            continue;
        };
        pairings.push((stem.to_string_lossy().into_owned(), text));
    }
    Ok(pairings)
}

fn files_in(dir: &Path, extension: &str) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut paths: Vec<PathBuf> = entries
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == extension))
        .collect();
    paths.sort();
    Ok(paths)
}

/// The artist keys stored on this node. A key file that is unreadable, is
/// not a seed, or is not the key its name says is quarantined.
pub(crate) fn load_artist_keys(
    data_dir: &Path,
    quarantined: &mut Vec<PathBuf>,
) -> io::Result<Vec<SecretKey>> {
    let mut keys = Vec::new();
    for path in files_in(&data_dir.join("artist-keys"), "key")? {
        let key = read_seed(&path)
            .ok()
            .flatten()
            .map(|seed| SecretKey::from_seed(*seed))
            .filter(|key| path == artist_key_path(data_dir, &key.public()));
        match key {
            Some(key) => keys.push(key),
            None => quarantined.push(quarantine(data_dir, &path)?),
        }
    }
    Ok(keys)
}

/// The kinds of signed message kept as files. An artist's file holds the
/// genesis document and the profile chain, as one chain message.
#[derive(Clone, Copy)]
pub(crate) enum Signed {
    Manifest,
    Revocation,
    Artist,
}

impl Signed {
    fn dir(self) -> &'static str {
        match self {
            Signed::Manifest => "manifests",
            Signed::Revocation => "revocations",
            Signed::Artist => "artists",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Signed::Manifest => "manifest",
            Signed::Revocation => "revocation",
            Signed::Artist => "artist",
        }
    }
}

pub(crate) fn store_signed(
    data_dir: &Path,
    kind: Signed,
    name: impl std::fmt::Display,
    bytes: &[u8],
) -> io::Result<()> {
    let name = format!("{name}.{}", kind.extension());
    write_atomic(&data_dir.join(kind.dir()).join(name), bytes)
}

/// Removes a stored message. One that is not there is not an error.
pub(crate) fn remove_signed(
    data_dir: &Path,
    kind: Signed,
    name: impl std::fmt::Display,
) -> io::Result<()> {
    let name = format!("{name}.{}", kind.extension());
    match fs::remove_file(data_dir.join(kind.dir()).join(name)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Every stored message of one kind, with the file it came from. Files that
/// cannot be read are quarantined; whether the contents verify is for the
/// caller to decide (and to quarantine).
pub(crate) fn load_signed(
    data_dir: &Path,
    kind: Signed,
    max_bytes: usize,
    quarantined: &mut Vec<PathBuf>,
) -> io::Result<Vec<(PathBuf, Vec<u8>)>> {
    let mut loaded = Vec::new();
    for path in files_in(&data_dir.join(kind.dir()), kind.extension())? {
        let too_large = fs::metadata(&path).is_ok_and(|meta| meta.len() > max_bytes as u64);
        match fs::read(&path) {
            Ok(bytes) if !too_large => loaded.push((path, bytes)),
            _ => quarantined.push(quarantine(data_dir, &path)?),
        }
    }
    Ok(loaded)
}

fn copy_marker(data_dir: &Path, manifest_hash: Blake3Hash, bitrate: u32) -> PathBuf {
    data_dir
        .join("copies")
        .join(format!("{manifest_hash}-{bitrate}.copy"))
}

/// Records that this node keeps a copy of a manifest at a bitrate. What the
/// copy holds is read back from the blob store; the marker is what makes a
/// copy that holds little or nothing yet survive a restart.
pub(crate) fn mark_copy(
    data_dir: &Path,
    manifest_hash: Blake3Hash,
    bitrate: u32,
) -> io::Result<()> {
    write_atomic(&copy_marker(data_dir, manifest_hash, bitrate), b"")
}

pub(crate) fn unmark_copy(data_dir: &Path, manifest_hash: Blake3Hash, bitrate: u32) {
    fs::remove_file(copy_marker(data_dir, manifest_hash, bitrate)).ok();
}

/// The copies this node keeps. Markers that cannot be understood are
/// removed: they hold no information.
pub(crate) fn marked_copies(data_dir: &Path) -> io::Result<Vec<(Blake3Hash, u32)>> {
    let mut copies = Vec::new();
    for path in files_in(&data_dir.join("copies"), "copy")? {
        let parsed = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.split_once('-'))
            .and_then(|(hash, bitrate)| Some((hash.parse().ok()?, bitrate.parse().ok()?)));
        match parsed {
            Some(copy) => copies.push(copy),
            None => {
                fs::remove_file(&path).ok();
            }
        }
    }
    Ok(copies)
}

/// BLAKE3 hash and size of a file, read in pieces.
/// On an operator's app: the servers it runs, one address to a line.
pub(crate) fn store_operated(data_dir: &Path, servers: &[String]) -> io::Result<()> {
    let text: String = servers.iter().map(|server| format!("{server}\n")).collect();
    write_atomic(&data_dir.join("operated-servers"), text.as_bytes())
}

pub(crate) fn load_operated(data_dir: &Path) -> Vec<String> {
    fs::read_to_string(data_dir.join("operated-servers"))
        .unwrap_or_default()
        .lines()
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

/// The operators' keys, one to a line.
pub(crate) fn store_operators(data_dir: &Path, operators: &[PublicKey]) -> io::Result<()> {
    let text: String = operators.iter().map(|key| format!("{key}\n")).collect();
    write_atomic(&data_dir.join("operators"), text.as_bytes())
}

pub(crate) fn load_operators(data_dir: &Path) -> Vec<PublicKey> {
    fs::read_to_string(data_dir.join("operators"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

/// The invites: the canonical CBOR of
/// `[[token hash, note, quota, expires, artist or empty], …]`.
pub(crate) fn store_invites(data_dir: &Path, invites: &[crate::state::Invite]) -> io::Result<()> {
    use supersonic_core::cbor::Value;
    let invites = invites
        .iter()
        .map(|invite| {
            Value::Array(vec![
                Value::Bytes(invite.hash.as_bytes().to_vec()),
                Value::Text(invite.note.clone()),
                Value::Uint(invite.quota_bytes),
                Value::Uint(invite.expires_at.0),
                Value::Bytes(
                    invite
                        .redeemed_by
                        .map(|artist| artist.as_bytes().to_vec())
                        .unwrap_or_default(),
                ),
            ])
        })
        .collect();
    write_atomic(&data_dir.join("invites"), &Value::Array(invites).encode())
}

/// The invites kept on disk. One that cannot be read is no invite.
pub(crate) fn load_invites(data_dir: &Path) -> Vec<crate::state::Invite> {
    use supersonic_core::cbor::Value;
    use supersonic_core::types::{ArtistId, Blake3Hash, Timestamp};
    let Ok(bytes) = fs::read(data_dir.join("invites")) else {
        return Vec::new();
    };
    let Ok(Value::Array(invites)) = Value::decode(&bytes) else {
        return Vec::new();
    };
    invites
        .iter()
        .filter_map(|invite| {
            let Value::Array(fields) = invite else {
                return None;
            };
            let [Value::Bytes(hash), Value::Text(note), Value::Uint(quota), Value::Uint(expires), Value::Bytes(artist)] =
                fields.as_slice()
            else {
                return None;
            };
            Some(crate::state::Invite {
                hash: Blake3Hash::from_bytes(hash.as_slice().try_into().ok()?),
                note: note.clone(),
                quota_bytes: *quota,
                expires_at: Timestamp(*expires),
                redeemed_by: if artist.is_empty() {
                    None
                } else {
                    Some(ArtistId::from_bytes(artist.as_slice().try_into().ok()?))
                },
            })
        })
        .collect()
}

/// Adds lines to the record of what operators did. Best effort: a log
/// that cannot be written does not stop the server.
pub(crate) fn append_admin_log(data_dir: &Path, lines: &[String]) {
    use std::io::Write;
    if lines.is_empty() {
        return;
    }
    if let Ok(mut file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data_dir.join("admin.log"))
    {
        for line in lines {
            writeln!(file, "{line}").ok();
        }
    }
}

/// What a server says of itself, as kept on disk: the canonical CBOR of
/// `[name, description, contact]`.
pub(crate) fn store_server_profile(
    data_dir: &Path,
    profile: &supersonic_core::feed::ServerProfile,
) -> io::Result<()> {
    use supersonic_core::cbor::Value;
    let bytes = Value::Array(vec![
        Value::Text(profile.name.clone()),
        Value::Text(profile.description.clone()),
        Value::Text(profile.contact.clone()),
    ])
    .encode();
    write_atomic(&data_dir.join("server-profile"), &bytes)
}

/// The profile kept on disk, if there is a valid one.
pub(crate) fn load_server_profile(data_dir: &Path) -> Option<supersonic_core::feed::ServerProfile> {
    use supersonic_core::cbor::Value;
    let bytes = fs::read(data_dir.join("server-profile")).ok()?;
    let Ok(Value::Array(fields)) = Value::decode(&bytes) else {
        return None;
    };
    let [Value::Text(name), Value::Text(description), Value::Text(contact)] = fields.as_slice()
    else {
        return None;
    };
    let profile = supersonic_core::feed::ServerProfile {
        name: name.clone(),
        description: description.clone(),
        contact: contact.clone(),
    };
    profile.valid().then_some(profile)
}

pub(crate) fn hash_file(path: &Path) -> io::Result<(Blake3Hash, u64)> {
    let mut hasher = blake3::Hasher::new();
    let size = io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok((Blake3Hash::from_bytes(*hasher.finalize().as_bytes()), size))
}

/// A track title made safe to use as a file name.
pub(crate) fn file_safe(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(80)
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "untitled".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_become_safe_file_names() {
        assert_eq!(file_safe("Hello"), "Hello");
        assert_eq!(file_safe("a/b\\c:d"), "a_b_c_d");
        assert_eq!(file_safe("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(file_safe(".."), "untitled");
        assert_eq!(file_safe("  "), "untitled");
        assert_eq!(file_safe("line\nbreak"), "line_break");
        assert_eq!(file_safe(&"x".repeat(200)).len(), 80);
    }

    #[test]
    fn seed_hex_round_trips_and_rejects_everything_else() {
        // TEST-ONLY seeds.
        for seed in [[0u8; 32], [0xff; 32], core::array::from_fn(|i| i as u8 * 7)] {
            let hex = seed_to_hex(&seed);
            assert!(hex
                .iter()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
            assert_eq!(*seed_from_hex(&hex[..]).unwrap(), seed);
        }
        let hex = seed_to_hex(&[0xab; 32]);
        let mut with_newline = hex.to_vec();
        with_newline.extend_from_slice(b"\r\n");
        assert_eq!(*seed_from_hex(&with_newline).unwrap(), [0xab; 32]);
        assert_eq!(*seed_from_hex(&b"AB".repeat(32)).unwrap(), [0xab; 32]);
        assert!(seed_from_hex(b"").is_none());
        assert!(seed_from_hex(&hex[..63]).is_none());
        assert!(seed_from_hex(&b"ab".repeat(33)).is_none());
        assert!(seed_from_hex(&b"zz".repeat(32)).is_none());
        assert!(seed_from_hex(&b"+1".repeat(32)).is_none());
        let mut inner_space = hex.to_vec();
        inner_space[10] = b' ';
        assert!(seed_from_hex(&inner_space).is_none());
    }

    #[test]
    fn seed_is_created_once_and_kept_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("node.key");
        let mut quarantined = Vec::new();
        let first = load_or_create_seed(dir.path(), &path, &mut quarantined).unwrap();
        let again = load_or_create_seed(dir.path(), &path, &mut quarantined).unwrap();
        assert_eq!(*again, *first);
        assert_ne!(*first, [0; 32]);
        assert!(quarantined.is_empty());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // No temporary files are left behind.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_key_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("some.key");
        assert!(create_private(&path, b"first").unwrap());
        assert!(!create_private(&path, b"second").unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"first");
    }

    #[test]
    fn a_corrupt_identity_is_quarantined_and_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("node.key");
        fs::write(&path, "not hex").unwrap();
        let mut quarantined = Vec::new();
        let seed = load_or_create_seed(dir.path(), &path, &mut quarantined).unwrap();
        assert_eq!(quarantined, vec![dir.path().join("quarantine/node.key")]);
        assert_eq!(fs::read(&quarantined[0]).unwrap(), b"not hex");
        assert_eq!(*read_seed(&path).unwrap().unwrap(), *seed);
    }

    #[test]
    fn artist_keys_round_trip_and_bad_ones_are_quarantined() {
        let dir = tempfile::tempdir().unwrap();
        // TEST-ONLY key from a fixed public seed.
        let seed = [7u8; 32];
        let public = store_artist_key(dir.path(), &seed).unwrap();
        assert_eq!(store_artist_key(dir.path(), &seed).unwrap(), public);
        assert_eq!(public, SecretKey::from_seed(seed).public());

        let keys_dir = dir.path().join("artist-keys");
        // Garbage, and a valid seed filed under the wrong name.
        fs::write(keys_dir.join("garbage.key"), "hello").unwrap();
        let other = PublicKey::from_bytes([1; 32]);
        fs::write(
            keys_dir.join(format!("{other}.key")),
            &seed_to_hex(&[8; 32])[..],
        )
        .unwrap();

        let mut quarantined = Vec::new();
        let keys = load_artist_keys(dir.path(), &mut quarantined).unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].public(), public);
        assert_eq!(quarantined.len(), 2);
        assert_eq!(files_in(&keys_dir, "key").unwrap().len(), 1);
    }

    #[test]
    fn atomic_writes_replace_whole_files_and_leave_no_temporaries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/file.bin");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two, longer").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two, longer");
        assert_eq!(fs::read_dir(dir.path().join("sub")).unwrap().count(), 1);
    }

    #[test]
    fn copy_markers_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let hash = Blake3Hash::of(b"manifest");
        mark_copy(dir.path(), hash, 128_000).unwrap();
        mark_copy(dir.path(), hash, 64_000).unwrap();
        mark_copy(dir.path(), hash, 64_000).unwrap();
        fs::write(dir.path().join("copies/nonsense.copy"), "").unwrap();
        let mut copies = marked_copies(dir.path()).unwrap();
        copies.sort();
        assert_eq!(copies, vec![(hash, 64_000), (hash, 128_000)]);
        unmark_copy(dir.path(), hash, 64_000);
        assert_eq!(marked_copies(dir.path()).unwrap(), vec![(hash, 128_000)]);
    }

    #[test]
    fn files_are_hashed_without_loading_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data");
        let data = vec![5u8; 200_000];
        fs::write(&path, &data).unwrap();
        assert_eq!(hash_file(&path).unwrap(), (Blake3Hash::of(&data), 200_000));
    }
}
