use std::time::Duration;

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{Episode, Podcast, User};
use crate::services::youtube;
use crate::support::api_error::ApiError;

#[laravel::query]
pub struct BackfillQuery {
    pub limit: Option<u32>,
}

/// `POST /api/v1/podcasts/{id}/youtube/backfill` — add older YouTube videos via yt-dlp.
pub async fn youtube_backfill(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
    Query(query): Query<BackfillQuery>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    if !mion.ytdlp_enabled {
        return Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "YTDLP_DISABLED",
            "YouTube backfill requires YTDLP_ENABLED=true and yt-dlp on the host.",
        )
        .into_response());
    }
    let limit = query.limit.unwrap_or(50).clamp(1, 500);
    let videos = match youtube::backfill_videos(
        &podcast.rss_url,
        podcast.youtube_single_video_id.as_deref(),
        &mion.ytdlp_binary,
        &mion.ytdlp_cookies_file,
        &mion.ytdlp_extra_args,
        limit,
        Duration::from_secs(120),
    )
    .await
    {
        Ok(videos) => videos,
        Err(message) => {
            return Ok(ApiError::new(StatusCode::BAD_GATEWAY, "YTDLP_BACKFILL_FAILED", message).into_response());
        }
    };

    let fetched = videos.len();
    let mut added = 0usize;
    for video in videos {
        let guid = format!("yt:video:{}", video.id);
        if Episode::first_where(Episode::podcast_id.eq(podcast.id) & Episode::guid.eq(&guid))
            .await?
            .is_some()
        {
            continue;
        }
        let audio_url = format!("https://www.youtube.com/watch?v={}", video.id);
        let image_url = format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", video.id);
        create!(Episode {
            podcast_id: podcast.id,
            guid: &guid,
            title: &video.title,
            audio_url: &audio_url,
            media_type: Some("video/youtube"),
            duration_seconds: video.duration_seconds,
            image_url: Some(image_url.as_str()),
            published_at: video.published_at,
        })
        .await?;
        added += 1;
    }

    Ok(Json(json!({
        "podcast_id": podcast.id,
        "fetched": fetched,
        "added": added,
    }))
    .into_response())
}
