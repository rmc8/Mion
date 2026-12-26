use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use laravel::config::Section;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::podcasts;
use crate::models::{Episode, GpodderEpisodeAction, PlaybackPosition, Podcast, Subscription};
use crate::support::api_error::ApiError;

use super::auth::{authenticate_gpodder, unauthorized};
use super::devices::touch_device;
use super::{EpisodeActionsQuery, NEXTCLOUD_DEVICE, SubscriptionsQuery, parse_body, read_body, sync_cursor};

#[derive(Debug, Deserialize, Default)]
struct SubscriptionDeltaPayload {
    #[serde(default)]
    add: Vec<String>,
    #[serde(default)]
    remove: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct GpodderEpisodeActionInput {
    podcast: String,
    episode: String,
    action: String,
    #[serde(default)]
    position: Option<i64>,
    #[serde(default)]
    total: Option<i64>,
    #[serde(default)]
    started: Option<i64>,
    #[serde(default)]
    timestamp: Option<String>,
}

struct ActionEntry {
    podcast: String,
    episode: String,
    action: String,
    position: Option<i64>,
    total: Option<i64>,
    started: Option<i64>,
    timestamp: Option<String>,
    sort_key: i64,
}

fn format_timestamp(seconds: i64) -> Option<String> {
    DateTime::from_timestamp(seconds, 0).map(|dt| dt.format("%Y-%m-%dT%H:%M:%S").to_string())
}

fn parse_timestamp(raw: Option<&str>) -> Timestamp {
    raw.and_then(|value| chrono::DateTime::parse_from_rfc3339(value.trim()).ok())
        .and_then(|dt| Timestamp::from_second(dt.timestamp()).ok())
        .unwrap_or_else(|| laravel::now().into())
}

async fn subscription_delta(user_id: u64, since: i64) -> laravel::Result<(Vec<String>, Vec<String>)> {
    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user_id))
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
            .map(|podcast| (podcast.id, podcast.rss_url))
            .collect()
    };

    let add = add_ids.iter().filter_map(|id| podcasts.get(id).cloned()).collect();
    let remove = remove_ids.iter().filter_map(|id| podcasts.get(id).cloned()).collect();
    Ok((add, remove))
}

