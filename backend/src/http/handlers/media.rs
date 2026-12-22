use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use laravel::config::Section;
use laravel::http::{StatusCode, header};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;
use tokio::fs;

use crate::config::mion::Mion;
use crate::http::handlers::server_settings;
use crate::models::{Episode, EpisodeFile, Podcast, User};
use crate::services::downloader::{self, DownloadError};
use crate::support::api_error::ApiError;
use crate::support::download_naming;
use crate::support::media_storage::{MediaStorage, StorageError};
use crate::support::storage::{extension_from_media_type_or_url, resolve_path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteRange {
    Inclusive { start: u64, end: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeParseError;

/// Parses a single HTTP `Range: bytes=...` header value against `file_len`.
///
/// # Errors
///
/// Returns `RangeParseError` when the range is syntactically invalid or unsatisfiable (`416`).
pub fn parse_byte_range(raw: &str, file_len: u64) -> Result<Option<ByteRange>, RangeParseError> {
    let trimmed = raw.trim();
    let Some(spec) = trimmed.strip_prefix("bytes=") else {
        return Ok(None);
    };

    if spec.contains(',') || file_len == 0 {
        return Err(RangeParseError);
    }

    let Some((start_str, end_str)) = spec.split_once('-') else {
        return Err(RangeParseError);
    };

    let start_str = start_str.trim();
    let end_str = end_str.trim();

    if start_str.is_empty() {
        let suffix: u64 = end_str.parse().map_err(|_| RangeParseError)?;
        if suffix == 0 {
            return Err(RangeParseError);
        }
        let start = file_len.saturating_sub(suffix);
        return Ok(Some(ByteRange::Inclusive {
            start,
            end: file_len - 1,
        }));
    }

    let start: u64 = start_str.parse().map_err(|_| RangeParseError)?;
    if start >= file_len {
        return Err(RangeParseError);
    }

    let end = if end_str.is_empty() {
        file_len - 1
    } else {
        let parsed: u64 = end_str.parse().map_err(|_| RangeParseError)?;
        if parsed < start {
            return Err(RangeParseError);
        }
        parsed.min(file_len - 1)
    };

    Ok(Some(ByteRange::Inclusive { start, end }))
}

/// Checks whether an `If-Range` header matches the strong `ETag` validator.
/// Weak ETags (`W/...`) never satisfy `If-Range` per RFC 9110.
#[must_use]
pub fn if_range_matches(if_range: &str, strong_etag: &str) -> bool {
    let trimmed = if_range.trim();
    if trimmed.starts_with("W/") {
        return false;
    }

    trimmed == strong_etag
}

fn map_storage_error(err: StorageError) -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", err.to_string())
}

fn media_storage(mion: &Mion) -> Result<MediaStorage, ApiError> {
    let base_path = laravel::config().app.base_path.clone();
    MediaStorage::from_config(mion, &base_path).map_err(map_storage_error)
}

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
            crate::support::download_jobs::finish_job(job_id, "failed", Some(err.to_string()));
            let _ = fs::remove_dir_all(&scratch_dir).await;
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

pub async fn stream_episode(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    stream_episode_for_user(user.id, id, &mion, request).await
}

pub(crate) async fn stream_episode_for_user(
    user_id: u64,
    id: u64,
    mion: &Mion,
    request: Request,
) -> laravel::Result<Response> {
    let Some(episode) = find_accessible_episode(user_id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    stream_episode_object(&episode, mion, request).await
}

/// Streams an episode without a per-user access check. Callers must verify access or a valid share
/// token before calling this function.
pub(crate) async fn stream_episode_object(
    episode: &Episode,
    mion: &Mion,
    request: Request,
) -> laravel::Result<Response> {
    let Some(record) = active_episode_file(episode.id).await? else {
        return Ok(Redirect::to(&episode.audio_url).into_response());
    };

    let storage = match media_storage(mion) {
        Ok(storage) => storage,
        Err(err) => return Ok(err.into_response()),
    };
    let Some(info) = (match storage.head(&record.local_path).await {
        Ok(info) => info,
        Err(err) => return Ok(map_storage_error(err).into_response()),
    }) else {
        return Ok(Redirect::to(&episode.audio_url).into_response());
    };

    let is_head = request.method() == laravel::http::Method::HEAD;
    let range_header = request.header("range").map(ToOwned::to_owned);
    let if_range_header = request.header("if-range").map(ToOwned::to_owned);
    let content_type = record
        .mime_type
        .as_deref()
        .or(episode.media_type.as_deref())
        .unwrap_or("audio/mpeg");

    serve_audio_object(ServeObject {
        storage: &storage,
        key: &record.local_path,
        file_len: info.size,
        etag: &info.etag,
        content_type,
        is_head,
        range_header: range_header.as_deref(),
        if_range_header: if_range_header.as_deref(),
    })
    .await
}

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

struct ServeObject<'a> {
    storage: &'a MediaStorage,
    key: &'a str,
    file_len: u64,
    etag: &'a str,
    content_type: &'a str,
    is_head: bool,
    range_header: Option<&'a str>,
    if_range_header: Option<&'a str>,
}

async fn serve_audio_object(context: ServeObject<'_>) -> laravel::Result<Response> {
    let ServeObject {
        storage,
        key,
        file_len,
        etag,
        content_type,
        is_head,
        range_header,
        if_range_header,
    } = context;
    // RFC 9110: ignore Range/If-Range on HEAD requests.
    let effective_range = if is_head {
        None
    } else if let Some(if_range) = if_range_header
        && !if_range_matches(if_range, etag)
    {
        None
    } else {
        range_header
    };

    let (status, start, end) = if let Some(raw) = effective_range {
        match parse_byte_range(raw, file_len) {
            Ok(Some(ByteRange::Inclusive { start, end })) => (StatusCode::PARTIAL_CONTENT, start, end),
            Ok(None) => (StatusCode::OK, 0, file_len.saturating_sub(1)),
            Err(RangeParseError) => {
                let response = http::Response::builder()
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(header::CONTENT_RANGE, format!("bytes */{file_len}"))
                    .header(header::ETAG, etag)
                    .body(Body::empty());
                return Ok(response
                    .map(Response::from_http)
                    .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response()));
            }
        }
    } else {
        (StatusCode::OK, 0, file_len.saturating_sub(1))
    };

    let content_len = if file_len == 0 { 0 } else { end - start + 1 };

    let mut builder = http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, content_len.to_string())
        .header(header::ETAG, etag);

    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{file_len}"));
    }

    if is_head || content_len == 0 {
        let response = builder.body(Body::empty());
        return Ok(response
            .map(Response::from_http)
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()));
    }

    let stream = match storage.stream_range(key, start, end).await {
        Ok(Some(stream)) => stream,
        Ok(None) => return Ok(ApiError::not_found("Episode media not found.").into_response()),
        Err(err) => return Ok(map_storage_error(err).into_response()),
    };
    let response = builder.body(Body::from_stream(stream));
    Ok(response
        .map(Response::from_http)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()))
}

