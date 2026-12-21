use std::collections::{HashMap, HashSet};

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::{
    favorites,
    podcasts::{self, CreatePodcastRequest},
    queue::{self, AddToQueueRequest},
    stats::{self, StatsQuery},
};
use crate::models::{Episode, FavoriteEpisode, FavoritePodcast, PlaybackPosition, Podcast, Subscription, User};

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

fn rpc_ok(id: Value, result: Value) -> Response {
    Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    }))
    .into_response()
}

fn rpc_err(id: Value, code: i32, message: impl Into<String>) -> Response {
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

fn tool_text(value: &Value, is_error: bool) -> Value {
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
        Err(e) => return Ok(rpc_err(Value::Null, -32700, format!("Parse error: {e}"))),
    };
    let id = req.id.clone().unwrap_or(Value::Null);

    if req.jsonrpc.as_deref().is_some_and(|v| v != "2.0") {
        return Ok(rpc_err(id, -32600, "Invalid JSON-RPC version; expected '2.0'"));
    }

    // Notifications have no `id` and expect 202 Accepted with an empty body.
    if req.method.starts_with("notifications/") || req.id.is_none() {
        return Ok(StatusCode::ACCEPTED.into_response());
    }

    match req.method.as_str() {
        "initialize" => Ok(rpc_ok(
            id,
            json!({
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
        "ping" => Ok(rpc_ok(id, json!({}))),
        "tools/list" => Ok(rpc_ok(id, json!({ "tools": tool_definitions() }))),
        "tools/call" => {
            let name = req.params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = req
                .params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            match call_tool(user, mion, name, &args).await {
                Ok(result) => Ok(rpc_ok(id, result)),
                Err(msg) => Ok(rpc_ok(id, tool_text(&json!({ "error": msg }), true))),
            }
        }
        other => Ok(rpc_err(id, -32601, format!("Method not found: {other}"))),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_podcasts",
            "description": "List podcasts the authenticated user is subscribed to.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "q": { "type": "string", "description": "Optional title or author filter." }
                }
            }
        },
        {
            "name": "list_episodes",
            "description": "List and filter podcast episodes across subscribed shows.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "podcast_id": { "type": "integer", "description": "Filter by podcast ID." },
                    "q": { "type": "string", "description": "Keyword search on episode title or description." },
                    "status": { "type": "string", "enum": ["unplayed", "in_progress", "completed"] },
                    "favorite": { "type": "boolean", "description": "If true, return only favorited episodes." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                }
            }
        },
        {
            "name": "get_episode",
            "description": "Get full metadata and show notes for a specific episode.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id"],
                "properties": {
                    "episode_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "get_queue",
            "description": "Get the user's current playback queue and total remaining duration.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "add_to_queue",
            "description": "Add an episode to the playback queue.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id"],
                "properties": {
                    "episode_id": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["play_next", "append"], "default": "append" }
                }
            }
        },
        {
            "name": "toggle_favorite",
            "description": "Favorite or unfavorite a podcast or episode.",
            "inputSchema": {
                "type": "object",
                "required": ["target", "id", "favorite"],
                "properties": {
                    "target": { "type": "string", "enum": ["podcast", "episode"] },
                    "id": { "type": "integer" },
                    "favorite": { "type": "boolean" }
                }
            }
        },
        {
            "name": "get_listening_stats",
            "description": "Get listening statistics and year-in-review summary.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "year": { "type": "string", "description": "Four-digit year (e.g. '2026') or 'all'." }
                }
            }
        },
        {
            "name": "subscribe_podcast",
            "description": "Subscribe to a podcast by RSS feed URL.",
            "inputSchema": {
                "type": "object",
                "required": ["rss_url"],
                "properties": {
                    "rss_url": { "type": "string", "format": "uri" }
                }
            }
        }
    ])
}

