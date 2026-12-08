//! `ArtistRecord::from_message` and `EndorsementList::decode` on arbitrary
//! bytes: what a peer answers when asked about an artist. They must never
//! panic, and a chain that is accepted must encode to the bytes it came
//! from and be offered again without effect.
#![no_main]

use libfuzzer_sys::fuzz_target;
use supersonic_core::identity::{ArtistRecord, EndorsementList, ProfileOutcome};

fuzz_target!(|data: &[u8]| {
    if let Ok(mut record) = ArtistRecord::from_message(data) {
        assert_eq!(record.to_message(), data);
        let chain = record.chain().to_vec();
        if !chain.is_empty() {
            assert_eq!(record.offer(&chain), Ok(ProfileOutcome::Known));
        }
    }
    if let Ok(list) = EndorsementList::decode(data) {
        assert_eq!(list.as_bytes(), data);
    }
});
