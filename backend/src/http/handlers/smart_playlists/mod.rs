use std::collections::{HashMap, HashSet};

use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Episode, FavoriteEpisode, PlaybackPosition, Podcast, SmartPlaylist, User};
use crate::support::api_error::ApiError;
use crate::support::artwork::episode_value;

mod evaluate;
mod filters;

pub use filters::SmartPlaylistFilters;

use super::queue::add_episode_to_queue;
use evaluate::evaluate;
use filters::{normalize_filters, parse_filters};

const DEFAULT_LIMIT: u64 = 50;
const MAX_LIMIT: u64 = 200;
const MAX_QUEUE_ITEMS: usize = 200;

#[laravel::input]
#[validate(authenticated)]
pub struct CreateSmartPlaylistRequest {
    #[validate(required, max_length(160))]
    pub name: String,
    pub filters: SmartPlaylistFilters,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSmartPlaylistRequest {
    pub name: Option<String>,
    pub filters: Option<SmartPlaylistFilters>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct EnqueueSmartPlaylistRequest {
    pub mode: Option<String>,
}

#[laravel::query]
pub struct SmartPlaylistEpisodesQuery {
    pub limit: Option<u64>,
    pub offset: Option<u64>,
}

fn playlist_payload(playlist: &SmartPlaylist) -> Value {
    json!({
        "id": playlist.id,
        "name": playlist.name,
        "filters": parse_filters(&playlist.filters),
    })
}

async fn find_owned(user_id: u64, id: u64) -> laravel::Result<Option<SmartPlaylist>> {
    SmartPlaylist::first_where(SmartPlaylist::id.eq(id) & SmartPlaylist::user_id.eq(user_id)).await
}

/// `GET /api/v1/smart-playlists` — lists saved smart playlists.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let playlists = SmartPlaylist::query()
        .filter(SmartPlaylist::user_id.eq(user.id))
        .order_by(SmartPlaylist::created_at.desc())
        .get()
        .await?;
    let payload: Vec<Value> = playlists.iter().map(playlist_payload).collect();
    Ok(Json(payload).into_response())
}

/// `GET /api/v1/smart-playlists/{id}` — returns one smart playlist.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(playlist) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Smart playlist not found.").into_response());
    };
    Ok(Json(playlist_payload(&playlist)).into_response())
}

/// `POST /api/v1/smart-playlists` — creates a smart playlist.
///
/// # Errors
///
/// Returns a database error if inserts fail.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CreateSmartPlaylistRequest>,
) -> laravel::Result<Response> {
    let name = input.name.trim();
    if name.is_empty() {
        return Ok(ApiError::bad_request("Smart playlist name must not be empty.").into_response());
    }
    let filters = match normalize_filters(input.filters) {
        Ok(filters) => filters,
        Err(message) => return Ok(ApiError::bad_request(message).into_response()),
    };
    let encoded = serde_json::to_string(&filters).unwrap_or_else(|_| "{}".to_string());
    let playlist = create!(SmartPlaylist {
        user_id: user.id,
        name,
        filters: encoded,
    })
    .await?;
    Ok((StatusCode::CREATED, Json(playlist_payload(&playlist))).into_response())
}

/// `PATCH /api/v1/smart-playlists/{id}` — updates a smart playlist.
///
/// # Errors
///
/// Returns a database error if lookups or updates fail.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<UpdateSmartPlaylistRequest>,
) -> laravel::Result<Response> {
    let Some(mut playlist) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Smart playlist not found.").into_response());
    };
    let name = match input.name {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(ApiError::bad_request("Smart playlist name must not be empty.").into_response());
            }
            trimmed.to_string()
        }
        None => playlist.name.clone(),
    };
    let filters = match input.filters {
        Some(next) => match normalize_filters(next) {
            Ok(filters) => match serde_json::to_string(&filters) {
                Ok(encoded) => encoded,
                Err(_) => playlist.filters.clone(),
            },
            Err(message) => return Ok(ApiError::bad_request(message).into_response()),
        },
        None => playlist.filters.clone(),
    };
    laravel::model::update!(playlist { name, filters }).await?;
    Ok(Json(playlist_payload(&playlist)).into_response())
}

