use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::HeaderValue;
use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};
use tokio::fs;

use crate::config::mion::Mion;
use crate::http::handlers::server_settings;
use crate::models::{Episode, EpisodeFile, EpisodeTranscript, Podcast, User};
use crate::services::downloader::{self, DownloadError};
use crate::services::transcript::{
    self, ParsedTranscript, Provider, TranscriptError, TranscriptSegment, build_snippet, snippet_start_time,
};
use crate::support::api_error::ApiError;
use crate::support::media_storage::MediaStorage;
use crate::support::storage::{extension_from_media_type_or_url, sanitize_filename_component};

const MAX_AUDIO_BYTES: u64 = 200 * 1024 * 1024;
const DEFAULT_SEARCH_LIMIT: u64 = 20;
const MAX_SEARCH_LIMIT: u64 = 100;

#[laravel::query]
pub struct TranscriptSearchQuery {
    pub q: Option<String>,
    pub limit: Option<u64>,
    pub offset: Option<u64>,
}

fn with_total_header(mut response: Response, total: u64) -> Response {
    if let Ok(value) = HeaderValue::from_str(&total.to_string()) {
        response.headers_mut().insert("x-total-count", value);
    }
    response
}

/// Finds an episode only when the user can access its podcast.
///
/// # Errors
///
/// Returns a database error if the lookup fails.
pub async fn accessible_episode(user_id: u64, episode_id: u64) -> laravel::Result<Option<Episode>> {
    crate::services::access::accessible_episode(user_id, episode_id).await
}

/// Serializes a stored transcript row for API and MCP responses.
#[must_use]
pub fn transcript_payload(episode_id: u64, row: &EpisodeTranscript) -> Value {
    let segments = row
        .segments
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Vec<TranscriptSegment>>(raw).ok())
        .unwrap_or_default();
    json!({
        "episode_id": episode_id,
        "source": row.source,
        "provider": row.provider,
        "language": row.language,
        "content": row.content,
        "segments": segments,
        "updated_at": row.updated_at,
    })
}

/// Inserts or replaces the single transcript row for an episode.
///
/// # Errors
///
/// Returns a database error if the save fails.
pub async fn save_transcript(
    episode_id: u64,
    source: &str,
    provider: Option<&str>,
    parsed: &ParsedTranscript,
) -> laravel::Result<EpisodeTranscript> {
    let segments = serde_json::to_string(&parsed.segments).ok();
    let language = parsed.language.as_deref();
    if let Some(mut existing) = EpisodeTranscript::first_where(EpisodeTranscript::episode_id.eq(episode_id)).await? {
        update!(existing {
            source,
            provider,
            language,
            content: &parsed.content,
            segments: segments.as_deref(),
        })
        .await?;
        Ok(existing)
    } else {
        create!(EpisodeTranscript {
            episode_id,
            source,
            provider,
            language,
            content: &parsed.content,
            segments: segments.as_deref(),
        })
        .await
    }
}

async fn index_saved_transcript(mion: &Mion, row: &EpisodeTranscript) {
    if let Err(err) = crate::services::semantic::index_episode_transcript(mion, row).await {
        tracing::debug!(episode_id = row.episode_id, error = %err, "Skipped semantic indexing");
    }
}

struct AudioSource {
    path: PathBuf,
    mime: String,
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
        DownloadError::HttpStatus(_) | DownloadError::Request(_) | DownloadError::MissingRedirectLocation => {
            ApiError::new(StatusCode::BAD_GATEWAY, "AUDIO_DOWNLOAD_FAILED", err.to_string())
        }
        DownloadError::ClientBuild(_) | DownloadError::Io(_) => {
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", err.to_string())
        }
    }
}

