use std::collections::HashMap;

use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::models::{Episode, FavoriteEpisode, Podcast};
use crate::support::api_error::ApiError;

use super::auth::{authenticate_gpodder, unauthorized};
use super::parse_body;
use super::read_body;

#[derive(Debug, Deserialize, Default)]
struct FavoritePayload {
    #[serde(default)]
    podcast: String,
    #[serde(default)]
    episode: String,
}

/// `GET /api/2/favorites/{username}.json`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn get_favorites(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let favorites = FavoriteEpisode::query()
        .filter(FavoriteEpisode::user_id.eq(user.id))
        .order_by(FavoriteEpisode::created_at.desc())
        .order_by(FavoriteEpisode::id.desc())
        .get()
        .await?;
    let episode_ids: Vec<u64> = favorites.iter().map(|favorite| favorite.episode_id).collect();
    let episodes: HashMap<u64, Episode> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        Episode::query()
            .filter(Episode::id.is_in(episode_ids))
            .get()
            .await?
            .into_iter()
            .map(|episode| (episode.id, episode))
            .collect()
    };
    let podcast_ids: Vec<u64> = episodes.values().map(|episode| episode.podcast_id).collect();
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

    let items: Vec<serde_json::Value> = favorites
        .into_iter()
        .filter_map(|favorite| {
            let episode = episodes.get(&favorite.episode_id)?;
            let podcast = podcasts.get(&episode.podcast_id)?;
            Some(json!({
                "podcast": podcast.rss_url,
                "episode": episode.audio_url,
                "title": episode.title,
                "link": episode.audio_url,
                "released": episode.published_at.map(laravel::time::Timestamp::as_second),
                "timestamp": favorite.created_at.as_second(),
            }))
        })
        .collect();

    Ok(Json(items).into_response())
}

/// `POST /api/2/favorites/{username}.json`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn post_favorite(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(bytes) = read_body(request).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<FavoritePayload>(&bytes) {
        Ok(payload) => payload,
        Err(response) => return Ok(response),
    };
    let podcast_url = payload.podcast.trim();
    let episode_url = payload.episode.trim();
    if podcast_url.is_empty() || episode_url.is_empty() {
        return Ok(ApiError::bad_request("podcast and episode URLs are required.").into_response());
    }
    let Some(podcast) = Podcast::first_where(Podcast::rss_url.eq(podcast_url)).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    if !crate::services::access::can_access_podcast(user.id, podcast.id).await? {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    }
    let Some(episode) =
        Episode::first_where(Episode::podcast_id.eq(podcast.id) & Episode::audio_url.eq(episode_url)).await?
    else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };

    if FavoriteEpisode::first_where(FavoriteEpisode::user_id.eq(user.id) & FavoriteEpisode::episode_id.eq(episode.id))
        .await?
        .is_none()
        && let Err(error) = create!(FavoriteEpisode {
            user_id: user.id,
            episode_id: episode.id,
        })
        .await
        && FavoriteEpisode::first_where(
            FavoriteEpisode::user_id.eq(user.id) & FavoriteEpisode::episode_id.eq(episode.id),
        )
        .await?
        .is_none()
    {
        return Err(error);
    }

    Ok(Json(json!({ "favorited": true })).into_response())
}

/// `DELETE /api/2/favorites/{username}.json` — removes an episode favorite.
///
/// The body uses the same `{ "podcast": "...", "episode": "..." }` shape as POST. Deleting an
/// already-absent favorite is idempotent and also returns 204.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn delete_favorite(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(bytes) = read_body(request).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<FavoritePayload>(&bytes) {
        Ok(payload) => payload,
        Err(response) => return Ok(response),
    };
    let podcast_url = payload.podcast.trim();
    let episode_url = payload.episode.trim();
    if podcast_url.is_empty() || episode_url.is_empty() {
        return Ok(ApiError::bad_request("podcast and episode URLs are required.").into_response());
    }
    let Some(podcast) = Podcast::first_where(Podcast::rss_url.eq(podcast_url)).await? else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    if !crate::services::access::can_access_podcast(user.id, podcast.id).await? {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let Some(episode) =
        Episode::first_where(Episode::podcast_id.eq(podcast.id) & Episode::audio_url.eq(episode_url)).await?
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    if let Some(favorite) =
        FavoriteEpisode::first_where(FavoriteEpisode::user_id.eq(user.id) & FavoriteEpisode::episode_id.eq(episode.id))
            .await?
    {
        favorite.delete().await?;
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}
