use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;
use tokio::fs;

use crate::config::mion::Mion;
use crate::http::handlers::server_settings;
use crate::models::{EpisodeTranscript, User};
use crate::services::transcript::{self, ParsedTranscript, Provider};
use crate::support::api_error::ApiError;
use crate::support::media_storage::MediaStorage;

mod audio;
mod search;
mod storage;

use audio::{cleanup_audio, map_transcript_error, resolve_audio_source};
pub use search::{TranscriptSearchQuery, run_search, search};
use storage::index_saved_transcript;
pub use storage::{accessible_episode, save_transcript, transcript_payload};

const MAX_AUDIO_BYTES: u64 = 200 * 1024 * 1024;

/// Returns the stored transcript, fetching and caching a Podcasting 2.0 transcript when needed.
///
/// # Errors
///
/// Returns a database error on storage failures.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    let Some(episode) = accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };

    if let Some(row) = EpisodeTranscript::first_where(EpisodeTranscript::episode_id.eq(episode.id)).await? {
        return Ok(Json(json!({ "transcript": transcript_payload(episode.id, &row) })).into_response());
    }

    let Some(url) = episode
        .transcript_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(Json(json!({ "transcript": null })).into_response());
    };

    match transcript::fetch_transcript(url, episode.transcript_type.as_deref(), mion.allow_private_urls).await {
        Ok(parsed) => {
            let parsed = ParsedTranscript {
                language: parsed.language.clone().or_else(|| episode.transcript_language.clone()),
                ..parsed
            };
            let row = save_transcript(episode.id, "podcast_transcript", None, &parsed).await?;
            index_saved_transcript(&mion, &row).await;
            Ok(Json(json!({ "transcript": transcript_payload(episode.id, &row) })).into_response())
        }
        Err(err) => {
            Ok(ApiError::new(StatusCode::BAD_GATEWAY, "TRANSCRIPT_FETCH_FAILED", err.to_string()).into_response())
        }
    }
}

/// Transcribes an episode with the configured STT provider and stores the result.
///
/// # Errors
///
/// Returns a database error on storage failures.
pub async fn transcribe(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    let Some(episode) = accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    if !user.can_use_media_tools() {
        return Ok(ApiError::forbidden("Guest accounts cannot transcribe media.").into_response());
    }
    if episode
        .media_type
        .as_deref()
        .is_some_and(|mime| mime.to_ascii_lowercase().starts_with("video/"))
    {
        return Ok(ApiError::bad_request("Transcription is not supported for video episodes.").into_response());
    }

    let settings = server_settings::load_settings(&mion).await;
    let config = server_settings::transcription_config(&settings);
    let provider = match transcript::validate_config(&config) {
        Ok(provider) => provider,
        Err(err) => {
            return Ok(
                ApiError::new(StatusCode::BAD_REQUEST, "TRANSCRIPTION_NOT_CONFIGURED", err.to_string()).into_response(),
            );
        }
    };

    let base_path = laravel::config().app.base_path.clone();
    let storage = match MediaStorage::from_config(&mion, &base_path) {
        Ok(storage) => storage,
        Err(err) => {
            return Ok(
                ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", err.to_string()).into_response(),
            );
        }
    };

    let audio = match resolve_audio_source(&mion, &storage, &episode).await {
        Ok(audio) => audio,
        Err(err) => return Ok(err.into_response()),
    };

    let result = if provider == Provider::Local {
        transcript::transcribe_local(&config, &audio.path).await
    } else {
        let metadata = match fs::metadata(&audio.path).await {
            Ok(metadata) => metadata,
            Err(err) => {
                cleanup_audio(&audio).await;
                return Ok(
                    ApiError::new(StatusCode::BAD_GATEWAY, "TRANSCRIPTION_FAILED", err.to_string()).into_response(),
                );
            }
        };
        if metadata.len() > MAX_AUDIO_BYTES {
            cleanup_audio(&audio).await;
            return Ok(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "AUDIO_TOO_LARGE",
                format!(
                    "Audio file exceeds maximum transcription size of {} MB.",
                    MAX_AUDIO_BYTES / (1024 * 1024)
                ),
            )
            .into_response());
        }
        match fs::read(&audio.path).await {
            Ok(bytes) => {
                let filename = audio
                    .path
                    .file_name()
                    .and_then(|value| value.to_str())
                    .unwrap_or("episode.mp3");
                transcript::transcribe_remote(&config, &bytes, filename, &audio.mime, mion.allow_private_urls).await
            }
            Err(err) => Err(transcript::TranscriptError::Io(err)),
        }
    };

    cleanup_audio(&audio).await;

    let parsed = match result {
        Ok(parsed) => parsed,
        Err(err) => return Ok(map_transcript_error(err).into_response()),
    };

    let source = if provider == Provider::Local {
        "whisper"
    } else {
        "transcription"
    };
    let row = save_transcript(episode.id, source, Some(provider.as_str()), &parsed).await?;
    index_saved_transcript(&mion, &row).await;
    Ok(Json(json!({ "transcript": transcript_payload(episode.id, &row) })).into_response())
}
