use std::collections::HashMap;

use laravel::prelude::*;
use serde_json::json;

use crate::models::{Episode, GpodderEpisodeAction, PlaybackPosition, Podcast, Subscription};

use super::auth::{authenticate_gpodder, unauthorized};
use super::devices::touch_device;
use super::{NEXTCLOUD_DEVICE, SinceQuery, sync_cursor};

const UPDATES_PER_PODCAST: usize = 5;

async fn stored_actions_by_episode(user_id: u64) -> laravel::Result<HashMap<(String, String), (i64, String)>> {
    let stored_actions: Vec<GpodderEpisodeAction> = GpodderEpisodeAction::query()
        .filter(GpodderEpisodeAction::user_id.eq(user_id))
        .order_by(GpodderEpisodeAction::id.asc())
        .get()
        .await?;
    let mut stored_by_episode: HashMap<(String, String), (i64, String)> = HashMap::new();
    for action in stored_actions {
        let acted_at = action
            .acted_at
            .map_or_else(|| action.created_at.as_second(), laravel::time::Timestamp::as_second);
        let key = (action.podcast_url, action.episode_url);
        let newer = stored_by_episode
            .get(&key)
            .is_none_or(|(current, _)| acted_at >= *current);
        if newer {
            stored_by_episode.insert(key, (acted_at, action.action));
        }
    }
    Ok(stored_by_episode)
}

fn episode_status(position: Option<&PlaybackPosition>, stored: Option<&(i64, String)>) -> String {
    let stored =
        stored.filter(|(acted_at, _)| position.is_none_or(|current| *acted_at >= current.observed_at.as_second()));
    if let Some((_, action)) = stored {
        return action.clone();
    }
    position.map_or_else(
        || "new".to_string(),
        |current| {
            if current.completed || current.position_seconds > 0 {
                "play".to_string()
            } else {
                "new".to_string()
            }
        },
    )
}

async fn episode_update_items(
    user_id: u64,
    since: i64,
    podcast_map: &HashMap<u64, Podcast>,
) -> laravel::Result<Vec<serde_json::Value>> {
    let active_ids: Vec<u64> = podcast_map.keys().copied().collect();
    if active_ids.is_empty() {
        return Ok(Vec::new());
    }
    let episodes: Vec<Episode> = Episode::query()
        .filter(Episode::podcast_id.is_in(active_ids))
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc())
        .get()
        .await?;
    let episode_ids: Vec<u64> = episodes.iter().map(|episode| episode.id).collect();
    let positions: HashMap<u64, PlaybackPosition> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        PlaybackPosition::query()
            .filter(PlaybackPosition::user_id.eq(user_id) & PlaybackPosition::episode_id.is_in(episode_ids))
            .get()
            .await?
            .into_iter()
            .map(|position| (position.episode_id, position))
            .collect()
    };
    let stored_by_episode = stored_actions_by_episode(user_id).await?;

    let mut per_podcast: HashMap<u64, usize> = HashMap::new();
    let mut items = Vec::new();
    for episode in episodes {
        let fresh = since <= 0
            || episode
                .published_at
                .is_some_and(|published| published.as_second() > since)
            || episode.created_at.as_second() > since;
        if !fresh {
            continue;
        }
        let count = per_podcast.entry(episode.podcast_id).or_insert(0);
        if *count >= UPDATES_PER_PODCAST {
            continue;
        }
        let Some(podcast) = podcast_map.get(&episode.podcast_id) else {
            continue;
        };
        *count += 1;
        let stored_key = (podcast.rss_url.clone(), episode.audio_url.clone());
        let status = episode_status(positions.get(&episode.id), stored_by_episode.get(&stored_key));
        items.push(json!({
            "title": episode.title,
            "url": episode.audio_url,
            "podcast_title": podcast.title,
            "podcast_url": podcast.rss_url,
            "description": episode.description_plain.or(episode.description).unwrap_or_default(),
            "website": null,
            "released": episode.published_at.and_then(|published| {
                chrono::DateTime::from_timestamp(published.as_second(), 0)
                    .map(|dt| dt.format("%Y-%m-%dT%H:%M:%S").to_string())
            }),
            "status": status,
        }));
    }
    Ok(items)
}

