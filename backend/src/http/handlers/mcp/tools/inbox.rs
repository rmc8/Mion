use laravel::config::Section;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::{
    inbox::{self, TriageRequest},
    library::{self, BulkEpisodeRequest},
};
use crate::models::User;

use super::super::tool_text;
use super::util::{required_u64, response_payload};

pub(in crate::http::handlers::mcp) async fn tool_archive_inbox(user: User, args: &Value) -> Result<Value, String> {
    let episode_ids: Vec<u64> = args
        .get("episode_ids")
        .and_then(Value::as_array)
        .ok_or_else(|| "Missing required integer array parameter: episode_ids".to_string())?
        .iter()
        .filter_map(Value::as_u64)
        .collect();
    let archived = args.get("archived").and_then(Value::as_bool).unwrap_or(true);
    let request = TriageRequest {
        episode_ids: episode_ids.clone(),
    };
    let response = if archived {
        inbox::archive(Authenticated(user), Valid(request)).await
    } else {
        inbox::unarchive(Authenticated(user), Valid(request)).await
    }
    .map_err(|err| err.to_string())?;
    let payload = response_payload(response).await?;
    Ok(tool_text(
        &json!({ "archived": archived, "episode_ids": episode_ids, "result": payload }),
        false,
    ))
}

pub(in crate::http::handlers::mcp) async fn tool_mark_episode_played(
    user: User,
    mion: Section<Mion>,
    args: &Value,
) -> Result<Value, String> {
    let episode_id = required_u64(args, "episode_id")?;
    let completed = args.get("completed").and_then(Value::as_bool).unwrap_or(true);
    let action = if completed { "mark_played" } else { "mark_unplayed" };
    let response = library::bulk(
        Authenticated(user),
        mion,
        Valid(BulkEpisodeRequest {
            action: action.to_string(),
            episode_ids: vec![episode_id],
        }),
    )
    .await
    .map_err(|err| err.to_string())?;
    let payload = response_payload(response).await?;
    Ok(tool_text(
        &json!({ "episode_id": episode_id, "completed": completed, "result": payload }),
        false,
    ))
}