async fn apply_subscription_delta(
    user_id: u64,
    raw_device: &str,
    payload: SubscriptionDeltaPayload,
    mion: &Mion,
) -> laravel::Result<()> {
    touch_device(user_id, raw_device).await?;

    for raw_url in payload.add {
        let url = raw_url.trim();
        if !url.is_empty() {
            let _ = podcasts::subscribe_url_for_user(user_id, url, mion).await;
        }
    }

    for raw_url in payload.remove {
        let url = raw_url.trim();
        if url.is_empty() {
            continue;
        }
        if let Some(podcast) = Podcast::first_where(Podcast::rss_url.eq(url)).await?
            && let Some(mut sub) = Subscription::first_where(
                Subscription::user_id.eq(user_id)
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
    Ok(())
}

/// `GET /api/2/subscriptions/{username}/{device}` — subscription delta since a cursor.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn get_subscriptions(
    Params((_username, device)): Params<(String, String)>,
    Query(query): Query<SubscriptionsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let timestamp = sync_cursor();
    let since = query.since.unwrap_or(0);
    let (add, remove) = subscription_delta(user.id, since).await?;
    touch_device(user.id, &device).await?;

    Ok(Json(json!({
        "add": add,
        "remove": remove,
        "timestamp": timestamp,
    }))
    .into_response())
}

/// `POST /api/2/subscriptions/{username}/{device}` — apply subscription additions and removals.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn post_subscriptions(
    mion: Section<Mion>,
    Params((_username, device)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let Ok(bytes) = read_body(request).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let Ok(payload) = serde_json::from_slice::<SubscriptionDeltaPayload>(&bytes) else {
        return Ok(ApiError::bad_request("Invalid subscription delta JSON.").into_response());
    };

    apply_subscription_delta(user.id, &device, payload, &mion).await?;

    Ok(Json(json!({
        "timestamp": Utc::now().timestamp(),
        "update_urls": [],
    }))
    .into_response())
}

async fn playback_action_entries(
    user_id: u64,
    since: i64,
    podcast_filter: Option<&str>,
    episode_filter: Option<&str>,
) -> laravel::Result<Vec<ActionEntry>> {
    let positions: Vec<PlaybackPosition> = PlaybackPosition::query()
        .filter(PlaybackPosition::user_id.eq(user_id))
        .order_by(PlaybackPosition::updated_at.asc())
        .get()
        .await?
        .into_iter()
        .filter(|position| since <= 0 || position.observed_at.as_second() >= since)
        .collect();
    let episode_ids: Vec<u64> = positions
        .iter()
        .map(|position| position.episode_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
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

    let mut entries = Vec::new();
    for position in &positions {
        let Some(episode) = episodes.get(&position.episode_id) else {
            continue;
        };
        let Some(podcast) = podcasts.get(&episode.podcast_id) else {
            continue;
        };
        if podcast_filter.is_some_and(|filter| podcast.rss_url != filter)
            || episode_filter.is_some_and(|filter| episode.audio_url != filter)
        {
            continue;
        }
        let seconds = position.observed_at.as_second();
        entries.push(ActionEntry {
            podcast: podcast.rss_url.clone(),
            episode: episode.audio_url.clone(),
            action: "play".to_string(),
            position: Some(position.position_seconds),
            total: Some(position.duration_seconds.or(episode.duration_seconds).unwrap_or(0)),
            started: Some(0),
            timestamp: format_timestamp(seconds),
            sort_key: seconds,
        });
    }
    Ok(entries)
}

/// Stored download/delete actions keep events that have no playback position.
async fn stored_action_entries(
    user_id: u64,
    since: i64,
    podcast_filter: Option<&str>,
    episode_filter: Option<&str>,
) -> laravel::Result<Vec<ActionEntry>> {
    let stored = GpodderEpisodeAction::query()
        .filter(GpodderEpisodeAction::user_id.eq(user_id))
        .order_by(GpodderEpisodeAction::id.asc())
        .get()
        .await?;
    let mut entries = Vec::new();
    for action in stored {
        let acted_at = action
            .acted_at
            .map_or_else(|| action.created_at.as_second(), laravel::time::Timestamp::as_second);
        if (since > 0 && acted_at < since)
            || podcast_filter.is_some_and(|filter| action.podcast_url != filter)
            || episode_filter.is_some_and(|filter| action.episode_url != filter)
        {
            continue;
        }
        entries.push(ActionEntry {
            podcast: action.podcast_url,
            episode: action.episode_url,
            action: action.action,
            position: action.position,
            total: action.total,
            started: action.started,
            timestamp: format_timestamp(acted_at),
            sort_key: acted_at,
        });
    }
    Ok(entries)
}

fn aggregate_entries(mut entries: Vec<ActionEntry>) -> Vec<ActionEntry> {
    let mut latest: HashMap<(String, String), usize> = HashMap::new();
    for (index, entry) in entries.iter().enumerate() {
        let key = (entry.podcast.clone(), entry.episode.clone());
        let newer = latest
            .get(&key)
            .is_none_or(|&current| entry.sort_key >= entries[current].sort_key);
        if newer {
            latest.insert(key, index);
        }
    }
    let mut keep: Vec<usize> = latest.into_values().collect();
    keep.sort_unstable();
    let mut slots: Vec<Option<ActionEntry>> = entries.drain(..).map(Some).collect();
    keep.into_iter().filter_map(|index| slots[index].take()).collect()
}

fn action_entry_json(entry: &ActionEntry) -> Value {
    json!({
        "podcast": entry.podcast,
        "episode": entry.episode,
        "action": entry.action,
        "started": entry.started,
        "position": entry.position,
        "total": entry.total,
        "timestamp": entry.timestamp,
    })
}

async fn episode_actions_payload(user_id: u64, query: &EpisodeActionsQuery) -> laravel::Result<Value> {
    let timestamp = sync_cursor();
    let since = query.since.unwrap_or(0);
    let podcast_filter = query
        .podcast
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let episode_filter = query
        .episode
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let mut entries = playback_action_entries(user_id, since, podcast_filter, episode_filter).await?;
    entries.extend(stored_action_entries(user_id, since, podcast_filter, episode_filter).await?);
    if query.aggregated {
        entries = aggregate_entries(entries);
    }
    let actions: Vec<Value> = entries.iter().map(action_entry_json).collect();

    Ok(json!({
        "actions": actions,
        "timestamp": timestamp,
    }))
}

/// `GET /api/2/episodes/{username}` — episode actions for sync.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn get_episode_actions(
    Params(_username): Params<String>,
    Query(query): Query<EpisodeActionsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    if let Some(device) = query.device.as_deref() {
        touch_device(user.id, device).await?;
    }

    Ok(Json(episode_actions_payload(user.id, &query).await?).into_response())
}

async fn apply_episode_actions(
    user_id: u64,
    raw_device: Option<&str>,
    actions: Vec<GpodderEpisodeActionInput>,
) -> laravel::Result<()> {
    if let Some(device) = raw_device {
        touch_device(user_id, device).await?;
    }

    for item in actions {
        let action = item.action.trim();
        if matches!(action, "download" | "delete") {
            let acted_at = parse_timestamp(item.timestamp.as_deref());
            create!(GpodderEpisodeAction {
                user_id,
                podcast_url: item.podcast.trim(),
                episode_url: item.episode.trim(),
                action,
                position: item.position,
                total: item.total,
                started: item.started,
                acted_at: Some(acted_at),
            })
            .await?;
            continue;
        }

        let is_new = action == "new";
        if !matches!(action, "play" | "new") {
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
        let duration = item.total.filter(|&value| value > 0).or(episode.duration_seconds);
        let completed = !is_new && duration.is_some_and(|total| total > 0 && position >= total.saturating_sub(30));
        let observed_at = parse_timestamp(item.timestamp.as_deref());

        if let Some(mut existing) = PlaybackPosition::first_where(
            PlaybackPosition::user_id.eq(user_id) & PlaybackPosition::episode_id.eq(episode.id),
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
                user_id,
                episode_id: episode.id,
                position_seconds: position,
                duration_seconds: duration,
                completed,
                observed_at,
            })
            .await;
        }
    }
    Ok(())
}

