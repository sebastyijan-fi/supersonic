//! `SignedManifest::decode` on arbitrary bytes: it must never panic, hang
//! or allocate without bound, and whatever it accepts must be exactly the
//! canonical encoding of what it returns.
#![no_main]

use libfuzzer_sys::fuzz_target;
use supersonic_core::copy::LocalCopy;
use supersonic_core::manifest::SignedManifest;

fuzz_target!(|data: &[u8]| {
    if let Ok(manifest) = SignedManifest::decode(data) {
        assert_eq!(manifest.as_bytes(), data);
        assert_eq!(manifest.manifest().validate(), Ok(()));
        // Everything downstream sizes itself from the manifest: building a
        // copy must be safe for anything decode lets through.
        for rendition in &manifest.manifest().tracks[0].renditions {
            let _ = LocalCopy::new(&manifest, rendition.bitrate);
        }
    }
});
