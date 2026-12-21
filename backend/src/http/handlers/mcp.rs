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
    transcripts,
};
use crate::models::{
    Episode, EpisodeTranscript, FavoriteEpisode, FavoritePodcast, PlaybackPosition, Playlist, PlaylistItem, Podcast,
    User,
};
use crate::services::transcript as transcript_service;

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
        },
        {
            "name": "unsubscribe_podcast",
            "description": "Unsubscribe from a podcast.",
            "inputSchema": {
                "type": "object",
                "required": ["podcast_id"],
                "properties": {
                    "podcast_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "refresh_podcast",
            "description": "Refresh a subscribed podcast feed to fetch new episodes.",
            "inputSchema": {
                "type": "object",
                "required": ["podcast_id"],
                "properties": {
                    "podcast_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "remove_from_queue",
            "description": "Remove an episode from the playback queue.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id"],
                "properties": {
                    "episode_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "clear_queue",
            "description": "Remove all episodes from the playback queue.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_playlists",
            "description": "List the user's playlists.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "get_playlist",
            "description": "Get a playlist and its ordered episodes.",
            "inputSchema": {
                "type": "object",
                "required": ["playlist_id"],
                "properties": {
                    "playlist_id": { "type": "integer" }
                }
            }
        },
        {
            "name": "search_transcripts",
            "description": "Search episode transcript text across the user's subscribed podcasts.",
            "inputSchema": {
                "type": "object",
                "required": ["q"],
                "properties": {
                    "q": { "type": "string", "description": "Text to search for in transcripts." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                }
            }
        },
        {
            "name": "semantic_search",
            "description": "Semantic/hybrid transcript search across accessible podcasts using embeddings (falls back to keyword search).",
            "inputSchema": {
                "type": "object",
                "required": ["q"],
                "properties": {
                    "q": { "type": "string", "description": "Natural-language query." },
                    "mode": { "type": "string", "enum": ["hybrid", "semantic", "keyword"], "description": "Search mode (default hybrid)." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
                }
            }
        },
        {
            "name": "ask_library",
            "description": "Answer a question from the user's transcripts with timestamped citations (RAG).",
            "inputSchema": {
                "type": "object",
                "required": ["question"],
                "properties": {
                    "question": { "type": "string", "description": "Question to answer from the library." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 12 }
                }
            }
        },
        {
            "name": "get_episode_transcript",
            "description": "Get the stored transcript for an episode, fetching a Podcasting 2.0 transcript when available.",
            "inputSchema": {
                "type": "object",
                "required": ["episode_id"],
                "properties": {
                    "episode_id": { "type": "integer" }
                }
            }
        }
    ])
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
            let _ = podcasts::refresh(Authenticated(user), mion, Params(podcast_id))
                .await
                .map_err(|e| e.to_string())?;
            Ok(tool_text(
                &json!({ "refreshed": true, "podcast_id": podcast_id }),
                false,
            ))
        }
        "remove_from_queue" => tool_remove_from_queue(user, args).await,
        "clear_queue" => {
            let _ = queue::clear(Authenticated(user)).await.map_err(|e| e.to_string())?;
            Ok(tool_text(&json!({ "cleared": true }), false))
        }
        "list_playlists" => tool_list_playlists(&user).await,
        "get_playlist" => tool_get_playlist(&user, args).await,
        "search_transcripts" => tool_search_transcripts(&user, args).await,
        "semantic_search" => tool_semantic_search(&user, mion, args).await,
        "ask_library" => tool_ask_library(&user, mion, args).await,
        "get_episode_transcript" => tool_get_episode_transcript(&user, mion, args).await,
        other => Err(format!("Unknown tool: {other}")),
    }
}

async fn tool_search_transcripts(user: &User, args: &Value) -> Result<Value, String> {
    let q = args
        .get("q")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "Missing required string parameter: q".to_string())?;
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(20).clamp(1, 100);
    let (items, total) = transcripts::run_search(user.id, q, limit, 0)
        .await
        .map_err(|err| err.to_string())?;
    Ok(tool_text(&json!({ "results": items, "total": total }), false))
}

async fn tool_semantic_search(user: &User, mion: Section<Mion>, args: &Value) -> Result<Value, String> {
    let q = args
        .get("q")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "Missing required string parameter: q".to_string())?;
    let mode = args.get("mode").and_then(Value::as_str).unwrap_or("hybrid");
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(20).clamp(1, 100);
    let payload = crate::services::semantic::search_for_user(user, &mion, q, mode, limit, 0)
        .await
        .map_err(|err| err.to_string())?;
    Ok(tool_text(&payload, false))
}

async fn tool_ask_library(user: &User, mion: Section<Mion>, args: &Value) -> Result<Value, String> {
    let question = args
        .get("question")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "Missing required string parameter: question".to_string())?;
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8).clamp(1, 12);
    match crate::services::semantic::ask(user, &mion, question, limit).await {
        Ok(payload) => Ok(tool_text(&payload, false)),
        Err(
            crate::services::semantic::AskError::BadRequest(message)
            | crate::services::semantic::AskError::NotConfigured(message)
            | crate::services::semantic::AskError::Upstream(message),
        ) => Ok(tool_text(&json!({ "error": message }), true)),
    }
}

