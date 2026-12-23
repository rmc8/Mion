use std::collections::{HashMap, HashSet};

use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::events::publish_sync;
use crate::models::{Episode, EpisodeBookmark, Podcast, User};
use crate::support::api_error::ApiError;

const MAX_NOTE_CHARS: usize = 2000;

#[laravel::input]
#[validate(authenticated)]
pub struct CreateBookmarkRequest {
    pub position_seconds: i64,
    pub note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateBookmarkRequest {
    pub note: Option<String>,
}

pub(crate) fn bookmark_json(bookmark: &EpisodeBookmark) -> serde_json::Value {
    json!({
        "id": bookmark.id,
        "episode_id": bookmark.episode_id,
        "position_seconds": bookmark.position_seconds,
        "note": bookmark.note,
        "created_at": bookmark.created_at.as_second(),
        "updated_at": bookmark.updated_at.as_second(),
    })
}

pub(crate) fn clean_note(note: Option<String>) -> Result<Option<String>, String> {
    let Some(trimmed) = note
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    if trimmed.chars().count() > MAX_NOTE_CHARS {
        return Err(format!("note must be {MAX_NOTE_CHARS} characters or fewer."));
    }
    Ok(Some(trimmed))
}

pub(crate) fn clean_note_str(note: Option<&str>) -> Result<Option<String>, String> {
    clean_note(note.map(ToOwned::to_owned))
}

pub(crate) fn validate_position(position: i64) -> Result<(), &'static str> {
    if position < 0 {
        return Err("position_seconds must be zero or greater.");
    }
    Ok(())
}

pub(crate) async fn bookmarks_for_episode(user_id: u64, episode_id: u64) -> laravel::Result<Vec<EpisodeBookmark>> {
    EpisodeBookmark::query()
        .filter(EpisodeBookmark::user_id.eq(user_id) & EpisodeBookmark::episode_id.eq(episode_id))
        .order_by(EpisodeBookmark::position_seconds.asc())
        .order_by(EpisodeBookmark::id.asc())
        .get()
        .await
}

pub(crate) async fn bookmarks_for_user(user_id: u64) -> laravel::Result<Vec<EpisodeBookmark>> {
    EpisodeBookmark::query()
        .filter(EpisodeBookmark::user_id.eq(user_id))
        .order_by(EpisodeBookmark::created_at.desc())
        .order_by(EpisodeBookmark::id.desc())
        .get()
        .await
}

/// Inserts a bookmark, or updates the note when the same position is already bookmarked.
pub(crate) async fn save_bookmark(
    user_id: u64,
    episode_id: u64,
    position_seconds: i64,
    note: Option<&str>,
) -> laravel::Result<(EpisodeBookmark, bool)> {
    if let Some(mut existing) = EpisodeBookmark::first_where(
        EpisodeBookmark::user_id.eq(user_id)
            & EpisodeBookmark::episode_id.eq(episode_id)
            & EpisodeBookmark::position_seconds.eq(position_seconds),
    )
    .await?
    {
        if note.is_some() {
            update!(existing { note }).await?;
        }
        publish_sync(user_id, "bookmarks");
        return Ok((existing, false));
    }

    let bookmark = create!(EpisodeBookmark {
        user_id,
        episode_id,
        position_seconds,
        note,
    })
    .await?;
    publish_sync(user_id, "bookmarks");
    Ok((bookmark, true))
}

pub(crate) async fn delete_owned_bookmark(user_id: u64, episode_id: u64, bookmark_id: u64) -> laravel::Result<bool> {
    let Some(bookmark) = EpisodeBookmark::first_where(
        EpisodeBookmark::id.eq(bookmark_id)
            & EpisodeBookmark::user_id.eq(user_id)
            & EpisodeBookmark::episode_id.eq(episode_id),
    )
    .await?
    else {
        return Ok(false);
    };
    bookmark.delete().await?;
    publish_sync(user_id, "bookmarks");
    Ok(true)
}

/// `GET /api/v1/episodes/{id}/bookmarks` — lists the current user's bookmark positions for an episode.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn index(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    let bookmarks = bookmarks_for_episode(user.id, episode.id).await?;
    let payload: Vec<serde_json::Value> = bookmarks.iter().map(bookmark_json).collect();
    Ok(Json(payload).into_response())
}

/// `GET /api/v1/bookmarks` — lists all bookmarks across the user's accessible library.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn index_all(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let allowed = crate::services::access::accessible_podcast_ids(user.id).await?;
    if allowed.is_empty() {
        return Ok(Json(Vec::<serde_json::Value>::new()).into_response());
    }
    let bookmarks = bookmarks_for_user(user.id).await?;
    if bookmarks.is_empty() {
        return Ok(Json(Vec::<serde_json::Value>::new()).into_response());
    }

    let allowed: HashSet<u64> = allowed.into_iter().collect();
    let episode_ids: Vec<u64> = bookmarks
        .iter()
        .map(|bookmark| bookmark.episode_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let episodes: HashMap<u64, Episode> = Episode::query()
        .filter(Episode::id.is_in(episode_ids))
        .get()
        .await?
        .into_iter()
        .filter(|episode| allowed.contains(&episode.podcast_id))
        .map(|episode| (episode.id, episode))
        .collect();
    let podcast_ids: Vec<u64> = episodes
        .values()
        .map(|episode| episode.podcast_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let podcasts: HashMap<u64, Podcast> = if podcast_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids.clone()))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect()
    };
    let speeds = crate::http::handlers::podcasts::podcast_speeds_for_user(user.id, &podcast_ids).await?;

    let payload: Vec<serde_json::Value> = bookmarks
        .iter()
        .filter_map(|bookmark| {
            let episode = episodes.get(&bookmark.episode_id)?;
            let podcast = podcasts.get(&episode.podcast_id);
            let speed = speeds.get(&episode.podcast_id).copied().unwrap_or(1.0);
            let mut item = bookmark_json(bookmark);
            item["episode"] = crate::support::artwork::episode_value(episode, podcast, speed);
            Some(item)
        })
        .collect();
    Ok(Json(payload).into_response())
}

