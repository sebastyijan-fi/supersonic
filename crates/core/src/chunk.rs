//! Chunk-level content verification against a BLAKE3 root.
//!
//! A blob is verified in chunks of [`CHUNK_SIZE`] bytes (the last one may be
//! shorter). Each chunk is a complete subtree of the blob's BLAKE3 hash
//! tree, so it can be checked against the root named in the manifest given
//! the hashes on its path. The root is the plain BLAKE3 hash of the whole
//! blob.
//!
//! The verification itself is done by the `bao-tree` crate, the same code
//! that iroh-blobs uses on the wire, configured for 16 KiB chunk groups. A
//! chunk travels as an **encoded chunk**: the bao encoding of that one chunk
//! group, which is the parent hash pairs on the path from the root followed
//! by the chunk's bytes. This module only wraps bao-tree behind a small,
//! synchronous, in-memory interface. See ADR 0007.
//!
//! An independent implementation on the `blake3` crate's low-level API lives
//! in this module's tests, purely as a cross-check of bao-tree.

use bao_tree::io::outboard::PreOrderMemOutboard;
use bao_tree::io::sync::{encode_ranges_validated, DecodeResponseIter};
use bao_tree::io::{BaoContentItem, DecodeError};
use bao_tree::{BaoTree, BlockSize, ChunkNum, ChunkRanges};

use crate::types::Blake3Hash;

/// The bao chunk-group size: 2^4 BLAKE3 chunks of 1024 bytes.
const BLOCK_SIZE: BlockSize = BlockSize::from_chunk_log(4);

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

/// Why a chunk was not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChunkError {
    /// The blob has no chunk with that index.
    #[error("chunk index out of range")]
    OutOfRange,
    /// The encoded chunk is truncated, too long, or otherwise not the
    /// encoding of that chunk of a blob of that size.
    #[error("encoded chunk is malformed")]
    Malformed,
    /// The data or the hashes on its path do not lead to the expected root.
    #[error("chunk does not match the root hash")]
    HashMismatch,
}

/// The BLAKE3 chunks (1024 bytes each) covered by verification chunk
/// `index`.
fn ranges(index: u64) -> ChunkRanges {
    ChunkRanges::from(ChunkNum(index * 16)..ChunkNum((index + 1) * 16))
}

/// Encodes chunk `index` of `data` for transfer: the hashes on its path
/// followed by its bytes. Returns `None` if there is no such chunk.
///
/// Hashes the whole blob, so it costs one pass over it. Meant for tests,
/// tools and the simulator; the network layer keeps the hash tree on disk.
pub fn encode_chunk(data: &[u8], index: u64) -> Option<Vec<u8>> {
    chunk_len(data.len() as u64, index)?;
    let outboard = PreOrderMemOutboard::create(data, BLOCK_SIZE);
    let mut encoded = Vec::new();
    encode_ranges_validated(data, &outboard, &ranges(index), &mut encoded)
        .expect("encoding complete in-memory data cannot fail");
    Some(encoded)
}

/// Verifies an encoded chunk against the blob's `root` and returns the
/// chunk's bytes.
///
/// `size` must come from the signed manifest. The encoding binds the chunk's
/// bytes and position to the root; it does not by itself prove the total
/// size of the blob, except through the shape of the path to this chunk.
pub fn verify_chunk(
    root: &Blake3Hash,
    size: u64,
    index: u64,
    encoded: &[u8],
) -> Result<Vec<u8>, ChunkError> {
    let expected_len = chunk_len(size, index).ok_or(ChunkError::OutOfRange)?;
    // At most CHUNK_SIZE, which fits any usize.
    let expected_len = usize::try_from(expected_len).map_err(|_| ChunkError::OutOfRange)?;
    let tree = BaoTree::new(size, BLOCK_SIZE);
    let ranges = ranges(index);
    let mut reader = encoded;
    let mut data = Vec::with_capacity(expected_len);
    let root = blake3::Hash::from_bytes(*root.as_bytes());
    for item in DecodeResponseIter::new(root, tree, &mut reader, &ranges) {
        match item {
            Ok(BaoContentItem::Leaf(leaf)) => data.extend_from_slice(&leaf.data),
            Ok(BaoContentItem::Parent(_)) => {}
            Err(DecodeError::ParentHashMismatch(_) | DecodeError::LeafHashMismatch(_)) => {
                return Err(ChunkError::HashMismatch)
            }
            Err(_) => return Err(ChunkError::Malformed),
        }
    }
    if !reader.is_empty() || data.len() != expected_len {
        return Err(ChunkError::Malformed);
    }
    Ok(data)
}

