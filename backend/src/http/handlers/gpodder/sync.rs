use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use laravel::config::Section;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::config::mion::Mion;
use crate::http::handlers::podcasts;
use crate::models::{Episode, PlaybackPosition, Podcast, Subscription};
use crate::support::api_error::ApiError;

use super::auth::{authenticate_gpodder, unauthorized};
use super::devices::ensure_device;
use super::{EpisodeActionsQuery, MAX_BODY_BYTES, SubscriptionsQuery, normalize_device};

#[derive(Debug, Deserialize)]
struct SubscriptionDeltaPayload {
    #[serde(default)]
    add: Vec<String>,
    #[serde(default)]
    remove: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct GpodderEpisodeAction {
    podcast: String,
    episode: String,
    action: String,
    #[serde(default)]
    position: Option<i64>,
    #[serde(default)]
    total: Option<i64>,
    #[serde(default)]
    timestamp: Option<String>,
}

pub async fn get_subscriptions(
    Params((_username, _device)): Params<(String, String)>,
    Query(query): Query<SubscriptionsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let since = query.since.unwrap_or(0);
    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user.id))
        .get()
        .await?;

    let mut add_ids = Vec::new();
    let mut remove_ids = Vec::new();
    for sub in &subs {
        match sub.deleted_at {
            None => {
                if since <= 0 || sub.updated_at.as_second() >= since {
                    add_ids.push(sub.podcast_id);
                }
            }
            Some(deleted_at) => {
                if since > 0 && deleted_at.as_second() >= since {
                    remove_ids.push(sub.podcast_id);
                }
            }
        }
    }

    let mut all_ids = add_ids.clone();
    all_ids.extend(remove_ids.iter().copied());
    all_ids.sort_unstable();
    all_ids.dedup();

    let podcasts: HashMap<u64, String> = if all_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(all_ids))
            .get()
            .await?
            .into_iter()
            .map(|p| (p.id, p.rss_url))
            .collect()
    };

    let add: Vec<String> = add_ids.iter().filter_map(|id| podcasts.get(id).cloned()).collect();
    let remove: Vec<String> = remove_ids.iter().filter_map(|id| podcasts.get(id).cloned()).collect();

    Ok(Json(json!({
        "add": add,
        "remove": remove,
        "timestamp": Utc::now().timestamp(),
    }))
    .into_response())
}

