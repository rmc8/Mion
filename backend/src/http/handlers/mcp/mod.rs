mod schema;
mod tools;

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::{
    podcasts, queue,
    stats::{self, StatsQuery},
};
use crate::models::User;

use schema::tool_definitions;
use tools::{
    response_payload, tool_add_bookmark, tool_add_to_playlist, tool_add_to_queue, tool_archive_inbox, tool_ask_library,
    tool_create_playlist, tool_create_smart_playlist, tool_delete_bookmark, tool_delete_playlist,
    tool_delete_smart_playlist, tool_enqueue_smart_playlist, tool_follow_host, tool_get_episode,
    tool_get_episode_transcript, tool_get_playlist, tool_list_bookmarks, tool_list_episodes,
    tool_list_host_suggestions, tool_list_hosts, tool_list_playlists, tool_list_podcasts, tool_list_smart_playlists,
    tool_mark_episode_played, tool_remove_from_playlist, tool_remove_from_queue, tool_reorder_playlist,
    tool_search_transcripts, tool_semantic_search, tool_subscribe_podcast, tool_toggle_favorite, tool_unfollow_host,
    tool_update_playlist, tool_update_smart_playlist,
};

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "mion";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: Option<String>,
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

fn rpc_ok(id: &Value, result: &Value) -> Response {
    Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    }))
    .into_response()
}

fn rpc_err(id: &Value, code: i32, message: impl Into<String>) -> Response {
    Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        }
    }))
    .into_response()
}

pub(super) fn tool_text(value: &Value, is_error: bool) -> Value {
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error,
    })
}

/// Discovery metadata for `GET /api/v1/mcp`.
pub async fn info() -> Json<Value> {
    Json(json!({
        "name": SERVER_NAME,
        "version": SERVER_VERSION,
        "protocol_version": PROTOCOL_VERSION,
        "transport": "streamable-http",
        "endpoint": "/api/v1/mcp",
        "auth": ["X-API-Key", "Authorization: Bearer <token>"],
        "openapi": "/api/v1/openapi.json",
    }))
}

/// MCP JSON-RPC 2.0 endpoint (`POST /api/v1/mcp`).
pub async fn handle(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Json(raw): Json<Value>,
) -> laravel::Result<Response> {
    let req: JsonRpcRequest = match serde_json::from_value(raw) {
        Ok(r) => r,
        Err(e) => return Ok(rpc_err(&Value::Null, -32700, format!("Parse error: {e}"))),
    };
    let id = req.id.clone().unwrap_or(Value::Null);

    if req.jsonrpc.as_deref().is_some_and(|v| v != "2.0") {
        return Ok(rpc_err(&id, -32600, "Invalid JSON-RPC version; expected '2.0'"));
    }

    if req.method.starts_with("notifications/") || req.id.is_none() {
        return Ok(StatusCode::ACCEPTED.into_response());
    }

    match req.method.as_str() {
        "initialize" => Ok(rpc_ok(
            &id,
            &json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {
                    "tools": { "listChanged": false }
                },
                "serverInfo": {
                    "name": SERVER_NAME,
                    "version": SERVER_VERSION,
                }
            }),
        )),
        "ping" => Ok(rpc_ok(&id, &json!({}))),
        "tools/list" => Ok(rpc_ok(&id, &json!({ "tools": tool_definitions() }))),
        "tools/call" => {
            let name = req.params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = req.params.get("arguments").cloned().unwrap_or_else(|| json!({}));

            match call_tool(user, mion, name, &args).await {
                Ok(result) => Ok(rpc_ok(&id, &result)),
                Err(msg) => Ok(rpc_ok(&id, &tool_text(&json!({ "error": msg }), true))),
            }
        }
        other => Ok(rpc_err(&id, -32601, format!("Method not found: {other}"))),
    }
}