#[cfg(test)]
pub(crate) mod reference {
    //! An independent chunk verifier built directly on the `blake3` crate's
    //! low-level tree API. TEST ONLY: it exists to cross-check bao-tree, so
    //! that a bug in either shows up as a disagreement.

    use blake3::hazmat::{self, HasherExt, Mode};

    use super::{chunk_len, CHUNK_SIZE};
    use crate::types::Blake3Hash;

    /// Why the reference verifier rejected a chunk.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum ChunkError {
        OutOfRange,
        WrongLength,
        MalformedProof,
        HashMismatch,
    }

    /// The sibling subtree hashes on the path from the root down to one chunk,
    /// root end first. Empty for a blob that fits in a single chunk.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct ChunkProof(pub(crate) Vec<[u8; 32]>);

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
    pub(crate) fn prove_chunk(data: &[u8], index: u64) -> Option<ChunkProof> {
        let size = data.len() as u64;
        chunk_len(size, index)?;
        let siblings = path(size, index)
            .map(|(_, offset, len)| {
                subtree_cv(offset, &data[offset as usize..(offset + len) as usize])
            })
            .collect();
        Some(ChunkProof(siblings))
    }

    /// Verifies that `data` is chunk `index` of the blob with the given `root`
    /// and `size`.
    ///
    /// `size` must come from the signed manifest. The proof binds the chunk's
    /// bytes and position to the root; it does not by itself prove the total
    /// size of the blob, except through the shape of the path to this chunk.
    pub(crate) fn verify_chunk(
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
}

#[cfg(test)]
mod tests {
    use super::reference;
    use super::*;
    use proptest::prelude::*;

