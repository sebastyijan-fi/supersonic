//! Calling a node by command name, with JSON in and out.
//!
//! The names and argument names are exactly those of the app's commands
//! (`src-tauri/src/commands.rs`), so that whatever speaks to the app can
//! speak to the bridge. A test in the app's crate checks the two lists
//! against each other.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::contract::{Node, NodeError, Problem, Severity};

/// Every command, by name.
pub const COMMANDS: [&str; 53] = [
    "get_library",
    "get_release",
    "get_artist",
    "play",
    "pause",
    "resume",
    "seek",
    "next_track",
    "previous_track",
    "set_volume",
    "get_playback",
    "pin_artist",
    "unpin_artist",
    "remove_release",
    "follow_artist",
    "unfollow_artist",
    "get_front_page",
    "keep_release",
    "unkeep_release",
    "search",
    "remove_artist",
    "read_folder",
    "create_draft",
    "update_draft",
    "validate_draft",
    "publish_draft",
    "discard_draft",
    "pair_origin",
    "join_server",
    "unpair_origin",
    "get_origin_status",
    "get_sharing_limits",
    "set_sharing_limits",
    "get_sharing_usage",
    "open_link",
    "add_server",
    "get_servers",
    "get_server",
    "remove_server",
    "get_operated_servers",
    "pair_operator",
    "get_operator_overview",
    "set_server_profile",
    "create_invite",
    "revoke_invite",
    "get_quality",
    "set_quality",
    "get_artist_page",
    "set_artist_page",
    "get_identity",
    "create_identity",
    "export_recovery_backup",
    "confirm_recovery_backup",
];

fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, NodeError> {
    let value = args.get(name).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|error| NodeError::Invalid {
        problems: vec![Problem {
            field: name.into(),
            message: error.to_string(),
            severity: Severity::Error,
        }],
    })
}

fn out<T: Serialize>(value: T) -> Result<Value, NodeError> {
    Ok(serde_json::to_value(value).expect("contract types are plain data"))
}

/// Runs one command.
pub fn dispatch(node: &mut dyn Node, command: &str, args: &Value) -> Result<Value, NodeError> {
    match command {
        "get_library" => out(node.library()),
        "get_release" => out(node.release(&arg::<String>(args, "releaseId")?)?),
        "get_artist" => out(node.artist(&arg::<String>(args, "artistId")?)?),
        "play" => out(node.play(&arg::<String>(args, "releaseId")?, arg(args, "trackIndex")?)?),
        "pause" => out(node.pause()),
        "resume" => out(node.resume()),
        "seek" => out(node.seek(arg(args, "positionMs")?)),
        "next_track" => out(node.next()),
        "previous_track" => out(node.previous()),
        "set_volume" => out(node.set_volume(arg(args, "volume")?)),
        "get_playback" => out(node.playback()),
        "pin_artist" => out(node.pin_artist(&arg::<String>(args, "artistId")?)?),
        "unpin_artist" => out(node.unpin_artist(&arg::<String>(args, "artistId")?)?),
        "follow_artist" => out(node.follow_artist(&arg::<String>(args, "artistId")?)?),
        "unfollow_artist" => out(node.unfollow_artist(&arg::<String>(args, "artistId")?)?),
        "get_front_page" => out(node.front_page()),
        "keep_release" => out(node.keep_release(&arg::<String>(args, "releaseId")?)?),
        "unkeep_release" => out(node.unkeep_release(&arg::<String>(args, "releaseId")?)?),
        "search" => out(node.search(&arg::<String>(args, "query")?)),
        "remove_release" => out(node.remove_release(&arg::<String>(args, "releaseId")?)?),
        "remove_artist" => out(node.remove_artist(&arg::<String>(args, "artistId")?)?),
        "read_folder" => out(node.read_folder(&arg::<String>(args, "path")?)?),
        "create_draft" => out(node.create_draft(arg(args, "input")?)?),
        "update_draft" => {
            out(node.update_draft(&arg::<String>(args, "draftId")?, arg(args, "input")?)?)
        }
        "validate_draft" => out(node.validate_draft(&arg::<String>(args, "draftId")?)?),
        "publish_draft" => out(node.publish_draft(&arg::<String>(args, "draftId")?)?),
        "discard_draft" => out(node.discard_draft(&arg::<String>(args, "draftId")?)?),
        "pair_origin" => out(node.pair_origin(&arg::<String>(args, "code")?)?),
        "join_server" => out(node.join_server(&arg::<String>(args, "invite")?)?),
        "unpair_origin" => out(node.unpair_origin()),
        "get_origin_status" => out(node.origin_status()),
        "get_sharing_limits" => out(node.sharing_limits()),
        "set_sharing_limits" => out(node.set_sharing_limits(arg(args, "limits")?)?),
        "get_sharing_usage" => out(node.sharing_usage()),
        "open_link" => out(node.open_link(&arg::<String>(args, "link")?)?),
        "add_server" => out(node.add_server(&arg::<String>(args, "link")?)?),
        "get_servers" => out(node.servers()),
        "get_server" => out(node.server(&arg::<String>(args, "id")?)?),
        "remove_server" => out(node.remove_server(&arg::<String>(args, "id")?)?),
        "get_operated_servers" => out(node.operated_servers()),
        "pair_operator" => out(node.pair_operator(
            &arg::<String>(args, "address")?,
            &arg::<String>(args, "code")?,
        )?),
        "get_operator_overview" => out(node.operator_overview(&arg::<String>(args, "serverId")?)?),
        "set_server_profile" => {
            out(node.set_server_profile(&arg::<String>(args, "serverId")?, arg(args, "profile")?)?)
        }
        "create_invite" => out(node.create_invite(
            &arg::<String>(args, "serverId")?,
            &arg::<String>(args, "note")?,
            arg(args, "days")?,
        )?),
        "revoke_invite" => out(node.revoke_invite(
            &arg::<String>(args, "serverId")?,
            &arg::<String>(args, "inviteId")?,
        )?),
        "get_quality" => out(node.quality()),
        "set_quality" => out(node.set_quality(arg(args, "quality")?)),
        "get_artist_page" => out(node.artist_page()?),
        "set_artist_page" => out(node.set_artist_page(arg(args, "page")?)?),
        "get_identity" => out(node.identity()),
        "create_identity" => out(node.create_identity(&arg::<String>(args, "name")?)?),
        "export_recovery_backup" => out(node.export_recovery_backup()?),
        "confirm_recovery_backup" => {
            out(node.confirm_recovery_backup(&arg::<Vec<String>>(args, "words")?)?)
        }
        other => Err(NodeError::NotFound {
            what: format!("command {other}"),
        }),
    }
}