/// `DELETE /api/v1/smart-playlists/{id}` — deletes a smart playlist.
///
/// # Errors
///
/// Returns a database error if lookups or deletes fail.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(playlist) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Smart playlist not found.").into_response());
    };
    playlist.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `GET /api/v1/smart-playlists/{id}/episodes` — evaluates and returns matching episodes.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn episodes(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Query(query): Query<SmartPlaylistEpisodesQuery>,
) -> laravel::Result<Response> {
    let Some(playlist) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Smart playlist not found.").into_response());
    };
    let filters = parse_filters(&playlist.filters);
    let all = evaluate(user.id, &filters).await?;
    let total = u64::try_from(all.len()).unwrap_or(u64::MAX);
    let limit = usize::try_from(query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)).unwrap_or(50);
    let offset = usize::try_from(query.offset.unwrap_or(0)).unwrap_or(0);
    let page: Vec<Episode> = all.into_iter().skip(offset).take(limit).collect();

    let podcast_ids: Vec<u64> = page.iter().map(|episode| episode.podcast_id).collect();
    let podcast_speeds = crate::http::handlers::podcasts::podcast_speeds_for_user(user.id, &podcast_ids).await?;
    let podcasts: HashMap<u64, Podcast> = if podcast_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect()
    };
    let episode_ids: Vec<u64> = page.iter().map(|episode| episode.id).collect();
    let favorite_ids: HashSet<u64> = if episode_ids.is_empty() {
        HashSet::new()
    } else {
        FavoriteEpisode::query()
            .filter(FavoriteEpisode::user_id.eq(user.id) & FavoriteEpisode::episode_id.is_in(episode_ids.clone()))
            .get()
            .await?
            .into_iter()
            .map(|favorite| favorite.episode_id)
            .collect()
    };
    let positions: HashMap<u64, PlaybackPosition> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        PlaybackPosition::query()
            .filter(PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.is_in(episode_ids))
            .get()
            .await?
            .into_iter()
            .map(|position| (position.episode_id, position))
            .collect()
    };

    let items: Vec<Value> = page
        .iter()
        .map(|episode| {
            let mut value = episode_value(
                episode,
                podcasts.get(&episode.podcast_id),
                podcast_speeds.get(&episode.podcast_id).copied().unwrap_or(1.0),
            );
            if let Some(object) = value.as_object_mut() {
                object.insert("is_favorited".to_string(), json!(favorite_ids.contains(&episode.id)));
                let position = positions.get(&episode.id);
                object.insert(
                    "completed".to_string(),
                    json!(position.is_some_and(|item| item.completed)),
                );
                object.insert(
                    "position_seconds".to_string(),
                    json!(position.map_or(0, |item| item.position_seconds)),
                );
            }
            value
        })
        .collect();

    Ok(Json(json!({ "items": items, "total": total })).into_response())
}

/// `POST /api/v1/smart-playlists/{id}/queue` — enqueues matching episodes.
///
/// # Errors
///
/// Returns a database error if lookups or queue operations fail.
pub async fn enqueue(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<EnqueueSmartPlaylistRequest>,
) -> laravel::Result<Response> {
    let Some(playlist) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Smart playlist not found.").into_response());
    };
    let mode = input.mode.as_deref().unwrap_or("append");
    if !matches!(mode, "play_next" | "append") {
        return Ok(ApiError::bad_request("mode must be 'play_next' or 'append'.").into_response());
    }
    let filters = parse_filters(&playlist.filters);
    let mut episodes = evaluate(user.id, &filters).await?;
    episodes.truncate(MAX_QUEUE_ITEMS);
    // `play_next` inserts each episode at the front, so reverse to keep result order.
    if mode == "play_next" {
        episodes.reverse();
    }
    for episode in &episodes {
        add_episode_to_queue(user.id, episode.id, mode).await?;
    }
    Ok(Json(json!({ "enqueued": episodes.len() })).into_response())
}