/// `POST /api/v1/episodes/{id}/bookmarks` — saves a playback position with an optional note.
///
/// # Errors
///
/// Returns a database error if lookups or writes fail.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<CreateBookmarkRequest>,
) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if let Err(message) = validate_position(input.position_seconds) {
        return Ok(ApiError::bad_request(message).into_response());
    }
    let note = match clean_note(input.note) {
        Ok(note) => note,
        Err(message) => return Ok(ApiError::bad_request(message).into_response()),
    };

    let (bookmark, created) = save_bookmark(user.id, episode.id, input.position_seconds, note.as_deref()).await?;
    if created {
        Ok((StatusCode::CREATED, Json(bookmark_json(&bookmark))).into_response())
    } else {
        Ok(Json(bookmark_json(&bookmark)).into_response())
    }
}

/// `PATCH /api/v1/episodes/{id}/bookmarks/{bookmark_id}` — replaces a bookmark's note.
///
/// An omitted, null, or blank note clears the stored memo.
///
/// # Errors
///
/// Returns a database error if lookups or writes fail.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params((id, bookmark_id)): Params<(u64, u64)>,
    Valid(input): Valid<UpdateBookmarkRequest>,
) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    let Some(mut bookmark) = EpisodeBookmark::first_where(
        EpisodeBookmark::id.eq(bookmark_id)
            & EpisodeBookmark::user_id.eq(user.id)
            & EpisodeBookmark::episode_id.eq(episode.id),
    )
    .await?
    else {
        return Ok(ApiError::not_found("Bookmark not found.").into_response());
    };

    let note = match clean_note(input.note) {
        Ok(note) => note,
        Err(message) => return Ok(ApiError::bad_request(message).into_response()),
    };
    update!(bookmark { note }).await?;
    publish_sync(user.id, "bookmarks");
    Ok(Json(bookmark_json(&bookmark)).into_response())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, laravel::validation::Validate)]
#[serde(default)]
pub struct ImportBookmarkItem {
    pub episode_guid: Option<String>,
    pub episode_id: Option<u64>,
    pub position_seconds: i64,
    pub note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ImportBookmarksRequest {
    pub bookmarks: Vec<ImportBookmarkItem>,
}

async fn resolve_import_episode(
    user_id: u64,
    allowed: &HashSet<u64>,
    item: &ImportBookmarkItem,
) -> laravel::Result<Option<Episode>> {
    if let Some(guid) = item
        .episode_guid
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let candidates = Episode::query().filter(Episode::guid.eq(guid)).get().await?;
        if let Some(episode) = candidates
            .into_iter()
            .find(|episode| allowed.contains(&episode.podcast_id))
        {
            return Ok(Some(episode));
        }
    }
    if let Some(episode_id) = item.episode_id {
        return crate::services::access::accessible_episode(user_id, episode_id).await;
    }
    Ok(None)
}

/// `POST /api/v1/bookmarks/import` — imports exported bookmarks, matching episodes by guid or id.
///
/// # Errors
///
/// Returns a database error when lookups or writes fail.
pub async fn import(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ImportBookmarksRequest>,
) -> laravel::Result<Response> {
    if input.bookmarks.len() > 5000 {
        return Ok(ApiError::bad_request("At most 5000 bookmarks can be imported at once.").into_response());
    }
    let allowed: HashSet<u64> = crate::services::access::accessible_podcast_ids(user.id)
        .await?
        .into_iter()
        .collect();
    let mut imported: u64 = 0;
    let mut skipped: u64 = 0;
    for item in &input.bookmarks {
        if validate_position(item.position_seconds).is_err() {
            skipped += 1;
            continue;
        }
        let note = match clean_note(item.note.clone()) {
            Ok(note) => note,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        let Some(episode) = resolve_import_episode(user.id, &allowed, item).await? else {
            skipped += 1;
            continue;
        };
        match save_bookmark(user.id, episode.id, item.position_seconds, note.as_deref()).await {
            Ok(_) => imported += 1,
            Err(err) => {
                tracing::warn!(?err, episode_id = episode.id, "Failed to import bookmark");
                skipped += 1;
            }
        }
    }
    Ok(Json(json!({ "imported": imported, "skipped": skipped })).into_response())
}

/// `DELETE /api/v1/episodes/{id}/bookmarks/{bookmark_id}` — removes a bookmark.
///
/// # Errors
///
/// Returns a database error if lookups or deletes fail.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params((id, bookmark_id)): Params<(u64, u64)>,
) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if !delete_owned_bookmark(user.id, episode.id, bookmark_id).await? {
        return Ok(ApiError::not_found("Bookmark not found.").into_response());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}
