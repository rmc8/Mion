use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use laravel::model::{create, update};

use crate::config::mion::Mion;
use crate::models::{Episode, EpisodeFile, Podcast};
use crate::services::downloader::{self, DownloadError, DownloadProgressCallback, DownloadedFile, YtDlpOptions};
use crate::support::download_naming;
use crate::support::media_storage::MediaStorage;

/// Returns whether an episode is downloaded through yt-dlp rather than a direct HTTP file.
#[must_use]
pub fn is_ytdlp_media_type(media_type: Option<&str>) -> bool {
    media_type.is_some_and(|mime| {
        mime.eq_ignore_ascii_case("video/youtube")
            || mime.eq_ignore_ascii_case(crate::services::ytdlp_sources::MEDIA_TYPE)
    })
}

/// Returns whether an episode is downloaded through yt-dlp rather than a direct HTTP file.
#[must_use]
pub fn is_ytdlp_episode(episode: &Episode) -> bool {
    is_ytdlp_media_type(episode.media_type.as_deref())
}

/// Builds yt-dlp options from server configuration.
#[must_use]
pub fn yt_dlp_options(mion: &Mion) -> YtDlpOptions<'_> {
    YtDlpOptions {
        binary: &mion.ytdlp_binary,
        cookies_file: &mion.ytdlp_cookies_file,
        audio_quality: &mion.ytdlp_audio_quality,
        extra_args: &mion.ytdlp_extra_args,
        allow_private: mion.allow_private_urls,
    }
}

#[must_use]
pub fn episode_filename(episode: &Episode, podcast: Option<&Podcast>, template: &str, ext: &str) -> String {
    let naming = download_naming::DownloadNaming::from_episode(episode, podcast);
    download_naming::render_filename(template, &naming, ext)
}

#[must_use]
pub fn object_key(episode: &Episode, filename: &str) -> String {
    format!("podcasts/{}/{}", episode.podcast_id, filename)
}

#[must_use]
pub fn scratch_dir(tmp_dir: &Path, prefix: &str, episode_id: u64) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    tmp_dir.join(format!("{prefix}-{episode_id}-{stamp}"))
}

/// Downloads episode audio either through yt-dlp (YouTube) or a direct HTTP stream.
///
/// # Errors
///
/// Returns a [`DownloadError`] when yt-dlp is disabled, the download fails, or validation fails.
pub async fn download_episode_audio(
    mion: &Mion,
    episode: &Episode,
    dest_dir: &Path,
    tmp_dir: &Path,
    filename: &str,
    on_progress: Option<DownloadProgressCallback<'_>>,
) -> Result<DownloadedFile, DownloadError> {
    if is_ytdlp_episode(episode) {
        if !mion.ytdlp_enabled {
            return Err(DownloadError::YtDlpDisabled);
        }
        downloader::download_youtube_audio(&episode.audio_url, dest_dir, tmp_dir, filename, yt_dlp_options(mion)).await
    } else {
        downloader::download_audio_file_with_progress(
            &episode.audio_url,
            dest_dir,
            tmp_dir,
            filename,
            mion.allow_private_urls,
            on_progress,
        )
        .await
    }
}

/// Creates or updates the stored [`EpisodeFile`] record after storing downloaded media.
///
/// # Errors
///
/// Returns a database error when the file record cannot be queried or written.
pub async fn upsert_episode_file(
    episode_id: u64,
    object_key: &str,
    downloaded: &DownloadedFile,
) -> laravel::Result<EpisodeFile> {
    let size = i64::try_from(downloaded.file_size_bytes).unwrap_or(i64::MAX);
    if let Some(mut existing) = EpisodeFile::first_where(EpisodeFile::episode_id.eq(episode_id)).await? {
        update!(existing {
            local_path: object_key,
            file_size_bytes: size,
            mime_type: downloaded.mime_type.as_deref(),
            etag: downloaded.etag.as_deref(),
            downloaded_at: laravel::now(),
            deleted_at: None::<laravel::time::Timestamp>,
        })
        .await?;
        Ok(existing)
    } else {
        create!(EpisodeFile {
            episode_id,
            local_path: object_key,
            file_size_bytes: size,
            mime_type: downloaded.mime_type.as_deref(),
            etag: downloaded.etag.as_deref(),
            downloaded_at: laravel::now(),
        })
        .await
    }
}

/// Stores a downloaded file under the standard episode media key and upserts its record.
///
/// # Errors
///
/// Returns an error when storage write or the database update fails.
pub async fn store_downloaded_episode(
    storage: &MediaStorage,
    episode: &Episode,
    filename: &str,
    downloaded: &DownloadedFile,
) -> Result<EpisodeFile, Box<dyn std::error::Error + Send + Sync>> {
    let key = object_key(episode, filename);
    storage.put_file(&key, &downloaded.path).await?;
    Ok(upsert_episode_file(episode.id, &key, downloaded).await?)
}
