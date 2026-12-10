//! The app's commands: one per method of the node, with the same names
//! as `supersonic_desktop_backend::dispatch`.

use std::sync::Mutex;

use supersonic_desktop_backend::contract::*;
use tauri::{AppHandle, State};
use tauri_specta::Event;

/// The node the app runs on.
pub struct Shared(pub Mutex<Box<dyn Node>>);

/// Something the node tells the UI without being asked.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, specta::Type, Event)]
pub struct Emitted(pub NodeEvent);

/// Calls the node and sends on whatever happened because of it.
pub fn with<T>(app: &AppHandle, shared: &Shared, call: impl FnOnce(&mut dyn Node) -> T) -> T {
    let (out, events) = {
        let mut node = shared.0.lock().expect("node");
        let out = call(node.as_mut());
        (out, node.take_events())
    };
    for event in events {
        // A window that is closing cannot be told; nothing to do.
        let _ = Emitted(event).emit(app);
    }
    out
}

/// What the library screen shows.
#[tauri::command]
#[specta::specta]
pub fn get_library(app: AppHandle, shared: State<'_, Shared>) -> Library {
    with(&app, &shared, |node| node.library())
}

/// One release.
#[tauri::command]
#[specta::specta]
pub fn get_release(
    app: AppHandle,
    shared: State<'_, Shared>,
    release_id: String,
) -> Result<ReleaseDetails, NodeError> {
    with(&app, &shared, |node| node.release(&release_id))
}

/// One artist.
#[tauri::command]
#[specta::specta]
pub fn get_artist(
    app: AppHandle,
    shared: State<'_, Shared>,
    artist_id: String,
) -> Result<ArtistDetails, NodeError> {
    with(&app, &shared, |node| node.artist(&artist_id))
}

/// Plays a track of a release, fetching it if need be.
#[tauri::command]
#[specta::specta]
pub fn play(
    app: AppHandle,
    shared: State<'_, Shared>,
    release_id: String,
    track_index: u32,
) -> Result<PlaybackState, NodeError> {
    with(&app, &shared, |node| node.play(&release_id, track_index))
}

/// Pauses.
#[tauri::command]
#[specta::specta]
pub fn pause(app: AppHandle, shared: State<'_, Shared>) -> PlaybackState {
    with(&app, &shared, |node| node.pause())
}

/// Carries on after a pause.
#[tauri::command]
#[specta::specta]
pub fn resume(app: AppHandle, shared: State<'_, Shared>) -> PlaybackState {
    with(&app, &shared, |node| node.resume())
}

/// Moves within the track.
#[tauri::command]
#[specta::specta]
pub fn seek(app: AppHandle, shared: State<'_, Shared>, position_ms: u64) -> PlaybackState {
    with(&app, &shared, |node| node.seek(position_ms))
}

/// The next track of the release.
#[tauri::command]
#[specta::specta]
pub fn next_track(app: AppHandle, shared: State<'_, Shared>) -> PlaybackState {
    with(&app, &shared, |node| node.next())
}

/// The track before, or the start of this one.
#[tauri::command]
#[specta::specta]
pub fn previous_track(app: AppHandle, shared: State<'_, Shared>) -> PlaybackState {
    with(&app, &shared, |node| node.previous())
}

/// Sets the volume, from 0 to 100.
#[tauri::command]
#[specta::specta]
pub fn set_volume(app: AppHandle, shared: State<'_, Shared>, volume: u8) -> PlaybackState {
    with(&app, &shared, |node| node.set_volume(volume))
}

/// The player as it is.
#[tauri::command]
#[specta::specta]
pub fn get_playback(app: AppHandle, shared: State<'_, Shared>) -> PlaybackState {
    with(&app, &shared, |node| node.playback())
}

/// Backs an artist up.
#[tauri::command]
#[specta::specta]
pub fn pin_artist(
    app: AppHandle,
    shared: State<'_, Shared>,
    artist_id: String,
) -> Result<ArtistSummary, NodeError> {
    with(&app, &shared, |node| node.pin_artist(&artist_id))
}

