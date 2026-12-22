use std::path::Path;

use laravel::config::Section;
use laravel::http::{StatusCode, UploadedFile};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::http::handlers::podcasts;
use crate::models::{Episode, EpisodeFile, Podcast, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{generate_token, hash_token};
use crate::support::media_storage::MediaStorage;
use crate::support::storage::sanitize_filename_component;

const AUDIO_TYPES: &[(&str, &str)] = &[
    ("mp3", "audio/mpeg"),
    ("m4a", "audio/mp4"),
    ("m4b", "audio/mp4"),
    ("aac", "audio/aac"),
    ("ogg", "audio/ogg"),
    ("oga", "audio/ogg"),
    ("opus", "audio/opus"),
    ("wav", "audio/wav"),
    ("flac", "audio/flac"),
    ("weba", "audio/webm"),
    ("webm", "audio/webm"),
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("mov", "video/quicktime"),
    ("aiff", "audio/aiff"),
    ("aif", "audio/aiff"),
];

#[laravel::input]
#[validate(authenticated)]
pub struct LocalUploadRequest {
    pub podcast_id: Option<u64>,
    pub title: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub files: Vec<UploadedFile>,
}

fn audio_mime(filename: &str, detected: Option<&str>) -> Option<String> {
    let ext = Path::new(filename)
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some(ext) => AUDIO_TYPES
            .iter()
            .find(|(candidate, _)| *candidate == ext)
            .map(|(_, mime)| (*mime).to_string()),
        None => detected
            .filter(|mime| mime.starts_with("audio/") || mime.starts_with("video/"))
            .map(ToString::to_string),
    }
}

fn strip_track_prefix(stem: &str) -> &str {
    let trimmed = stem.trim_start();
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && digits <= 3 {
        let rest = &trimmed[digits..];
        let rest = rest.trim_start_matches(['.', '-', '_', ')', ' ', '\t']);
        if !rest.is_empty() && rest.len() < trimmed.len() {
            return rest;
        }
    }
    trimmed
}

/// Extracts an optional artist and a title from an audio filename such as
/// `01 - Artist - Episode Title.mp3` or `Artist - Title.m4a`.
#[must_use]
pub fn parse_audio_filename(raw: &str) -> (Option<String>, String) {
    let filename = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let stem = filename.rsplit_once('.').map_or(filename, |(value, _)| value).trim();
    let cleaned = strip_track_prefix(stem).trim();
    if let Some((artist, title)) = cleaned.split_once(" - ") {
        let artist = artist.trim();
        let title = title.trim();
        if !artist.is_empty() && !title.is_empty() {
            return (Some(artist.to_string()), title.to_string());
        }
    }
    (
        None,
        if cleaned.is_empty() {
            filename.to_string()
        } else {
            cleaned.to_string()
        },
    )
}

fn storage_for(mion: &Mion) -> Result<MediaStorage, ApiError> {
    let base_path = laravel::config().app.base_path.clone();
    MediaStorage::from_config(mion, &base_path)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", err.to_string()))
}

pub async fn upload(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<LocalUploadRequest>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    if input.files.is_empty() {
        return Ok(ApiError::bad_request("At least one audio file is required.").into_response());
    }

    let storage = match storage_for(&mion) {
        Ok(storage) => storage,
        Err(err) => return Ok(err.into_response()),
    };

    let (podcast, created_podcast) = if let Some(podcast_id) = input.podcast_id {
        let Some(podcast) = Podcast::find(podcast_id).await? else {
            return Ok(ApiError::not_found("Podcast not found.").into_response());
        };
        if !podcast.is_local {
            return Ok(ApiError::bad_request("Episodes can only be uploaded to a local podcast.").into_response());
        }
        (podcast, false)
    } else {
        let first_name = input.files[0].client_name();
        let (artist, title) = parse_audio_filename(first_name);
        let explicit_title = input.title.as_deref().map(str::trim).filter(|value| !value.is_empty());
        let podcast_title = explicit_title.map(ToOwned::to_owned).unwrap_or_else(|| {
            artist.clone().filter(|value| !value.is_empty()).unwrap_or_else(|| {
                if title.is_empty() {
                    "Local Uploads".to_string()
                } else {
                    title
                }
            })
        });
        let author = input
            .author
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .or(artist);
        let description = input
            .description
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned);
        let token = generate_token("local_");
        let podcast = create!(Podcast {
            rss_url: format!("local://{}", token.plaintext),
            title: &podcast_title,
            author: author.as_deref(),
            description_plain: description.as_deref(),
            is_local: true,
            last_fetched_at: laravel::now(),
        })
        .await?;
        podcasts::ensure_subscription(user.id, podcast.id).await?;
        podcasts::ensure_podcast_setting(user.id, podcast.id).await?;
        (podcast, true)
    };

    let explicit_title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    let explicit_description = input
        .description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    let single_file = input.files.len() == 1;

    let mut uploaded: Vec<serde_json::Value> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();

    for file in input.files {
        let safe_name = sanitize_filename_component(file.client_name());
        let detected = file.content_type();
        let Some(mime) = audio_mime(file.client_name(), detected) else {
            return Ok(
                ApiError::bad_request(format!("Unsupported audio file type: {}", file.client_name())).into_response(),
            );
        };
        let size = file.size();
        let guid = format!("local-{}", hash_token(&format!("{safe_name}|{size}")));
        if Episode::first_where(Episode::podcast_id.eq(podcast.id) & Episode::guid.eq(&guid))
            .await?
            .is_some()
        {
            skipped.push(file.client_name().to_string());
            continue;
        }

        let key = format!("local/{}/{guid}/{safe_name}", podcast.id);
        let stored_size = match storage.put_file(&key, file.path()).await {
            Ok(size) => size,
            Err(err) => {
                return Ok(
                    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", err.to_string()).into_response(),
                );
            }
        };
        let size_i64 = i64::try_from(stored_size).unwrap_or(i64::MAX);
        let (artist, derived_title) = parse_audio_filename(file.client_name());
        let title = explicit_title.clone().filter(|_| single_file).unwrap_or(derived_title);
        let description = explicit_description.clone().filter(|_| single_file);
        let episode = create!(Episode {
            podcast_id: podcast.id,
            guid: &guid,
            title: &title,
            description_plain: description.as_deref(),
            audio_url: format!("local://{}", file.client_name()),
            source_filename: Some(safe_name.as_str()),
            media_type: Some(mime.as_str()),
            file_size_bytes: Some(size_i64),
            published_at: laravel::now(),
        })
        .await?;
        create!(EpisodeFile {
            episode_id: episode.id,
            local_path: &key,
            file_size_bytes: size_i64,
            mime_type: Some(mime.as_str()),
            downloaded_at: laravel::now(),
        })
        .await?;

        uploaded.push(json!({
            "id": episode.id,
            "title": episode.title,
            "filename": file.client_name(),
            "artist": artist,
            "size_bytes": size_i64,
            "mime_type": mime,
        }));
    }

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "podcast_id": podcast.id,
            "podcast": {
                "id": podcast.id,
                "title": podcast.title,
                "is_local": podcast.is_local,
                "created": created_podcast,
            },
            "episodes": uploaded,
            "skipped": skipped,
        })),
    )
        .into_response())
}

