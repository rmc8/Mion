use std::collections::HashMap;

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::{
    playlists::{self, AddPlaylistItemRequest, CreatePlaylistRequest, ReorderPlaylistRequest},
    smart_playlists::{
        self, CreateSmartPlaylistRequest, EnqueueSmartPlaylistRequest, SmartPlaylistFilters, UpdateSmartPlaylistRequest,
    },
};
use crate::models::{Episode, Playlist, PlaylistItem, User};

use super::super::tool_text;
use super::util::{required_u64, response_payload};

pub(in crate::http::handlers::mcp) async fn tool_create_playlist(user: User, args: &Value) -> Result<Value, String> {
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "Missing required string parameter: name".to_string())?
        .to_string();
    let description = args.get("description").and_then(Value::as_str).map(str::to_string);
    let response = playlists::store(Authenticated(user), Valid(CreatePlaylistRequest { name, description }))
        .await
        .map_err(|err| err.to_string())?;
    Ok(tool_text(&response_payload(response).await?, false))
}

pub(in crate::http::handlers::mcp) async fn tool_add_to_playlist(user: User, args: &Value) -> Result<Value, String> {
    let playlist_id = required_u64(args, "playlist_id")?;
    let episode_id = required_u64(args, "episode_id")?;
    let response = playlists::add_item(
        Authenticated(user),
        Params(playlist_id),
        Valid(AddPlaylistItemRequest { episode_id }),
    )
    .await
    .map_err(|err| err.to_string())?;
    let payload = response_payload(response).await?;
    Ok(tool_text(
        &json!({ "playlist_id": playlist_id, "episode_id": episode_id, "item": payload }),
        false,
    ))
}

pub(in crate::http::handlers::mcp) async fn tool_remove_from_playlist(
    user: User,
    args: &Value,
) -> Result<Value, String> {
    let playlist_id = required_u64(args, "playlist_id")?;
    let episode_id = required_u64(args, "episode_id")?;
    let response = playlists::remove_item(Authenticated(user), Params((playlist_id, episode_id)))
        .await
        .map_err(|err| err.to_string())?;
    response_payload(response).await?;
    Ok(tool_text(
        &json!({ "removed": true, "playlist_id": playlist_id, "episode_id": episode_id }),
        false,
    ))
}

pub(in crate::http::handlers::mcp) async fn tool_delete_playlist(user: User, args: &Value) -> Result<Value, String> {
    let playlist_id = required_u64(args, "playlist_id")?;
    let response = playlists::destroy(Authenticated(user), Params(playlist_id))
        .await
        .map_err(|err| err.to_string())?;
    response_payload(response).await?;
    Ok(tool_text(
        &json!({ "deleted": true, "playlist_id": playlist_id }),
        false,
    ))
}

pub(in crate::http::handlers::mcp) async fn tool_update_playlist(user: User, args: &Value) -> Result<Value, String> {
    let playlist_id = required_u64(args, "playlist_id")?;
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "Missing required string parameter: name".to_string())?
        .to_string();
    let description = args.get("description").and_then(Value::as_str).map(str::to_string);
    let response = playlists::update_playlist(
        Authenticated(user),
        Params(playlist_id),
        Valid(CreatePlaylistRequest { name, description }),
    )
    .await
    .map_err(|err| err.to_string())?;
    Ok(tool_text(&response_payload(response).await?, false))
}

pub(in crate::http::handlers::mcp) async fn tool_reorder_playlist(user: User, args: &Value) -> Result<Value, String> {
    let playlist_id = required_u64(args, "playlist_id")?;
    let episode_ids = args
        .get("episode_ids")
        .and_then(Value::as_array)
        .ok_or_else(|| "Missing required array parameter: episode_ids".to_string())?
        .iter()
        .filter_map(Value::as_u64)
        .collect::<Vec<_>>();
    let response = playlists::reorder(
        Authenticated(user),
        Params(playlist_id),
        Valid(ReorderPlaylistRequest { episode_ids }),
    )
    .await
    .map_err(|err| err.to_string())?;
    Ok(tool_text(&response_payload(response).await?, false))
}

pub(in crate::http::handlers::mcp) async fn tool_list_smart_playlists(user: User) -> Result<Value, String> {
    let response = smart_playlists::index(Authenticated(user))
        .await
        .map_err(|err| err.to_string())?;
    Ok(tool_text(&response_payload(response).await?, false))
}

