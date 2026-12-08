//! The origin protocol on arbitrary bytes: what any device may send an
//! origin before it is paired, and what an origin may answer. The
//! decoders must never panic, and whatever decodes must encode to the
//! bytes it came from. A typed code must normalize without panicking.
#![no_main]

use libfuzzer_sys::fuzz_target;
use supersonic_core::pairing::{normalize_code, Answer, Request};

fuzz_target!(|data: &[u8]| {
    if let Ok(request) = Request::decode(data) {
        assert_eq!(request.encode().as_deref(), Some(data));
    }
    if let Ok(answer) = Answer::decode(data) {
        assert_eq!(answer.encode(), data);
    }
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = normalize_code(text);
    }
});
