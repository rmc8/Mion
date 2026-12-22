use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;

use crate::config::mion::Mion;
use crate::http::handlers::{feeds, media};
use crate::models::{PlaybackPosition, Podcast};

use super::COMPLETED_THRESHOLD_SECS;
use super::auth::{json_error, read_json_body, request_user, unauthorized};
use super::serialize::{item_json, parse_episode_id, progress_json};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProgressBody {
    current_time: Option<f64>,
    duration: Option<f64>,
    is_finished: Option<bool>,
    progress: Option<f64>,
}

/// `GET /abs/api/items/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn item(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(episode_id) = parse_episode_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    };
    let podcast = Podcast::find(episode.podcast_id).await?;
    let position = PlaybackPosition::first_where(
        PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(episode.id),
    )
    .await?;
    Ok(Json(item_json(&episode, podcast.as_ref(), position.as_ref())).into_response())
}

/// `GET /abs/api/items/{id}/cover`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn item_cover(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(episode_id) = parse_episode_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    };
    if let Some(image_url) = episode.image_url.as_deref() {
        return Ok(Redirect::to(image_url).into_response());
    }
    let origin = feeds::request_origin(&request);
    let podcast = Podcast::find(episode.podcast_id).await?;
    if let Some(image_url) = podcast.and_then(|podcast| podcast.image_url) {
        return Ok(Redirect::to(&image_url).into_response());
    }
    let cover_url = format!("{origin}/api/v1/podcasts/{}/cover", episode.podcast_id);
    Ok(Redirect::to(&cover_url).into_response())
}

/// `GET /abs/api/items/{id}/download` and `/play`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn item_stream(
    Params(id): Params<String>,
    mion: Section<Mion>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(episode_id) = parse_episode_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    if crate::services::access::accessible_episode(user.id, episode_id)
        .await?
        .is_none()
    {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    }
    media::stream_episode_for_user(user.id, episode_id, &mion, request).await
}

/// `GET /abs/api/me/progress/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn get_progress(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(episode_id) = parse_episode_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    };
    let position = PlaybackPosition::first_where(
        PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(episode.id),
    )
    .await?;
    Ok(Json(progress_json(&episode, position.as_ref())).into_response())
}

/// `PATCH /abs/api/me/progress/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn update_progress(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(episode_id) = parse_episode_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<ProgressBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    };
    let duration = body
        .duration
        .filter(|value| value.is_finite() && *value > 0.0)
        .map(|value| value.round() as i64)
        .or(episode.duration_seconds);
    let position_from_progress = body
        .progress
        .filter(|value| value.is_finite())
        .zip(duration)
        .map(|(progress, duration)| (progress.clamp(0.0, 1.0) * duration as f64).round() as i64);
    let position_seconds = body
        .current_time
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map(|value| value.round() as i64)
        .or(position_from_progress)
        .unwrap_or(0);
    let duration_secs = duration.map(|value| value as f64);
    let completed = body.is_finished.unwrap_or(false)
        || duration_secs
            .is_some_and(|duration| duration > 0.0 && (duration - position_seconds as f64) <= COMPLETED_THRESHOLD_SECS);
    let observed_at = laravel::now();
    let existing = PlaybackPosition::first_where(
        PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(episode.id),
    )
    .await?;
    let saved = match existing {
        Some(mut current) => {
            update!(current {
                position_seconds,
                duration_seconds: duration,
                completed,
                observed_at,
            })
            .await?;
            current
        }
        None => {
            create!(PlaybackPosition {
                user_id: user.id,
                episode_id: episode.id,
                position_seconds,
                duration_seconds: duration,
                completed,
                observed_at,
            })
            .await?
        }
    };
    Ok(Json(progress_json(&episode, Some(&saved))).into_response())
}
