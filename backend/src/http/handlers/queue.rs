use std::collections::HashMap;

use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::events::publish_sync;
use crate::models::{Episode, PlaybackPosition, Podcast, QueueItem, User};
use crate::support::api_error::ApiError;
use crate::support::artwork::episode_value;

const MODE_PLAY_NEXT: &str = "play_next";
const MODE_APPEND: &str = "append";

#[laravel::input]
#[validate(authenticated)]
pub struct AddToQueueRequest {
    pub episode_id: u64,
    pub mode: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ReorderQueueRequest {
    pub episode_ids: Vec<u64>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<serde_json::Value>> {
    let items = QueueItem::query()
        .filter(QueueItem::user_id.eq(user.id))
        .order_by(QueueItem::position.asc())
        .get()
        .await?;

    let ep_ids: Vec<u64> = items.iter().map(|item| item.episode_id).collect();
    if ep_ids.is_empty() {
        return Ok(Json(json!({
            "items": [],
            "total_remaining_seconds": 0,
        })));
    }

    let episodes: HashMap<u64, Episode> = Episode::query()
        .filter(Episode::id.is_in(ep_ids.clone()))
        .get()
        .await?
        .into_iter()
        .map(|ep| (ep.id, ep))
        .collect();

    let positions: HashMap<u64, PlaybackPosition> = PlaybackPosition::query()
        .filter(PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.is_in(ep_ids))
        .get()
        .await?
        .into_iter()
        .map(|pos| (pos.episode_id, pos))
        .collect();

    let mut podcast_ids: Vec<u64> = episodes.values().map(|episode| episode.podcast_id).collect();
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

    let mut total_remaining: i64 = 0;
    let payload: Vec<serde_json::Value> = items
        .into_iter()
        .filter_map(|item| {
            let episode = episodes.get(&item.episode_id)?;
            let pos = positions.get(&item.episode_id);
            let current_pos = pos.map_or(0, |p| p.position_seconds);
            let remaining = episode
                .duration_seconds
                .map_or(0, |dur| dur.saturating_sub(current_pos));
            total_remaining = total_remaining.saturating_add(remaining);

            let podcast_speed = podcast_speeds.get(&episode.podcast_id).copied().unwrap_or(1.0);
            let episode_json = episode_value(episode, podcasts.get(&episode.podcast_id), podcast_speed);

            Some(json!({
                "id": item.id,
                "position": item.position,
                "episode": episode_json,
                "playback_position_seconds": current_pos,
                "remaining_seconds": remaining,
                "added_at": item.added_at.as_second(),
            }))
        })
        .collect();

    Ok(Json(json!({
        "items": payload,
        "total_remaining_seconds": total_remaining,
    })))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<AddToQueueRequest>,
) -> laravel::Result<Response> {
    let mode = input.mode.as_deref().unwrap_or(MODE_APPEND);
    if !matches!(mode, MODE_PLAY_NEXT | MODE_APPEND) {
        return Ok(ApiError::bad_request("mode must be 'play_next' or 'append'.").into_response());
    }

    let Some(episode) = Episode::find(input.episode_id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };

    if !crate::services::access::can_access_podcast(user.id, episode.podcast_id).await? {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }

    let item = add_episode_to_queue(user.id, episode.id, mode).await?;
    publish_sync(user.id, "queue");
    Ok((StatusCode::CREATED, Json(item)).into_response())
}

pub async fn reorder(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ReorderQueueRequest>,
) -> laravel::Result<Response> {
    db::transaction(async |_| {
        for (idx, episode_id) in input.episode_ids.iter().enumerate() {
            let new_pos = i64::try_from(idx).unwrap_or(i64::MAX);
            if let Some(mut item) =
                QueueItem::first_where(QueueItem::user_id.eq(user.id) & QueueItem::episode_id.eq(*episode_id)).await?
            {
                update!(item { position: new_pos }).await?;
            }
        }
        Ok(())
    })
    .await?;

    publish_sync(user.id, "queue");
    Ok(Json(json!({ "status": "reordered" })).into_response())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(episode_id): Params<u64>,
) -> laravel::Result<Response> {
    let Some(item) =
        QueueItem::first_where(QueueItem::user_id.eq(user.id) & QueueItem::episode_id.eq(episode_id)).await?
    else {
        return Ok(ApiError::not_found("Queue item not found.").into_response());
    };

    item.delete().await?;
    publish_sync(user.id, "queue");
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn clear(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let user_id = user.id;
    db::query!("DELETE FROM queue_items WHERE user_id = {user_id}")
        .delete()
        .await?;
    publish_sync(user_id, "queue");
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Inserts or moves an episode in a user's queue (`play_next` puts it first; `append` adds it last).
pub async fn add_episode_to_queue(user_id: u64, episode_id: u64, mode: &str) -> laravel::Result<QueueItem> {
    db::transaction(async |_| {
        if let Some(existing) =
            QueueItem::first_where(QueueItem::user_id.eq(user_id) & QueueItem::episode_id.eq(episode_id)).await?
        {
            existing.delete().await?;
        }

        let position = if mode == MODE_PLAY_NEXT {
            db::query!("UPDATE queue_items SET position = position + 1 WHERE user_id = {user_id}")
                .update()
                .await?;
            0
        } else {
            let max_pos = db::query!("SELECT MAX(position) FROM queue_items WHERE user_id = {user_id}")
                .scalar::<Option<i64>>()
                .await?
                .flatten()
                .unwrap_or(-1);
            max_pos.saturating_add(1)
        };

        create!(QueueItem {
            user_id,
            episode_id,
            position,
            added_at: laravel::now(),
        })
        .await
    })
    .await
    .inspect(|_| publish_sync(user_id, "queue"))
}
