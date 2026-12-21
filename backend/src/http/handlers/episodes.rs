use std::collections::HashMap;

use laravel::prelude::*;
use serde_json::json;

use crate::models::{Episode, Podcast, Subscription, User};
use crate::support::api_error::ApiError;

const DEFAULT_LIMIT: u64 = 50;
const MAX_LIMIT: u64 = 100;

#[laravel::query]
pub struct EpisodeQuery {
    pub podcast_id: Option<u64>,
    pub q: Option<String>,
    pub limit: Option<u64>,
    pub offset: Option<u64>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<EpisodeQuery>,
) -> laravel::Result<Json<Vec<serde_json::Value>>> {
    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
        .get()
        .await?;

    let mut allowed_ids: Vec<u64> = subs.iter().map(|sub| sub.podcast_id).collect();
    if let Some(podcast_id) = filters.podcast_id {
        allowed_ids.retain(|id| *id == podcast_id);
    }

    if allowed_ids.is_empty() {
        return Ok(Json(Vec::new()));
    }

    let limit = filters.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = filters.offset.unwrap_or(0);

    let mut query = Episode::query()
        .filter(Episode::podcast_id.is_in(allowed_ids.clone()))
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc());

    if let Some(search) = filters.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        query = query.filter(Episode::title.contains(search));
    }

    let episodes = query.limit(limit).offset(offset).get().await?;
    let podcasts: HashMap<u64, Podcast> = Podcast::query()
        .filter(Podcast::id.is_in(allowed_ids))
        .get()
        .await?
        .into_iter()
        .map(|podcast| (podcast.id, podcast))
        .collect();

    let payload = episodes
        .into_iter()
        .map(|episode| {
            let podcast = podcasts.get(&episode.podcast_id);
            let artwork = episode
                .image_url
                .as_deref()
                .or_else(|| podcast.and_then(|p| p.image_url.as_deref()));

            json!({
                "id": episode.id,
                "podcast_id": episode.podcast_id,
                "podcast_title": podcast.map(|p| p.title.as_str()),
                "guid": episode.guid,
                "title": episode.title,
                "description": episode.description,
                "description_plain": episode.description_plain,
                "audio_url": episode.audio_url,
                "media_type": episode.media_type,
                "file_size_bytes": episode.file_size_bytes,
                "duration_seconds": episode.duration_seconds,
                "episode_number": episode.episode_number,
                "season_number": episode.season_number,
                "image_url": artwork,
                "chapters_url": episode.chapters_url,
                "chapters_type": episode.chapters_type,
                "published_at": episode.published_at,
                "created_at": episode.created_at,
                "updated_at": episode.updated_at,
            })
        })
        .collect();

    Ok(Json(payload))
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(episode) = Episode::find(id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };

    let subscribed = Subscription::first_where(
        Subscription::user_id.eq(user.id)
            & Subscription::podcast_id.eq(episode.podcast_id)
            & Subscription::deleted_at.is_null(),
    )
    .await?
    .is_some();

    if !subscribed {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }

    Ok(Json(episode).into_response())
}
