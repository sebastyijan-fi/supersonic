//! Helpers for reading typed fields out of decoded CBOR maps.
//!
//! Reading is strict: a missing field, a field of the wrong type and an
//! unknown field are all errors. Unknown fields are rejected rather than
//! ignored so that nothing unsigned-for can ride along in a message, and so
//! that a decoded message always re-encodes to the same bytes.

use std::collections::BTreeMap;

use crate::cbor::Value;

/// A decoded message does not have the expected shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SchemaError {
    /// A map was expected.
    #[error("expected a map")]
    NotAMap,
    /// A required field is absent.
    #[error("missing field {0}")]
    MissingField(u64),
    /// A field this protocol version does not define is present.
    #[error("unknown field {0}")]
    UnknownField(u64),
    /// A field has the wrong CBOR type or the wrong fixed length.
    #[error("field {0} has the wrong type or length")]
    WrongType(u64),
    /// A field holds a value outside the range its type allows.
    #[error("field {0} is out of range")]
    OutOfRange(u64),
}

pub(crate) struct Fields(BTreeMap<u64, Value>);

/// Takes the signature out of a decoded message. What is left is exactly
/// what was signed, because the input was canonical.
pub(crate) fn take_signature(
    map: &mut BTreeMap<u64, Value>,
    key: u64,
) -> Result<crate::types::Signature, SchemaError> {
    match map.remove(&key) {
        Some(Value::Bytes(signature)) => Ok(crate::types::Signature::from_bytes(
            signature
                .try_into()
                .map_err(|_| SchemaError::WrongType(key))?,
        )),
        Some(_) => Err(SchemaError::WrongType(key)),
        None => Err(SchemaError::MissingField(key)),
    }
}

impl Fields {
    pub(crate) fn new(value: Value) -> Result<Self, SchemaError> {
        match value {
            Value::Map(entries) => Ok(Self(entries)),
            _ => Err(SchemaError::NotAMap),
        }
    }

    pub(crate) fn optional(&mut self, key: u64) -> Option<Value> {
        self.0.remove(&key)
    }

    pub(crate) fn required(&mut self, key: u64) -> Result<Value, SchemaError> {
        self.optional(key).ok_or(SchemaError::MissingField(key))
    }

    pub(crate) fn uint(&mut self, key: u64) -> Result<u64, SchemaError> {
        match self.required(key)? {
            Value::Uint(n) => Ok(n),
            _ => Err(SchemaError::WrongType(key)),
        }
    }

    pub(crate) fn int(&mut self, key: u64) -> Result<i64, SchemaError> {
        match self.required(key)? {
            value @ (Value::Uint(_) | Value::Neg(_)) => {
                value.as_i64().ok_or(SchemaError::OutOfRange(key))
            }
            _ => Err(SchemaError::WrongType(key)),
        }
    }

    pub(crate) fn text(&mut self, key: u64) -> Result<String, SchemaError> {
        match self.required(key)? {
            Value::Text(text) => Ok(text),
            _ => Err(SchemaError::WrongType(key)),
        }
    }

    pub(crate) fn array(&mut self, key: u64) -> Result<Vec<Value>, SchemaError> {
        match self.required(key)? {
            Value::Array(items) => Ok(items),
            _ => Err(SchemaError::WrongType(key)),
        }
    }

    pub(crate) fn bytes<const N: usize>(&mut self, key: u64) -> Result<[u8; N], SchemaError> {
        let value = self.required(key)?;
        fixed_bytes(key, value)
    }

    pub(crate) fn optional_bytes<const N: usize>(
        &mut self,
        key: u64,
    ) -> Result<Option<[u8; N]>, SchemaError> {
        self.optional(key)
            .map(|value| fixed_bytes(key, value))
            .transpose()
    }

    pub(crate) fn optional_array(&mut self, key: u64) -> Result<Option<Vec<Value>>, SchemaError> {
        match self.optional(key) {
            None => Ok(None),
            Some(Value::Array(items)) => Ok(Some(items)),
            Some(_) => Err(SchemaError::WrongType(key)),
        }
    }

    /// Fails if any field was not consumed.
    pub(crate) fn finish(self) -> Result<(), SchemaError> {
        match self.0.keys().next() {
            Some(key) => Err(SchemaError::UnknownField(*key)),
            None => Ok(()),
        }
    }
}

fn fixed_bytes<const N: usize>(key: u64, value: Value) -> Result<[u8; N], SchemaError> {
    match value {
        Value::Bytes(bytes) => bytes.try_into().map_err(|_| SchemaError::WrongType(key)),
        _ => Err(SchemaError::WrongType(key)),
    }
}
