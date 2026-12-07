//! A small canonical CBOR codec.
//!
//! Implements exactly the subset of CBOR (RFC 8949) that Supersonic messages
//! use, in the core deterministic encoding (RFC 8949 section 4.2.1):
//!
//! - unsigned and negative integers, byte strings, text strings, arrays, and
//!   maps whose keys are unsigned integers;
//! - every length and integer in its shortest form;
//! - map keys strictly ascending (which for unsigned keys is the bytewise
//!   order of their encodings), so no duplicates;
//! - no indefinite lengths, tags, floats or simple values.
//!
//! The decoder is as strict as the encoder: any input that is not the one
//! canonical encoding of a value is rejected. So for every byte string `b`,
//! `decode(b) == Ok(v)` implies `encode(v) == b`. Signatures rely on this.
//! See ADR 0002.

use std::collections::BTreeMap;

/// Maximum nesting depth the decoder accepts.
pub const MAX_DEPTH: usize = 8;

/// Most array slots reserved up front on the word of a length header. The
/// header is checked against the input that remains, but a slot is many
/// times larger than the one byte an item needs, and nested arrays can each
/// make the claim again. Beyond this the array grows as items really arrive.
const MAX_PREALLOCATED_ITEMS: usize = 256;

/// A CBOR data item in the supported subset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// An unsigned integer (major type 0).
    Uint(u64),
    /// A negative integer (major type 1), holding `n` for the value `-1 - n`.
    Neg(u64),
    /// A byte string (major type 2).
    Bytes(Vec<u8>),
    /// A UTF-8 text string (major type 3).
    Text(String),
    /// An array (major type 4).
    Array(Vec<Value>),
    /// A map with unsigned integer keys (major type 5).
    Map(BTreeMap<u64, Value>),
}

/// Why a byte string is not a canonical encoding in the supported subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CborError {
    /// The input ended in the middle of an item.
    #[error("unexpected end of input")]
    UnexpectedEnd,
    /// Bytes remain after the top-level item.
    #[error("trailing bytes after the top-level item")]
    TrailingBytes,
    /// An integer or length was not in its shortest form.
    #[error("integer or length not in shortest form")]
    NonShortestInt,
    /// An indefinite-length item or a reserved encoding.
    #[error("indefinite-length or reserved encoding")]
    IndefiniteOrReserved,
    /// A tag, float or simple value.
    #[error("unsupported CBOR type (tag, float or simple value)")]
    UnsupportedType,
    /// A map key that is not an unsigned integer.
    #[error("map key is not an unsigned integer")]
    NonUintKey,
    /// Map keys not strictly ascending (unsorted or duplicated).
    #[error("map keys not strictly ascending")]
    UnsortedKeys,
    /// A text string that is not valid UTF-8.
    #[error("text string is not valid UTF-8")]
    InvalidUtf8,
    /// A declared length larger than the remaining input.
    #[error("declared length exceeds input")]
    LengthExceedsInput,
    /// Nesting deeper than [`MAX_DEPTH`].
    #[error("nesting too deep")]
    TooDeep,
}

impl Value {
    /// The value for a signed integer.
    pub fn from_i64(n: i64) -> Self {
        if n >= 0 {
            Value::Uint(n as u64)
        } else {
            // -1 - n == !n in two's complement.
            Value::Neg(!(n as u64))
        }
    }

    /// The integer as an `i64`, if this is an integer that fits.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Uint(n) => i64::try_from(*n).ok(),
            Value::Neg(n) => i64::try_from(*n).ok().map(|n| -1 - n),
            _ => None,
        }
    }

    /// The canonical encoding of this value.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        out
    }

    fn encode_into(&self, out: &mut Vec<u8>) {
        match self {
            Value::Uint(n) => write_head(out, 0, *n),
            Value::Neg(n) => write_head(out, 1, *n),
            Value::Bytes(bytes) => {
                write_head(out, 2, bytes.len() as u64);
                out.extend_from_slice(bytes);
            }
            Value::Text(text) => {
                write_head(out, 3, text.len() as u64);
                out.extend_from_slice(text.as_bytes());
            }
            Value::Array(items) => {
                write_head(out, 4, items.len() as u64);
                for item in items {
                    item.encode_into(out);
                }
            }
            Value::Map(entries) => {
                write_head(out, 5, entries.len() as u64);
                // BTreeMap iterates in ascending key order, which is the
                // canonical order for unsigned integer keys.
                for (key, value) in entries {
                    write_head(out, 0, *key);
                    value.encode_into(out);
                }
            }
        }
    }

    /// Decodes `bytes`, accepting only the canonical encoding of a single
    /// value in the supported subset.
    pub fn decode(bytes: &[u8]) -> Result<Value, CborError> {
        let mut reader = Reader { buf: bytes, pos: 0 };
        let value = reader.value(0)?;
        if reader.pos != bytes.len() {
            return Err(CborError::TrailingBytes);
        }
        Ok(value)
    }
}