pub async fn rescan(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    if !podcast.is_local {
        return Ok(ApiError::bad_request("Only local podcasts can be rescanned.").into_response());
    }
    let storage = match storage_for(&mion) {
        Ok(storage) => storage,
        Err(err) => return Ok(err.into_response()),
    };

    let episodes = Episode::query()
        .filter(Episode::podcast_id.eq(podcast.id))
        .get()
        .await?;
    let episode_ids: Vec<u64> = episodes.iter().map(|episode| episode.id).collect();
    let files: Vec<EpisodeFile> = if episode_ids.is_empty() {
        Vec::new()
    } else {
        EpisodeFile::query()
            .filter(EpisodeFile::episode_id.is_in(episode_ids) & EpisodeFile::deleted_at.is_null())
            .get()
            .await?
    };
    let mut files_by_episode = std::collections::HashMap::new();
    for file in files {
        files_by_episode.insert(file.episode_id, file);
    }

    let mut checked = 0usize;
    let mut updated = 0usize;
    let mut removed = 0usize;
    let mut errors = 0usize;

    for mut episode in episodes {
        checked += 1;
        let Some(mut file) = files_by_episode.remove(&episode.id) else {
            continue;
        };
        match storage.head(&file.local_path).await {
            Ok(Some(info)) => {
                let size_i64 = i64::try_from(info.size).unwrap_or(i64::MAX);
                if episode.file_size_bytes != Some(size_i64) || file.file_size_bytes != size_i64 {
                    update!(episode {
                        file_size_bytes: Some(size_i64)
                    })
                    .await?;
                    update!(file {
                        file_size_bytes: size_i64
                    })
                    .await?;
                    updated += 1;
                }
            }
            Ok(None) => {
                file.delete().await?;
                episode.delete().await?;
                removed += 1;
            }
            Err(err) => {
                tracing::warn!(error = %err, podcast_id = podcast.id, episode_id = episode.id, "Local rescan failed");
                errors += 1;
            }
        }
    }

    Ok(Json(json!({
        "checked": checked,
        "updated": updated,
        "removed": removed,
        "errors": errors,
    }))
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_audio_filename_should_extract_artist_and_title() {
        assert_eq!(
            parse_audio_filename("01 - Show Name - Episode 42.mp3"),
            (Some("Show Name".to_string()), "Episode 42".to_string())
        );
        assert_eq!(
            parse_audio_filename("folder/Show Name - Pilot.m4a"),
            (Some("Show Name".to_string()), "Pilot".to_string())
        );
        assert_eq!(
            parse_audio_filename("MyRecording.flac"),
            (None, "MyRecording".to_string())
        );
        assert_eq!(parse_audio_filename("03_track.wav"), (None, "track".to_string()));
    }

    #[test]
    fn audio_mime_should_accept_audio_extensions_and_reject_others() {
        assert_eq!(audio_mime("ep.mp3", None).as_deref(), Some("audio/mpeg"));
        assert_eq!(audio_mime("EP.M4A", None).as_deref(), Some("audio/mp4"));
        assert_eq!(audio_mime("notes.txt", Some("audio/mpeg")), None);
        assert_eq!(audio_mime("unknown", Some("audio/ogg")).as_deref(), Some("audio/ogg"));
    }
}
