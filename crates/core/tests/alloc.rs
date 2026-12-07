//! The decoder's memory use is bounded by a small multiple of its input,
//! whatever the input claims about itself.
//!
//! Measured with a counting allocator, which is why this is its own test
//! binary and the one place in `core` that needs `unsafe`.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use supersonic_core::cbor::Value;
use supersonic_core::manifest::{SignedManifest, MAX_MANIFEST_BYTES};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        PEAK.fetch_max(live, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Peak additional memory while running `f`.
fn peak_during(f: impl FnOnce()) -> usize {
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    f();
    PEAK.load(Ordering::Relaxed).saturating_sub(before)
}

/// The largest input the manifest decoder accepts, made of nested arrays
/// that each claim to hold as many items as there are bytes left.
fn nested_arrays_claiming_everything() -> Vec<u8> {
    let mut input = Vec::with_capacity(MAX_MANIFEST_BYTES);
    for _ in 0..8 {
        let remaining = (MAX_MANIFEST_BYTES - input.len() - 5) as u32;
        input.push(0x9a); // array, 32-bit length
        input.extend_from_slice(&remaining.to_be_bytes());
    }
    input.resize(MAX_MANIFEST_BYTES, 0x00);
    input
}

// One test function: the allocator is global, so tests must not run in
// parallel with each other.
#[test]
fn decoding_hostile_input_uses_memory_in_proportion_to_its_size() {
    let input = nested_arrays_claiming_everything();

    let peak = peak_during(|| {
        let _ = Value::decode(&input);
    });
    // The honest worst case is the floor: a megabyte of one-byte items is a
    // megabyte of 32-byte values, plus half as much again while the array
    // grows. This input used to cost 256 times its size, because each of
    // the eight nested arrays reserved room for everything it claimed.
    let limit = 64 * MAX_MANIFEST_BYTES;
    assert!(peak <= limit, "decoding used {peak} bytes, limit {limit}");

    let peak = peak_during(|| {
        assert!(SignedManifest::decode(&input).is_err());
    });
    assert!(peak <= limit, "manifest decoding used {peak} bytes");
}