async fn tool_get_episode_transcript(user: &User, mion: Section<Mion>, args: &Value) -> Result<Value, String> {
    let episode_id = args
        .get("episode_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "Missing required integer parameter: episode_id".to_string())?;
    let Some(episode) = transcripts::accessible_episode(user.id, episode_id)
        .await
        .map_err(|err| err.to_string())?
    else {
        return Ok(tool_text(&json!({ "error": "Episode not found." }), true));
    };
    if let Some(row) = EpisodeTranscript::first_where(EpisodeTranscript::episode_id.eq(episode.id))
        .await
        .map_err(|err| err.to_string())?
    {
        return Ok(tool_text(&transcripts::transcript_payload(episode.id, &row), false));
    }
    let Some(url) = episode
        .transcript_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(tool_text(&json!({ "transcript": null }), false));
    };
    match transcript_service::fetch_transcript(url, episode.transcript_type.as_deref(), mion.allow_private_urls).await {
        Ok(parsed) => {
            let parsed = transcript_service::ParsedTranscript {
                language: parsed.language.clone().or_else(|| episode.transcript_language.clone()),
                ..parsed
            };
            let row = transcripts::save_transcript(episode.id, "podcast_transcript", None, &parsed)
                .await
                .map_err(|err| err.to_string())?;
            if let Err(err) = crate::services::semantic::index_episode_transcript(&mion, &row).await {
                tracing::debug!(episode_id = episode.id, error = %err, "Skipped semantic indexing");
            }
            Ok(tool_text(&transcripts::transcript_payload(episode.id, &row), false))
        }
        Err(err) => Ok(tool_text(&json!({ "error": err.to_string() }), true)),
    }
}

async fn tool_list_podcasts(user: &User, args: &Value) -> Result<Value, String> {
    let query_filter = args
        .get("q")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());

    let podcast_ids: Vec<u64> = crate::services::access::accessible_podcast_ids(user.id)
        .await
        .map_err(|e| e.to_string())?;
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
            p.title.to_lowercase().contains(q) || p.author.as_deref().is_some_and(|a| a.to_lowercase().contains(q))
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

async fn tool_list_episodes(user: &User, args: &Value) -> Result<Value, String> {
    let sub_ids: Vec<u64> = crate::services::access::accessible_podcast_ids(user.id)
        .await
        .map_err(|e| e.to_string())?;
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
        .map_or(20, |v| usize::try_from(v.clamp(1, 100)).unwrap_or(20));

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
                "published_at": ep.published_at.map(laravel::time::Timestamp::as_second),
            })
        })
        .collect();

    Ok(tool_text(&json!(rows), false))
}

async fn tool_get_episode(user: &User, args: &Value) -> Result<Value, String> {
    let episode_id = args
        .get("episode_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "Missing required integer parameter: episode_id".to_string())?;
    let Some(ep) = Episode::find(episode_id).await.map_err(|e| e.to_string())? else {
        return Err("Episode not found".to_string());
    };
    let subscribed = crate::services::access::can_access_podcast(user.id, ep.podcast_id)
        .await
        .map_err(|e| e.to_string())?;
    if !subscribed {
        return Err("Episode not found".to_string());
    }
    let podcast = Podcast::find(ep.podcast_id).await.map_err(|e| e.to_string())?;
    let pos =
        PlaybackPosition::first_where(PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(ep.id))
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
            "published_at": ep.published_at.map(laravel::time::Timestamp::as_second),
        }),
        false,
    ))
}

async fn tool_add_to_queue(user: User, args: &Value) -> Result<Value, String> {
    let episode_id = args
        .get("episode_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "Missing required integer parameter: episode_id".to_string())?;
    let mode = args.get("mode").and_then(Value::as_str).map(String::from);
    let req = AddToQueueRequest { episode_id, mode };
    let _ = queue::store(Authenticated(user.clone()), Valid(req))
        .await
        .map_err(|e| e.to_string())?;
    let Json(payload) = queue::index(Authenticated(user)).await.map_err(|e| e.to_string())?;
    Ok(tool_text(&payload, false))
}

async fn tool_toggle_favorite(user: User, args: &Value) -> Result<Value, String> {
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

    Ok(tool_text(
        &json!({ "target": target, "id": target_id, "favorited": fav }),
        false,
    ))
}

async fn tool_remove_from_queue(user: User, args: &Value) -> Result<Value, String> {
    let episode_id = args
        .get("episode_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "Missing required integer parameter: episode_id".to_string())?;
    let _ = queue::destroy(Authenticated(user.clone()), Params(episode_id))
        .await
        .map_err(|e| e.to_string())?;
    let Json(payload) = queue::index(Authenticated(user)).await.map_err(|e| e.to_string())?;
    Ok(tool_text(&payload, false))
}

async fn tool_list_playlists(user: &User) -> Result<Value, String> {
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

async fn tool_get_playlist(user: &User, args: &Value) -> Result<Value, String> {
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

async fn tool_subscribe_podcast(user: User, mion: Section<Mion>, args: &Value) -> Result<Value, String> {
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
