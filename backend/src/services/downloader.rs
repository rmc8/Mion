use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::header::{CONTENT_TYPE, ETAG, LOCATION};
use reqwest::{Client, redirect};
use thiserror::Error;
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;

use crate::config::mion::Mion;
use crate::support::auth::{API_KEY_PREFIX, generate_token};
use crate::support::ssrf::{SsrfError, validate_outbound_url};
use crate::support::storage::TempFileGuard;

const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_REDIRECTS: usize = 5;
const MAX_AUDIO_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB
const MIN_FREE_SPACE_BYTES: u64 = 16 * 1024 * 1024;
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/mion)";

static DOWNLOAD_SEMAPHORE: LazyLock<Arc<Semaphore>> = LazyLock::new(|| {
    let configured = laravel::config().section::<Mion>().max_parallel_downloads.max(1);
    Arc::new(Semaphore::new(configured))
});

fn download_semaphore() -> &'static Arc<Semaphore> {
    &DOWNLOAD_SEMAPHORE
}

fn available_space(path: &Path) -> Result<u64, DownloadError> {
    let stats =
        nix::sys::statvfs::statvfs(path).map_err(|err| DownloadError::Io(std::io::Error::other(err.to_string())))?;
    let bytes = u128::from(stats.blocks_available()).saturating_mul(u128::from(stats.fragment_size()));
    Ok(u64::try_from(bytes).unwrap_or(u64::MAX))
}

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error(transparent)]
    Ssrf(#[from] SsrfError),
    #[error("failed to build HTTP client: {0}")]
    ClientBuild(#[source] reqwest::Error),
    #[error("failed to download media: {0}")]
    Request(#[source] reqwest::Error),
    #[error("media server returned HTTP {0}")]
    HttpStatus(u16),
    #[error("too many redirects while downloading media")]
    TooManyRedirects,
    #[error("media redirect is missing a Location header")]
    MissingRedirectLocation,
    #[error("media file exceeds maximum allowed size of {MAX_AUDIO_BYTES} bytes")]
    FileTooLarge,
    #[error("not enough free space to download media")]
    InsufficientSpace,
    #[error("filesystem error while saving media: {0}")]
    Io(#[from] std::io::Error),
    #[error("yt-dlp is disabled")]
    YtDlpDisabled,
    #[error("yt-dlp is not available: {0}")]
    YtDlpUnavailable(String),
    #[error("yt-dlp failed: {0}")]
    YtDlpFailed(String),
    #[error("yt-dlp timed out")]
    YtDlpTimeout,
}

#[derive(Debug, Clone)]
pub struct DownloadedFile {
    pub path: PathBuf,
    pub file_size_bytes: u64,
    pub mime_type: Option<String>,
    pub etag: Option<String>,
}

/// Streams a remote audio file into `tmp_dir` (same filesystem as `dest_dir`) and atomically renames it.
///
/// # Errors
///
/// Returns a `DownloadError` if URL validation fails, the remote request fails, the file exceeds
/// `MAX_AUDIO_BYTES`, or disk I/O fails. Temporary files are removed on any failure path.
pub async fn download_audio_file(
    raw_url: &str,
    dest_dir: &Path,
    tmp_dir: &Path,
    filename: &str,
    allow_private: bool,
) -> Result<DownloadedFile, DownloadError> {
    download_audio_file_with_progress(raw_url, dest_dir, tmp_dir, filename, allow_private, None).await
}

pub type DownloadProgressCallback<'a> = &'a (dyn Fn(u64, Option<u64>) + Send + Sync);

/// Same as `download_audio_file`, optionally reporting received bytes and content length.
///
/// # Errors
///
/// Returns the same errors as `download_audio_file`.
pub async fn download_audio_file_with_progress(
    raw_url: &str,
    dest_dir: &Path,
    tmp_dir: &Path,
    filename: &str,
    allow_private: bool,
    on_progress: Option<DownloadProgressCallback<'_>>,
) -> Result<DownloadedFile, DownloadError> {
    let _permit = download_semaphore()
        .acquire()
        .await
        .expect("download semaphore is never closed");
    fs::create_dir_all(tmp_dir).await?;
    fs::create_dir_all(dest_dir).await?;
    let free_bytes = available_space(tmp_dir)?;
    if free_bytes < MIN_FREE_SPACE_BYTES {
        return Err(DownloadError::InsufficientSpace);
    }

    let client = Client::builder()
        .timeout(DOWNLOAD_TIMEOUT)
        .redirect(redirect::Policy::none())
        .user_agent(USER_AGENT)
        .build()
        .map_err(DownloadError::ClientBuild)?;

    let mut current_url = validate_outbound_url(raw_url, allow_private).await?;

    for _ in 0..=MAX_REDIRECTS {
        let response = client
            .get(current_url.clone())
            .send()
            .await
            .map_err(DownloadError::Request)?;
        let status = response.status();

        if status.is_redirection() {
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|val| val.to_str().ok())
                .ok_or(DownloadError::MissingRedirectLocation)?;
            let next_url = current_url
                .join(location)
                .map_err(|err| SsrfError::InvalidUrl(err.to_string()))?;
            current_url = validate_outbound_url(next_url.as_str(), allow_private).await?;
            continue;
        }

        if !status.is_success() {
            return Err(DownloadError::HttpStatus(status.as_u16()));
        }

        let total_hint = response.content_length();
        if let Some(len) = total_hint
            && len > MAX_AUDIO_BYTES
        {
            return Err(DownloadError::FileTooLarge);
        }
        if let Some(len) = total_hint
            && available_space(tmp_dir)? < len.saturating_add(MIN_FREE_SPACE_BYTES)
        {
            return Err(DownloadError::InsufficientSpace);
        }

        let mime_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|val| val.to_str().ok())
            .map(ToOwned::to_owned);
        let etag = response
            .headers()
            .get(ETAG)
            .and_then(|val| val.to_str().ok())
            .map(ToOwned::to_owned);

        let token = generate_token(API_KEY_PREFIX);
        let temp_path = tmp_dir.join(format!("{}.part", &token.hash[..24]));
        let mut guard = TempFileGuard::new(temp_path.clone());
        let mut file = File::create(&temp_path).await?;
        let mut total_bytes: u64 = 0;

        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(DownloadError::Request)?;
            let chunk_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
            total_bytes = total_bytes.checked_add(chunk_len).ok_or(DownloadError::FileTooLarge)?;
            if total_bytes > MAX_AUDIO_BYTES {
                return Err(DownloadError::FileTooLarge);
            }
            file.write_all(&bytes).await?;
            if let Some(callback) = on_progress {
                callback(total_bytes, total_hint);
            }
        }

        file.flush().await?;
        drop(file);

        let dest_path = dest_dir.join(filename);
        fs::rename(&temp_path, &dest_path).await?;
        guard.disarm();

        return Ok(DownloadedFile {
            path: dest_path,
            file_size_bytes: total_bytes,
            mime_type,
            etag,
        });
    }

    Err(DownloadError::TooManyRedirects)
}

