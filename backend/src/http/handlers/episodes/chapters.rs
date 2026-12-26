use std::time::Duration;

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::models::{Episode, EpisodeSkipSegment, Podcast, SkipSegmentReport, User};
use crate::services::skip_segments::{self, is_ad_chapter_title, segments_overlap};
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

fn visible_chapters(episode: &Episode, mut points: Vec<ChapterPoint>) -> Vec<ChapterPoint> {
    if let Some(duration) = episode.duration_seconds
        && duration > 0
    {
        let duration = duration as f64;
        points.retain(|point| point.start_time < duration);
    }
    points
}

fn push_unique_segment(segments: &mut Vec<Value>, segment: Value, suppressed: &[(f64, f64)]) {
    let start = segment["start_time"].as_f64().unwrap_or_default();
    let end = segment["end_time"].as_f64().unwrap_or_default();
    if end <= start {
        return;
    }
    if suppressed
        .iter()
        .any(|(other_start, other_end)| segments_overlap(start, end, *other_start, *other_end))
    {
        return;
    }
    let overlaps = segments.iter().any(|existing| {
        let existing_start = existing["start_time"].as_f64().unwrap_or_default();
        let existing_end = existing["end_time"].as_f64().unwrap_or_default();
        segments_overlap(start, end, existing_start, existing_end)
    });
    if !overlaps {
        segments.push(segment);
    }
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
    if let Some(podcast) = Podcast::find(episode.podcast_id).await?
        && !podcast.skip_segments_enabled
    {
        return Ok(Json(json!({ "segments": [] })).into_response());
    }

    let stored = EpisodeSkipSegment::query()
        .filter(EpisodeSkipSegment::episode_id.eq(episode.id))
        .order_by(EpisodeSkipSegment::start_time.asc())
        .get()
        .await?;
    let suppressed: Vec<(f64, f64)> = stored
        .iter()
        .map(|segment| (segment.start_time, segment.end_time))
        .collect();
    let mut segments: Vec<Value> = stored
        .into_iter()
        .filter(|segment| segment.disabled_at.is_none())
        .map(|segment| {
            json!({
                "id": segment.id,
                "start_time": segment.start_time,
                "end_time": segment.end_time,
                "category": segment.category,
                "title": segment.title,
                "source": segment.source,
                "confidence": segment.confidence,
            })
        })
        .collect();

    let chapters = visible_chapters(&episode, episode_chapters(&episode, mion.allow_private_urls).await);
    let episode_end = episode
        .duration_seconds
        .filter(|seconds| *seconds > 0)
        .map(|seconds| seconds as f64)
        .or_else(|| chapters.last().map(|chapter| chapter.start_time))
        .unwrap_or(0.0);

    for (index, chapter) in chapters.iter().enumerate() {
        if !is_ad_chapter_title(&chapter.title) {
            continue;
        }
        let start = chapter.start_time;
        let end = chapters.get(index + 1).map_or(episode_end, |next| next.start_time);
        if end > start {
            push_unique_segment(
                &mut segments,
                json!({
                    "start_time": start,
                    "end_time": end,
                    "category": "ad",
                    "title": chapter.title,
                    "source": "chapters",
                }),
                &suppressed,
            );
        }
    }

    if mion.sponsorblock_enabled
        && let Some(video_id) = crate::services::sponsorblock::video_id_for_episode(&episode)
    {
        match crate::services::sponsorblock::fetch_segments(&mion, &video_id).await {
            Ok(sponsor_segments) => {
                for segment in sponsor_segments {
                    push_unique_segment(&mut segments, segment, &suppressed);
                }
            }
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

/// `POST /api/v1/episodes/{id}/skip-segments/detect` — run chapter, transcript, keyword,
/// and optional LLM ad detection, persisting learned skip segments.
pub async fn detect_skip_segments(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(mut episode) = Episode::find(id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if !crate::services::access::can_access_podcast(user.id, episode.podcast_id).await? {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }

    let chapters = visible_chapters(&episode, episode_chapters(&episode, mion.allow_private_urls).await);
    let points: Vec<(f64, String)> = chapters
        .iter()
        .map(|chapter| (chapter.start_time, chapter.title.clone()))
        .collect();
    let report = skip_segments::detect_episode(&episode, &points, &mion).await?;
    update!(episode {
        processed_at: Some(laravel::now())
    })
    .await?;

    Ok(Json(json!({
        "episode_id": episode.id,
        "processed": true,
        "chapters": report.chapters,
        "repeats": report.repeats,
        "keywords": report.keywords,
        "llm": report.llm,
        "inserted": report.inserted,
    }))
    .into_response())
}

/// `POST /api/v1/episodes/{id}/skip-segments/{segment_id}/report` — report a false positive.
/// Two distinct users or one administrator disable the segment.
pub async fn report_skip_segment(
    Authenticated(user): Authenticated<User>,
    Params((id, segment_id)): Params<(u64, u64)>,
) -> laravel::Result<Response> {
    let Some(episode) = crate::services::access::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    let Some(mut segment) = EpisodeSkipSegment::first_where(
        EpisodeSkipSegment::id.eq(segment_id) & EpisodeSkipSegment::episode_id.eq(episode.id),
    )
    .await?
    else {
        return Ok(ApiError::not_found("Skip segment not found.").into_response());
    };

    let existing = SkipSegmentReport::first_where(
        SkipSegmentReport::segment_id.eq(segment.id) & SkipSegmentReport::user_id.eq(user.id),
    )
    .await?;
    if existing.is_none() {
        create!(SkipSegmentReport {
            segment_id: segment.id,
            user_id: user.id,
        })
        .await?;
    }
    let reports = SkipSegmentReport::query()
        .filter(SkipSegmentReport::segment_id.eq(segment.id))
        .count()
        .await?;
    let mut disabled = segment.disabled_at.is_some();
    if !disabled && (user.is_admin() || reports >= 2) {
        update!(segment {
            disabled_at: Some(laravel::now())
        })
        .await?;
        disabled = true;
    }
    Ok(Json(json!({
        "segment_id": segment.id,
        "reports": reports,
        "disabled": disabled,
        "disabled_at": segment.disabled_at,
    }))
    .into_response())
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