/// `POST /api/2/episodes/{username}` — apply episode actions.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn post_episode_actions(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let Ok(bytes) = read_body(request).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let Ok(actions) = serde_json::from_slice::<Vec<GpodderEpisodeActionInput>>(&bytes) else {
        return Ok(ApiError::bad_request("Invalid episode actions JSON.").into_response());
    };

    apply_episode_actions(user.id, None, actions).await?;

    Ok(Json(json!({
        "timestamp": Utc::now().timestamp(),
        "update_urls": [],
    }))
    .into_response())
}

// ---------------------------------------------------------------------------
// Nextcloud gPodder Sync compatibility (AntennaPod Nextcloud mode)
// ---------------------------------------------------------------------------

/// `GET /index.php/apps/gpoddersync/subscriptions?since=T`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn nextcloud_subscriptions(
    Query(query): Query<SubscriptionsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let timestamp = sync_cursor();
    let since = query.since.unwrap_or(0);
    let (add, remove) = subscription_delta(user.id, since).await?;
    touch_device(user.id, NEXTCLOUD_DEVICE).await?;
    Ok(Json(json!({
        "add": add,
        "remove": remove,
        "timestamp": timestamp,
    }))
    .into_response())
}

/// `POST /index.php/apps/gpoddersync/subscription_change/create`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn nextcloud_subscription_change(mion: Section<Mion>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(bytes) = read_body(request).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<SubscriptionDeltaPayload>(&bytes) {
        Ok(payload) => payload,
        Err(response) => return Ok(response),
    };
    apply_subscription_delta(user.id, NEXTCLOUD_DEVICE, payload, &mion).await?;
    Ok(Json(json!({ "timestamp": sync_cursor() })).into_response())
}

/// `GET /index.php/apps/gpoddersync/episode_action?since=T`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn nextcloud_episode_actions(
    Query(query): Query<EpisodeActionsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    touch_device(user.id, NEXTCLOUD_DEVICE).await?;
    Ok(Json(episode_actions_payload(user.id, &query).await?).into_response())
}

/// `POST /index.php/apps/gpoddersync/episode_action/create`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn nextcloud_episode_action_change(request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(bytes) = read_body(request).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let Ok(actions) = serde_json::from_slice::<Vec<GpodderEpisodeActionInput>>(&bytes) else {
        return Ok(ApiError::bad_request("Invalid episode actions JSON.").into_response());
    };
    apply_episode_actions(user.id, Some(NEXTCLOUD_DEVICE), actions).await?;
    Ok(Json(json!({ "timestamp": sync_cursor() })).into_response())
}