/// Downloads YouTube audio using an optional external `yt-dlp` binary.
///
/// # Errors
///
/// Returns a `DownloadError` when the URL is blocked, `yt-dlp` is missing or fails, or the
/// produced file cannot be moved into place.
pub struct YtDlpOptions<'a> {
    pub binary: &'a str,
    pub cookies_file: &'a str,
    pub audio_quality: &'a str,
    pub extra_args: &'a str,
    pub allow_private: bool,
}

/// Splits a user-supplied argument string into argv entries, honoring single and double quotes.
#[must_use]
pub fn split_extra_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut pushed = false;
    for ch in raw.chars() {
        match quote {
            Some(q) if ch == q => {
                quote = None;
                pushed = true;
            }
            Some(_) => current.push(ch),
            None if ch == '\'' || ch == '"' => {
                quote = Some(ch);
                pushed = true;
            }
            None if ch.is_whitespace() => {
                if pushed || !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                    pushed = false;
                }
            }
            None => current.push(ch),
        }
    }
    if pushed || !current.is_empty() {
        args.push(current);
    }
    args
}

pub async fn download_youtube_audio(
    raw_url: &str,
    dest_dir: &Path,
    tmp_dir: &Path,
    filename: &str,
    options: YtDlpOptions<'_>,
) -> Result<DownloadedFile, DownloadError> {
    validate_outbound_url(raw_url, options.allow_private).await?;
    fs::create_dir_all(tmp_dir).await?;
    fs::create_dir_all(dest_dir).await?;
    let token = generate_token(API_KEY_PREFIX);
    let work_dir = tmp_dir.join(format!("ytdlp-{}", &token.hash[..24]));
    fs::create_dir_all(&work_dir).await?;
    let output_template = work_dir.join("audio.%(ext)s");
    let binary = if options.binary.trim().is_empty() {
        "yt-dlp"
    } else {
        options.binary.trim()
    };
    let quality = if options.audio_quality.trim().is_empty() {
        "5"
    } else {
        options.audio_quality.trim()
    };
    let mut command = tokio::process::Command::new(binary);
    command
        .arg("-x")
        .arg("--audio-format")
        .arg("mp3")
        .arg("--audio-quality")
        .arg(quality)
        .arg("--no-playlist")
        .arg("--force-overwrites");
    if !options.cookies_file.trim().is_empty() {
        command.arg("--cookies").arg(options.cookies_file.trim());
    }
    command.args(split_extra_args(options.extra_args));
    command
        .arg("-o")
        .arg(&output_template)
        .arg(raw_url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);

    let result = tokio::time::timeout(Duration::from_secs(900), command.output()).await;
    let output = match result {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => {
            let _ = fs::remove_dir_all(&work_dir).await;
            return Err(DownloadError::YtDlpUnavailable(err.to_string()));
        }
        Err(_) => {
            let _ = fs::remove_dir_all(&work_dir).await;
            return Err(DownloadError::YtDlpTimeout);
        }
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut lines: Vec<&str> = stderr.lines().rev().take(5).collect();
        lines.reverse();
        let _ = fs::remove_dir_all(&work_dir).await;
        return Err(DownloadError::YtDlpFailed(format!(
            "yt-dlp exited with {}: {}",
            output.status,
            lines.join("\n")
        )));
    }

    let mut produced: Option<PathBuf> = None;
    let mut entries = fs::read_dir(&work_dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        if entry.file_type().await?.is_file() {
            produced = Some(entry.path());
            break;
        }
    }
    let Some(produced_path) = produced else {
        let _ = fs::remove_dir_all(&work_dir).await;
        return Err(DownloadError::YtDlpFailed("yt-dlp produced no output file".to_string()));
    };
    let size = fs::metadata(&produced_path).await?.len();
    let dest_path = dest_dir.join(filename);
    fs::rename(&produced_path, &dest_path).await?;
    let _ = fs::remove_dir_all(&work_dir).await;
    Ok(DownloadedFile {
        path: dest_path,
        file_size_bytes: size,
        mime_type: Some("audio/mpeg".to_string()),
        etag: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn available_space_is_positive_for_temp_dir() {
        let free = available_space(&std::env::temp_dir()).expect("statvfs temp dir");
        assert!(free > 0);
    }

    #[test]
    fn split_extra_args_honors_quotes_and_whitespace() {
        assert_eq!(
            split_extra_args(
                "--no-warnings --format 'bestaudio[ext=m4a]' --header \"Referer: https://example.com/a b\""
            ),
            vec![
                "--no-warnings".to_string(),
                "--format".to_string(),
                "bestaudio[ext=m4a]".to_string(),
                "--header".to_string(),
                "Referer: https://example.com/a b".to_string(),
            ]
        );
        assert!(split_extra_args("   ").is_empty());
    }
}
