use laravel::prelude::*;
use serde_json::json;

use crate::models::{Episode, Podcast, Subscription, User};
use crate::support::api_error::ApiError;

const DEFAULT_LIMIT: u64 = 10;
const MAX_LIMIT: u64 = 50;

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

    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
        .get()
        .await?;
    let podcast_ids: Vec<u64> = subs.iter().map(|sub| sub.podcast_id).collect();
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
    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user_id) & Subscription::deleted_at.is_null())
        .get()
        .await?;
    Ok(subs.iter().map(|sub| sub.podcast_id).collect())
}
