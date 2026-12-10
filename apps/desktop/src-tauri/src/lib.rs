//! The desktop app: a window onto a node.
//!
//! The UI is in `../src` (React). It reaches the node only through the
//! commands in [`commands`] and the one event they emit; both are
//! described in `docs/spec/desktop-contract.md` and have generated
//! TypeScript twins in
//! `packages/client-core/src/generated/bindings.ts`.

pub mod commands;

use std::sync::Mutex;
use std::time::Duration;

use tauri::Manager;
use tauri_specta::{collect_commands, collect_events, Builder};

use commands::Shared;

/// How often the node is given time, in milliseconds.
const TICK_MS: u64 = 250;

/// The commands and events, for the app and for the generated bindings.
pub fn bindings() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::get_library,
            commands::get_release,
            commands::get_artist,
            commands::play,
            commands::pause,
            commands::resume,
            commands::seek,
            commands::next_track,
            commands::previous_track,
            commands::set_volume,
            commands::get_playback,
            commands::pin_artist,
            commands::unpin_artist,
            commands::remove_release,
            commands::follow_artist,
            commands::unfollow_artist,
            commands::get_front_page,
            commands::keep_release,
            commands::unkeep_release,
            commands::search,
            commands::remove_artist,
            commands::read_folder,
            commands::create_draft,
            commands::update_draft,
            commands::validate_draft,
            commands::publish_draft,
            commands::discard_draft,
            commands::pair_origin,
            commands::join_server,
            commands::unpair_origin,
            commands::get_origin_status,
            commands::get_sharing_limits,
            commands::set_sharing_limits,
            commands::get_sharing_usage,
            commands::open_link,
            commands::add_server,
            commands::get_servers,
            commands::get_server,
            commands::remove_server,
            commands::get_operated_servers,
            commands::pair_operator,
            commands::get_operator_overview,
            commands::set_server_profile,
            commands::create_invite,
            commands::revoke_invite,
            commands::get_quality,
            commands::set_quality,
            commands::get_artist_page,
            commands::set_artist_page,
            commands::get_identity,
            commands::create_identity,
            commands::export_recovery_backup,
            commands::confirm_recovery_backup,
        ])
        .events(collect_events![commands::Emitted])
        // Byte counts and times are u64 in Rust and plain numbers in
        // TypeScript: exact up to 2^53, which is far more than either
        // will ever be.
        .dangerously_cast_bigints_to_number()
}

/// Runs the app.
pub fn run() {
    let node = match supersonic_desktop_backend::node_from_env() {
        Ok(node) => node,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    let bindings = bindings();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Shared(Mutex::new(node)))
        .invoke_handler(bindings.invoke_handler())
        .setup(move |app| {
            bindings.mount_events(app);
            // Covers are files the real node writes; the webview may
            // show those and no other file.
            if let Some(dir) = supersonic_desktop_backend::data_dir() {
                app.asset_protocol_scope()
                    .allow_directory(dir.join("covers"), false)
                    .ok();
            }
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(TICK_MS));
                let shared = handle.state::<Shared>();
                commands::with(&handle, &shared, |node| node.tick(TICK_MS));
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the app could not start");
}
