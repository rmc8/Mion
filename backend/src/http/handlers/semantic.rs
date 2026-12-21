use axum::http::HeaderValue;
use laravel::config::Section;
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::User;
use crate::services::semantic::{self, AskError};
use crate::support::api_error::ApiError;

const DEFAULT_LIMIT: u64 = 20;
const MAX_LIMIT: u64 = 100;

#[laravel::query]
pub struct SemanticSearchQuery {
    pub q: Option<String>,
    pub limit: Option<u64>,
    pub offset: Option<u64>,
    pub mode: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AskRequest {
    pub question: String,
    pub limit: Option<u64>,
}

/// `GET /api/v1/semantic/search?q=...&mode=hybrid|semantic|keyword`
///
/// # Errors
///
/// Returns a database error if keyword search fails.
pub async fn search(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Query(query): Query<SemanticSearchQuery>,
) -> laravel::Result<Response> {
    let Some(term) = query.q.as_deref().map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(ApiError::bad_request("Query parameter 'q' must not be empty.").into_response());
    };
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = query.offset.unwrap_or(0);
    let mode = query.mode.as_deref().unwrap_or("hybrid");
    let payload = semantic::search_for_user(&user, &mion, term, mode, limit, offset).await?;
    let total = payload.get("total").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let mut response = Json(payload).into_response();
    if let Ok(value) = HeaderValue::from_str(&total.to_string()) {
        response.headers_mut().insert("x-total-count", value);
    }
    Ok(response)
}

/// `POST /api/v1/semantic/ask` — RAG answer with timestamped citations.
///
/// # Errors
///
/// Returns a database error if retrieval fails unexpectedly.
pub async fn ask(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<AskRequest>,
) -> laravel::Result<Response> {
    let question = input.question.trim();
    if question.is_empty() {
        return Ok(ApiError::bad_request("Question must not be empty.").into_response());
    }
    let limit = input.limit.unwrap_or(8).clamp(1, 12);
    match semantic::ask(&user, &mion, question, limit).await {
        Ok(payload) => Ok(Json(payload).into_response()),
        Err(AskError::BadRequest(message)) => Ok(ApiError::bad_request(message).into_response()),
        Err(AskError::NotConfigured(message)) => {
            Ok(ApiError::new(laravel::http::StatusCode::BAD_REQUEST, "RAG_NOT_CONFIGURED", message).into_response())
        }
        Err(AskError::Upstream(message)) => {
            Ok(ApiError::new(laravel::http::StatusCode::BAD_GATEWAY, "RAG_FAILED", message).into_response())
        }
    }
}

/// `GET /api/v1/semantic/status`
///
/// # Errors
///
/// Returns a database error if chunk statistics cannot be loaded.
pub async fn status(Authenticated(_user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    Ok(Json(semantic::status(&mion).await?).into_response())
}

/// `POST /api/v1/semantic/reindex` — rebuild chunks and embeddings for all transcripts (admin only).
///
/// # Errors
///
/// Returns a database error if the reindex fails unexpectedly.
pub async fn reindex(Authenticated(user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }
    match semantic::reindex_all(&mion).await {
        Ok(report) => Ok(Json(json!({
            "transcripts": report.transcripts,
            "indexed_chunks": report.indexed_chunks,
            "failed": report.failed,
            "errors": report.errors,
        }))
        .into_response()),
        Err(message) => Ok(ApiError::new(
            laravel::http::StatusCode::BAD_REQUEST,
            "SEMANTIC_REINDEX_FAILED",
            message,
        )
        .into_response()),
    }
}
