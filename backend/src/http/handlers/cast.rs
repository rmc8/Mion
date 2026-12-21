use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::http::handlers::{feeds, media};
use crate::models::{PlaybackPosition, Podcast, User};
use crate::support::api_error::ApiError;
use crate::support::signed_token;

const CAST_TOKEN_TTL_SECS: u64 = 12 * 3600;
const CAST_PURPOSE: &str = "cast";

#[laravel::query]
pub struct CastSessionQuery {
    pub episode_id: u64,
}

#[laravel::query]
pub struct CastMediaQuery {
    pub token: Option<String>,
}

fn app_secret() -> Option<String> {
    laravel::config().app.key.clone().filter(|key| !key.is_empty())
}

/// Creates a short-lived token and absolute media URL for a Cast receiver.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn create_session(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<CastSessionQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, query.episode_id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if episode
        .media_type
        .as_deref()
        .is_some_and(|mime| mime.eq_ignore_ascii_case("video/youtube"))
    {
        return Ok(ApiError::bad_request("YouTube episodes cannot be cast directly.").into_response());
    }
    let Some(secret) = app_secret() else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "APP_KEY_MISSING",
            "APP_KEY is not configured.",
        )
        .into_response());
    };
    let token = signed_token::issue(
        &secret,
        CAST_PURPOSE,
        user.id,
        Some(episode.id),
        CAST_TOKEN_TTL_SECS,
        signed_token::now_unix_seconds(),
    );
    let origin = feeds::request_origin(&request);
    let media_url = format!("{origin}/api/v1/cast/media/{}?token={token}", episode.id);
    let podcast = Podcast::find(episode.podcast_id).await?;
    let artwork_url = episode
        .image_url
        .clone()
        .or_else(|| podcast.as_ref().and_then(|podcast| podcast.image_url.clone()));
    let position_seconds = PlaybackPosition::first_where(
        PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(episode.id),
    )
    .await?
    .map_or(0, |position| position.position_seconds);
    let content_type = episode
        .media_type
        .as_deref()
        .map(str::trim)
        .filter(|mime| !mime.is_empty() && !mime.eq_ignore_ascii_case("video/youtube"))
        .unwrap_or("audio/mpeg");

    Ok(Json(json!({
        "episode_id": episode.id,
        "token": token,
        "media_url": media_url,
        "content_type": content_type,
        "title": episode.title,
        "subtitle": podcast.map(|podcast| podcast.title),
        "artwork_url": artwork_url,
        "duration_seconds": episode.duration_seconds,
        "position_seconds": position_seconds,
    }))
    .into_response())
}

/// Streams episode media to a Cast receiver using a signed query token.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn media(
    Params(episode_id): Params<u64>,
    Query(query): Query<CastMediaQuery>,
    mion: Section<Mion>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(secret) = app_secret() else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "APP_KEY_MISSING",
            "APP_KEY is not configured.",
        )
        .into_response());
    };
    let Some(token) = query.token.as_deref() else {
        return Ok(invalid_token());
    };
    let Some(claims) = signed_token::verify(&secret, CAST_PURPOSE, token, signed_token::now_unix_seconds()) else {
        return Ok(invalid_token());
    };
    if claims.resource != Some(episode_id) {
        return Ok(invalid_token());
    }
    let Some(user) = User::find(claims.user_id).await? else {
        return Ok(invalid_token());
    };
    if user.is_disabled() {
        return Ok(invalid_token());
    }
    if crate::services::access::accessible_episode(user.id, episode_id)
        .await?
        .is_none()
    {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }
    media::stream_episode_for_user(user.id, episode_id, &mion, request).await
}

fn invalid_token() -> Response {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "INVALID_CAST_TOKEN",
        "Invalid or expired cast token.",
    )
    .into_response()
}
