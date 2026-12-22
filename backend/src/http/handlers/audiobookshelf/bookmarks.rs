use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::models::AbsBookmark;

use super::auth::{json_error, read_json_body, request_user, unauthorized};
use super::serialize::{bookmark_json, parse_episode_id};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BookmarkBody {
    library_item_id: Option<String>,
    episode_id: Option<String>,
    time: Option<f64>,
    title: Option<String>,
}

/// `GET /abs/api/me/bookmarks`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn bookmarks(request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let rows = AbsBookmark::query()
        .filter(AbsBookmark::user_id.eq(user.id))
        .order_by(AbsBookmark::created_at.desc())
        .get()
        .await?;
    let bookmarks: Vec<Value> = rows.iter().map(bookmark_json).collect();
    Ok(Json(json!({ "bookmarks": bookmarks, "total": bookmarks.len() })).into_response())
}

/// `POST /abs/api/me/bookmarks`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn create_bookmark(request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<BookmarkBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    let raw_id = body.library_item_id.or(body.episode_id).unwrap_or_default();
    let Some(episode_id) = parse_episode_id(&raw_id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid item id"));
    };
    let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Item not found"));
    };
    let time_seconds = body
        .time
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map_or(0, |value| value.round() as i64);
    let title = body
        .title
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let saved = create!(AbsBookmark {
        user_id: user.id,
        episode_id: episode.id,
        time_seconds,
        title,
    })
    .await?;
    Ok((StatusCode::CREATED, Json(bookmark_json(&saved))).into_response())
}

/// `PATCH /abs/api/me/bookmarks/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn update_bookmark(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(bookmark_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid bookmark id"));
    };
    let Some(mut bookmark) =
        AbsBookmark::first_where(AbsBookmark::id.eq(bookmark_id) & AbsBookmark::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Bookmark not found"));
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<BookmarkBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    if let Some(time) = body.time.filter(|value| value.is_finite() && *value >= 0.0) {
        bookmark.time_seconds = time.round() as i64;
    }
    if let Some(title) = body.title {
        let trimmed = title.trim();
        bookmark.title = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    update!(bookmark {
        time_seconds: bookmark.time_seconds,
        title: bookmark.title.clone(),
    })
    .await?;
    Ok(Json(bookmark_json(&bookmark)).into_response())
}

/// `DELETE /abs/api/me/bookmarks/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn delete_bookmark(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(bookmark_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid bookmark id"));
    };
    let Some(bookmark) =
        AbsBookmark::first_where(AbsBookmark::id.eq(bookmark_id) & AbsBookmark::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Bookmark not found"));
    };
    bookmark.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