async fn call_tool(user: User, mion: Section<Mion>, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "list_podcasts" => tool_list_podcasts(&user, args).await,
        "list_episodes" => tool_list_episodes(&user, args).await,
        "get_episode" => tool_get_episode(&user, args).await,
        "get_queue" => {
            let Json(payload) = queue::index(Authenticated(user)).await.map_err(|e| e.to_string())?;
            Ok(tool_text(&payload, false))
        }
        "add_to_queue" => tool_add_to_queue(user, args).await,
        "toggle_favorite" => tool_toggle_favorite(user, args).await,
        "get_listening_stats" => {
            let year = args.get("year").and_then(Value::as_str).map(String::from);
            let Json(payload) = stats::overview(Authenticated(user), Query(StatsQuery { year }))
                .await
                .map_err(|e| e.to_string())?;
            Ok(tool_text(&payload, false))
        }
        "subscribe_podcast" => tool_subscribe_podcast(user, mion, args).await,
        "unsubscribe_podcast" => {
            let podcast_id = args
                .get("podcast_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing required integer parameter: podcast_id".to_string())?;
            let _ = podcasts::unsubscribe(Authenticated(user), Params(podcast_id))
                .await
                .map_err(|e| e.to_string())?;
            Ok(tool_text(
                &json!({ "unsubscribed": true, "podcast_id": podcast_id }),
                false,
            ))
        }
        "refresh_podcast" => {
            let podcast_id = args
                .get("podcast_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing required integer parameter: podcast_id".to_string())?;
            let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
            let response = podcasts::refresh(
                Authenticated(user),
                mion,
                Params(podcast_id),
                Query(podcasts::RefreshQuery { force: Some(force) }),
            )
            .await
            .map_err(|e| e.to_string())?;
            let result = response_payload(response).await?;
            let mut payload = result.as_object().cloned().unwrap_or_default();
            payload.insert("refreshed".to_string(), Value::Bool(true));
            payload.insert("podcast_id".to_string(), json!(podcast_id));
            payload.insert("force".to_string(), json!(force));
            Ok(tool_text(&Value::Object(payload), false))
        }
        "remove_from_queue" => tool_remove_from_queue(user, args).await,
        "clear_queue" => {
            let _ = queue::clear(Authenticated(user)).await.map_err(|e| e.to_string())?;
            Ok(tool_text(&json!({ "cleared": true }), false))
        }
        "list_playlists" => tool_list_playlists(&user).await,
        "get_playlist" => tool_get_playlist(&user, args).await,
        "create_playlist" => tool_create_playlist(user, args).await,
        "add_to_playlist" => tool_add_to_playlist(user, args).await,
        "remove_from_playlist" => tool_remove_from_playlist(user, args).await,
        "delete_playlist" => tool_delete_playlist(user, args).await,
        "update_playlist" => tool_update_playlist(user, args).await,
        "reorder_playlist" => tool_reorder_playlist(user, args).await,
        "list_smart_playlists" => tool_list_smart_playlists(user).await,
        "update_smart_playlist" => tool_update_smart_playlist(user, args).await,
        "delete_smart_playlist" => tool_delete_smart_playlist(user, args).await,
        "archive_inbox" => tool_archive_inbox(user, args).await,
        "mark_episode_played" => tool_mark_episode_played(user, mion, args).await,
        "create_smart_playlist" => tool_create_smart_playlist(user, args).await,
        "enqueue_smart_playlist" => tool_enqueue_smart_playlist(user, args).await,
        "list_bookmarks" => tool_list_bookmarks(&user, args).await,
        "add_bookmark" => tool_add_bookmark(&user, args).await,
        "delete_bookmark" => tool_delete_bookmark(&user, args).await,
        "search_transcripts" => tool_search_transcripts(&user, args).await,
        "semantic_search" => tool_semantic_search(&user, mion, args).await,
        "ask_library" => tool_ask_library(&user, mion, args).await,
        "get_episode_transcript" => tool_get_episode_transcript(&user, mion, args).await,
        "list_hosts" => tool_list_hosts(&user, args).await,
        "list_host_suggestions" => tool_list_host_suggestions(&user).await,
        "follow_host" => tool_follow_host(user, args).await,
        "unfollow_host" => tool_unfollow_host(user, args).await,
        other => Err(format!("Unknown tool: {other}")),
    }
}
