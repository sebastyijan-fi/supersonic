//! The holders protocol on arbitrary bytes: what any device may send an
//! origin, and what any origin may answer. The decoders must never panic,
//! and whatever decodes must encode to the bytes it came from.
#![no_main]

use libfuzzer_sys::fuzz_target;
use supersonic_core::holders::{
    decode_count, decode_holders, encode_count, encode_holders, Request,
};

fuzz_target!(|data: &[u8]| {
    if let Ok(request) = Request::decode(data) {
        assert_eq!(request.encode().as_deref(), Some(data));
    }
    if let Ok(holders) = decode_holders(data) {
        assert_eq!(encode_holders(&holders), data);
    }
    if let Ok(count) = decode_count(data) {
        assert_eq!(encode_count(count), data);
    }
});
