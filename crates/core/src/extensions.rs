//! Extensions: a small signed map that readers ignore where they do not
//! understand it (ADR 0018).
//!
//! An extension can never be relied on for anything that matters: no
//! extension changes whether a message is valid or what audio it names.
//! That is what keeps them harmless. Whatever later has to be relied on
//! becomes a real field in a new protocol version.
//!
//! On the wire the map is an array of `[key, value]` pairs with the keys
//! strictly ascending in byte order, and is left out when empty. An array
//! and not a CBOR map, because the canonical subset of ADR 0002 has maps
//! with unsigned keys only, and widening it for one field is not worth a
//! second ordering rule in the decoder.

use std::collections::BTreeMap;

use crate::cbor::Value;

/// Most entries in one extension map.
pub const MAX_EXTENSIONS: usize = 16;
/// Largest encoded extension map, in bytes.
pub const MAX_EXTENSIONS_BYTES: usize = 1024;
/// Longest extension key, in bytes.
pub const MAX_EXTENSION_KEY_BYTES: usize = 64;

/// The value of one extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionValue {
    /// Text.
    Text(String),
    /// Bytes.
    Bytes(Vec<u8>),
    /// An unsigned integer.
    Uint(u64),
}

/// An extension map that is not acceptable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExtensionsError {
    /// More than [`MAX_EXTENSIONS`] entries.
    #[error("more than {MAX_EXTENSIONS} extensions")]
    TooMany,
    /// Encoded, the map is larger than [`MAX_EXTENSIONS_BYTES`].
    #[error("extensions larger than {MAX_EXTENSIONS_BYTES} bytes")]
    TooLarge,
    /// A key that is empty, too long, or has characters other than
    /// `a`-`z`, `0`-`9`, `.`, `-` and `_`.
    #[error("extension key is empty, too long or has characters that are not allowed")]
    BadKey,
    /// Not an array of `[text, value]` pairs with strictly ascending keys
    /// and at least one entry, or a value of a type extensions do not have.
    #[error("extensions are not a sorted array of key and value pairs")]
    Malformed,
}

/// A signed map of extensions. Keys without a dot are reserved for the
/// Supersonic spec; anyone else uses a reversed domain name
/// (`org.example.mood`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extensions(BTreeMap<String, ExtensionValue>);

