use serde_json::{Value, json};

use crate::http::handlers::episode_bookmarks;
use crate::models::User;

use super::super::tool_text;

pub(in crate::http::handlers::mcp) async fn tool_list_bookmarks(user: &User, args: &Value) -> Result<Value, String> {
    let episode_id = args.get("episode_id").and_then(Value::as_u64);
    let bookmarks = match episode_id {
        Some(episode_id) => {
            let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id)
                .await
                .map_err(|e| e.to_string())?
            else {
                return Err("Episode not found".to_string());
            };
            episode_bookmarks::bookmarks_for_episode(user.id, episode.id)
                .await
                .map_err(|e| e.to_string())?
        }
        None => episode_bookmarks::bookmarks_for_user(user.id)
            .await
            .map_err(|e| e.to_string())?,
    };
    let items: Vec<Value> = bookmarks.iter().map(episode_bookmarks::bookmark_json).collect();
    Ok(tool_text(&json!({ "bookmarks": items }), false))
}

pub(in crate::http::handlers::mcp) async fn tool_add_bookmark(user: &User, args: &Value) -> Result<Value, String> {
    let episode_id = args
        .get("episode_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "Missing required integer parameter: episode_id".to_string())?;
    let position = args
        .get("position_seconds")
        .and_then(Value::as_i64)
        .ok_or_else(|| "Missing required integer parameter: position_seconds".to_string())?;
    episode_bookmarks::validate_position(position).map_err(str::to_string)?;
    let note = args.get("note").and_then(Value::as_str).map(str::to_string);
    let note = episode_bookmarks::clean_note(note)?;
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Err("Episode not found".to_string());
    };
    let (bookmark, created) = episode_bookmarks::save_bookmark(user.id, episode.id, position, note.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    Ok(tool_text(
        &json!({ "bookmark": episode_bookmarks::bookmark_json(&bookmark), "created": created }),
        false,
    ))
}

pub(in crate::http::handlers::mcp) async fn tool_delete_bookmark(user: &User, args: &Value) -> Result<Value, String> {
    let episode_id = args
        .get("episode_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "Missing required integer parameter: episode_id".to_string())?;
    let bookmark_id = args
        .get("bookmark_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "Missing required integer parameter: bookmark_id".to_string())?;
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Err("Episode not found".to_string());
    };
    let removed = episode_bookmarks::delete_owned_bookmark(user.id, episode.id, bookmark_id)
        .await
        .map_err(|e| e.to_string())?;
    if !removed {
        return Err("Bookmark not found".to_string());
    }
    Ok(tool_text(
        &json!({ "deleted": true, "bookmark_id": bookmark_id }),
        false,
    ))
}