async fn removed_podcast_urls(
    user_id: u64,
    since: i64,
    podcast_map: &mut HashMap<u64, Podcast>,
) -> laravel::Result<Vec<String>> {
    let removed_subs: Vec<Subscription> = Subscription::query()
        .filter(Subscription::user_id.eq(user_id) & Subscription::deleted_at.is_not_null())
        .get()
        .await?;
    let removed_ids: Vec<u64> = removed_subs
        .iter()
        .filter(|sub| since > 0 && sub.deleted_at.is_some_and(|deleted_at| deleted_at.as_second() >= since))
        .map(|sub| sub.podcast_id)
        .collect();
    if !removed_ids.is_empty() {
        let removed_podcasts = Podcast::query().filter(Podcast::id.is_in(removed_ids)).get().await?;
        for podcast in removed_podcasts {
            podcast_map.entry(podcast.id).or_insert(podcast);
        }
    }
    Ok(removed_subs
        .iter()
        .filter(|sub| since > 0 && sub.deleted_at.is_some_and(|deleted_at| deleted_at.as_second() >= since))
        .filter_map(|sub| podcast_map.get(&sub.podcast_id).map(|podcast| podcast.rss_url.clone()))
        .collect())
}

async fn updates_payload(user_id: u64, since: i64) -> laravel::Result<serde_json::Value> {
    let timestamp = sync_cursor();
    let subs: Vec<Subscription> = Subscription::query()
        .filter(Subscription::user_id.eq(user_id) & Subscription::deleted_at.is_null())
        .get()
        .await?;
    let active_ids: Vec<u64> = subs.iter().map(|sub| sub.podcast_id).collect();
    let podcasts: Vec<Podcast> = if active_ids.is_empty() {
        Vec::new()
    } else {
        Podcast::query().filter(Podcast::id.is_in(active_ids)).get().await?
    };
    let mut podcast_map: HashMap<u64, Podcast> = podcasts.into_iter().map(|p| (p.id, p)).collect();

    let add: Vec<serde_json::Value> = subs
        .iter()
        .filter(|sub| since <= 0 || sub.updated_at.as_second() >= since)
        .filter_map(|sub| podcast_map.get(&sub.podcast_id))
        .map(podcast_json)
        .collect();
    let updates = episode_update_items(user_id, since, &podcast_map).await?;
    let remove = removed_podcast_urls(user_id, since, &mut podcast_map).await?;

    Ok(json!({
        "add": add,
        "remove": remove,
        "rem": remove,
        "updates": updates,
        "timestamp": timestamp,
    }))
}

fn podcast_json(podcast: &Podcast) -> serde_json::Value {
    json!({
        "url": podcast.rss_url,
        "title": podcast.title,
        "description": podcast.description.clone().unwrap_or_default(),
        "website": podcast.website_url,
        "subscribers": 0,
        "logo_url": podcast.image_url,
        "author": podcast.author.clone().unwrap_or_default(),
        "language": podcast.language,
    })
}

/// `GET /api/2/updates/{username}/{device}.json?since=T`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn get_updates(
    Params((_username, device)): Params<(String, String)>,
    Query(query): Query<SinceQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    touch_device(user.id, &device).await?;
    Ok(Json(updates_payload(user.id, query.since.unwrap_or(0)).await?).into_response())
}

/// `GET /index.php/apps/gpoddersync/device_updates?since=T` (Nextcloud-compatible combined updates)
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn nextcloud_updates(Query(query): Query<SinceQuery>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    touch_device(user.id, NEXTCLOUD_DEVICE).await?;
    Ok(Json(updates_payload(user.id, query.since.unwrap_or(0)).await?).into_response())
}
