use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::{library, queue};
use crate::models::{SavedSearch, User};
use crate::support::api_error::ApiError;

#[laravel::input]
#[validate(authenticated)]
pub struct SaveSearchRequest {
    #[validate(required, max_length(160))]
    pub name: String,
    #[validate(required, max_length(300))]
    pub query: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct EnqueueSavedSearchRequest {
    pub mode: Option<String>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<SavedSearch>>> {
    let rows = SavedSearch::query()
        .filter(SavedSearch::user_id.eq(user.id))
        .order_by(SavedSearch::created_at.desc())
        .get()
        .await?;
    Ok(Json(rows))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<SaveSearchRequest>,
) -> laravel::Result<Response> {
    let name = input.name.trim();
    let query = input.query.trim();
    if name.is_empty() || query.is_empty() {
        return Ok(ApiError::bad_request("Name and query must not be empty.").into_response());
    }
    let saved = create!(SavedSearch {
        user_id: user.id,
        name,
        term: query,
    })
    .await?;
    Ok((StatusCode::CREATED, Json(saved)).into_response())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(saved) = SavedSearch::first_where(SavedSearch::id.eq(id) & SavedSearch::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Saved search not found.").into_response());
    };
    saved.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn enqueue(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<EnqueueSavedSearchRequest>,
) -> laravel::Result<Response> {
    let Some(saved) = SavedSearch::first_where(SavedSearch::id.eq(id) & SavedSearch::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Saved search not found.").into_response());
    };
    let mode = input.mode.as_deref().unwrap_or("append");
    if !matches!(mode, "play_next" | "append") {
        return Ok(ApiError::bad_request("mode must be 'play_next' or 'append'.").into_response());
    }

    let episodes = library::matching_episodes(user.id, &saved.term, 100).await?;
    // `play_next` inserts each episode at the front, so reverse to keep result order.
    let ordered: Vec<u64> = if mode == "play_next" {
        episodes.into_iter().rev().map(|episode| episode.id).collect()
    } else {
        episodes.into_iter().map(|episode| episode.id).collect()
    };
    for episode_id in &ordered {
        queue::add_episode_to_queue(user.id, *episode_id, mode).await?;
    }

    Ok(Json(json!({ "enqueued": ordered.len() })).into_response())
}
