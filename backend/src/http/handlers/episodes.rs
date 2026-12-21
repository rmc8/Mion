use std::collections::{HashMap, HashSet};
use std::time::Duration;

use axum::http::HeaderValue;
use laravel::config::Section;
use laravel::prelude::*;
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{Episode, FavoriteEpisode, PlaybackPosition, Podcast, Subscription, User};
use crate::services::rss;
use crate::support::api_error::ApiError;
use crate::support::ssrf;

const DEFAULT_LIMIT: u64 = 50;
const MAX_LIMIT: u64 = 100;

#[laravel::query]
pub struct EpisodeQuery {
    pub podcast_id: Option<u64>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub favorite: Option<bool>,
    pub status: Option<String>,
    pub limit: Option<u64>,
    pub offset: Option<u64>,
}

fn with_total_header(mut response: Response, total: u64) -> Response {
    if let Ok(value) = HeaderValue::from_str(&total.to_string()) {
        response.headers_mut().insert("x-total-count", value);
    }
    response
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<EpisodeQuery>,
) -> laravel::Result<Response> {
    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
        .get()
        .await?;

    let mut allowed_ids: Vec<u64> = subs.iter().map(|sub| sub.podcast_id).collect();
    if let Some(podcast_id) = filters.podcast_id {
        allowed_ids.retain(|id| *id == podcast_id);
    }

    if allowed_ids.is_empty() {
        return Ok(with_total_header(
            Json(Vec::<serde_json::Value>::new()).into_response(),
            0,
        ));
    }

    let favorite_ids: HashSet<u64> = FavoriteEpisode::query()
        .filter(FavoriteEpisode::user_id.eq(user.id))
        .get()
        .await?
        .into_iter()
        .map(|fav| fav.episode_id)
        .collect();

    let only_favorites = filters.favorite.unwrap_or(false);
    let fav_list: Vec<u64> = favorite_ids.iter().copied().collect();
    if only_favorites && fav_list.is_empty() {
        return Ok(with_total_header(
            Json(Vec::<serde_json::Value>::new()).into_response(),
            0,
        ));
    }

    let status_filter = filters
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| matches!(*s, "unplayed" | "in_progress" | "completed"));

    let positions_by_episode: HashMap<u64, PlaybackPosition> = PlaybackPosition::query()
        .filter(PlaybackPosition::user_id.eq(user.id))
        .get()
        .await?
        .into_iter()
        .map(|pos| (pos.episode_id, pos))
        .collect();

    let completed_ids: Vec<u64> = positions_by_episode
        .values()
        .filter(|p| p.completed)
        .map(|p| p.episode_id)
        .collect();
    let in_progress_ids: Vec<u64> = positions_by_episode
        .values()
        .filter(|p| !p.completed && p.position_seconds > 0)
        .map(|p| p.episode_id)
        .collect();

    if status_filter == Some("completed") && completed_ids.is_empty() {
        return Ok(with_total_header(
            Json(Vec::<serde_json::Value>::new()).into_response(),
            0,
        ));
    }
    if status_filter == Some("in_progress") && in_progress_ids.is_empty() {
        return Ok(with_total_header(
            Json(Vec::<serde_json::Value>::new()).into_response(),
            0,
        ));
    }

    let limit = filters.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = filters.offset.unwrap_or(0);
    let search = filters.q.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let mut count_query = Episode::query().filter(Episode::podcast_id.is_in(allowed_ids.clone()));
    if only_favorites {
        count_query = count_query.filter(Episode::id.is_in(fav_list.clone()));
    }
    match status_filter {
        Some("completed") => {
            count_query = count_query.filter(Episode::id.is_in(completed_ids.clone()));
        }
        Some("in_progress") => {
            count_query = count_query.filter(Episode::id.is_in(in_progress_ids.clone()));
        }
        Some("unplayed") if !completed_ids.is_empty() => {
            count_query = count_query.filter(Episode::id.is_not_in(completed_ids.clone()));
        }
        _ => {}
    }
    if let Some(term) = search {
        count_query = count_query.filter(Episode::title.contains(term) | Episode::description_plain.contains(term));
    }
    let total = count_query.count().await?;

    let mut query = Episode::query().filter(Episode::podcast_id.is_in(allowed_ids.clone()));
    if only_favorites {
        query = query.filter(Episode::id.is_in(fav_list));
    }
    match status_filter {
        Some("completed") => {
            query = query.filter(Episode::id.is_in(completed_ids));
        }
        Some("in_progress") => {
            query = query.filter(Episode::id.is_in(in_progress_ids));
        }
        Some("unplayed") if !completed_ids.is_empty() => {
            query = query.filter(Episode::id.is_not_in(completed_ids));
        }
        _ => {}
    }
    if let Some(term) = search {
        query = query.filter(Episode::title.contains(term) | Episode::description_plain.contains(term));
    }

    query = match filters.sort.as_deref() {
        Some("oldest") => query.order_by(Episode::published_at.asc()).order_by(Episode::id.asc()),
        Some("longest") => query
            .order_by(Episode::duration_seconds.desc())
            .order_by(Episode::id.desc()),
        Some("shortest") => query
            .order_by(Episode::duration_seconds.asc())
            .order_by(Episode::id.asc()),
        Some("title") => query.order_by(Episode::title.asc()).order_by(Episode::id.asc()),
        _ => query
            .order_by(Episode::published_at.desc())
            .order_by(Episode::id.desc()),
    };

    let episodes = query.limit(limit).offset(offset).get().await?;
    let podcasts: HashMap<u64, Podcast> = Podcast::query()
        .filter(Podcast::id.is_in(allowed_ids))
        .get()
        .await?
        .into_iter()
        .map(|podcast| (podcast.id, podcast))
        .collect();

    let payload: Vec<serde_json::Value> = episodes
        .into_iter()
        .map(|episode| {
            let podcast = podcasts.get(&episode.podcast_id);
            let artwork = episode
                .image_url
                .as_deref()
                .or_else(|| podcast.and_then(|p| p.image_url.as_deref()));
            let is_favorited = favorite_ids.contains(&episode.id);
            let pos = positions_by_episode.get(&episode.id);
            let position_seconds = pos.map_or(0, |p| p.position_seconds);
            let completed = pos.is_some_and(|p| p.completed);

            json!({
                "id": episode.id,
                "podcast_id": episode.podcast_id,
                "podcast_title": podcast.map(|p| p.title.as_str()),
                "guid": episode.guid,
                "title": episode.title,
                "audio_url": episode.audio_url,
                "media_type": episode.media_type,
                "file_size_bytes": episode.file_size_bytes,
                "duration_seconds": episode.duration_seconds,
                "episode_number": episode.episode_number,
                "season_number": episode.season_number,
                "image_url": artwork,
                "transcript_url": episode.transcript_url,
                "transcript_type": episode.transcript_type,
                "transcript_language": episode.transcript_language,
                "is_favorited": is_favorited,
                "position_seconds": position_seconds,
                "completed": completed,
                "published_at": episode.published_at,
                "created_at": episode.created_at,
                "updated_at": episode.updated_at,
            })
        })
        .collect();

    Ok(with_total_header(Json(payload).into_response(), total))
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

    let is_favorited =
        FavoriteEpisode::first_where(FavoriteEpisode::user_id.eq(user.id) & FavoriteEpisode::episode_id.eq(id))
            .await?
            .is_some();

    let pos =
        PlaybackPosition::first_where(PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(id))
            .await?;
    let position_seconds = pos.as_ref().map_or(0, |p| p.position_seconds);
    let completed = pos.is_some_and(|p| p.completed);

    let podcast = Podcast::find(episode.podcast_id).await?;
    let artwork = episode
        .image_url
        .as_deref()
        .or_else(|| podcast.as_ref().and_then(|p| p.image_url.as_deref()));

    let mut value = serde_json::to_value(&episode).unwrap_or_else(|_| json!({}));
    if let Some(obj) = value.as_object_mut() {
        obj.insert("is_favorited".to_string(), json!(is_favorited));
        obj.insert("position_seconds".to_string(), json!(position_seconds));
        obj.insert("completed".to_string(), json!(completed));
        obj.insert(
            "podcast_title".to_string(),
            json!(podcast.as_ref().map(|p| p.title.as_str())),
        );
        obj.insert("image_url".to_string(), json!(artwork));
        if let Some(raw_desc) = episode.description.as_deref() {
            obj.insert("description_plain".to_string(), json!(rss::strip_html_tags(raw_desc)));
        }
    }

    Ok(Json(value).into_response())
}

