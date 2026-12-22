use std::collections::HashMap;

use laravel::prelude::*;
use serde_json::json;

use crate::models::{Episode, ListeningEvent, Podcast, User};
use crate::support::artwork::episode_artwork;

const DEFAULT_LIMIT: u64 = 50;
const MAX_LIMIT: u64 = 100;
const MIN_HISTORY_DELTA_SECS: i64 = 60;

#[laravel::query]
pub struct HistoryQuery {
    pub limit: Option<u64>,
    pub offset: Option<u64>,
}

/// `GET /api/v1/history?limit=&offset=` — paged listening history for the current user.
///
/// # Errors
///
/// Returns a database error if a query fails.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<HistoryQuery>,
) -> laravel::Result<Response> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = query.offset.unwrap_or(0);

    let total = ListeningEvent::query()
        .filter(ListeningEvent::user_id.eq(user.id))
        .filter(ListeningEvent::delta_seconds.ge(MIN_HISTORY_DELTA_SECS))
        .count()
        .await?;
    let events = ListeningEvent::query()
        .filter(ListeningEvent::user_id.eq(user.id))
        .filter(ListeningEvent::delta_seconds.ge(MIN_HISTORY_DELTA_SECS))
        .order_by(ListeningEvent::listened_at.desc())
        .order_by(ListeningEvent::id.desc())
        .limit(limit)
        .offset(offset)
        .get()
        .await?;

    let episode_ids: Vec<u64> = events.iter().map(|event| event.episode_id).collect();
    let episodes: HashMap<u64, Episode> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        Episode::query()
            .filter(Episode::id.is_in(episode_ids))
            .get()
            .await?
            .into_iter()
            .map(|episode| (episode.id, episode))
            .collect()
    };

    let podcast_ids: Vec<u64> = events.iter().map(|event| event.podcast_id).collect();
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

    let items: Vec<serde_json::Value> = events
        .into_iter()
        .map(|event| {
            let episode = episodes.get(&event.episode_id);
            let podcast = podcasts.get(&event.podcast_id);
            json!({
                "id": event.id,
                "episode_id": event.episode_id,
                "episode_title": episode.map(|item| item.title.as_str()),
                "podcast_id": event.podcast_id,
                "podcast_title": podcast.map(|item| item.title.as_str()),
                "image_url": episode.and_then(|item| episode_artwork(item, podcast)),
                "media_kind": event.media_kind,
                "client": event.client,
                "delta_seconds": event.delta_seconds,
                "duration_seconds": episode.and_then(|item| item.duration_seconds),
                "listened_at": event.listened_at.as_second(),
            })
        })
        .collect();

    Ok(Json(json!({ "items": items, "total": total })).into_response())
}
