use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::User;
use crate::services::podcast_index;
use crate::support::api_error::ApiError;

#[laravel::query]
pub struct PodcastIndexQuery {
    pub q: Option<String>,
    pub limit: Option<u64>,
}

#[laravel::query]
pub struct PodcastIndexTrendingQuery {
    pub lang: Option<String>,
    pub cat: Option<String>,
    pub limit: Option<u64>,
}

pub async fn podcastindex_config(mion: Section<Mion>) -> Response {
    Json(json!({ "enabled": podcast_index::is_configured(&mion) })).into_response()
}

/// Searches podcasts through the configured Podcast Index credentials.
///
/// # Errors
///
/// Returns a database error if the authenticated user lookup fails.
pub async fn podcastindex_search(
    Authenticated(_user): Authenticated<User>,
    mion: Section<Mion>,
    Query(query): Query<PodcastIndexQuery>,
) -> laravel::Result<Response> {
    let Some(term) = query.q.as_deref().map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(ApiError::bad_request("Query parameter 'q' must not be empty.").into_response());
    };
    if !podcast_index::is_configured(&mion) {
        return Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "PODCASTINDEX_NOT_CONFIGURED",
            "Podcast Index API keys are not configured.",
        )
        .into_response());
    }
    match podcast_index::search(&mion, term, query.limit.unwrap_or(20)).await {
        Ok(results) => Ok(Json(results).into_response()),
        Err(message) => Ok(ApiError::new(StatusCode::BAD_GATEWAY, "PODCASTINDEX_FAILED", message).into_response()),
    }
}

/// Lists trending podcasts from Podcast Index with optional language and category filters.
///
/// # Errors
///
/// Returns a database error if the authenticated user lookup fails.
pub async fn podcastindex_trending(
    Authenticated(_user): Authenticated<User>,
    mion: Section<Mion>,
    Query(query): Query<PodcastIndexTrendingQuery>,
) -> laravel::Result<Response> {
    if !podcast_index::is_configured(&mion) {
        return Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "PODCASTINDEX_NOT_CONFIGURED",
            "Podcast Index API keys are not configured.",
        )
        .into_response());
    }
    let lang = query.lang.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let category = query.cat.as_deref().map(str::trim).filter(|value| !value.is_empty());
    match podcast_index::trending(&mion, lang, category, query.limit.unwrap_or(20)).await {
        Ok(results) => Ok(Json(results).into_response()),
        Err(message) => Ok(ApiError::new(StatusCode::BAD_GATEWAY, "PODCASTINDEX_FAILED", message).into_response()),
    }
}
