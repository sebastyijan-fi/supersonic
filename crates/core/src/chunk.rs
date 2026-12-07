//! Chunk-level content verification against a BLAKE3 root.
//!
//! A blob is verified in chunks of [`CHUNK_SIZE`] bytes (the last one may be
//! shorter). Each chunk is a complete subtree of the blob's BLAKE3 hash
//! tree, so a chunk can be checked against the root named in the manifest
//! given only the hashes of the sibling subtrees on its path: a
//! [`ChunkProof`]. The root is the plain BLAKE3 hash of the whole blob.
//!
//! This is the same construction as BLAKE3 verified streaming (bao) with
//! 16 KiB chunk groups. On the wire, transfer and proofs are handled by the
//! network layer; this module is the pure reference check that the state
//! machines and the simulator can rely on. See ADR 0007.

use blake3::hazmat::{self, HasherExt, Mode};

use crate::types::Blake3Hash;

/// Size of a verification chunk in bytes: 16 BLAKE3 chunks.
pub const CHUNK_SIZE: u64 = 16 * 1024;

/// Number of chunks in a blob of `size` bytes.
pub const fn chunk_count(size: u64) -> u64 {
    size.div_ceil(CHUNK_SIZE)
}

/// Length in bytes of chunk `index` of a blob of `size` bytes, or `None` if
/// the blob has no such chunk.
pub const fn chunk_len(size: u64, index: u64) -> Option<u64> {
    if index >= chunk_count(size) {
        return None;
    }
    let start = index * CHUNK_SIZE;
    let remaining = size - start;
    Some(if remaining < CHUNK_SIZE {
        remaining
    } else {
        CHUNK_SIZE
    })
}

/// The BLAKE3 root of a whole blob, as stored in a manifest rendition.
pub fn blob_root(data: &[u8]) -> Blake3Hash {
    Blake3Hash::of(data)
}

/// The sibling subtree hashes on the path from the root down to one chunk,
/// root end first. Empty for a blob that fits in a single chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkProof(pub Vec<[u8; 32]>);

/// Why a chunk was not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChunkError {
    /// The blob has no chunk with that index.
    #[error("chunk index out of range")]
    OutOfRange,
    /// The data is not the length that chunk must have.
    #[error("chunk has the wrong length")]
    WrongLength,
    /// The proof has the wrong number of hashes for this blob and chunk.
    #[error("proof has the wrong shape")]
    MalformedProof,
    /// The data and proof do not hash to the expected root.
    #[error("chunk does not match the root hash")]
    HashMismatch,
}

/// For each level from the root down to chunk `index`, whether the chunk is
/// in the left subtree. `size` must be nonzero and `index` in range.
fn path(size: u64, index: u64) -> impl Iterator<Item = (bool, u64, u64)> {
    // Yields (target_is_left, sibling_offset, sibling_len).
    let target = index * CHUNK_SIZE;
    let mut offset = 0;
    let mut len = size;
    std::iter::from_fn(move || {
        if len <= CHUNK_SIZE {
            return None;
        }
        // Always a multiple of CHUNK_SIZE here, so subtrees stay aligned to
        // chunk boundaries all the way down.
        let left = hazmat::left_subtree_len(len);
        if target < offset + left {
            let sibling = (true, offset + left, len - left);
            len = left;
            Some(sibling)
        } else {
            let sibling = (false, offset, left);
            offset += left;
            len -= left;
            Some(sibling)
        }
    })
}

/// Chaining value of the subtree that starts `offset` bytes into a blob.
fn subtree_cv(offset: u64, data: &[u8]) -> [u8; 32] {
    blake3::Hasher::new()
        .set_input_offset(offset)
        .update(data)
        .finalize_non_root()
}