async fn find_accessible_episode(user_id: u64, episode_id: u64) -> laravel::Result<Option<Episode>> {
    crate::services::access::accessible_episode(user_id, episode_id).await
}

async fn episode_exists_file(episode_id: u64) -> laravel::Result<bool> {
    Ok(active_episode_file(episode_id).await?.is_some())
}

async fn active_episode_file(episode_id: u64) -> laravel::Result<Option<EpisodeFile>> {
    EpisodeFile::first_where(EpisodeFile::episode_id.eq(episode_id) & EpisodeFile::deleted_at.is_null()).await
}

fn map_download_error(err: DownloadError) -> ApiError {
    match err {
        DownloadError::Ssrf(_) => ApiError::bad_request(err.to_string()),
        DownloadError::FileTooLarge | DownloadError::TooManyRedirects => {
            ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "DOWNLOAD_REJECTED", err.to_string())
        }
        DownloadError::HttpStatus(_) | DownloadError::Request(_) | DownloadError::MissingRedirectLocation => {
            ApiError::new(StatusCode::BAD_GATEWAY, "DOWNLOAD_FAILED", err.to_string())
        }
        DownloadError::ClientBuild(_) | DownloadError::Io(_) => {
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", err.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_byte_range_should_handle_inclusive_open_and_suffix_ranges() {
        assert_eq!(
            parse_byte_range("bytes=2-5", 10),
            Ok(Some(ByteRange::Inclusive { start: 2, end: 5 }))
        );
        assert_eq!(
            parse_byte_range("bytes=7-", 10),
            Ok(Some(ByteRange::Inclusive { start: 7, end: 9 }))
        );
        assert_eq!(
            parse_byte_range("bytes=-2", 10),
            Ok(Some(ByteRange::Inclusive { start: 8, end: 9 }))
        );
        assert_eq!(parse_byte_range("bytes=20-", 10), Err(RangeParseError));
        assert_eq!(parse_byte_range("bytes=5-2", 10), Err(RangeParseError));
        assert_eq!(parse_byte_range("bytes=-0", 10), Err(RangeParseError));
    }

    #[test]
    fn if_range_matches_should_reject_weak_and_mismatched_etags() {
        assert!(if_range_matches("\"abc-123\"", "\"abc-123\""));
        assert!(!if_range_matches("W/\"abc-123\"", "\"abc-123\""));
        assert!(!if_range_matches("\"other\"", "\"abc-123\""));
    }
}
