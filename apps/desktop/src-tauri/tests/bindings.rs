//! The TypeScript side is generated from the Rust side, and the copy in
//! the repository is the current one.
//!
//! To regenerate after changing a command or a contract type:
//! `UPDATE_BINDINGS=1 cargo test -p supersonic-desktop --test bindings`

use specta_typescript::Typescript;
use supersonic_desktop_backend::dispatch::COMMANDS;

#[test]
fn the_checked_in_bindings_are_current() {
    let checked_in = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../packages/client-core/src/generated/bindings.ts"
    );
    let dir = tempfile::tempdir().unwrap();
    let fresh = dir.path().join("bindings.ts");
    supersonic_desktop::bindings()
        .export(Typescript::default(), &fresh)
        .unwrap();
    let fresh = std::fs::read_to_string(fresh).unwrap();
    if std::env::var_os("UPDATE_BINDINGS").is_some() {
        std::fs::write(checked_in, &fresh).unwrap();
    }
    let current = std::fs::read_to_string(checked_in).unwrap_or_default();
    assert!(
        current == fresh,
        "packages/client-core/src/generated/bindings.ts is out of date: run with UPDATE_BINDINGS=1"
    );
    // The bridge answers to the same names the app does.
    for command in COMMANDS {
        assert!(fresh.contains(&format!("\"{command}\"")), "{command}");
    }
    assert_eq!(fresh.matches("__TAURI_INVOKE").count() - 1, COMMANDS.len());
}