/// Builds the proof for chunk `index` of `data`. Returns `None` if there is
/// no such chunk.
///
/// Rehashes the sibling subtrees, so it costs about one pass over the blob.
/// Meant for origins, tests and the simulator, not for the transfer path.
pub fn prove_chunk(data: &[u8], index: u64) -> Option<ChunkProof> {
    let size = data.len() as u64;
    chunk_len(size, index)?;
    let siblings = path(size, index)
        .map(|(_, offset, len)| subtree_cv(offset, &data[offset as usize..(offset + len) as usize]))
        .collect();
    Some(ChunkProof(siblings))
}

/// Verifies that `data` is chunk `index` of the blob with the given `root`
/// and `size`.
///
/// `size` must come from the signed manifest. The proof binds the chunk's
/// bytes and position to the root; it does not by itself prove the total
/// size of the blob, except through the shape of the path to this chunk.
pub fn verify_chunk(
    root: &Blake3Hash,
    size: u64,
    index: u64,
    data: &[u8],
    proof: &ChunkProof,
) -> Result<(), ChunkError> {
    let expected_len = chunk_len(size, index).ok_or(ChunkError::OutOfRange)?;
    if data.len() as u64 != expected_len {
        return Err(ChunkError::WrongLength);
    }
    let directions: Vec<bool> = path(size, index).map(|(is_left, _, _)| is_left).collect();
    if proof.0.len() != directions.len() {
        return Err(ChunkError::MalformedProof);
    }
    let computed = if directions.is_empty() {
        // The whole blob is this one chunk.
        blake3::hash(data)
    } else {
        let ordered = |cv: [u8; 32], level: usize| {
            if directions[level] {
                (cv, proof.0[level])
            } else {
                (proof.0[level], cv)
            }
        };
        let mut cv = subtree_cv(index * CHUNK_SIZE, data);
        for level in (1..directions.len()).rev() {
            let (left, right) = ordered(cv, level);
            cv = hazmat::merge_subtrees_non_root(&left, &right, Mode::Hash);
        }
        let (left, right) = ordered(cv, 0);
        hazmat::merge_subtrees_root(&left, &right, Mode::Hash)
    };
    // `blake3::Hash` equality is constant-time.
    if computed == blake3::Hash::from_bytes(*root.as_bytes()) {
        Ok(())
    } else {
        Err(ChunkError::HashMismatch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Deterministic pseudo-random blob contents.
    pub(crate) fn blob(size: usize, seed: u8) -> Vec<u8> {
        let mut data = vec![0u8; size];
        blake3::Hasher::new()
            .update(&[seed])
            .finalize_xof()
            .fill(&mut data);
        data
    }

    fn chunk_of(data: &[u8], index: u64) -> &[u8] {
        let start = (index * CHUNK_SIZE) as usize;
        let len = chunk_len(data.len() as u64, index).unwrap() as usize;
        &data[start..start + len]
    }

    const C: usize = CHUNK_SIZE as usize;
    const SIZES: &[usize] = &[
        1,
        1023,
        1024,
        1025,
        C - 1,
        C,
        C + 1,
        2 * C,
        2 * C + 1,
        3 * C,
        5 * C + 777,
        8 * C,
        13 * C + 1,
    ];

    #[test]
    fn chunk_geometry() {
        assert_eq!(chunk_count(0), 0);
        assert_eq!(chunk_count(1), 1);
        assert_eq!(chunk_count(CHUNK_SIZE), 1);
        assert_eq!(chunk_count(CHUNK_SIZE + 1), 2);
        assert_eq!(chunk_len(0, 0), None);
        assert_eq!(chunk_len(CHUNK_SIZE + 1, 0), Some(CHUNK_SIZE));
        assert_eq!(chunk_len(CHUNK_SIZE + 1, 1), Some(1));
        assert_eq!(chunk_len(CHUNK_SIZE + 1, 2), None);
    }

    #[test]
    fn every_chunk_of_every_size_verifies() {
        for &size in SIZES {
            let data = blob(size, 1);
            let root = blob_root(&data);
            for index in 0..chunk_count(size as u64) {
                let proof = prove_chunk(&data, index).unwrap();
                assert_eq!(
                    verify_chunk(&root, size as u64, index, chunk_of(&data, index), &proof),
                    Ok(()),
                    "size {size} chunk {index}"
                );
            }
            assert_eq!(prove_chunk(&data, chunk_count(size as u64)), None);
        }
    }

    #[test]
    fn tampered_chunk_is_rejected() {
        for &size in SIZES {
            let data = blob(size, 2);
            let root = blob_root(&data);
            for index in 0..chunk_count(size as u64) {
                let proof = prove_chunk(&data, index).unwrap();
                let good = chunk_of(&data, index);
                // Flip one bit at the start, middle and end of the chunk.
                for position in [0, good.len() / 2, good.len() - 1] {
                    let mut bad = good.to_vec();
                    bad[position] ^= 0x01;
                    assert_eq!(
                        verify_chunk(&root, size as u64, index, &bad, &proof),
                        Err(ChunkError::HashMismatch),
                        "size {size} chunk {index} byte {position}"
                    );
                }
            }
        }
    }

    #[test]
    fn tampered_proof_root_size_or_position_is_rejected() {
        let size = 5 * C + 777;
        let data = blob(size, 3);
        let root = blob_root(&data);
        let index = 2;
        let chunk = chunk_of(&data, index);
        let proof = prove_chunk(&data, index).unwrap();
        assert!(proof.0.len() >= 2);

        for level in 0..proof.0.len() {
            let mut bad = proof.clone();
            bad.0[level][0] ^= 1;
            assert_eq!(
                verify_chunk(&root, size as u64, index, chunk, &bad),
                Err(ChunkError::HashMismatch)
            );
        }

        let mut short = proof.clone();
        short.0.pop();
        assert_eq!(
            verify_chunk(&root, size as u64, index, chunk, &short),
            Err(ChunkError::MalformedProof)
        );
        let mut long = proof.clone();
        long.0.push([0; 32]);
        assert_eq!(
            verify_chunk(&root, size as u64, index, chunk, &long),
            Err(ChunkError::MalformedProof)
        );

        let wrong_root = blob_root(&blob(size, 4));
        assert_eq!(
            verify_chunk(&wrong_root, size as u64, index, chunk, &proof),
            Err(ChunkError::HashMismatch)
        );

        // A valid chunk presented at a different position.
        assert_eq!(
            verify_chunk(&root, size as u64, index + 1, chunk, &proof),
            Err(ChunkError::HashMismatch)
        );
        // A valid chunk of another blob.
        let other = blob(size, 4);
        assert_eq!(
            verify_chunk(&root, size as u64, index, chunk_of(&other, index), &proof),
            Err(ChunkError::HashMismatch)
        );

        assert_eq!(
            verify_chunk(&root, size as u64, index, &chunk[1..], &proof),
            Err(ChunkError::WrongLength)
        );
        assert_eq!(
            verify_chunk(&root, size as u64, 6, chunk, &proof),
            Err(ChunkError::OutOfRange)
        );
        // Claiming a blob size that puts the chunk at a different depth.
        assert_eq!(
            verify_chunk(&root, (3 * C) as u64, index, chunk, &proof),
            Err(ChunkError::MalformedProof)
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        #[test]
        fn random_blobs_verify_and_reject_tampering(
            size in 1usize..(12 * C),
            seed in any::<u8>(),
            index in any::<proptest::sample::Index>(),
            position in any::<proptest::sample::Index>(),
            xor in 1u8..,
        ) {
            let data = blob(size, seed);
            let root = blob_root(&data);
            let index = index.index(chunk_count(size as u64) as usize) as u64;
            let chunk = chunk_of(&data, index);
            let proof = prove_chunk(&data, index).unwrap();
            prop_assert_eq!(verify_chunk(&root, size as u64, index, chunk, &proof), Ok(()));

            let mut bad = chunk.to_vec();
            let position = position.index(bad.len());
            bad[position] ^= xor;
            prop_assert_eq!(
                verify_chunk(&root, size as u64, index, &bad, &proof),
                Err(ChunkError::HashMismatch)
            );
        }
    }
}
