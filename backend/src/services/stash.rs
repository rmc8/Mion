use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;
use tokio::fs;
use url::Url;

use crate::config::mion::Mion;
use crate::models::StashItem;
use crate::services::downloader::{self, DownloadError};
use crate::support::media_storage::{MediaStorage, StorageError};
use crate::support::storage::{extension_from_media_type_or_url, resolve_path};

const DIRECT_AUDIO_EXTENSIONS: &[&str] = &["mp3", "m4a", "m4b", "aac", "ogg", "oga", "opus", "wav", "flac", "weba"];

#[derive(Debug, Error)]
pub enum StashError {
    #[error("stash requires a direct audio URL unless YTDLP_ENABLED=true is set")]
    Unsupported(String),
    #[error(transparent)]
    Download(#[from] DownloadError),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
}

pub struct StashDownload {
    pub local_path: String,
    pub file_size_bytes: i64,
    pub mime_type: Option<String>,
}

/// Returns `true` when the URL path ends with a known direct audio extension.
#[must_use]
pub fn is_direct_audio_url(raw: &str) -> bool {
    Url::parse(raw)
        .ok()
        .and_then(|url| {
            url.path_segments()
                .and_then(|mut segments| segments.next_back())
                .map(ToOwned::to_owned)
        })
        .and_then(|segment| segment.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()))
        .is_some_and(|ext| DIRECT_AUDIO_EXTENSIONS.contains(&ext.as_str()))
}

/// Suggests a title from the URL path or host.
#[must_use]
pub fn suggest_title(raw: &str) -> String {
    let Ok(url) = Url::parse(raw) else {
        return "Stashed audio".to_string();
    };
    let candidate = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .filter(|segment| !segment.trim().is_empty())
        .map(|segment| {
            segment
                .rsplit_once('.')
                .map_or(segment.to_string(), |(stem, _)| stem.to_string())
        })
        .or_else(|| url.host_str().map(ToOwned::to_owned))
        .unwrap_or_else(|| "Stashed audio".to_string());
    let decoded = urlencoding_decode(&candidate);
    let cleaned = decoded.trim().chars().take(120).collect::<String>();
    if cleaned.is_empty() {
        "Stashed audio".to_string()
    } else {
        cleaned
    }
}

fn urlencoding_decode(value: &str) -> String {
    value.replace("%20", " ").replace(['+', '_'], " ")
}

fn extension_for(url: &str, mime_type: Option<&str>) -> String {
    if let Ok(parsed) = Url::parse(url)
        && let Some(segment) = parsed.path_segments().and_then(|mut segments| segments.next_back())
        && let Some((_, ext)) = segment.rsplit_once('.')
    {
        let ext = ext.to_ascii_lowercase();
        if DIRECT_AUDIO_EXTENSIONS.contains(&ext.as_str()) {
            return ext;
        }
    }
    let from_mime = extension_from_media_type_or_url(mime_type, url);
    if from_mime.is_empty() {
        "mp3".to_string()
    } else {
        from_mime.to_string()
    }
}

/// Downloads the stash item media into media storage and returns its stored object metadata.
///
/// # Errors
///
/// Returns an error when the URL is unsupported without yt-dlp, the download fails, or storage
/// cannot be written.
pub async fn download_item(item: &StashItem, mion: &Mion) -> Result<StashDownload, StashError> {
    let direct = is_direct_audio_url(&item.url);
    if !direct && !mion.ytdlp_enabled {
        return Err(StashError::Unsupported(
            "Stash requires a direct audio URL unless YTDLP_ENABLED=true is set.".to_string(),
        ));
    }

    let base_path = laravel::config().app.base_path.clone();
    let media_dir = resolve_path(&base_path, &mion.media_dir);
    let tmp_dir = media_dir.join(".tmp");
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |value| value.as_nanos());
    let scratch_dir = tmp_dir.join(format!("stash-{}-{stamp}", item.id));
    fs::create_dir_all(&tmp_dir).await?;

    let extension = if direct {
        extension_for(&item.url, None)
    } else {
        "mp3".to_string()
    };
    let filename = format!("stash-{}.{}", item.id, extension);
    let result = if direct {
        downloader::download_audio_file_with_progress(
            &item.url,
            &scratch_dir,
            &tmp_dir,
            &filename,
            mion.allow_private_urls,
            None,
        )
        .await
    } else {
        downloader::download_youtube_audio(
            &item.url,
            &scratch_dir,
            &tmp_dir,
            &filename,
            downloader::YtDlpOptions {
                binary: &mion.ytdlp_binary,
                cookies_file: &mion.ytdlp_cookies_file,
                audio_quality: &mion.ytdlp_audio_quality,
                extra_args: &mion.ytdlp_extra_args,
                allow_private: mion.allow_private_urls,
            },
        )
        .await
    };
    let downloaded = match result {
        Ok(downloaded) => downloaded,
        Err(err) => {
            let _ = fs::remove_dir_all(&scratch_dir).await;
            return Err(StashError::Download(err));
        }
    };

    let storage = MediaStorage::from_config(mion, &base_path)?;
    let key = format!("stash/{}/{}", item.user_id, filename);
    let stored = storage.put_file(&key, &downloaded.path).await;
    let _ = fs::remove_dir_all(&scratch_dir).await;
    let size = stored?;
    Ok(StashDownload {
        local_path: key,
        file_size_bytes: i64::try_from(size).unwrap_or(i64::MAX),
        mime_type: downloaded.mime_type,
    })
}
