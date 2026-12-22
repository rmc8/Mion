use serde_json::{Value, json};

use crate::models::{AbsBookmark, Episode, PlaybackPosition, Podcast, User};

use super::LIBRARY_ID;

pub(super) fn abs_user_json(user: &User) -> Value {
    let user_type = if user.is_admin() { "root" } else { "user" };
    json!({
        "id": user.id.to_string(),
        "username": user.email,
        "email": user.email,
        "name": user.name,
        "type": user_type,
        "token": Value::Null,
        "mediaProgress": [],
        "bookmarks": [],
        "seriesHideFromContinueListening": [],
        "permissions": {
            "update": user.is_admin(),
            "delete": user.is_admin(),
            "upload": false,
            "download": user.can_use_media_tools(),
            "accessAllLibraries": true,
            "accessAllTags": true,
            "accessExplicitContent": true
        },
        "librariesAccessible": [],
        "itemTagsSelected": [],
        "enabled": !user.is_disabled(),
        "createdAt": user.created_at.as_second() * 1000,
        "updatedAt": user.updated_at.as_second() * 1000
    })
}

pub(super) fn library_json() -> Value {
    let now_ms = chrono::Utc::now().timestamp_millis();
    json!({
        "id": LIBRARY_ID,
        "name": "Podcasts",
        "mediaType": "podcast",
        "icon": "podcast",
        "provider": "mion",
        "folders": [{
            "id": LIBRARY_ID,
            "fullPath": "/podcasts",
            "libraryId": LIBRARY_ID,
            "addedAt": now_ms
        }],
        "settings": {
            "coverAspectRatio": 1,
            "disableWatcher": true,
            "skipMatchingMediaWithAsin": false,
            "skipMatchingMediaWithIsbn": false,
            "autoScanCronExpression": null
        },
        "createdAt": now_ms,
        "updatedAt": now_ms
    })
}

pub(super) fn item_id(episode_id: u64) -> String {
    format!("ep-{episode_id}")
}

pub(super) fn parse_episode_id(raw: &str) -> Option<u64> {
    raw.trim().strip_prefix("ep-").unwrap_or(raw.trim()).parse::<u64>().ok()
}

pub(super) fn progress_json(episode: &Episode, position: Option<&PlaybackPosition>) -> Value {
    let current_time = position.map_or(0, |pos| pos.position_seconds);
    let duration = episode
        .duration_seconds
        .or_else(|| position.and_then(|pos| pos.duration_seconds));
    let finished = position.is_some_and(|pos| pos.completed);
    let progress = match duration.filter(|value| *value > 0) {
        Some(duration) => (current_time as f64 / duration as f64).clamp(0.0, 1.0),
        None => 0.0,
    };
    let updated_ms = position.map_or(0, |pos| pos.updated_at.as_second() * 1000);
    json!({
        "id": item_id(episode.id),
        "libraryItemId": item_id(episode.id),
        "episodeId": Value::Null,
        "duration": duration,
        "progress": progress,
        "currentTime": current_time,
        "isFinished": finished,
        "hideFromContinueListening": false,
        "lastUpdate": updated_ms,
        "startedAt": if current_time > 0 || finished { updated_ms } else { 0 },
        "finishedAt": if finished { updated_ms } else { 0 }
    })
}

