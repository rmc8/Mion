use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;

use crate::config::mion::Mion;
use crate::http::handlers::{feeds, media};
use crate::models::User;
use crate::support::api_error::ApiError;
use crate::support::auth::app_secret;
use crate::support::signed_token;

const EXTERNAL_PURPOSE: &str = "external";
const EXTERNAL_TOKEN_TTL_SECS: u64 = 3600;

#[laravel::query]
pub struct ExternalMediaQuery {
    pub token: Option<String>,
}

/// `POST /api/v1/episodes/{id}/external-url` — short-lived signed stream URL for external players.
///
/// # Errors
///
/// Returns a database error if the access check fails.
pub async fn episode_external_url(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if episode
        .media_type
        .as_deref()
        .is_some_and(|mime| mime.eq_ignore_ascii_case("video/youtube"))
    {
        return Ok(ApiError::bad_request("YouTube episodes cannot be opened in an external player.").into_response());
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
        EXTERNAL_PURPOSE,
        user.id,
        Some(episode.id),
        EXTERNAL_TOKEN_TTL_SECS,
        signed_token::now_unix_seconds(),
    );
    let origin = feeds::request_origin(&request);
    Ok(Json(serde_json::json!({
        "episode_id": episode.id,
        "title": episode.title,
        "url": format!("{origin}/api/v1/external/media/{}?token={token}", episode.id),
        "expires_in_seconds": EXTERNAL_TOKEN_TTL_SECS,
    }))
    .into_response())
}

/// Public media endpoint authenticated by the short-lived signed external-player token.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn external_media(
    Params(episode_id): Params<u64>,
    Query(query): Query<ExternalMediaQuery>,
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
    let invalid = || {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "INVALID_EXTERNAL_TOKEN",
            "Invalid or expired external player token.",
        )
        .into_response()
    };
    let Some(token) = query.token.as_deref() else {
        return Ok(invalid());
    };
    let Some(claims) = signed_token::verify(&secret, EXTERNAL_PURPOSE, token, signed_token::now_unix_seconds()) else {
        return Ok(invalid());
    };
    if claims.resource != Some(episode_id) {
        return Ok(invalid());
    }
    let Some(user) = User::find(claims.user_id).await? else {
        return Ok(invalid());
    };
    if user.is_disabled() {
        return Ok(invalid());
    }
    if crate::services::access::accessible_episode(user.id, episode_id)
        .await?
        .is_none()
    {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }
    media::stream_episode_for_user(user.id, episode_id, &mion, request).await
}
