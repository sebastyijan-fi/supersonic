//! Files in the node's data directory, other than the blob store.
//!
//! ```text
//! <data_dir>/
//!   node.key            network identity seed (hex), created on first start
//!   artist-keys/<pubkey>.key   artist signing key seeds (hex)
//!   manifests/<hash>.manifest  signed manifests, canonical CBOR
//!   blobs/              the transport's blob store
//! ```
//!
//! Key files are created readable by the owner only.

use std::io::Write;
use std::path::{Path, PathBuf};

use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::SignedManifest;
use supersonic_core::types::{Blake3Hash, PublicKey};

use crate::NodeError;

fn write_private(path: &Path, contents: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(contents.as_bytes())
}

fn read_seed(path: &Path) -> Result<[u8; 32], NodeError> {
    // A seed has the same shape as a BLAKE3 hash: 32 bytes of hex.
    std::fs::read_to_string(path)?
        .trim()
        .parse::<Blake3Hash>()
        .map(|seed| *seed.as_bytes())
        .map_err(|_| NodeError::BadKeyFile(path.to_owned()))
}

fn hex(seed: &[u8; 32]) -> String {
    Blake3Hash::from_bytes(*seed).to_string()
}

/// Fresh key material from the operating system.
pub fn random_seed() -> [u8; 32] {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).expect("the operating system provides randomness");
    seed
}

pub(crate) fn load_or_create_seed(path: &Path) -> Result<[u8; 32], NodeError> {
    if path.exists() {
        return read_seed(path);
    }
    let seed = random_seed();
    write_private(path, &hex(&seed))?;
    Ok(seed)
}

pub(crate) fn store_artist_key(
    data_dir: &Path,
    seed: &[u8; 32],
    public: &PublicKey,
) -> Result<(), NodeError> {
    let dir = data_dir.join("artist-keys");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{public}.key"));
    if !path.exists() {
        write_private(&path, &hex(seed))?;
    }
    Ok(())
}

fn files_in(dir: &Path, extension: &str) -> Result<Vec<PathBuf>, NodeError> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == extension))
        .collect();
    paths.sort();
    Ok(paths)
}

pub(crate) fn load_artist_keys(data_dir: &Path) -> Result<Vec<SecretKey>, NodeError> {
    files_in(&data_dir.join("artist-keys"), "key")?
        .iter()
        .map(|path| read_seed(path).map(SecretKey::from_seed))
        .collect()
}

pub(crate) fn store_manifest(data_dir: &Path, manifest: &SignedManifest) -> Result<(), NodeError> {
    let dir = data_dir.join("manifests");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join(format!("{}.manifest", manifest.hash())),
        manifest.as_bytes(),
    )?;
    Ok(())
}

pub(crate) fn load_manifests(data_dir: &Path) -> Result<Vec<Vec<u8>>, NodeError> {
    files_in(&data_dir.join("manifests"), "manifest")?
        .iter()
        .map(|path| std::fs::read(path).map_err(NodeError::from))
        .collect()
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
    fn seed_is_created_once_and_kept_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("node.key");
        let first = load_or_create_seed(&path).unwrap();
        assert_eq!(load_or_create_seed(&path).unwrap(), first);
        assert_ne!(first, [0; 32]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::write(&path, "not hex").unwrap();
        assert!(matches!(
            load_or_create_seed(&path),
            Err(NodeError::BadKeyFile(_))
        ));
    }

    #[test]
    fn artist_keys_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        // TEST-ONLY key from a fixed public seed.
        let seed = [7u8; 32];
        let public = SecretKey::from_seed(seed).public();
        store_artist_key(dir.path(), &seed, &public).unwrap();
        store_artist_key(dir.path(), &seed, &public).unwrap();
        let keys = load_artist_keys(dir.path()).unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].public(), public);
    }
}
