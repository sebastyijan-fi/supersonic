//! `SignedGenesis::decode` on arbitrary bytes: it must never panic, and
//! whatever it accepts must be exactly the canonical encoding of what it
//! returns.
#![no_main]

use libfuzzer_sys::fuzz_target;
use supersonic_core::identity::SignedGenesis;

fuzz_target!(|data: &[u8]| {
    if let Ok(genesis) = SignedGenesis::decode(data) {
        assert_eq!(genesis.as_bytes(), data);
    }
});