pub async fn post_subscriptions(
    mion: Section<Mion>,
    Params((_username, device)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let Ok(bytes) = axum::body::to_bytes(request.into_http().into_body(), MAX_BODY_BYTES).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let Ok(payload) = serde_json::from_slice::<SubscriptionDeltaPayload>(&bytes) else {
        return Ok(ApiError::bad_request("Invalid subscription delta JSON.").into_response());
    };

    if !normalize_device(&device).is_empty() {
        let _ = ensure_device(user.id, &device).await;
    }

    for raw_url in payload.add {
        let url = raw_url.trim();
        if !url.is_empty() {
            let _ = podcasts::subscribe_url_for_user(user.id, url, mion.allow_private_urls).await;
        }
    }

    for raw_url in payload.remove {
        let url = raw_url.trim();
        if url.is_empty() {
            continue;
        }
        if let Some(podcast) = Podcast::first_where(Podcast::rss_url.eq(url)).await?
            && let Some(mut sub) = Subscription::first_where(
                Subscription::user_id.eq(user.id)
                    & Subscription::podcast_id.eq(podcast.id)
                    & Subscription::deleted_at.is_null(),
            )
            .await?
        {
            let _ = update!(sub {
                deleted_at: laravel::now()
            })
            .await;
        }
    }

    Ok(Json(json!({
        "timestamp": Utc::now().timestamp(),
        "update_urls": [],
    }))
    .into_response())
}

pub async fn get_episode_actions(
    Params(_username): Params<String>,
    Query(query): Query<EpisodeActionsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let since = query.since.unwrap_or(0);
    let positions: Vec<PlaybackPosition> = PlaybackPosition::query()
        .filter(PlaybackPosition::user_id.eq(user.id))
        .order_by(PlaybackPosition::updated_at.asc())
        .get()
        .await?
        .into_iter()
        .filter(|pos| since <= 0 || pos.updated_at.as_second() >= since)
        .collect();

    if positions.is_empty() {
        return Ok(Json(json!({
            "actions": [],
            "timestamp": Utc::now().timestamp(),
        }))
        .into_response());
    }

    let episode_ids: Vec<u64> = positions
        .iter()
        .map(|pos| pos.episode_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let episodes: HashMap<u64, Episode> = Episode::query()
        .filter(Episode::id.is_in(episode_ids))
        .get()
        .await?
        .into_iter()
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
            .filter(Podcast::id.is_in(podcast_ids))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect()
    };

    let podcast_filter = query.podcast.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let episode_filter = query.episode.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let mut actions = Vec::new();
    for pos in &positions {
        let Some(episode) = episodes.get(&pos.episode_id) else {
            continue;
        };
        let Some(podcast) = podcasts.get(&episode.podcast_id) else {
            continue;
        };
        if podcast_filter.is_some_and(|filter| podcast.rss_url != filter) {
            continue;
        }
        if episode_filter.is_some_and(|filter| episode.audio_url != filter) {
            continue;
        }
        let timestamp = DateTime::from_timestamp(pos.observed_at.as_second(), 0)
            .map(|dt| dt.format("%Y-%m-%dT%H:%M:%S").to_string());

        actions.push(json!({
            "podcast": podcast.rss_url,
            "episode": episode.audio_url,
            "action": "play",
            "started": 0,
            "position": pos.position_seconds,
            "total": pos.duration_seconds.or(episode.duration_seconds).unwrap_or(0),
            "timestamp": timestamp,
        }));
    }

    Ok(Json(json!({
        "actions": actions,
        "timestamp": Utc::now().timestamp(),
    }))
    .into_response())
}

pub async fn post_episode_actions(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let Ok(bytes) = axum::body::to_bytes(request.into_http().into_body(), MAX_BODY_BYTES).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let Ok(actions) = serde_json::from_slice::<Vec<GpodderEpisodeAction>>(&bytes) else {
        return Ok(ApiError::bad_request("Invalid episode actions JSON.").into_response());
    };

    for item in actions {
        let action = item.action.trim();
        let is_new = action == "new";
        if !matches!(action, "play" | "new") {
            // "download" and "delete" do not affect server playback progress.
            continue;
        }

        let Some(podcast) = Podcast::first_where(Podcast::rss_url.eq(item.podcast.trim())).await? else {
            continue;
        };
        let Some(episode) =
            Episode::first_where(Episode::podcast_id.eq(podcast.id) & Episode::audio_url.eq(item.episode.trim()))
                .await?
        else {
            continue;
        };

        let position = if is_new { 0 } else { item.position.unwrap_or(0).max(0) };
        let duration = item.total.filter(|&v| v > 0).or(episode.duration_seconds);
        let completed = !is_new && duration.is_some_and(|d| d > 0 && position >= d.saturating_sub(30));
        let observed_at = item
            .timestamp
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .and_then(|dt| laravel::time::Timestamp::from_second(dt.timestamp()).ok())
            .unwrap_or_else(|| laravel::now().into());

        if let Some(mut existing) = PlaybackPosition::first_where(
            PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(episode.id),
        )
        .await?
        {
            if observed_at >= existing.observed_at {
                let _ = update!(existing {
                    position_seconds: position,
                    duration_seconds: duration,
                    completed,
                    observed_at,
                })
                .await;
            }
        } else {
            let _ = create!(PlaybackPosition {
                user_id: user.id,
                episode_id: episode.id,
                position_seconds: position,
                duration_seconds: duration,
                completed,
                observed_at,
            })
            .await;
        }
    }

    Ok(Json(json!({
        "timestamp": Utc::now().timestamp(),
        "update_urls": [],
    }))
    .into_response())
}