fn write_head(out: &mut Vec<u8>, major: u8, n: u64) {
    let major = major << 5;
    if n < 24 {
        out.push(major | n as u8);
    } else if n <= 0xff {
        out.push(major | 24);
        out.push(n as u8);
    } else if n <= 0xffff {
        out.push(major | 25);
        out.extend_from_slice(&(n as u16).to_be_bytes());
    } else if n <= 0xffff_ffff {
        out.push(major | 26);
        out.extend_from_slice(&(n as u32).to_be_bytes());
    } else {
        out.push(major | 27);
        out.extend_from_slice(&n.to_be_bytes());
    }
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], CborError> {
        if n > self.remaining() {
            return Err(CborError::UnexpectedEnd);
        }
        let slice = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    /// Reads an item head: the major type and its argument.
    fn head(&mut self) -> Result<(u8, u64), CborError> {
        let first = self.take(1)?[0];
        let major = first >> 5;
        let info = first & 0x1f;
        if major >= 6 {
            return Err(CborError::UnsupportedType);
        }
        let (width, min) = match info {
            0..=23 => return Ok((major, u64::from(info))),
            24 => (1, 24),
            25 => (2, 0x100),
            26 => (4, 0x1_0000),
            27 => (8, 0x1_0000_0000),
            _ => return Err(CborError::IndefiniteOrReserved),
        };
        let mut be = [0u8; 8];
        be[8 - width..].copy_from_slice(self.take(width)?);
        let n = u64::from_be_bytes(be);
        if n < min {
            return Err(CborError::NonShortestInt);
        }
        Ok((major, n))
    }

    /// Converts a declared byte length or item count to `usize`, rejecting it
    /// if the input cannot possibly hold that much (every item is at least
    /// one byte). This bounds allocation by the input size.
    fn bounded_len(&self, n: u64) -> Result<usize, CborError> {
        match usize::try_from(n) {
            Ok(n) if n <= self.remaining() => Ok(n),
            _ => Err(CborError::LengthExceedsInput),
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, CborError> {
        if depth > MAX_DEPTH {
            return Err(CborError::TooDeep);
        }
        let (major, n) = self.head()?;
        match major {
            0 => Ok(Value::Uint(n)),
            1 => Ok(Value::Neg(n)),
            2 => {
                let len = self.bounded_len(n)?;
                Ok(Value::Bytes(self.take(len)?.to_vec()))
            }
            3 => {
                let len = self.bounded_len(n)?;
                let text =
                    std::str::from_utf8(self.take(len)?).map_err(|_| CborError::InvalidUtf8)?;
                Ok(Value::Text(text.to_owned()))
            }
            4 => {
                let len = self.bounded_len(n)?;
                let mut items = Vec::with_capacity(len.min(MAX_PREALLOCATED_ITEMS));
                for _ in 0..len {
                    items.push(self.value(depth + 1)?);
                }
                Ok(Value::Array(items))
            }
            5 => {
                let len = self.bounded_len(n)?;
                let mut entries = BTreeMap::new();
                let mut previous: Option<u64> = None;
                for _ in 0..len {
                    let (key_major, key) = self.head()?;
                    if key_major != 0 {
                        return Err(CborError::NonUintKey);
                    }
                    if previous.is_some_and(|previous| key <= previous) {
                        return Err(CborError::UnsortedKeys);
                    }
                    previous = Some(key);
                    entries.insert(key, self.value(depth + 1)?);
                }
                Ok(Value::Map(entries))
            }
            _ => unreachable!("head() rejects major types 6 and 7"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn arb_value() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            any::<u64>().prop_map(Value::Uint),
            any::<u64>().prop_map(Value::Neg),
            // Bias towards the encoding-width boundaries.
            prop_oneof![
                Just(23u64),
                Just(24),
                Just(255),
                Just(256),
                Just(65535),
                Just(65536)
            ]
            .prop_map(Value::Uint),
            proptest::collection::vec(any::<u8>(), 0..40).prop_map(Value::Bytes),
            ".{0,20}".prop_map(Value::Text),
        ];
        leaf.prop_recursive(4, 48, 6, |inner| {
            prop_oneof![
                proptest::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
                proptest::collection::btree_map(any::<u64>(), inner, 0..6).prop_map(Value::Map),
            ]
        })
    }

    #[test]
    fn rfc8949_examples() {
        // From RFC 8949 appendix A.
        let cases: &[(Value, &[u8])] = &[
            (Value::Uint(0), &[0x00]),
            (Value::Uint(23), &[0x17]),
            (Value::Uint(24), &[0x18, 0x18]),
            (Value::Uint(1000), &[0x19, 0x03, 0xe8]),
            (Value::Uint(1_000_000), &[0x1a, 0x00, 0x0f, 0x42, 0x40]),
            (
                Value::Uint(u64::MAX),
                &[0x1b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            ),
            (Value::from_i64(-1), &[0x20]),
            (Value::from_i64(-100), &[0x38, 0x63]),
            (Value::from_i64(-1000), &[0x39, 0x03, 0xe7]),
            (Value::Bytes(vec![1, 2, 3, 4]), &[0x44, 1, 2, 3, 4]),
            (Value::Text("IETF".into()), &[0x64, 0x49, 0x45, 0x54, 0x46]),
            (
                Value::Array(vec![Value::Uint(1), Value::Uint(2), Value::Uint(3)]),
                &[0x83, 1, 2, 3],
            ),
            (
                Value::Map(BTreeMap::from([(1, Value::Uint(2)), (3, Value::Uint(4))])),
                &[0xa2, 1, 2, 3, 4],
            ),
        ];
        for (value, bytes) in cases {
            assert_eq!(value.encode(), *bytes);
            assert_eq!(Value::decode(bytes).as_ref(), Ok(value));
        }
    }

    #[test]
    fn rejects_non_canonical_and_unsupported() {
        let cases: &[(&[u8], CborError)] = &[
            (&[], CborError::UnexpectedEnd),
            (&[0x18], CborError::UnexpectedEnd),
            (&[0x00, 0x00], CborError::TrailingBytes),
            (&[0x18, 0x17], CborError::NonShortestInt),
            (&[0x19, 0x00, 0xff], CborError::NonShortestInt),
            (&[0x1a, 0x00, 0x00, 0xff, 0xff], CborError::NonShortestInt),
            (
                &[0x1b, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff],
                CborError::NonShortestInt,
            ),
            (&[0x58, 0x01, 0xaa], CborError::NonShortestInt),
            (&[0x5f, 0x41, 0x00, 0xff], CborError::IndefiniteOrReserved),
            (&[0x9f, 0xff], CborError::IndefiniteOrReserved),
            (&[0x1c], CborError::IndefiniteOrReserved),
            (&[0xc0, 0x00], CborError::UnsupportedType),
            (&[0xf5], CborError::UnsupportedType),
            (&[0xf9, 0x3c, 0x00], CborError::UnsupportedType),
            (&[0xa1, 0x61, 0x61, 0x00], CborError::NonUintKey),
            (&[0xa2, 0x02, 0x00, 0x01, 0x00], CborError::UnsortedKeys),
            (&[0xa2, 0x01, 0x00, 0x01, 0x00], CborError::UnsortedKeys),
            (&[0x62, 0xff, 0xfe], CborError::InvalidUtf8),
            (&[0x44, 0x00], CborError::LengthExceedsInput),
            (
                &[0x9a, 0xff, 0xff, 0xff, 0xff],
                CborError::LengthExceedsInput,
            ),
        ];
        for (bytes, error) in cases {
            assert_eq!(Value::decode(bytes), Err(*error), "input {bytes:02x?}");
        }
    }

    #[test]
    fn rejects_deep_nesting() {
        let mut bytes = vec![0x81; MAX_DEPTH + 1];
        bytes.push(0x00);
        assert_eq!(Value::decode(&bytes), Err(CborError::TooDeep));
        assert!(Value::decode(&bytes[1..]).is_ok());
    }

    #[test]
    fn signed_integers_round_trip() {
        for n in [0, 1, -1, 23, -24, -25, 6000, -6000, i64::MAX, i64::MIN] {
            assert_eq!(Value::from_i64(n).as_i64(), Some(n));
        }
        assert_eq!(Value::Uint(u64::MAX).as_i64(), None);
        assert_eq!(Value::Neg(u64::MAX).as_i64(), None);
    }

    proptest! {
        #[test]
        fn encode_then_decode_is_identity(value in arb_value()) {
            prop_assert_eq!(Value::decode(&value.encode()), Ok(value));
        }

        /// The determinism property: whatever decodes, re-encodes to the
        /// identical bytes.
        #[test]
        fn decode_then_encode_is_identity(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
            if let Ok(value) = Value::decode(&bytes) {
                prop_assert_eq!(value.encode(), bytes);
            }
        }

        /// Same property, starting from valid encodings with one byte
        /// changed, to reach deeper into the decoder than random bytes do.
        #[test]
        fn mutated_encodings_stay_canonical(
            value in arb_value(),
            position in any::<proptest::sample::Index>(),
            xor in 1u8..,
        ) {
            let mut bytes = value.encode();
            let position = position.index(bytes.len());
            bytes[position] ^= xor;
            if let Ok(decoded) = Value::decode(&bytes) {
                prop_assert_eq!(decoded.encode(), bytes);
            }
        }
    }
}
