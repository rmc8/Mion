use std::collections::{HashMap, HashSet};

use laravel::config::Section;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::{
    episode_bookmarks, favorites,
    inbox::{self, TriageRequest},
    library::{self, BulkEpisodeRequest},
    playlists::{self, AddPlaylistItemRequest, CreatePlaylistRequest},
    podcasts::{self, CreatePodcastRequest},
    queue::{self, AddToQueueRequest},
    smart_playlists::{self, CreateSmartPlaylistRequest, EnqueueSmartPlaylistRequest, SmartPlaylistFilters},
    transcripts,
};
use crate::models::{
    Episode, EpisodeTranscript, FavoriteEpisode, FavoritePodcast, PlaybackPosition, Playlist, PlaylistItem, Podcast,
    User,
};
use crate::services::transcript as transcript_service;

use super::tool_text;

pub(super) async fn tool_search_transcripts(user: &User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_semantic_search(user: &User, mion: Section<Mion>, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_ask_library(user: &User, mion: Section<Mion>, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_get_episode_transcript(
    user: &User,
    mion: Section<Mion>,
    args: &Value,
) -> Result<Value, String> {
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

pub(super) async fn tool_list_podcasts(user: &User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_list_episodes(user: &User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_get_episode(user: &User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_add_to_queue(user: User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_list_bookmarks(user: &User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_add_bookmark(user: &User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_delete_bookmark(user: &User, args: &Value) -> Result<Value, String> {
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

fn required_u64(args: &Value, name: &str) -> Result<u64, String> {
    args.get(name)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("Missing required integer parameter: {name}"))
}

async fn response_payload(response: Response) -> Result<Value, String> {
    let status = response.status();
    let (_, body) = response.into_http().into_parts();
    let bytes = axum::body::to_bytes(body, 1024 * 1024)
        .await
        .map_err(|err| err.to_string())?;
    let value: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    if status.is_success() {
        Ok(value)
    } else {
        Err(format!("Request failed with status {}: {value}", status.as_u16()))
    }
}

pub(super) async fn tool_create_playlist(user: User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_add_to_playlist(user: User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_remove_from_playlist(user: User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_delete_playlist(user: User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_archive_inbox(user: User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_mark_episode_played(user: User, mion: Section<Mion>, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_create_smart_playlist(user: User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_enqueue_smart_playlist(user: User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_toggle_favorite(user: User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_remove_from_queue(user: User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_list_playlists(user: &User) -> Result<Value, String> {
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

pub(super) async fn tool_get_playlist(user: &User, args: &Value) -> Result<Value, String> {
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

pub(super) async fn tool_subscribe_podcast(user: User, mion: Section<Mion>, args: &Value) -> Result<Value, String> {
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