/// Stops backing an artist up.
#[tauri::command]
#[specta::specta]
pub fn unpin_artist(
    app: AppHandle,
    shared: State<'_, Shared>,
    artist_id: String,
) -> Result<ArtistSummary, NodeError> {
    with(&app, &shared, |node| node.unpin_artist(&artist_id))
}

/// Follows an artist.
#[tauri::command]
#[specta::specta]
pub fn follow_artist(
    app: AppHandle,
    shared: State<'_, Shared>,
    artist_id: String,
) -> Result<ArtistSummary, NodeError> {
    with(&app, &shared, |node| node.follow_artist(&artist_id))
}

/// Stops following an artist.
#[tauri::command]
#[specta::specta]
pub fn unfollow_artist(
    app: AppHandle,
    shared: State<'_, Shared>,
    artist_id: String,
) -> Result<ArtistSummary, NodeError> {
    with(&app, &shared, |node| node.unfollow_artist(&artist_id))
}

/// What is new from what the user follows.
#[tauri::command]
#[specta::specta]
pub fn get_front_page(app: AppHandle, shared: State<'_, Shared>) -> FrontPage {
    with(&app, &shared, |node| node.front_page())
}

/// Puts a release on the shelf.
#[tauri::command]
#[specta::specta]
pub fn keep_release(
    app: AppHandle,
    shared: State<'_, Shared>,
    release_id: String,
) -> Result<ReleaseSummary, NodeError> {
    with(&app, &shared, |node| node.keep_release(&release_id))
}

/// Takes a release off the shelf.
#[tauri::command]
#[specta::specta]
pub fn unkeep_release(
    app: AppHandle,
    shared: State<'_, Shared>,
    release_id: String,
) -> Result<ReleaseSummary, NodeError> {
    with(&app, &shared, |node| node.unkeep_release(&release_id))
}

/// Searches everything this device knows.
#[tauri::command]
#[specta::specta]
pub fn search(app: AppHandle, shared: State<'_, Shared>, query: String) -> SearchResults {
    with(&app, &shared, |node| node.search(&query))
}

/// Removes a release's audio from this device.
#[tauri::command]
#[specta::specta]
pub fn remove_release(
    app: AppHandle,
    shared: State<'_, Shared>,
    release_id: String,
) -> Result<ReleaseSummary, NodeError> {
    with(&app, &shared, |node| node.remove_release(&release_id))
}

/// Removes everything of an artist from this device.
#[tauri::command]
#[specta::specta]
pub fn remove_artist(
    app: AppHandle,
    shared: State<'_, Shared>,
    artist_id: String,
) -> Result<ArtistSummary, NodeError> {
    with(&app, &shared, |node| node.remove_artist(&artist_id))
}

/// Reads a folder on this machine as a release to be.
#[tauri::command]
#[specta::specta]
pub fn read_folder(
    app: AppHandle,
    shared: State<'_, Shared>,
    path: String,
) -> Result<FolderDraft, NodeError> {
    with(&app, &shared, |node| node.read_folder(&path))
}

/// Starts a draft of a release.
#[tauri::command]
#[specta::specta]
pub fn create_draft(
    app: AppHandle,
    shared: State<'_, Shared>,
    input: DraftInput,
) -> Result<Draft, NodeError> {
    with(&app, &shared, |node| node.create_draft(input))
}

/// Replaces what a draft holds.
#[tauri::command]
#[specta::specta]
pub fn update_draft(
    app: AppHandle,
    shared: State<'_, Shared>,
    draft_id: String,
    input: DraftInput,
) -> Result<Draft, NodeError> {
    with(&app, &shared, |node| node.update_draft(&draft_id, input))
}

/// Checks a draft.
#[tauri::command]
#[specta::specta]
pub fn validate_draft(
    app: AppHandle,
    shared: State<'_, Shared>,
    draft_id: String,
) -> Result<Validation, NodeError> {
    with(&app, &shared, |node| node.validate_draft(&draft_id))
}