    /// Deterministic pseudo-random blob contents.
    fn blob(size: usize, seed: u8) -> Vec<u8> {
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
                let encoded = encode_chunk(&data, index).unwrap();
                assert_eq!(
                    verify_chunk(&root, size as u64, index, &encoded).as_deref(),
                    Ok(chunk_of(&data, index)),
                    "size {size} chunk {index}"
                );
            }
            assert_eq!(encode_chunk(&data, chunk_count(size as u64)), None);
        }
    }

    #[test]
    fn every_single_bit_flip_in_an_encoded_chunk_is_rejected() {
        // Covers the chunk's bytes and every hash on its path.
        for &size in &[1, C, C + 1, 5 * C + 777] {
            let data = blob(size, 2);
            let root = blob_root(&data);
            for index in 0..chunk_count(size as u64) {
                let encoded = encode_chunk(&data, index).unwrap();
                let step = (encoded.len() / 97).max(1);
                for position in (0..encoded.len()).step_by(step) {
                    let mut bad = encoded.clone();
                    bad[position] ^= 0x01;
                    assert_eq!(
                        verify_chunk(&root, size as u64, index, &bad),
                        Err(ChunkError::HashMismatch),
                        "size {size} chunk {index} byte {position}"
                    );
                }
            }
        }
    }

    #[test]
    fn wrong_root_size_position_or_framing_is_rejected() {
        let size = 5 * C + 777;
        let data = blob(size, 3);
        let root = blob_root(&data);
        let index = 2;
        let encoded = encode_chunk(&data, index).unwrap();

        let wrong_root = blob_root(&blob(size, 4));
        assert_eq!(
            verify_chunk(&wrong_root, size as u64, index, &encoded),
            Err(ChunkError::HashMismatch)
        );
        // A valid chunk presented at a different position.
        assert_eq!(
            verify_chunk(&root, size as u64, index + 1, &encoded),
            Err(ChunkError::HashMismatch)
        );
        // A valid chunk of another blob.
        let other = encode_chunk(&blob(size, 4), index).unwrap();
        assert_eq!(
            verify_chunk(&root, size as u64, index, &other),
            Err(ChunkError::HashMismatch)
        );
        assert_eq!(
            verify_chunk(&root, size as u64, 6, &encoded),
            Err(ChunkError::OutOfRange)
        );
        // Truncated and extended encodings.
        assert_eq!(
            verify_chunk(&root, size as u64, index, &encoded[..encoded.len() - 1]),
            Err(ChunkError::Malformed)
        );
        assert_eq!(
            verify_chunk(&root, size as u64, index, &encoded[..40]),
            Err(ChunkError::Malformed)
        );
        let mut extended = encoded.clone();
        extended.push(0);
        assert_eq!(
            verify_chunk(&root, size as u64, index, &extended),
            Err(ChunkError::Malformed)
        );
        // Claiming a blob size that puts the chunk at a different depth.
        assert!(verify_chunk(&root, (3 * C) as u64, index, &encoded).is_err());
        assert!(verify_chunk(&root, (40 * C) as u64, index, &encoded).is_err());
    }

    /// bao-tree and the independent reference verifier must agree: same
    /// root, same chunks accepted, same tampering rejected.
    #[test]
    fn bao_tree_agrees_with_the_reference_verifier() {
        for &size in SIZES {
            let data = blob(size, 5);
            let root = blob_root(&data);
            for index in 0..chunk_count(size as u64) {
                let chunk = chunk_of(&data, index);
                let proof = reference::prove_chunk(&data, index).unwrap();
                assert_eq!(
                    reference::verify_chunk(&root, size as u64, index, chunk, &proof),
                    Ok(())
                );
                let encoded = encode_chunk(&data, index).unwrap();
                let verified = verify_chunk(&root, size as u64, index, &encoded).unwrap();
                assert_eq!(verified, chunk);

                // The bytes bao-tree hands back also satisfy the reference.
                assert_eq!(
                    reference::verify_chunk(&root, size as u64, index, &verified, &proof),
                    Ok(())
                );
                // Tampered data is rejected by both.
                let mut bad = chunk.to_vec();
                bad[chunk.len() / 2] ^= 0x40;
                assert_eq!(
                    reference::verify_chunk(&root, size as u64, index, &bad, &proof),
                    Err(reference::ChunkError::HashMismatch)
                );
                let mut bad_encoded = encoded.clone();
                let position = encoded.len() - chunk.len() + chunk.len() / 2;
                bad_encoded[position] ^= 0x40;
                assert_eq!(
                    verify_chunk(&root, size as u64, index, &bad_encoded),
                    Err(ChunkError::HashMismatch)
                );
            }
        }
    }

    #[test]
    fn reference_verifier_rejects_bad_proofs() {
        let size = 5 * C + 777;
        let data = blob(size, 3);
        let root = blob_root(&data);
        let chunk = chunk_of(&data, 2);
        let proof = reference::prove_chunk(&data, 2).unwrap();
        for level in 0..proof.0.len() {
            let mut bad = proof.clone();
            bad.0[level][0] ^= 1;
            assert_eq!(
                reference::verify_chunk(&root, size as u64, 2, chunk, &bad),
                Err(reference::ChunkError::HashMismatch)
            );
        }
        let mut short = proof.clone();
        short.0.pop();
        assert_eq!(
            reference::verify_chunk(&root, size as u64, 2, chunk, &short),
            Err(reference::ChunkError::MalformedProof)
        );
        assert_eq!(
            reference::verify_chunk(&root, size as u64, 2, &chunk[1..], &proof),
            Err(reference::ChunkError::WrongLength)
        );
        assert_eq!(
            reference::verify_chunk(&root, size as u64, 6, chunk, &proof),
            Err(reference::ChunkError::OutOfRange)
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
            let encoded = encode_chunk(&data, index).unwrap();
            let verified = verify_chunk(&root, size as u64, index, &encoded);
            prop_assert_eq!(verified.as_deref(), Ok(chunk));

            // Any change anywhere in the encoding is rejected.
            let mut bad = encoded.clone();
            let position = position.index(bad.len());
            bad[position] ^= xor;
            prop_assert_eq!(
                verify_chunk(&root, size as u64, index, &bad),
                Err(ChunkError::HashMismatch)
            );

            // And the reference verifier agrees on the genuine chunk.
            let proof = reference::prove_chunk(&data, index).unwrap();
            prop_assert_eq!(
                reference::verify_chunk(&root, size as u64, index, chunk, &proof),
                Ok(())
            );
        }
    }
}
