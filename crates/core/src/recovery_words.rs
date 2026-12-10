//! An artist's recovery key as twelve words to write down.
//!
//! The words are the BIP-39 English encoding of 128 random bits, with
//! BIP-39's checksum: any standard word list checks them. What they
//! stand for is ours: the recovery key's seed is derived from those
//! bits with BLAKE3 under its own context, not with BIP-39's PBKDF2,
//! and there is no passphrase. See `docs/spec/identity.md`, section 8.
//!
//! This is a format people keep on paper for years. It MUST NOT change:
//! a later scheme gets another context and another word count.

use bip39::{Language, Mnemonic};
use zeroize::Zeroizing;

/// The BLAKE3 key-derivation context for the recovery key's seed.
pub const RECOVERY_SEED_CONTEXT: &str = "supersonic.zone/recovery-key/v0";

/// How many words there are.
pub const WORDS: usize = 12;

/// Why some text is not an artist's recovery words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WordsError {
    /// Not twelve words.
    #[error("expected twelve words, found {0}")]
    Count(usize),
    /// A word that is not on the list. Its place, counted from 1.
    #[error("word {0} is not on the word list")]
    UnknownWord(usize),
    /// Twelve words from the list that do not belong together: one of
    /// them is wrong, or they are in the wrong order.
    #[error("the words do not belong together: one is wrong or out of place")]
    Checksum,
}

/// The 128 bits the words stand for. Whoever has them has the last
/// word on the artist's identity.
pub struct RecoveryWords(Zeroizing<[u8; 16]>);

impl RecoveryWords {
    /// From 128 bits that MUST come from the system's random source.
    pub fn from_entropy(entropy: [u8; 16]) -> Self {
        Self(Zeroizing::new(entropy))
    }

    /// Reads the words as a person typed them: any case, any amount
    /// of space between them.
    pub fn parse(text: &str) -> Result<Self, WordsError> {
        let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        if words.len() != WORDS {
            return Err(WordsError::Count(words.len()));
        }
        let list = Language::English.word_list();
        if let Some(at) = words.iter().position(|word| !list.contains(&word.as_str())) {
            return Err(WordsError::UnknownWord(at + 1));
        }
        let mnemonic = Mnemonic::parse_in_normalized(Language::English, &words.join(" "))
            .map_err(|_| WordsError::Checksum)?;
        let (bytes, length) = mnemonic.to_entropy_array();
        if length != 16 {
            return Err(WordsError::Count(words.len()));
        }
        let mut entropy = Zeroizing::new([0u8; 16]);
        entropy.copy_from_slice(&bytes[..16]);
        Ok(Self(entropy))
    }

    /// The twelve words, lower case, one space between them.
    pub fn words(&self) -> Zeroizing<String> {
        let mnemonic = Mnemonic::from_entropy_in(Language::English, self.0.as_slice())
            .expect("16 bytes are a valid amount of entropy");
        Zeroizing::new(mnemonic.to_string())
    }

    /// The seed of the recovery key.
    pub fn seed(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(blake3::derive_key(RECOVERY_SEED_CONTEXT, self.0.as_slice()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// BIP-39's own test vectors for the words; the seeds are ours.
    #[test]
    fn the_words_are_bip39s_and_the_seed_is_ours() {
        let zero = RecoveryWords::from_entropy([0; 16]);
        assert_eq!(
            zero.words().as_str(),
            "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon \
             abandon about"
        );
        let ones = RecoveryWords::from_entropy([0xff; 16]);
        assert_eq!(
            ones.words().as_str(),
            "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong"
        );
        let sevens = RecoveryWords::from_entropy([0x7f; 16]);
        assert_eq!(
            sevens.words().as_str(),
            "legal winner thank year wave sausage worth useful legal winner thank yellow"
        );
        // Pinned: these are in docs/spec/vectors-v0.txt. They must
        // never change: people hold the words on paper.
        assert_eq!(
            hex(zero.seed().as_slice()),
            "f1a1d94cb38fc8838b6e90196872e66216f1bc61fc47acc18fb659b0ec61b55b"
        );
        assert_eq!(
            hex(ones.seed().as_slice()),
            "4deaa9d82f48b6304254c044b2ce5cad0eb5b322af76b0d53ec91a03b2798cd1"
        );
        assert_eq!(
            hex(sevens.seed().as_slice()),
            "a48cb67585395e822307adcbdfbd577ff22763a21e346cbfb1e0273459ab5e80"
        );
    }

    #[test]
    fn words_are_read_as_people_type_them() {
        let words = RecoveryWords::from_entropy([0x7f; 16]);
        let typed =
            "  Legal winner THANK year\twave sausage\nworth useful legal winner thank yellow ";
        let read = RecoveryWords::parse(typed).unwrap();
        assert_eq!(read.seed().as_slice(), words.seed().as_slice());
    }

    #[test]
    fn what_is_wrong_with_the_words_is_said() {
        let wrong = |text: &str| RecoveryWords::parse(text).err();
        assert_eq!(wrong("legal winner"), Some(WordsError::Count(2)));
        assert_eq!(wrong(""), Some(WordsError::Count(0)));
        assert_eq!(
            wrong("legal winner thank year wave sausage worth usefull legal winner thank yellow"),
            Some(WordsError::UnknownWord(8))
        );
        // Two words swapped; the last word changed.
        assert_eq!(
            wrong("winner legal thank year wave sausage worth useful legal winner thank yellow"),
            Some(WordsError::Checksum)
        );
        assert_eq!(
            wrong("legal winner thank year wave sausage worth useful legal winner thank year"),
            Some(WordsError::Checksum)
        );
        // Twenty-four valid words are somebody else's scheme.
        let long = ["abandon"; 23].join(" ") + " art";
        assert_eq!(wrong(&long), Some(WordsError::Count(24)));
    }
}