/// Encodes, signs on this machine and pushes to the artist's server.
#[tauri::command]
#[specta::specta]
pub fn publish_draft(
    app: AppHandle,
    shared: State<'_, Shared>,
    draft_id: String,
) -> Result<(), NodeError> {
    with(&app, &shared, |node| node.publish_draft(&draft_id))
}

/// Throws a draft away.
#[tauri::command]
#[specta::specta]
pub fn discard_draft(
    app: AppHandle,
    shared: State<'_, Shared>,
    draft_id: String,
) -> Result<(), NodeError> {
    with(&app, &shared, |node| node.discard_draft(&draft_id))
}

/// Pairs with the artist's server, using the code it printed.
#[tauri::command]
#[specta::specta]
pub fn pair_origin(
    app: AppHandle,
    shared: State<'_, Shared>,
    code: String,
) -> Result<OriginStatus, NodeError> {
    with(&app, &shared, |node| node.pair_origin(&code))
}

/// Joins a server as the artist, with an invite link.
#[tauri::command]
#[specta::specta]
pub fn join_server(
    app: AppHandle,
    shared: State<'_, Shared>,
    invite: String,
) -> Result<OriginStatus, NodeError> {
    with(&app, &shared, |node| node.join_server(&invite))
}

/// Forgets the server.
#[tauri::command]
#[specta::specta]
pub fn unpair_origin(app: AppHandle, shared: State<'_, Shared>) -> OriginStatus {
    with(&app, &shared, |node| node.unpair_origin())
}

/// The server as it is.
#[tauri::command]
#[specta::specta]
pub fn get_origin_status(app: AppHandle, shared: State<'_, Shared>) -> OriginStatus {
    with(&app, &shared, |node| node.origin_status())
}

/// What the user allows this device to give.
#[tauri::command]
#[specta::specta]
pub fn get_sharing_limits(app: AppHandle, shared: State<'_, Shared>) -> SharingLimits {
    with(&app, &shared, |node| node.sharing_limits())
}

/// Changes what the user allows.
#[tauri::command]
#[specta::specta]
pub fn set_sharing_limits(
    app: AppHandle,
    shared: State<'_, Shared>,
    limits: SharingLimits,
) -> Result<SharingLimits, NodeError> {
    with(&app, &shared, |node| node.set_sharing_limits(limits))
}

/// What this device gives.
#[tauri::command]
#[specta::specta]
pub fn get_sharing_usage(app: AppHandle, shared: State<'_, Shared>) -> SharingUsage {
    with(&app, &shared, |node| node.sharing_usage())
}

/// Reads a link a person pasted: a release, or a server and what it
/// lists.
#[tauri::command]
#[specta::specta]
pub fn open_link(
    app: AppHandle,
    shared: State<'_, Shared>,
    link: String,
) -> Result<Opened, NodeError> {
    with(&app, &shared, |node| node.open_link(&link))
}

/// Follows a server: what it lists appears in the library.
#[tauri::command]
#[specta::specta]
pub fn add_server(
    app: AppHandle,
    shared: State<'_, Shared>,
    link: String,
) -> Result<ServerDetails, NodeError> {
    with(&app, &shared, |node| node.add_server(&link))
}

/// The servers this device follows.
#[tauri::command]
#[specta::specta]
pub fn get_servers(app: AppHandle, shared: State<'_, Shared>) -> Vec<ServerSummary> {
    with(&app, &shared, |node| node.servers())
}

/// A followed server's page.
#[tauri::command]
#[specta::specta]
pub fn get_server(
    app: AppHandle,
    shared: State<'_, Shared>,
    id: String,
) -> Result<ServerDetails, NodeError> {
    with(&app, &shared, |node| node.server(&id))
}

/// Stops following a server.
#[tauri::command]
#[specta::specta]
pub fn remove_server(
    app: AppHandle,
    shared: State<'_, Shared>,
    id: String,
) -> Result<(), NodeError> {
    with(&app, &shared, |node| node.remove_server(&id))
}

/// The servers this app runs.
#[tauri::command]
#[specta::specta]
pub fn get_operated_servers(app: AppHandle, shared: State<'_, Shared>) -> Vec<OperatedServer> {
    with(&app, &shared, |node| node.operated_servers())
}

