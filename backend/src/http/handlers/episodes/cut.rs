use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::User;
use crate::services::cut::{self, CutError};
use crate::support::api_error::ApiError;

/// `POST /api/v1/episodes/{id}/cut` — generate a cached ad-free cut from active skip segments.
pub async fn generate_cut(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    match cut::generate_cut(&episode, &mion).await {
        Ok(cut) => Ok(Json(json!({
            "episode_id": episode.id,
            "ready": true,
            "bytes": cut.info.size,
        }))
        .into_response()),
        Err(CutError::Disabled) => Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "AUDIO_CUT_DISABLED",
            "Audio cut redistribution is disabled (set AUDIO_CUT_ENABLED=true).",
        )
        .into_response()),
        Err(CutError::NoSegments) => {
            Ok(ApiError::new(StatusCode::BAD_REQUEST, "NO_SKIP_SEGMENTS", "No active skip segments.").into_response())
        }
        Err(CutError::DurationRequired) => Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "DURATION_REQUIRED",
            "Episode duration is required for cut redistribution.",
        )
        .into_response()),
        Err(CutError::EmptyResult) => Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "EMPTY_RESULT",
            "No audio remains after removing skip segments.",
        )
        .into_response()),
        Err(err) => Ok(ApiError::new(StatusCode::BAD_GATEWAY, "AUDIO_CUT_FAILED", err.to_string()).into_response()),
    }
}