pub(super) fn item_json(episode: &Episode, podcast: Option<&Podcast>, position: Option<&PlaybackPosition>) -> Value {
    let added_ms = episode.created_at.as_second() * 1000;
    let updated_ms = episode.updated_at.as_second() * 1000;
    let author = podcast.and_then(|podcast| podcast.author.clone());
    let publisher = podcast.map(|podcast| podcast.title.clone());
    let language = podcast.and_then(|podcast| podcast.language.clone());
    let mime = episode.media_type.as_deref().unwrap_or("audio/mpeg").to_string();
    let title = episode.title.clone();
    let audio_file = json!({
        "index": 1,
        "ino": episode.id.to_string(),
        "metadata": {
            "filename": format!("ep-{}.{}", episode.id, media_extension(&mime)),
            "ext": media_extension(&mime),
            "path": format!("/podcasts/{}/ep-{}.{}", episode.podcast_id, episode.id, media_extension(&mime)),
            "size": episode.file_size_bytes.unwrap_or(0),
            "mtimeMs": updated_ms,
            "ctimeMs": updated_ms,
            "birthtimeMs": added_ms,
            "title": title,
            "author": author,
            "narrator": Value::Null,
            "series": Value::Null,
            "genre": Value::Null,
            "publishedYear": published_year(episode),
            "publishedDate": episode.published_at.map(|ts| ts.as_second()),
            "track": episode.episode_number,
            "trackTotal": Value::Null,
            "disc": Value::Null,
            "discTotal": Value::Null,
            "genres": [],
            "tags": [],
            "language": language,
            "explicit": false,
            "isbn": Value::Null,
            "asin": Value::Null,
            "subtitle": Value::Null,
            "description": episode.description_plain,
            "publisher": publisher,
        },
        "duration": episode.duration_seconds,
        "bitRate": Value::Null,
        "codec": Value::Null,
        "codecProfile": Value::Null,
        "channels": Value::Null,
        "sampleRate": Value::Null,
        "bitDepth": Value::Null,
        "mimeType": mime,
        "format": Value::Null,
        "tags": [],
        "metadata": {
            "filename": format!("ep-{}.{}", episode.id, media_extension(&mime)),
            "ext": media_extension(&mime),
            "path": format!("/podcasts/{}/ep-{}.{}", episode.podcast_id, episode.id, media_extension(&mime)),
            "size": episode.file_size_bytes.unwrap_or(0),
            "mtimeMs": updated_ms,
            "ctimeMs": updated_ms,
            "birthtimeMs": added_ms,
            "title": title,
            "author": author,
            "publisher": publisher,
            "description": episode.description_plain,
            "language": language,
            "publishedDate": episode.published_at.map(|ts| ts.as_second()),
            "genres": [],
            "tags": [],
            "explicit": false,
        }
    });
    json!({
        "id": item_id(episode.id),
        "ino": format!("{:x}", episode.id),
        "libraryId": LIBRARY_ID,
        "folderId": LIBRARY_ID,
        "path": format!("/podcasts/{}/ep-{}.{}", episode.podcast_id, episode.id, media_extension(&mime)),
        "relPath": format!("{}/ep-{}.{}", episode.podcast_id, episode.id, media_extension(&mime)),
        "isFile": true,
        "mtimeMs": updated_ms,
        "ctimeMs": updated_ms,
        "birthtimeMs": added_ms,
        "addedAt": added_ms,
        "updatedAt": updated_ms,
        "mediaType": "podcast",
        "media": {
            "id": item_id(episode.id),
            "libraryItemId": item_id(episode.id),
            "metadata": {
                "title": episode.title,
                "titleIgnorePrefix": episode.title,
                "subtitle": Value::Null,
                "author": author,
                "authorName": author,
                "authorNameLF": author,
                "narratorName": Value::Null,
                "seriesName": Value::Null,
                "genres": [],
                "publishedYear": published_year(episode),
                "publishedDate": episode.published_at.map(|ts| ts.as_second()),
                "publisher": publisher,
                "description": episode.description_plain,
                "isbn": Value::Null,
                "asin": Value::Null,
                "language": language,
                "explicit": false,
                "tags": [],
                "narrators": []
            },
            "coverPath": Value::Null,
            "tags": [],
            "audioFile": audio_file,
            "audioFiles": [audio_file],
            "chapters": [],
            "episodes": [],
            "duration": episode.duration_seconds,
            "size": episode.file_size_bytes.unwrap_or(0),
            "numAudioFiles": 1,
            "numChapters": 0,
            "numEpisodes": 1,
            "ebookFile": Value::Null
        },
        "userMediaProgress": progress_json(episode, position),
    })
}

pub(super) fn media_extension(mime: &str) -> &'static str {
    let base = mime.split(';').next().unwrap_or(mime).trim().to_ascii_lowercase();
    match base.as_str() {
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => "m4a",
        "audio/aac" => "aac",
        "audio/ogg" | "application/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/flac" => "flac",
        "audio/webm" => "webm",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        _ => "mp3",
    }
}

fn published_year(episode: &Episode) -> Option<i32> {
    episode
        .published_at
        .and_then(|ts| chrono::DateTime::from_timestamp(ts.as_second(), 0))
        .and_then(|date| date.format("%Y").to_string().parse().ok())
}

pub(super) fn bookmark_json(bookmark: &AbsBookmark) -> Value {
    let created_ms = bookmark.created_at.as_second() * 1000;
    json!({
        "id": bookmark.id.to_string(),
        "libraryItemId": item_id(bookmark.episode_id),
        "episodeId": item_id(bookmark.episode_id),
        "title": bookmark.title,
        "time": bookmark.time_seconds,
        "createdAt": created_ms,
        "updatedAt": bookmark.updated_at.as_second() * 1000
    })
}