#[derive(Debug, Deserialize)]
struct PodcastingChaptersFile {
    #[serde(default)]
    chapters: Vec<PodcastingChapter>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PodcastingChapter {
    start_time: f64,
    title: Option<String>,
    img: Option<String>,
    url: Option<String>,
}

pub async fn chapters(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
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

    let Some(chapters_url) = episode
        .chapters_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    else {
        return Ok(Json(json!({ "chapters": [] })).into_response());
    };

    if ssrf::validate_outbound_url(chapters_url, mion.allow_private_urls)
        .await
        .is_err()
    {
        return Ok(Json(json!({ "chapters": [] })).into_response());
    }

    let Ok(client) = Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent("Mion/0.1 (+https://github.com/rmc8/Mion)")
        .build()
    else {
        return Ok(Json(json!({ "chapters": [] })).into_response());
    };

    let Ok(res) = client.get(chapters_url).send().await else {
        return Ok(Json(json!({ "chapters": [] })).into_response());
    };
    if !res.status().is_success() {
        return Ok(Json(json!({ "chapters": [] })).into_response());
    }

    let Ok(bytes) = res.bytes().await else {
        return Ok(Json(json!({ "chapters": [] })).into_response());
    };

    let parsed: PodcastingChaptersFile = match serde_json::from_slice(&bytes) {
        Ok(data) => data,
        Err(_) => return Ok(Json(json!({ "chapters": [] })).into_response()),
    };

    let chapters: Vec<serde_json::Value> = parsed
        .chapters
        .into_iter()
        .filter(|ch| ch.start_time.is_finite() && ch.start_time >= 0.0)
        .map(|ch| {
            json!({
                "start_time": ch.start_time,
                "title": ch.title.unwrap_or_default(),
                "img": ch.img,
                "url": ch.url,
            })
        })
        .collect();

    Ok(Json(json!({ "chapters": chapters })).into_response())
}