/// Becomes a server's operator, with the code it printed.
#[tauri::command]
#[specta::specta]
pub fn pair_operator(
    app: AppHandle,
    shared: State<'_, Shared>,
    address: String,
    code: String,
) -> Result<OperatedServer, NodeError> {
    with(&app, &shared, |node| node.pair_operator(&address, &code))
}

/// Asks a server this app runs how it is.
#[tauri::command]
#[specta::specta]
pub fn get_operator_overview(
    app: AppHandle,
    shared: State<'_, Shared>,
    server_id: String,
) -> Result<OperatorOverview, NodeError> {
    with(&app, &shared, |node| node.operator_overview(&server_id))
}

/// Sets what the server says of itself.
#[tauri::command]
#[specta::specta]
pub fn set_server_profile(
    app: AppHandle,
    shared: State<'_, Shared>,
    server_id: String,
    profile: ServerProfileInput,
) -> Result<OperatorOverview, NodeError> {
    with(&app, &shared, |node| {
        node.set_server_profile(&server_id, profile)
    })
}

/// Makes an invite for one artist.
#[tauri::command]
#[specta::specta]
pub fn create_invite(
    app: AppHandle,
    shared: State<'_, Shared>,
    server_id: String,
    note: String,
    days: u32,
) -> Result<NewInvite, NodeError> {
    with(&app, &shared, |node| {
        node.create_invite(&server_id, &note, days)
    })
}

/// Voids an invite nobody used.
#[tauri::command]
#[specta::specta]
pub fn revoke_invite(
    app: AppHandle,
    shared: State<'_, Shared>,
    server_id: String,
    invite_id: String,
) -> Result<OperatorOverview, NodeError> {
    with(&app, &shared, |node| {
        node.revoke_invite(&server_id, &invite_id)
    })
}

/// The quality music is played and kept in.
#[tauri::command]
#[specta::specta]
pub fn get_quality(app: AppHandle, shared: State<'_, Shared>) -> Quality {
    with(&app, &shared, |node| node.quality())
}

/// Changes it, from the next track started.
#[tauri::command]
#[specta::specta]
pub fn set_quality(app: AppHandle, shared: State<'_, Shared>, quality: Quality) -> Quality {
    with(&app, &shared, |node| node.set_quality(quality))
}

/// What the artist says of themselves, to edit.
#[tauri::command]
#[specta::specta]
pub fn get_artist_page(app: AppHandle, shared: State<'_, Shared>) -> Result<ArtistPage, NodeError> {
    with(&app, &shared, |node| node.artist_page())
}

/// Replaces it: signed here, sent to the artist's server, public.
#[tauri::command]
#[specta::specta]
pub fn set_artist_page(
    app: AppHandle,
    shared: State<'_, Shared>,
    page: ArtistPage,
) -> Result<ArtistPage, NodeError> {
    with(&app, &shared, |node| node.set_artist_page(page))
}

/// The artist identity, if any.
#[tauri::command]
#[specta::specta]
pub fn get_identity(app: AppHandle, shared: State<'_, Shared>) -> IdentityStatus {
    with(&app, &shared, |node| node.identity())
}

/// Creates an artist identity; its keys stay on this machine.
#[tauri::command]
#[specta::specta]
pub fn create_identity(
    app: AppHandle,
    shared: State<'_, Shared>,
    name: String,
) -> Result<IdentityStatus, NodeError> {
    with(&app, &shared, |node| node.create_identity(&name))
}

/// The recovery key, to print.
#[tauri::command]
#[specta::specta]
pub fn export_recovery_backup(
    app: AppHandle,
    shared: State<'_, Shared>,
) -> Result<RecoveryBackup, NodeError> {
    with(&app, &shared, |node| node.export_recovery_backup())
}

/// Confirms the backup by giving the words asked for.
#[tauri::command]
#[specta::specta]
pub fn confirm_recovery_backup(
    app: AppHandle,
    shared: State<'_, Shared>,
    words: Vec<String>,
) -> Result<IdentityStatus, NodeError> {
    with(&app, &shared, |node| node.confirm_recovery_backup(&words))
}
