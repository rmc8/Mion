use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{EpisodeSummary, User};
use crate::services::summary::{self, SummaryError, SummaryMethod};
use crate::support::api_error::ApiError;

#[laravel::input]
#[validate(authenticated)]
pub struct GenerateSummaryRequest {
    pub method: Option<String>,
}

fn payload(episode_id: u64, row: &EpisodeSummary) -> serde_json::Value {
    json!({
        "episode_id": episode_id,
        "summary": row.summary,
        "method": row.method,
        "model": row.model,
        "updated_at": row.updated_at,
    })
}

/// `GET /api/v1/episodes/{id}/summary` — stored summary for an episode, or null.
pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    match EpisodeSummary::first_where(EpisodeSummary::episode_id.eq(episode.id)).await? {
        Some(row) => Ok(Json(json!({
            "episode_id": episode.id,
            "summary": payload(episode.id, &row),
        }))
        .into_response()),
        None => Ok(Json(json!({ "episode_id": episode.id, "summary": null })).into_response()),
    }
}

/// `POST /api/v1/episodes/{id}/summary` — generate and store an extractive or LLM summary.
pub async fn generate(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
    Valid(input): Valid<GenerateSummaryRequest>,
) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    let method_raw = input.method.as_deref().unwrap_or("extractive");
    let Some(method) = SummaryMethod::parse(method_raw) else {
        return Ok(ApiError::bad_request("method must be 'extractive', 'llm', or 'auto'.").into_response());
    };

    let generated = match summary::generate(&episode, method, &mion).await {
        Ok(generated) => generated,
        Err(err) => return Ok(map_summary_error(err)),
    };

    let row = if let Some(mut existing) = EpisodeSummary::first_where(EpisodeSummary::episode_id.eq(episode.id)).await?
    {
        update!(existing {
            method: &generated.method,
            model: generated.model.as_deref(),
            summary: &generated.summary,
        })
        .await?;
        existing
    } else {
        create!(EpisodeSummary {
            episode_id: episode.id,
            method: &generated.method,
            model: generated.model.as_deref(),
            summary: &generated.summary,
        })
        .await?
    };

    Ok(Json(json!({
        "episode_id": episode.id,
        "summary": payload(episode.id, &row),
    }))
    .into_response())
}

fn map_summary_error(err: SummaryError) -> Response {
    let message = err.to_string();
    match err {
        SummaryError::NoTranscript => {
            ApiError::new(StatusCode::BAD_REQUEST, "TRANSCRIPT_REQUIRED", message).into_response()
        }
        SummaryError::LlmNotConfigured(_) => {
            ApiError::new(StatusCode::BAD_REQUEST, "LLM_NOT_CONFIGURED", message).into_response()
        }
        SummaryError::Fetch(_) => {
            ApiError::new(StatusCode::BAD_GATEWAY, "TRANSCRIPT_FETCH_FAILED", message).into_response()
        }
        SummaryError::LlmFailed(_) | SummaryError::Database(_) => {
            ApiError::new(StatusCode::BAD_GATEWAY, "SUMMARY_FAILED", message).into_response()
        }
    }
}
