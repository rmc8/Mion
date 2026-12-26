use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use tokio::fs;

use crate::config::mion::Mion;
use crate::http::handlers::server_settings;
use crate::models::{DownloadEvent, Episode, Podcast, User};
use crate::services::downloader::DownloadError;
use crate::services::episode_download;
use crate::support::api_error::ApiError;
use crate::support::storage::{extension_from_media_type_or_url, resolve_path};

use super::{active_episode_file, episode_exists_file, find_accessible_episode, map_storage_error, media_storage};

fn download_client(request: &Request) -> String {
    if let Some(value) = request
        .header("x-mion-client")
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return value.chars().take(64).collect();
    }
    let agent = request.header("user-agent").unwrap_or_default().to_ascii_lowercase();
    if agent.contains("mionmobile") {
        "mobile".to_string()
    } else if agent.contains("mozilla") {
        "web".to_string()
    } else {
        "api".to_string()
    }
}

async fn record_download_event(
    episode: &Episode,
    user_id: u64,
    client: &str,
    feed_key: Option<&str>,
    status: &str,
    bytes: i64,
    error_message: Option<&str>,
) {
    if let Err(err) = create!(DownloadEvent {
        episode_id: episode.id,
        podcast_id: episode.podcast_id,
        user_id: Some(user_id),
        client,
        feed_key,
        status,
        bytes,
        error_message,
    })
    .await
    {
        tracing::warn!(error = %err, episode_id = episode.id, "Failed to record download event");
    }
}

pub async fn download(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(episode) = find_accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if !user.can_use_media_tools() {
        return Ok(ApiError::forbidden("Guest accounts cannot download media.").into_response());
    }
    let is_youtube = episode_download::is_youtube_episode(&episode);
    if is_youtube && !mion.ytdlp_enabled {
        return Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "YTDLP_DISABLED",
            "YouTube episodes require YTDLP_ENABLED=true and yt-dlp on the host.",
        )
        .into_response());
    }

    let storage = match media_storage(&mion) {
        Ok(storage) => storage,
        Err(err) => return Ok(err.into_response()),
    };

    if let Some(existing) = active_episode_file(episode.id).await? {
        match storage.head(&existing.local_path).await {
            Ok(Some(_)) => return Ok(Json(existing).into_response()),
            Ok(None) => {}
            Err(err) => return Ok(map_storage_error(err).into_response()),
        }
    }

    let base_path = laravel::config().app.base_path.clone();
    let media_dir = resolve_path(&base_path, &mion.media_dir);
    let tmp_dir = media_dir.join(".tmp");
    let scratch_dir = episode_download::scratch_dir(&tmp_dir, "download", episode.id);

    let ext = if is_youtube {
        "mp3"
    } else {
        extension_from_media_type_or_url(episode.media_type.as_deref(), &episode.audio_url)
    };
    let podcast = Podcast::find(episode.podcast_id).await?;
    let settings = server_settings::load_settings(&mion).await;
    let filename =
        episode_download::episode_filename(&episode, podcast.as_ref(), &settings.download_filename_template, ext);
    let client = download_client(&request);
    let feed_key = podcast.as_ref().map(|show| show.rss_url.as_str());

    let job_id = crate::support::download_jobs::start_job(
        user.id,
        episode.id,
        episode.title.clone(),
        episode
            .file_size_bytes
            .and_then(|value| u64::try_from(value).ok())
            .unwrap_or(0),
    );
    crate::events::publish_sync(user.id, "jobs");
    let on_progress = move |received: u64, total: Option<u64>| {
        crate::support::download_jobs::update_progress(job_id, received, total);
    };

    let download_result = episode_download::download_episode_audio(
        &mion,
        &episode,
        &scratch_dir,
        &tmp_dir,
        &filename,
        Some(&on_progress),
    )
    .await;
    if crate::support::download_jobs::is_cancelled(job_id) {
        let _ = fs::remove_dir_all(&scratch_dir).await;
        record_download_event(&episode, user.id, &client, feed_key, "failed", 0, Some("Cancelled")).await;
        return Ok(
            ApiError::new(StatusCode::CONFLICT, "DOWNLOAD_CANCELLED", "Download was cancelled.").into_response(),
        );
    }
    let downloaded = match download_result {
        Ok(file) => file,
        Err(err) => {
            let reason = err.to_string();
            crate::support::download_jobs::finish_job(job_id, "failed", Some(reason.clone()));
            crate::events::publish_sync(user.id, "jobs");
            let _ = fs::remove_dir_all(&scratch_dir).await;
            record_download_event(&episode, user.id, &client, feed_key, "failed", 0, Some(&reason)).await;
            if !is_youtube {
                let settings = crate::http::handlers::server_settings::load_settings(&mion).await;
                let msg = format!("Download failed for {}: {}", episode.title, reason);
                crate::http::handlers::server_settings::notify_webhook(&mion, &settings, "download_failed", &msg).await;
            }
            return Ok(map_download_error(err).into_response());
        }
    };

    let object_key = episode_download::object_key(&episode, &filename);
    if let Err(err) = storage.put_file(&object_key, &downloaded.path).await {
        crate::support::download_jobs::finish_job(job_id, "failed", Some(err.to_string()));
        crate::events::publish_sync(user.id, "jobs");
        let _ = fs::remove_dir_all(&scratch_dir).await;
        let reason = err.to_string();
        record_download_event(&episode, user.id, &client, feed_key, "failed", 0, Some(&reason)).await;
        return Ok(map_storage_error(err).into_response());
    }
    let record = episode_download::upsert_episode_file(episode.id, &object_key, &downloaded).await?;
    crate::support::download_jobs::finish_job(job_id, "completed", None);
    crate::events::publish_sync(user.id, "jobs");
    let _ = fs::remove_dir_all(&scratch_dir).await;

    record_download_event(
        &episode,
        user.id,
        &client,
        feed_key,
        "completed",
        record.file_size_bytes,
        None,
    )
    .await;

    Ok((StatusCode::CREATED, Json(record)).into_response())
}

