use laravel::prelude::*;

use crate::models::{Episode, Subscription, User};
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
) -> laravel::Result<Json<Vec<Episode>>> {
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
        .filter(Episode::podcast_id.is_in(allowed_ids))
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc());

    if let Some(search) = filters.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        query = query.filter(Episode::title.contains(search));
    }

    let episodes = query.limit(limit).offset(offset).get().await?;
    Ok(Json(episodes))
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
