use std::time::Duration;

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::update;
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{Episode, User};
use crate::support::api_error::ApiError;
use crate::support::ssrf;

use super::{CustomChapter, UpdateChaptersRequest};

const MAX_CUSTOM_CHAPTERS: usize = 500;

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
