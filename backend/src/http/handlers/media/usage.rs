use std::collections::HashMap;

use laravel::prelude::*;
use serde_json::json;

use crate::models::{Episode, EpisodeFile, Podcast, User};

pub async fn storage_usage(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<serde_json::Value>> {
    let podcast_ids: Vec<u64> = crate::services::access::accessible_podcast_ids(user.id).await?;
    if podcast_ids.is_empty() {
        return Ok(Json(json!({ "total_bytes": 0, "podcasts": [] })));
    }

    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(podcast_ids.clone()))
        .get()
        .await?;
    let titles: HashMap<u64, String> = podcasts.into_iter().map(|p| (p.id, p.title)).collect();

    let episodes = Episode::query()
        .filter(Episode::podcast_id.is_in(podcast_ids))
        .get()
        .await?;
    let ep_to_podcast: HashMap<u64, u64> = episodes.iter().map(|ep| (ep.id, ep.podcast_id)).collect();
    let ep_ids: Vec<u64> = episodes.iter().map(|ep| ep.id).collect();
    if ep_ids.is_empty() {
        return Ok(Json(json!({ "total_bytes": 0, "podcasts": [] })));
    }

    let files = EpisodeFile::query()
        .filter(EpisodeFile::episode_id.is_in(ep_ids) & EpisodeFile::deleted_at.is_null())
        .get()
        .await?;

    let mut total_bytes: i64 = 0;
    let mut by_podcast: HashMap<u64, (i64, usize)> = HashMap::new();
    for file in files {
        total_bytes = total_bytes.saturating_add(file.file_size_bytes);
        if let Some(&podcast_id) = ep_to_podcast.get(&file.episode_id) {
            let entry = by_podcast.entry(podcast_id).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(file.file_size_bytes);
            entry.1 += 1;
        }
    }

    let mut breakdown: Vec<serde_json::Value> = by_podcast
        .into_iter()
        .map(|(podcast_id, (bytes, count))| {
            json!({
                "podcast_id": podcast_id,
                "title": titles.get(&podcast_id).cloned().unwrap_or_default(),
                "bytes": bytes,
                "episode_count": count,
            })
        })
        .collect();
    breakdown.sort_by(|a, b| b["bytes"].as_i64().cmp(&a["bytes"].as_i64()));

    Ok(Json(json!({
        "total_bytes": total_bytes,
        "podcasts": breakdown,
    })))
}
