use std::time::{SystemTime, UNIX_EPOCH};

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use tokio::fs;

use crate::config::mion::Mion;
use crate::http::handlers::server_settings;
use crate::models::{EpisodeFile, Podcast, User};
use crate::services::downloader::{self, DownloadError};
use crate::support::api_error::ApiError;
use crate::support::download_naming;
use crate::support::storage::{extension_from_media_type_or_url, resolve_path};

use super::{active_episode_file, episode_exists_file, find_accessible_episode, map_storage_error, media_storage};

pub async fn download(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    let Some(episode) = find_accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if !user.can_use_media_tools() {
        return Ok(ApiError::forbidden("Guest accounts cannot download media.").into_response());
    }
    if episode
        .media_type
        .as_deref()
        .is_some_and(|mime| mime.eq_ignore_ascii_case("video/youtube"))
    {
        return Ok(ApiError::bad_request("YouTube episodes cannot be downloaded.").into_response());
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
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let scratch_dir = tmp_dir.join(format!("download-{}-{stamp}", episode.id));

    let ext = extension_from_media_type_or_url(episode.media_type.as_deref(), &episode.audio_url);
    let podcast = Podcast::find(episode.podcast_id).await?;
    let settings = server_settings::load_settings(&mion).await;
    let naming = download_naming::DownloadNaming::from_episode(&episode, podcast.as_ref());
    let filename = download_naming::render_filename(&settings.download_filename_template, &naming, ext);

    let job_id = crate::support::download_jobs::start_job(
        user.id,
        episode.id,
        episode.title.clone(),
        episode
            .file_size_bytes
            .and_then(|value| u64::try_from(value).ok())
            .unwrap_or(0),
    );
    let on_progress = move |received: u64, total: Option<u64>| {
        crate::support::download_jobs::update_progress(job_id, received, total);
    };

    let downloaded = match downloader::download_audio_file_with_progress(
        &episode.audio_url,
        &scratch_dir,
        &tmp_dir,
        &filename,
        mion.allow_private_urls,
        Some(&on_progress),
    )
    .await
    {
        Ok(file) => file,
        Err(err) => {
            let reason = err.to_string();
            crate::support::download_jobs::finish_job(job_id, "failed", Some(reason.clone()));
            let _ = fs::remove_dir_all(&scratch_dir).await;
            let settings = crate::http::handlers::server_settings::load_settings(&mion).await;
            let msg = format!("Download failed for {}: {}", episode.title, reason);
            crate::http::handlers::server_settings::notify_webhook(&mion, &settings, "download_failed", &msg).await;
            return Ok(map_download_error(err).into_response());
        }
    };

    let object_key = format!("podcasts/{}/{}", episode.podcast_id, filename);
    let stored_size = match storage.put_file(&object_key, &downloaded.path).await {
        Ok(size) => size,
        Err(err) => {
            crate::support::download_jobs::finish_job(job_id, "failed", Some(err.to_string()));
            let _ = fs::remove_dir_all(&scratch_dir).await;
            return Ok(map_storage_error(err).into_response());
        }
    };
    crate::support::download_jobs::finish_job(job_id, "completed", None);
    let _ = fs::remove_dir_all(&scratch_dir).await;
    let size_i64 = i64::try_from(stored_size).unwrap_or(i64::MAX);

    let record = if let Some(mut existing) = EpisodeFile::first_where(EpisodeFile::episode_id.eq(episode.id)).await? {
        update!(existing {
            local_path: &object_key,
            file_size_bytes: size_i64,
            mime_type: downloaded.mime_type.as_deref(),
            etag: downloaded.etag.as_deref(),
            downloaded_at: laravel::now(),
            deleted_at: None::<laravel::time::Timestamp>,
        })
        .await?;
        existing
    } else {
        create!(EpisodeFile {
            episode_id: episode.id,
            local_path: &object_key,
            file_size_bytes: size_i64,
            mime_type: downloaded.mime_type.as_deref(),
            etag: downloaded.etag.as_deref(),
            downloaded_at: laravel::now(),
        })
        .await?
    };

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
    }
}
