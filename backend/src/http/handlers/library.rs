use laravel::config::Section;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{Episode, PlaybackPosition, Podcast, User};
use crate::support::api_error::ApiError;

const DEFAULT_LIMIT: u64 = 10;
const MAX_LIMIT: u64 = 50;
const MAX_BULK_EPISODES: usize = 200;

#[laravel::input]
#[validate(authenticated)]
pub struct BulkEpisodeRequest {
    pub action: String,
    pub episode_ids: Vec<u64>,
}

/// Bulk episode actions for the library UI: mark played/unplayed, queue, or delete downloads.
///
/// # Errors
///
/// Returns a database error if a query fails.
pub async fn bulk(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<BulkEpisodeRequest>,
) -> laravel::Result<Response> {
    let action = input.action.trim();
    if !matches!(
        action,
        "mark_played" | "mark_unplayed" | "queue_append" | "queue_play_next" | "delete_downloads"
    ) {
        return Ok(ApiError::bad_request(
            "action must be 'mark_played', 'mark_unplayed', 'queue_append', 'queue_play_next', or 'delete_downloads'.",
        )
        .into_response());
    }
    if input.episode_ids.is_empty() {
        return Ok(ApiError::bad_request("episode_ids must not be empty.").into_response());
    }
    if input.episode_ids.len() > MAX_BULK_EPISODES {
        return Ok(ApiError::bad_request("Too many episodes in one request.").into_response());
    }
    if action == "delete_downloads" && !user.can_use_media_tools() {
        return Ok(ApiError::forbidden("Guest accounts cannot delete downloads.").into_response());
    }

    let mut seen = std::collections::HashSet::new();
    let mut processed = 0usize;
    let mut skipped: Vec<u64> = Vec::new();
    for episode_id in input.episode_ids {
        if !seen.insert(episode_id) {
            continue;
        }
        let Some(episode) = crate::services::access::accessible_episode(user.id, episode_id).await? else {
            skipped.push(episode_id);
            continue;
        };
        match action {
            "mark_played" => set_completion(user.id, &episode, true).await?,
            "mark_unplayed" => set_completion(user.id, &episode, false).await?,
            "queue_append" => {
                crate::http::handlers::queue::add_episode_to_queue(user.id, episode.id, "append").await?;
            }
            "queue_play_next" => {
                crate::http::handlers::queue::add_episode_to_queue(user.id, episode.id, "play_next").await?;
            }
            "delete_downloads" => {
                if let Err(err) = crate::http::handlers::media::remove_episode_download(&mion, episode.id).await? {
                    return Ok(err.into_response());
                }
            }
            _ => {}
        }
        processed += 1;
    }

    Ok(Json(json!({
        "action": action,
        "processed": processed,
        "skipped_episode_ids": skipped,
    }))
    .into_response())
}

async fn set_completion(user_id: u64, episode: &Episode, completed: bool) -> laravel::Result<()> {
    let observed_at = laravel::now();
    let existing = PlaybackPosition::first_where(
        PlaybackPosition::user_id.eq(user_id) & PlaybackPosition::episode_id.eq(episode.id),
    )
    .await?;
    let position_seconds = if completed {
        episode
            .duration_seconds
            .filter(|seconds| *seconds > 0)
            .unwrap_or_else(|| existing.as_ref().map_or(0, |pos| pos.position_seconds))
    } else {
        0
    };
    match existing {
        Some(mut current) => {
            update!(current {
                position_seconds,
                duration_seconds: episode.duration_seconds,
                completed,
                observed_at,
            })
            .await?;
        }
        None => {
            create!(PlaybackPosition {
                user_id,
                episode_id: episode.id,
                position_seconds,
                duration_seconds: episode.duration_seconds,
                completed,
                observed_at,
            })
            .await?;
        }
    }
    Ok(())
}

#[laravel::query]
pub struct LibrarySearchQuery {
    pub q: Option<String>,
    pub limit: Option<u64>,
}

/// Searches subscribed podcasts and their episodes by title and description.
///
/// # Errors
///
/// Returns a database error if a query fails.
pub async fn search(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<LibrarySearchQuery>,
) -> laravel::Result<Response> {
    let Some(term) = filters.q.as_deref().map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(ApiError::bad_request("Query parameter 'q' must not be empty.").into_response());
    };
    let limit = filters.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let podcast_ids: Vec<u64> = crate::services::access::accessible_podcast_ids(user.id).await?;
    if podcast_ids.is_empty() {
        return Ok(Json(json!({ "podcasts": [], "episodes": [] })).into_response());
    }

    let episodes = matching_episodes(user.id, term, limit).await?;
    let podcasts = matching_podcasts(user.id, term, limit).await?;

    let podcast_map: std::collections::HashMap<u64, Podcast> = if episodes.is_empty() {
        std::collections::HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(episodes.iter().map(|episode| episode.podcast_id).collect::<Vec<_>>()))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect()
    };

    let podcasts = podcasts
        .into_iter()
        .map(|podcast| {
            json!({
                "id": podcast.id,
                "title": podcast.title,
                "author": podcast.author,
                "image_url": podcast.image_url,
                "description_plain": podcast.description_plain,
            })
        })
        .collect::<Vec<_>>();

    let episodes = episodes
        .into_iter()
        .map(|episode| {
            let podcast = podcast_map.get(&episode.podcast_id);
            json!({
                "id": episode.id,
                "podcast_id": episode.podcast_id,
                "podcast_title": podcast.map(|value| value.title.clone()),
                "title": episode.title,
                "image_url": episode.image_url,
                "published_at": episode.published_at,
                "duration_seconds": episode.duration_seconds,
                "description_plain": episode.description_plain,
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(json!({ "podcasts": podcasts, "episodes": episodes })).into_response())
}

pub(crate) async fn matching_podcasts(user_id: u64, term: &str, limit: u64) -> laravel::Result<Vec<Podcast>> {
    let podcast_ids = subscribed_podcast_ids(user_id).await?;
    if podcast_ids.is_empty() {
        return Ok(Vec::new());
    }
    Podcast::query()
        .filter(
            Podcast::id.is_in(podcast_ids)
                & (Podcast::title.contains(term)
                    | Podcast::author.contains(term)
                    | Podcast::description_plain.contains(term)),
        )
        .order_by(Podcast::title.asc())
        .limit(limit)
        .get()
        .await
}

pub(crate) async fn matching_episodes(user_id: u64, term: &str, limit: u64) -> laravel::Result<Vec<Episode>> {
    let podcast_ids = subscribed_podcast_ids(user_id).await?;
    if podcast_ids.is_empty() {
        return Ok(Vec::new());
    }
    Episode::query()
        .filter(
            Episode::podcast_id.is_in(podcast_ids)
                & (Episode::title.contains(term) | Episode::description_plain.contains(term)),
        )
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc())
        .limit(limit)
        .get()
        .await
}

async fn subscribed_podcast_ids(user_id: u64) -> laravel::Result<Vec<u64>> {
    crate::services::access::accessible_podcast_ids(user_id).await
}
