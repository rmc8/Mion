use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::Timestamp;
use rand::Rng;
use serde_json::json;

use crate::config::mion::Mion;
use crate::http::handlers::media;
use crate::models::{Episode, EpisodeShare, Podcast, User};
use crate::support::api_error::ApiError;
use crate::support::artwork::episode_artwork;

const MIN_TTL_SECS: u64 = 60;
const MAX_TTL_SECS: u64 = 30 * 24 * 3600;

#[laravel::input]
#[validate(authenticated)]
pub struct CreateShareRequest {
    pub expires_in_seconds: Option<u64>,
}

fn share_payload(share: &EpisodeShare) -> serde_json::Value {
    json!({
        "id": share.id,
        "episode_id": share.episode_id,
        "token": share.token,
        "share_path": format!("/share/{}", share.token),
        "expires_at": share.expires_at.map(|expires| expires.as_second()),
    })
}

fn is_active(share: &EpisodeShare, now_secs: i64) -> bool {
    share.revoked_at.is_none()
        && share
            .expires_at
            .is_none_or(|expires_at| expires_at.as_second() > now_secs)
}

fn new_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// `POST /api/v1/episodes/{id}/shares` — creates a time-limited public share link.
///
/// # Errors
///
/// Returns a database error if lookups or inserts fail.
pub async fn create(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<CreateShareRequest>,
) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if episode
        .media_type
        .as_deref()
        .is_some_and(|mime| mime.eq_ignore_ascii_case("video/youtube"))
    {
        return Ok(ApiError::bad_request("YouTube episodes cannot be shared.").into_response());
    }
    let expires_at = match input.expires_in_seconds {
        None | Some(0) => None,
        Some(requested) => {
            let ttl = requested.clamp(MIN_TTL_SECS, MAX_TTL_SECS);
            let now: Timestamp = laravel::now().into();
            let seconds = now.as_second().saturating_add(i64::try_from(ttl).unwrap_or(i64::MAX));
            Some(
                Timestamp::from_second(seconds)
                    .map_err(|err| laravel::Error::from(std::io::Error::new(std::io::ErrorKind::InvalidData, err)))?,
            )
        }
    };
    let share = create!(EpisodeShare {
        user_id: user.id,
        episode_id: episode.id,
        token: &new_token(),
        expires_at,
    })
    .await?;

    Ok((StatusCode::CREATED, Json(share_payload(&share))).into_response())
}

/// `GET /api/v1/episodes/{id}/shares` — lists active share links for an episode.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn index(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    let now: laravel::time::Timestamp = laravel::now().into();
    let now_secs = now.as_second();
    let mut shares = EpisodeShare::query()
        .filter(EpisodeShare::user_id.eq(user.id) & EpisodeShare::episode_id.eq(episode.id))
        .order_by(EpisodeShare::created_at.desc())
        .get()
        .await?;
    shares.retain(|share| is_active(share, now_secs));
    let payload: Vec<serde_json::Value> = shares.iter().map(share_payload).collect();
    Ok(Json(payload).into_response())
}

/// `DELETE /api/v1/episodes/{id}/shares/{share_id}` — revokes a share link.
///
/// # Errors
///
/// Returns a database error if lookups or updates fail.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params((id, share_id)): Params<(u64, u64)>,
) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    let Some(mut share) = EpisodeShare::first_where(
        EpisodeShare::id.eq(share_id) & EpisodeShare::user_id.eq(user.id) & EpisodeShare::episode_id.eq(episode.id),
    )
    .await?
    else {
        return Ok(ApiError::not_found("Share link not found.").into_response());
    };
    let now: laravel::time::Timestamp = laravel::now().into();
    laravel::model::update!(share { revoked_at: Some(now) }).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn active_share(token: &str) -> laravel::Result<Option<EpisodeShare>> {
    let Some(share) = EpisodeShare::first_where(EpisodeShare::token.eq(token.trim())).await? else {
        return Ok(None);
    };
    let now: laravel::time::Timestamp = laravel::now().into();
    Ok(is_active(&share, now.as_second()).then_some(share))
}

/// `GET /api/v1/shares/{token}` — public metadata for a shared episode.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn public_show(Params(token): Params<String>) -> laravel::Result<Response> {
    let Some(share) = active_share(&token).await? else {
        return Ok(invalid_share());
    };
    let Some(episode) = Episode::find(share.episode_id).await? else {
        return Ok(invalid_share());
    };
    let podcast = Podcast::find(episode.podcast_id).await?;
    Ok(Json(json!({
        "episode_id": episode.id,
        "title": episode.title,
        "podcast_title": podcast.as_ref().map(|item| item.title.as_str()),
        "description_plain": episode.description_plain,
        "image_url": episode_artwork(&episode, podcast.as_ref()),
        "duration_seconds": episode.duration_seconds,
        "published_at": episode.published_at.map(laravel::time::Timestamp::as_second),
        "media_path": format!("/api/v1/shares/{}/media", share.token),
        "expires_at": share.expires_at.map(|expires| expires.as_second()),
    }))
    .into_response())
}

/// `GET /api/v1/shares/{token}/media` — streams the shared episode audio.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn public_media(
    Params(token): Params<String>,
    mion: Section<Mion>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(share) = active_share(&token).await? else {
        return Ok(invalid_share());
    };
    let Some(episode) = Episode::find(share.episode_id).await? else {
        return Ok(invalid_share());
    };
    media::stream_episode_object(&episode, &mion, request).await
}

fn invalid_share() -> Response {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "SHARE_NOT_FOUND",
        "Share link is invalid or expired.",
    )
    .into_response()
}