async fn resolve_audio_source(mion: &Mion, storage: &MediaStorage, episode: &Episode) -> Result<AudioSource, ApiError> {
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

async fn cleanup_audio(audio: &AudioSource) {
    if let Some(dir) = audio.cleanup_dir.as_deref() {
        let _ = fs::remove_dir_all(dir).await;
    }
}

fn map_transcript_error(err: TranscriptError) -> ApiError {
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
            Err(err) => Err(TranscriptError::Io(err)),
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

/// Uses SQLite FTS5 (trigram) or PostgreSQL trigram substring search for queries of three or more characters.
/// Returns `None` when the caller should fall back to `LIKE`.
async fn matching_transcript_ids(needle: &str) -> laravel::Result<Option<Vec<u64>>> {
    if needle.chars().count() < 3 {
        return Ok(None);
    }
    let connection = match laravel::db::default_connection() {
        Ok(connection) => connection,
        Err(_) => return Ok(None),
    };

    let rows = match connection.driver() {
        laravel::db::Driver::Sqlite => {
            let quoted = format!("\"{}\"", needle.replace('"', "\"\""));
            connection
                .query("SELECT rowid AS id FROM episode_transcripts_fts WHERE episode_transcripts_fts MATCH ?")
                .bind(quoted)
                .select()
                .await?
        }
        laravel::db::Driver::Postgres => {
            let escaped = needle.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            connection
                .query(
                    "SELECT id FROM episode_transcripts \
                     WHERE content ILIKE $1 ESCAPE E'\\\\'",
                )
                .bind(format!("%{escaped}%"))
                .select()
                .await?
        }
        laravel::db::Driver::MySql | laravel::db::Driver::MariaDb => return Ok(None),
    };
    let mut ids = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i64 = row.try_get("id")?;
        if let Ok(id) = u64::try_from(id) {
            ids.push(id);
        }
    }
    Ok(Some(ids))
}

/// Searches transcript text across the user's subscribed podcasts.
///
/// # Errors
///
/// Returns a database error if a query fails.
pub async fn run_search(user_id: u64, query: &str, limit: u64, offset: u64) -> laravel::Result<(Vec<Value>, u64)> {
    let needle = query.trim();
    if needle.is_empty() {
        return Ok((Vec::new(), 0));
    }

    let podcast_ids: Vec<u64> = crate::services::access::accessible_podcast_ids(user_id).await?;
    if podcast_ids.is_empty() {
        return Ok((Vec::new(), 0));
    }

    let episodes = Episode::query()
        .filter(Episode::podcast_id.is_in(podcast_ids.clone()))
        .get()
        .await?;
    let episode_map: HashMap<u64, Episode> = episodes.into_iter().map(|ep| (ep.id, ep)).collect();
    if episode_map.is_empty() {
        return Ok((Vec::new(), 0));
    }

    let transcripts = match matching_transcript_ids(needle).await? {
        Some(ids) if ids.is_empty() => Vec::new(),
        Some(ids) => {
            EpisodeTranscript::query()
                .filter(EpisodeTranscript::id.is_in(ids))
                .order_by(EpisodeTranscript::updated_at.desc())
                .get()
                .await?
        }
        None => {
            EpisodeTranscript::query()
                .filter(EpisodeTranscript::content.contains(needle))
                .order_by(EpisodeTranscript::updated_at.desc())
                .get()
                .await?
        }
    };

    let mut matches: Vec<(Episode, EpisodeTranscript)> = transcripts
        .into_iter()
        .filter_map(|row| episode_map.get(&row.episode_id).cloned().map(|ep| (ep, row)))
        .collect();
    matches.sort_by(|(left, _), (right, _)| {
        right
            .published_at
            .map(|value| value.as_second())
            .cmp(&left.published_at.map(|value| value.as_second()))
    });

    let total = u64::try_from(matches.len()).unwrap_or(u64::MAX);
    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(podcast_ids))
        .get()
        .await?
        .into_iter()
        .map(|podcast| (podcast.id, podcast))
        .collect::<HashMap<_, _>>();

    let items = matches
        .into_iter()
        .skip(usize::try_from(offset).unwrap_or(usize::MAX))
        .take(usize::try_from(limit).unwrap_or(usize::MAX))
        .map(|(episode, row)| {
            let segments = row
                .segments
                .as_deref()
                .and_then(|raw| serde_json::from_str::<Vec<TranscriptSegment>>(raw).ok())
                .unwrap_or_default();
            let snippet = build_snippet(&row.content, needle, 60);
            let start_time = snippet_start_time(&segments, needle);
            let podcast = podcasts.get(&episode.podcast_id);
            json!({
                "episode_id": episode.id,
                "podcast_id": episode.podcast_id,
                "podcast_title": podcast.map(|value| value.title.clone()),
                "episode_title": episode.title,
                "image_url": crate::support::artwork::episode_artwork(&episode, podcast),
                "published_at": episode.published_at,
                "snippet": snippet,
                "start_time": start_time,
            })
        })
        .collect();

    Ok((items, total))
}

/// Handles `GET /transcripts/search?q=...`.
///
/// # Errors
///
/// Returns a database error if a query fails.
pub async fn search(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<TranscriptSearchQuery>,
) -> laravel::Result<Response> {
    let Some(query) = filters.q.as_deref().map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(ApiError::bad_request("Query parameter q is required.").into_response());
    };
    let limit = filters.limit.unwrap_or(DEFAULT_SEARCH_LIMIT).clamp(1, MAX_SEARCH_LIMIT);
    let offset = filters.offset.unwrap_or(0);
    let (items, total) = run_search(user.id, query, limit, offset).await?;
    Ok(with_total_header(Json(items).into_response(), total))
}
