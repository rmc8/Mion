use std::collections::{HashMap, HashSet};
use std::time::Duration;

use axum::http::HeaderValue;
use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::update;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{Episode, FavoriteEpisode, PlaybackPosition, Podcast, User};
use crate::services::rss;
use crate::support::api_error::ApiError;
use crate::support::ssrf;

const DEFAULT_LIMIT: u64 = 50;
const MAX_LIMIT: u64 = 100;
const MAX_CUSTOM_CHAPTERS: usize = 500;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateEpisodeMetadataRequest {
    pub title: Option<String>,
    pub description_plain: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, laravel::validation::Validate)]
pub struct CustomChapter {
    pub start_time: f64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub img: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateChaptersRequest {
    pub chapters: Vec<CustomChapter>,
}

fn valid_http_url(raw: &str) -> bool {
    matches!(url::Url::parse(raw), Ok(url) if matches!(url.scheme(), "http" | "https"))
}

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
    let mut allowed_ids: Vec<u64> = crate::services::access::accessible_podcast_ids(user.id).await?;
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

    if !crate::services::access::can_access_podcast(user.id, episode.podcast_id).await? {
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
        obj.insert(
            "soundbites".to_string(),
            crate::http::handlers::podcasts::decode_json_list(episode.soundbites.as_deref()),
        );
        obj.insert(
            "persons".to_string(),
            crate::http::handlers::podcasts::decode_json_list(episode.persons.as_deref()),
        );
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

fn custom_chapters(episode: &Episode) -> Option<Vec<ChapterPoint>> {
    let raw = episode.custom_chapters.as_deref()?;
    let mut chapters: Vec<ChapterPoint> = serde_json::from_str::<Vec<CustomChapter>>(raw)
        .ok()?
        .into_iter()
        .filter(|chapter| chapter.start_time.is_finite() && chapter.start_time >= 0.0)
        .map(|chapter| ChapterPoint {
            start_time: chapter.start_time,
            title: chapter.title,
            img: chapter.img,
            url: chapter.url,
        })
        .collect();
    chapters.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
    Some(chapters)
}

async fn episode_chapters(episode: &Episode, allow_private_urls: bool) -> Vec<ChapterPoint> {
    if let Some(chapters) = custom_chapters(episode) {
        return chapters;
    }
    fetch_chapters(episode, allow_private_urls).await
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

    let Ok(client) = crate::support::http::build_client(
        allow_private_urls,
        Duration::from_secs(8),
        "Mion/0.1 (+https://github.com/rmc8/Mion)",
    ) else {
        return Vec::new();
    };

    let Ok(res) = client.get(chapters_url).send().await else {
        return Vec::new();
    };
    if !res.status().is_success() {
        return Vec::new();
    }

    let Ok(bytes) = crate::support::http::read_limited_body(res, 2 * 1024 * 1024, "Chapters").await else {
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
    if !crate::services::access::can_access_podcast(user.id, episode.podcast_id).await? {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }

    let chapters = visible_chapters(&episode, episode_chapters(&episode, mion.allow_private_urls).await);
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

    if !crate::services::access::can_access_podcast(user.id, episode.podcast_id).await? {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }

    let chapters: Vec<serde_json::Value> =
        visible_chapters(&episode, episode_chapters(&episode, mion.allow_private_urls).await)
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

    Ok(Json(json!({ "chapters": chapters, "custom": episode.custom_chapters.is_some() })).into_response())
}

pub async fn update_metadata(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<UpdateEpisodeMetadataRequest>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(mut episode) = Episode::find(id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if let Some(raw) = input.title {
        let value = raw.trim();
        if value.is_empty() {
            return Ok(ApiError::bad_request("Title must not be empty.").into_response());
        }
        update!(episode { title: value }).await?;
    }
    if let Some(raw) = input.description_plain {
        let value = raw.trim();
        let description = if value.is_empty() {
            None
        } else {
            Some(value.to_string())
        };
        update!(episode {
            description: None::<String>,
            description_plain: description.as_deref(),
        })
        .await?;
    }
    if let Some(raw) = input.image_url {
        let value = raw.trim();
        let image_url = if value.is_empty() {
            None
        } else {
            if !valid_http_url(value) {
                return Ok(ApiError::bad_request("image_url must be an http or https URL.").into_response());
            }
            Some(value.to_string())
        };
        update!(episode {
            image_url: image_url.as_deref(),
        })
        .await?;
    }
    Ok(Json(json!({ "status": "updated" })).into_response())
}

pub async fn update_chapters(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<UpdateChaptersRequest>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(mut episode) = Episode::find(id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if input.chapters.len() > MAX_CUSTOM_CHAPTERS {
        return Ok(ApiError::bad_request("Too many chapters.").into_response());
    }
    let mut chapters: Vec<CustomChapter> = input
        .chapters
        .into_iter()
        .filter(|chapter| chapter.start_time.is_finite() && chapter.start_time >= 0.0)
        .map(|chapter| CustomChapter {
            start_time: chapter.start_time,
            title: chapter.title.trim().to_string(),
            img: chapter
                .img
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
            url: chapter
                .url
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
        })
        .collect();
    chapters.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
    let encoded = serde_json::to_string(&chapters).unwrap_or_else(|_| "[]".to_string());
    update!(episode {
        custom_chapters: Some(encoded),
    })
    .await?;
    Ok(Json(json!({ "chapters": chapters, "custom": true })).into_response())
}

pub async fn reset_chapters(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(mut episode) = Episode::find(id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    update!(episode {
        custom_chapters: None::<String>,
    })
    .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
