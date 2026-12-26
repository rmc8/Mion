use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use laravel::http::StatusCode;
use tokio::fs;

use crate::config::mion::Mion;
use crate::models::{Episode, EpisodeFile};
use crate::services::downloader::{self, DownloadError};
use crate::services::transcript::TranscriptError;
use crate::support::api_error::ApiError;
use crate::support::media_storage::MediaStorage;
use crate::support::storage::{extension_from_media_type_or_url, sanitize_filename_component};

pub(super) struct AudioSource {
    pub(super) path: PathBuf,
    pub(super) mime: String,
    cleanup_dir: Option<PathBuf>,
}

fn guess_audio_mime(mime: Option<&str>, path: &std::path::Path) -> String {
    if let Some(meta) = mime.map(str::trim).filter(|value| !value.is_empty()) {
        return meta.to_string();
    }
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp3" => "audio/mpeg".to_string(),
        "m4a" | "mp4" => "audio/mp4".to_string(),
        "wav" => "audio/wav".to_string(),
        "ogg" | "oga" => "audio/ogg".to_string(),
        "opus" => "audio/opus".to_string(),
        "flac" => "audio/flac".to_string(),
        "webm" => "audio/webm".to_string(),
        "aac" => "audio/aac".to_string(),
        _ => "application/octet-stream".to_string(),
    }
}

fn map_download_error(err: DownloadError) -> ApiError {
    match err {
        DownloadError::Ssrf(_) => ApiError::bad_request(err.to_string()),
        DownloadError::FileTooLarge | DownloadError::TooManyRedirects => ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "AUDIO_DOWNLOAD_REJECTED",
            err.to_string(),
        ),
        DownloadError::InsufficientSpace => ApiError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "INSUFFICIENT_STORAGE",
            err.to_string(),
        ),
        DownloadError::HttpStatus(_) | DownloadError::Request(_) | DownloadError::MissingRedirectLocation => {
            ApiError::new(StatusCode::BAD_GATEWAY, "AUDIO_DOWNLOAD_FAILED", err.to_string())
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

pub(super) fn map_transcript_error(err: TranscriptError) -> ApiError {
    match err {
        TranscriptError::NotConfigured(message) | TranscriptError::InvalidConfig(message) => {
            ApiError::new(StatusCode::BAD_REQUEST, "TRANSCRIPTION_NOT_CONFIGURED", message)
        }
        TranscriptError::Ssrf(err) => ApiError::bad_request(err.to_string()),
        TranscriptError::Http { status, body } => ApiError::new(
            StatusCode::BAD_GATEWAY,
            "TRANSCRIPTION_FAILED",
            format!("Transcription provider returned HTTP {status}: {body}"),
        ),
        TranscriptError::Request(message) | TranscriptError::Parse(message) | TranscriptError::Local(message) => {
            ApiError::new(StatusCode::BAD_GATEWAY, "TRANSCRIPTION_FAILED", message)
        }
        TranscriptError::Io(err) => ApiError::new(StatusCode::BAD_GATEWAY, "TRANSCRIPTION_FAILED", err.to_string()),
    }
}

pub(super) async fn resolve_audio_source(
    mion: &Mion,
    storage: &MediaStorage,
    episode: &Episode,
) -> Result<AudioSource, ApiError> {
    let base_path = laravel::config().app.base_path.clone();
    let media_dir = crate::support::storage::resolve_path(&base_path, &mion.media_dir);
    let tmp_root = media_dir.join(".tmp");
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |value| value.as_nanos());
    let work_dir = tmp_root.join(format!("transcribe-{}-{stamp}", episode.id));

    if let Some(file) =
        EpisodeFile::first_where(EpisodeFile::episode_id.eq(episode.id) & EpisodeFile::deleted_at.is_null())
            .await
            .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", err.to_string()))?
    {
        if let Some(path) = storage.local_path(&file.local_path)
            && path.is_file()
        {
            let mime = guess_audio_mime(file.mime_type.as_deref(), &path);
            return Ok(AudioSource {
                path,
                mime,
                cleanup_dir: None,
            });
        }
        if storage.local_path(&file.local_path).is_none() {
            match storage.materialize_to_file(&file.local_path, &work_dir).await {
                Ok(Some(path)) => {
                    let mime = guess_audio_mime(file.mime_type.as_deref(), &path);
                    return Ok(AudioSource {
                        path,
                        mime,
                        cleanup_dir: Some(work_dir),
                    });
                }
                Ok(None) => {}
                Err(err) => {
                    let _ = fs::remove_dir_all(&work_dir).await;
                    return Err(ApiError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "STORAGE_ERROR",
                        err.to_string(),
                    ));
                }
            }
        }
    }

    let ext = extension_from_media_type_or_url(episode.media_type.as_deref(), &episode.audio_url);
    let filename = sanitize_filename_component(&format!("episode-{}.{ext}", episode.id));

    let downloaded = downloader::download_audio_file(
        &episode.audio_url,
        &work_dir,
        &tmp_root,
        &filename,
        mion.allow_private_urls,
    )
    .await
    .map_err(|err| {
        let _ = std::fs::remove_dir_all(&work_dir);
        map_download_error(err)
    })?;

    let mime = guess_audio_mime(downloaded.mime_type.as_deref(), &downloaded.path);
    Ok(AudioSource {
        path: downloaded.path,
        mime,
        cleanup_dir: Some(work_dir),
    })
}

pub(super) async fn cleanup_audio(audio: &AudioSource) {
    if let Some(dir) = audio.cleanup_dir.as_deref() {
        let _ = fs::remove_dir_all(dir).await;
    }
}
