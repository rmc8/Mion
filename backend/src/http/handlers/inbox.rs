use std::collections::{HashMap, HashSet};

use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::events::publish_sync;
use crate::models::{Episode, EpisodeTriage, PlaybackPosition, Podcast, User};
use crate::support::api_error::ApiError;

const DEFAULT_LIMIT: u64 = 30;
const MAX_LIMIT: u64 = 100;
const MAX_IDS: usize = 500;

#[laravel::query]
pub struct InboxQuery {
    pub view: Option<String>,
    pub limit: Option<u64>,
    pub offset: Option<u64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TriageRequest {
    pub episode_ids: Vec<u64>,
}

/// `GET /api/v1/inbox?view=inbox|archived` — unplayed inbox episodes or archived ones.
///
/// # Errors
///
/// Returns a database error if a query fails.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<InboxQuery>,
) -> laravel::Result<Response> {
    let archived_view = matches!(query.view.as_deref(), Some("archived"));
    let followed_view = matches!(query.view.as_deref(), Some("followed"));
    let limit = usize::try_from(query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)).unwrap_or(30);
    let offset = usize::try_from(query.offset.unwrap_or(0)).unwrap_or(0);

    let podcast_ids = crate::services::access::accessible_podcast_ids(user.id).await?;
    if podcast_ids.is_empty() {
        return Ok(Json(json!({ "items": [], "total": 0 })).into_response());
    }

    let followed_keys: HashSet<String> = if followed_view {
        crate::http::handlers::person_follows::followed_keys(user.id).await?
    } else {
        HashSet::new()
    };
    if followed_view && followed_keys.is_empty() {
        return Ok(Json(json!({ "items": [], "total": 0 })).into_response());
    }
    let followed_podcast_ids: HashSet<u64> = if followed_view {
        Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids.clone()))
            .get()
            .await?
            .into_iter()
            .filter(|podcast| crate::http::handlers::person_follows::podcast_matches_keys(podcast, &followed_keys))
            .map(|podcast| podcast.id)
            .collect()
    } else {
        HashSet::new()
    };

    let episodes = Episode::query()
        .filter(Episode::podcast_id.is_in(podcast_ids))
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc())
        .get()
        .await?;

    let positions: HashMap<u64, PlaybackPosition> = PlaybackPosition::query()
        .filter(PlaybackPosition::user_id.eq(user.id))
        .get()
        .await?
        .into_iter()
        .map(|position| (position.episode_id, position))
        .collect();
    let triage: HashMap<u64, EpisodeTriage> = EpisodeTriage::query()
        .filter(EpisodeTriage::user_id.eq(user.id))
        .get()
        .await?
        .into_iter()
        .map(|entry| (entry.episode_id, entry))
        .collect();

    let mut filtered: Vec<Episode> = episodes
        .into_iter()
        .filter(|episode| {
            let is_archived = triage.get(&episode.id).is_some_and(|entry| entry.archived_at.is_some());
            let is_completed = positions.get(&episode.id).is_some_and(|position| position.completed);
            if archived_view {
                is_archived
            } else if !is_archived && !is_completed {
                if followed_view {
                    followed_podcast_ids.contains(&episode.podcast_id)
                        || crate::http::handlers::person_follows::episode_matches_keys(episode, &followed_keys)
                } else {
                    true
                }
            } else {
                false
            }
        })
        .collect();

    let total = u64::try_from(filtered.len()).unwrap_or(u64::MAX);
    let page: Vec<Episode> = filtered.drain(..).skip(offset).take(limit).collect();

    let mut podcast_ids: Vec<u64> = page.iter().map(|episode| episode.podcast_id).collect();
    podcast_ids.sort_unstable();
    podcast_ids.dedup();
    let podcast_speeds = crate::http::handlers::podcasts::podcast_speeds_for_user(user.id, &podcast_ids).await?;
    let podcasts: HashMap<u64, Podcast> = if podcast_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect()
    };

    let items: Vec<serde_json::Value> = page
        .into_iter()
        .map(|episode| {
            let podcast = podcasts.get(&episode.podcast_id);
            let position = positions.get(&episode.id);
            let entry = triage.get(&episode.id);
            let podcast_speed = podcast_speeds.get(&episode.podcast_id).copied().unwrap_or(1.0);
            let mut value = crate::support::artwork::episode_value(&episode, podcast, podcast_speed);
            if let Some(object) = value.as_object_mut() {
                object.insert(
                    "completed".to_string(),
                    json!(position.is_some_and(|item| item.completed)),
                );
                object.insert(
                    "position_seconds".to_string(),
                    json!(position.map_or(0, |item| item.position_seconds)),
                );
                object.insert(
                    "archived_at".to_string(),
                    json!(entry.and_then(|item| item.archived_at.map(|value| value.as_second()))),
                );
            }
            value
        })
        .collect();

    Ok(Json(json!({ "items": items, "total": total })).into_response())
}

/// `POST /api/v1/inbox/archive` — moves episodes out of the inbox.
///
/// # Errors
///
/// Returns a database error if a query fails.
pub async fn archive(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<TriageRequest>,
) -> laravel::Result<Response> {
    set_archived(user.id, input.episode_ids, true).await
}

/// `POST /api/v1/inbox/unarchive` — restores archived episodes to the inbox.
///
/// # Errors
///
/// Returns a database error if a query fails.
pub async fn unarchive(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<TriageRequest>,
) -> laravel::Result<Response> {
    set_archived(user.id, input.episode_ids, false).await
}

async fn set_archived(user_id: u64, episode_ids: Vec<u64>, archived: bool) -> laravel::Result<Response> {
    if episode_ids.is_empty() {
        return Ok(ApiError::bad_request("episode_ids must not be empty.").into_response());
    }
    if episode_ids.len() > MAX_IDS {
        return Ok(ApiError::bad_request("Too many episodes in one request.").into_response());
    }

    let mut seen = std::collections::HashSet::new();
    let mut processed = 0usize;
    for episode_id in episode_ids {
        if !seen.insert(episode_id) {
            continue;
        }
        if crate::services::access::accessible_episode(user_id, episode_id)
            .await?
            .is_none()
        {
            continue;
        }
        let existing =
            EpisodeTriage::first_where(EpisodeTriage::user_id.eq(user_id) & EpisodeTriage::episode_id.eq(episode_id))
                .await?;
        let archived_at = if archived { Some(laravel::now()) } else { None };
        match existing {
            Some(mut entry) => {
                update!(entry { archived_at }).await?;
            }
            None => {
                create!(EpisodeTriage {
                    user_id,
                    episode_id,
                    archived_at,
                })
                .await?;
            }
        }
        processed += 1;
    }
    publish_sync(user_id, "inbox");
    Ok(Json(json!({ "archived": archived, "processed": processed })).into_response())
}