pub(in crate::http::handlers::mcp) async fn tool_update_smart_playlist(
    user: User,
    args: &Value,
) -> Result<Value, String> {
    let smart_playlist_id = required_u64(args, "smart_playlist_id")?;
    let name = args.get("name").and_then(Value::as_str).map(str::to_string);
    let filters = match args.get("filters") {
        Some(value) if !value.is_null() => Some(
            serde_json::from_value::<SmartPlaylistFilters>(value.clone())
                .map_err(|err| format!("Invalid filters: {err}"))?,
        ),
        _ => None,
    };
    let response = smart_playlists::update(
        Authenticated(user),
        Params(smart_playlist_id),
        Valid(UpdateSmartPlaylistRequest { name, filters }),
    )
    .await
    .map_err(|err| err.to_string())?;
    Ok(tool_text(&response_payload(response).await?, false))
}

pub(in crate::http::handlers::mcp) async fn tool_delete_smart_playlist(
    user: User,
    args: &Value,
) -> Result<Value, String> {
    let smart_playlist_id = required_u64(args, "smart_playlist_id")?;
    let response = smart_playlists::destroy(Authenticated(user), Params(smart_playlist_id))
        .await
        .map_err(|err| err.to_string())?;
    response_payload(response).await?;
    Ok(tool_text(
        &json!({ "deleted": true, "smart_playlist_id": smart_playlist_id }),
        false,
    ))
}

pub(in crate::http::handlers::mcp) async fn tool_create_smart_playlist(
    user: User,
    args: &Value,
) -> Result<Value, String> {
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "Missing required string parameter: name".to_string())?
        .to_string();
    let filters_value = args.get("filters").cloned().unwrap_or_else(|| json!({}));
    let filters: SmartPlaylistFilters =
        serde_json::from_value(filters_value).map_err(|err| format!("Invalid filters: {err}"))?;
    let response = smart_playlists::store(Authenticated(user), Valid(CreateSmartPlaylistRequest { name, filters }))
        .await
        .map_err(|err| err.to_string())?;
    Ok(tool_text(&response_payload(response).await?, false))
}

pub(in crate::http::handlers::mcp) async fn tool_enqueue_smart_playlist(
    user: User,
    args: &Value,
) -> Result<Value, String> {
    let smart_playlist_id = required_u64(args, "smart_playlist_id")?;
    let mode = args.get("mode").and_then(Value::as_str).map(str::to_string);
    let response = smart_playlists::enqueue(
        Authenticated(user),
        Params(smart_playlist_id),
        Valid(EnqueueSmartPlaylistRequest { mode }),
    )
    .await
    .map_err(|err| err.to_string())?;
    Ok(tool_text(&response_payload(response).await?, false))
}

pub(in crate::http::handlers::mcp) async fn tool_list_playlists(user: &User) -> Result<Value, String> {
    let playlists = Playlist::query()
        .filter(Playlist::user_id.eq(user.id))
        .order_by(Playlist::created_at.desc())
        .get()
        .await
        .map_err(|e| e.to_string())?;
    let rows: Vec<Value> = playlists
        .into_iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "description": p.description,
            })
        })
        .collect();
    Ok(tool_text(&json!(rows), false))
}

pub(in crate::http::handlers::mcp) async fn tool_get_playlist(user: &User, args: &Value) -> Result<Value, String> {
    let playlist_id = args
        .get("playlist_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "Missing required integer parameter: playlist_id".to_string())?;
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(playlist_id) & Playlist::user_id.eq(user.id))
        .await
        .map_err(|e| e.to_string())?
    else {
        return Err("Playlist not found".to_string());
    };
    let items = PlaylistItem::query()
        .filter(PlaylistItem::playlist_id.eq(playlist.id))
        .order_by(PlaylistItem::position.asc())
        .get()
        .await
        .map_err(|e| e.to_string())?;
    let episode_ids: Vec<u64> = items.iter().map(|i| i.episode_id).collect();
    let episodes: HashMap<u64, (String, Option<i64>)> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        Episode::query()
            .filter(Episode::id.is_in(episode_ids))
            .get()
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|e| (e.id, (e.title, e.duration_seconds)))
            .collect()
    };

    Ok(tool_text(
        &json!({
            "id": playlist.id,
            "name": playlist.name,
            "description": playlist.description,
            "items": items
                .into_iter()
                .map(|item| {
                    let ep = episodes.get(&item.episode_id);
                    json!({
                        "episode_id": item.episode_id,
                        "position": item.position,
                        "title": ep.map(|(t, _)| t.as_str()),
                        "duration_seconds": ep.and_then(|(_, d)| *d),
                    })
                })
                .collect::<Vec<_>>(),
        }),
        false,
    ))
}