async fn call_tool(user: User, mion: Section<Mion>, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "list_podcasts" => {
            let query_filter = args
                .get("q")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty());

            let subs = Subscription::query()
                .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
                .get()
                .await
                .map_err(|e| e.to_string())?;
            let podcast_ids: Vec<u64> = subs.into_iter().map(|s| s.podcast_id).collect();
            if podcast_ids.is_empty() {
                return Ok(tool_text(&json!([]), false));
            }

            let fav_ids: HashSet<u64> = FavoritePodcast::query()
                .filter(FavoritePodcast::user_id.eq(user.id))
                .get()
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|f| f.podcast_id)
                .collect();

            let podcasts = Podcast::query()
                .filter(Podcast::id.is_in(podcast_ids))
                .order_by(Podcast::title.asc())
                .get()
                .await
                .map_err(|e| e.to_string())?;

            let rows: Vec<Value> = podcasts
                .into_iter()
                .filter(|p| {
                    let Some(ref q) = query_filter else {
                        return true;
                    };
                    p.title.to_lowercase().contains(q)
                        || p.author.as_deref().is_some_and(|a| a.to_lowercase().contains(q))
                })
                .map(|p| {
                    json!({
                        "id": p.id,
                        "title": p.title,
                        "author": p.author,
                        "rss_url": p.rss_url,
                        "is_favorited": fav_ids.contains(&p.id),
                    })
                })
                .collect();

            Ok(tool_text(&json!(rows), false))
        }
        "list_episodes" => {
            let subs = Subscription::query()
                .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
                .get()
                .await
                .map_err(|e| e.to_string())?;
            let sub_ids: Vec<u64> = subs.into_iter().map(|s| s.podcast_id).collect();
            if sub_ids.is_empty() {
                return Ok(tool_text(&json!([]), false));
            }

            let filter_podcast_id = args.get("podcast_id").and_then(Value::as_u64);
            let q = args
                .get("q")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty());
            let status_filter = args.get("status").and_then(Value::as_str);
            let fav_only = args.get("favorite").and_then(Value::as_bool).unwrap_or(false);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .map(|v| v.clamp(1, 100) as usize)
                .unwrap_or(20);

            let podcasts: HashMap<u64, String> = Podcast::query()
                .filter(Podcast::id.is_in(sub_ids.clone()))
                .get()
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|p| (p.id, p.title))
                .collect();

            let target_ids = match filter_podcast_id {
                Some(pid) if sub_ids.contains(&pid) => vec![pid],
                Some(_) => return Ok(tool_text(&json!([]), false)),
                None => sub_ids,
            };

            let episodes = Episode::query()
                .filter(Episode::podcast_id.is_in(target_ids))
                .order_by(Episode::published_at.desc())
                .get()
                .await
                .map_err(|e| e.to_string())?;

            let positions: HashMap<u64, PlaybackPosition> = PlaybackPosition::query()
                .filter(PlaybackPosition::user_id.eq(user.id))
                .get()
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|p| (p.episode_id, p))
                .collect();

            let fav_ids: HashSet<u64> = FavoriteEpisode::query()
                .filter(FavoriteEpisode::user_id.eq(user.id))
                .get()
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|f| f.episode_id)
                .collect();

            let rows: Vec<Value> = episodes
                .into_iter()
                .filter(|ep| {
                    if fav_only && !fav_ids.contains(&ep.id) {
                        return false;
                    }
                    if let Some(ref kw) = q {
                        let hit = ep.title.to_lowercase().contains(kw)
                            || ep
                                .description_plain
                                .as_deref()
                                .is_some_and(|d| d.to_lowercase().contains(kw));
                        if !hit {
                            return false;
                        }
                    }
                    if let Some(st) = status_filter {
                        let pos = positions.get(&ep.id);
                        let completed = pos.is_some_and(|p| p.completed);
                        let sec = pos.map_or(0, |p| p.position_seconds);
                        let matches = match st {
                            "completed" => completed,
                            "in_progress" => !completed && sec > 0,
                            "unplayed" => !completed && sec == 0,
                            _ => true,
                        };
                        if !matches {
                            return false;
                        }
                    }
                    true
                })
                .take(limit)
                .map(|ep| {
                    let pos = positions.get(&ep.id);
                    json!({
                        "id": ep.id,
                        "podcast_id": ep.podcast_id,
                        "podcast_title": podcasts.get(&ep.podcast_id),
                        "title": ep.title,
                        "duration_seconds": ep.duration_seconds,
                        "position_seconds": pos.map_or(0, |p| p.position_seconds),
                        "completed": pos.is_some_and(|p| p.completed),
                        "is_favorited": fav_ids.contains(&ep.id),
                        "published_at": ep.published_at.map(|d| d.as_second()),
                    })
                })
                .collect();

            Ok(tool_text(&json!(rows), false))
        }
        "get_episode" => {
            let episode_id = args
                .get("episode_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing required integer parameter: episode_id".to_string())?;
            let Some(ep) = Episode::find(episode_id).await.map_err(|e| e.to_string())? else {
                return Err("Episode not found".to_string());
            };
            let subscribed = Subscription::first_where(
                Subscription::user_id.eq(user.id)
                    & Subscription::podcast_id.eq(ep.podcast_id)
                    & Subscription::deleted_at.is_null(),
            )
            .await
            .map_err(|e| e.to_string())?
            .is_some();
            if !subscribed {
                return Err("Episode not found".to_string());
            }
            let podcast = Podcast::find(ep.podcast_id).await.map_err(|e| e.to_string())?;
            let pos = PlaybackPosition::first_where(
                PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(ep.id),
            )
            .await
            .map_err(|e| e.to_string())?;

            Ok(tool_text(
                &json!({
                    "id": ep.id,
                    "podcast_id": ep.podcast_id,
                    "podcast_title": podcast.map(|p| p.title),
                    "title": ep.title,
                    "description_plain": ep.description_plain,
                    "duration_seconds": ep.duration_seconds,
                    "position_seconds": pos.as_ref().map_or(0, |p| p.position_seconds),
                    "completed": pos.as_ref().is_some_and(|p| p.completed),
                    "published_at": ep.published_at.map(|d| d.as_second()),
                }),
                false,
            ))
        }
        "get_queue" => {
            let Json(payload) = queue::index(Authenticated(user))
                .await
                .map_err(|e| e.to_string())?;
            Ok(tool_text(&payload, false))
        }
        "add_to_queue" => {
            let episode_id = args
                .get("episode_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing required integer parameter: episode_id".to_string())?;
            let mode = args.get("mode").and_then(Value::as_str).map(String::from);
            let req = AddToQueueRequest { episode_id, mode };
            let _ = queue::store(Authenticated(user.clone()), Valid(req))
                .await
                .map_err(|e| e.to_string())?;
            let Json(payload) = queue::index(Authenticated(user))
                .await
                .map_err(|e| e.to_string())?;
            Ok(tool_text(&payload, false))
        }
        "toggle_favorite" => {
            let target = args
                .get("target")
                .and_then(Value::as_str)
                .ok_or_else(|| "Missing required parameter: target ('podcast' or 'episode')".to_string())?;
            let target_id = args
                .get("id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing required integer parameter: id".to_string())?;
            let fav = args
                .get("favorite")
                .and_then(Value::as_bool)
                .ok_or_else(|| "Missing required boolean parameter: favorite".to_string())?;

            let _ = match (target, fav) {
                ("podcast", true) => favorites::favorite_podcast(Authenticated(user), Params(target_id)).await,
                ("podcast", false) => favorites::unfavorite_podcast(Authenticated(user), Params(target_id)).await,
                ("episode", true) => favorites::favorite_episode(Authenticated(user), Params(target_id)).await,
                ("episode", false) => favorites::unfavorite_episode(Authenticated(user), Params(target_id)).await,
                _ => return Err("target must be 'podcast' or 'episode'".to_string()),
            }
            .map_err(|e| e.to_string())?;

            Ok(tool_text(&json!({ "target": target, "id": target_id, "favorited": fav }), false))
        }
        "get_listening_stats" => {
            let year = args.get("year").and_then(Value::as_str).map(String::from);
            let Json(payload) = stats::overview(Authenticated(user), Query(StatsQuery { year }))
                .await
                .map_err(|e| e.to_string())?;
            Ok(tool_text(&payload, false))
        }
        "subscribe_podcast" => {
            let rss_url = args
                .get("rss_url")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Missing required parameter: rss_url".to_string())?
                .to_string();
            let _ = podcasts::store(
                Authenticated(user),
                mion,
                Valid(CreatePodcastRequest {
                    rss_url: rss_url.clone(),
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
            Ok(tool_text(&json!({ "subscribed": true, "rss_url": rss_url }), false))
        }
        other => Err(format!("Unknown tool: {other}")),
    }
}