fn key_is_well_formed(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_EXTENSION_KEY_BYTES
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

impl Extensions {
    /// No extensions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The value under `key`, if any.
    pub fn get(&self, key: &str) -> Option<&ExtensionValue> {
        self.0.get(key)
    }

    /// The text under `key`, if there is a text there.
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.0.get(key) {
            Some(ExtensionValue::Text(text)) => Some(text),
            _ => None,
        }
    }

    /// Every entry, in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &ExtensionValue)> {
        self.0.iter().map(|(key, value)| (key.as_str(), value))
    }

    /// Sets `key`, replacing what was there. Limits are checked by
    /// [`Extensions::validate`], which signing calls.
    pub fn insert(&mut self, key: impl Into<String>, value: ExtensionValue) {
        self.0.insert(key.into(), value);
    }

    /// Checks the limits.
    pub fn validate(&self) -> Result<(), ExtensionsError> {
        if self.0.len() > MAX_EXTENSIONS {
            return Err(ExtensionsError::TooMany);
        }
        if !self.0.keys().all(|key| key_is_well_formed(key)) {
            return Err(ExtensionsError::BadKey);
        }
        match self.to_value() {
            Some(value) if value.encode().len() > MAX_EXTENSIONS_BYTES => {
                Err(ExtensionsError::TooLarge)
            }
            _ => Ok(()),
        }
    }

    /// The wire form, or `None` when there are no extensions: the field is
    /// then left out.
    pub(crate) fn to_value(&self) -> Option<Value> {
        if self.0.is_empty() {
            return None;
        }
        Some(Value::Array(
            self.0
                .iter()
                .map(|(key, value)| {
                    Value::Array(vec![
                        Value::Text(key.clone()),
                        match value {
                            ExtensionValue::Text(text) => Value::Text(text.clone()),
                            ExtensionValue::Bytes(bytes) => Value::Bytes(bytes.clone()),
                            ExtensionValue::Uint(n) => Value::Uint(*n),
                        },
                    ])
                })
                .collect(),
        ))
    }

    /// Reads the wire form, checking order and limits. `None` is the
    /// absent field.
    pub(crate) fn from_value(value: Option<Value>) -> Result<Self, ExtensionsError> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        // Checked on the encoding as it arrived, before anything is built.
        if value.encode().len() > MAX_EXTENSIONS_BYTES {
            return Err(ExtensionsError::TooLarge);
        }
        let Value::Array(pairs) = value else {
            return Err(ExtensionsError::Malformed);
        };
        // An empty map has one encoding: the field left out.
        if pairs.is_empty() {
            return Err(ExtensionsError::Malformed);
        }
        if pairs.len() > MAX_EXTENSIONS {
            return Err(ExtensionsError::TooMany);
        }
        let mut entries = BTreeMap::new();
        let mut previous: Option<String> = None;
        for pair in pairs {
            let Value::Array(pair) = pair else {
                return Err(ExtensionsError::Malformed);
            };
            let Ok([Value::Text(key), value]) = <[Value; 2]>::try_from(pair) else {
                return Err(ExtensionsError::Malformed);
            };
            if !key_is_well_formed(&key) {
                return Err(ExtensionsError::BadKey);
            }
            if previous.as_ref().is_some_and(|previous| key <= *previous) {
                return Err(ExtensionsError::Malformed);
            }
            let value = match value {
                Value::Text(text) => ExtensionValue::Text(text),
                Value::Bytes(bytes) => ExtensionValue::Bytes(bytes),
                Value::Uint(n) => ExtensionValue::Uint(n),
                _ => return Err(ExtensionsError::Malformed),
            };
            previous = Some(key.clone());
            entries.insert(key, value);
        }
        Ok(Self(entries))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn text(s: &str) -> ExtensionValue {
        ExtensionValue::Text(s.into())
    }

    #[test]
    fn round_trips_and_is_absent_when_empty() {
        assert_eq!(Extensions::new().to_value(), None);
        assert_eq!(Extensions::from_value(None), Ok(Extensions::new()));

        let mut extensions = Extensions::new();
        extensions.insert("isrc", text("FIXXX2600001"));
        extensions.insert("org.example.mood", ExtensionValue::Uint(7));
        extensions.insert("blob", ExtensionValue::Bytes(vec![1, 2, 3]));
        assert_eq!(extensions.validate(), Ok(()));
        let value = extensions.to_value();
        assert_eq!(Extensions::from_value(value), Ok(extensions.clone()));
        assert_eq!(extensions.text("isrc"), Some("FIXXX2600001"));
        assert_eq!(extensions.text("org.example.mood"), None);
        assert_eq!(
            extensions.iter().map(|(key, _)| key).collect::<Vec<_>>(),
            ["blob", "isrc", "org.example.mood"]
        );
    }

    #[test]
    fn limits_are_enforced_both_ways() {
        let mut many = Extensions::new();
        for n in 0..=MAX_EXTENSIONS {
            many.insert(format!("k{n:02}"), ExtensionValue::Uint(0));
        }
        assert_eq!(many.validate(), Err(ExtensionsError::TooMany));
        assert_eq!(
            Extensions::from_value(many.to_value()),
            Err(ExtensionsError::TooMany)
        );

        let mut large = Extensions::new();
        large.insert("a", text(&"x".repeat(MAX_EXTENSIONS_BYTES)));
        assert_eq!(large.validate(), Err(ExtensionsError::TooLarge));
        assert_eq!(
            Extensions::from_value(large.to_value()),
            Err(ExtensionsError::TooLarge)
        );

        for key in ["", "Upper", "has space", "é", &"k".repeat(65)] {
            let mut bad = Extensions::new();
            bad.insert(key, ExtensionValue::Uint(0));
            assert_eq!(bad.validate(), Err(ExtensionsError::BadKey), "{key:?}");
            assert_eq!(
                Extensions::from_value(bad.to_value()),
                Err(ExtensionsError::BadKey)
            );
        }
    }

    #[test]
    fn only_the_one_canonical_form_is_read() {
        let pair = |key: &str| Value::Array(vec![Value::Text(key.into()), Value::Uint(1)]);
        let malformed = [
            Value::Array(vec![]),
            Value::Uint(1),
            Value::Array(vec![pair("b"), pair("a")]),
            Value::Array(vec![pair("a"), pair("a")]),
            Value::Array(vec![Value::Uint(1)]),
            Value::Array(vec![Value::Array(vec![Value::Text("a".into())])]),
            Value::Array(vec![Value::Array(vec![Value::Uint(1), Value::Uint(1)])]),
            Value::Array(vec![Value::Array(vec![
                Value::Text("a".into()),
                Value::Array(vec![]),
            ])]),
            Value::Array(vec![Value::Array(vec![
                Value::Text("a".into()),
                Value::Neg(0),
            ])]),
        ];
        for value in malformed {
            assert_eq!(
                Extensions::from_value(Some(value.clone())),
                Err(ExtensionsError::Malformed),
                "{value:?}"
            );
        }
    }

    proptest! {
        #[test]
        fn valid_maps_round_trip(
            entries in proptest::collection::btree_map(
                "[a-z0-9._-]{1,12}",
                prop_oneof![
                    ".{0,12}".prop_map(ExtensionValue::Text),
                    proptest::collection::vec(any::<u8>(), 0..12).prop_map(ExtensionValue::Bytes),
                    any::<u64>().prop_map(ExtensionValue::Uint),
                ],
                0..8,
            )
        ) {
            let extensions = Extensions(entries);
            prop_assert_eq!(extensions.validate(), Ok(()));
            prop_assert_eq!(Extensions::from_value(extensions.to_value()), Ok(extensions));
        }
    }
}