pub async fn delete_download(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    if !user.can_use_media_tools() {
        return Ok(ApiError::forbidden("Guest accounts cannot delete downloads.").into_response());
    }
    let Some(episode) = find_accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if !episode_exists_file(episode.id).await? {
        return Ok(ApiError::not_found("Downloaded file not found.").into_response());
    }
    match remove_episode_download(&mion, episode.id).await? {
        Ok(true) => Ok(StatusCode::NO_CONTENT.into_response()),
        Ok(false) => Ok(ApiError::not_found("Downloaded file not found.").into_response()),
        Err(err) => Ok(err.into_response()),
    }
}

/// Removes an active downloaded file record and its stored object.
/// Returns `false` when no active download exists.
pub(crate) async fn remove_episode_download(mion: &Mion, episode_id: u64) -> laravel::Result<Result<bool, ApiError>> {
    let Some(mut record) = active_episode_file(episode_id).await? else {
        return Ok(Ok(false));
    };
    let storage = match media_storage(mion) {
        Ok(storage) => storage,
        Err(err) => return Ok(Err(err)),
    };
    if let Err(err) = storage.delete(&record.local_path).await {
        tracing::warn!(error = %err, key = %record.local_path, "Failed to delete stored media object");
    }
    update!(record {
        deleted_at: laravel::now()
    })
    .await?;
    Ok(Ok(true))
}

fn map_download_error(err: DownloadError) -> ApiError {
    match err {
        DownloadError::Ssrf(_) => ApiError::bad_request(err.to_string()),
        DownloadError::FileTooLarge | DownloadError::TooManyRedirects => {
            ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "DOWNLOAD_REJECTED", err.to_string())
        }
        DownloadError::InsufficientSpace => ApiError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "INSUFFICIENT_STORAGE",
            err.to_string(),
        ),
        DownloadError::HttpStatus(_) | DownloadError::Request(_) | DownloadError::MissingRedirectLocation => {
            ApiError::new(StatusCode::BAD_GATEWAY, "DOWNLOAD_FAILED", err.to_string())
        }
        DownloadError::ClientBuild(_) | DownloadError::Io(_) => {
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", err.to_string())
        }
        DownloadError::YtDlpDisabled => ApiError::new(StatusCode::BAD_REQUEST, "YTDLP_DISABLED", err.to_string()),
        DownloadError::YtDlpUnavailable(_) => {
            ApiError::new(StatusCode::BAD_REQUEST, "YTDLP_UNAVAILABLE", err.to_string())
        }
        DownloadError::YtDlpFailed(_) | DownloadError::YtDlpTimeout => {
            ApiError::new(StatusCode::BAD_GATEWAY, "YTDLP_FAILED", err.to_string())
        }
    }
}
