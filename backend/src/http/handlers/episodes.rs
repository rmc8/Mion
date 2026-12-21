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
                "chapters_url": episode.chapters_url,
                "chapters_type": episode.chapters_type,
                "description_plain": episode.description_plain,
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

struct ChapterPoint {
    start_time: f64,
    title: String,
    img: Option<String>,
    url: Option<String>,
}

async fn fetch_chapters(episode: &Episode, allow_private_urls: bool) -> Vec<ChapterPoint> {
    let Some(chapters_url) = episode
        .chapters_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    else {
        return Vec::new();
    };

    if ssrf::validate_outbound_url(chapters_url, allow_private_urls)
        .await
        .is_err()
    {
        return Vec::new();
    }

    let Ok(client) = Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent("Mion/0.1 (+https://github.com/rmc8/Mion)")
        .build()
    else {
        return Vec::new();
    };

    let Ok(res) = client.get(chapters_url).send().await else {
        return Vec::new();
    };
    if !res.status().is_success() {
        return Vec::new();
    }

    let Ok(bytes) = res.bytes().await else {
        return Vec::new();
    };

    let Ok(parsed) = serde_json::from_slice::<PodcastingChaptersFile>(&bytes) else {
        return Vec::new();
    };

    let mut points: Vec<ChapterPoint> = parsed
        .chapters
        .into_iter()
        .filter(|ch| ch.start_time.is_finite() && ch.start_time >= 0.0)
        .map(|ch| ChapterPoint {
            start_time: ch.start_time,
            title: ch.title.unwrap_or_default(),
            img: ch.img,
            url: ch.url,
        })
        .collect();
    points.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
    points
}

fn is_ad_chapter_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    for token in lower.split(|c: char| !c.is_alphanumeric()) {
        if matches!(
            token,
            "ad" | "ads" | "sponsor" | "sponsored" | "promo" | "promotion" | "pr" | "cm"
        ) {
            return true;
        }
    }
    lower.contains("広告") || lower.contains("スポンサー") || lower.contains("提供")
}

fn visible_chapters(episode: &Episode, mut points: Vec<ChapterPoint>) -> Vec<ChapterPoint> {
    if let Some(duration) = episode.duration_seconds
        && duration > 0
    {
        let duration = duration as f64;
        points.retain(|point| point.start_time < duration);
    }
    points
}

pub async fn skip_segments(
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

    let chapters = visible_chapters(&episode, fetch_chapters(&episode, mion.allow_private_urls).await);
    let episode_end = episode
        .duration_seconds
        .filter(|seconds| *seconds > 0)
        .map(|seconds| seconds as f64)
        .or_else(|| chapters.last().map(|chapter| chapter.start_time))
        .unwrap_or(0.0);

    let mut segments = Vec::new();
    for (index, chapter) in chapters.iter().enumerate() {
        if !is_ad_chapter_title(&chapter.title) {
            continue;
        }
        let start = chapter.start_time;
        let end = chapters.get(index + 1).map_or(episode_end, |next| next.start_time);
        if end > start {
            segments.push(json!({
                "start_time": start,
                "end_time": end,
                "category": "ad",
                "title": chapter.title,
                "source": "chapters",
            }));
        }
    }

    if mion.sponsorblock_enabled
        && let Some(video_id) = crate::services::sponsorblock::video_id_for_episode(&episode)
    {
        match crate::services::sponsorblock::fetch_segments(&mion, &video_id).await {
            Ok(sponsor_segments) => segments.extend(sponsor_segments),
            Err(err) => tracing::warn!(error = %err, episode_id = episode.id, "SponsorBlock lookup failed"),
        }
    }
    segments.sort_by(|left, right| {
        left["start_time"]
            .as_f64()
            .unwrap_or_default()
            .total_cmp(&right["start_time"].as_f64().unwrap_or_default())
    });

    Ok(Json(json!({ "segments": segments })).into_response())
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

    let chapters: Vec<serde_json::Value> =
        visible_chapters(&episode, fetch_chapters(&episode, mion.allow_private_urls).await)
            .into_iter()
            .map(|ch| {
                json!({
                    "start_time": ch.start_time,
                    "title": ch.title,
                    "img": ch.img,
                    "url": ch.url,
                })
            })
            .collect();

    Ok(Json(json!({ "chapters": chapters })).into_response())
}
