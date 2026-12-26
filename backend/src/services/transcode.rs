use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use futures_util::StreamExt;
use futures_util::stream;
use reqwest::header::LOCATION;
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdout, Command};

use crate::config::mion::Mion;
use crate::models::{Episode, EpisodeFile};
use crate::support::http as support_http;
use crate::support::media_storage::{ByteStream, MediaStorage, ObjectInfo, StorageError};
use crate::support::ssrf::{SsrfError, validate_outbound_url};
use crate::support::storage::{TempFileGuard, resolve_path};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REDIRECTS: usize = 5;
const MAX_SOURCE_BYTES: u64 = 1024 * 1024 * 1024;
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(900);
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";

#[derive(Debug, Error)]
pub enum TranscodeError {
    #[error("audio transcoding is disabled (set AUDIO_TRANSCODE_ENABLED=true)")]
    Disabled,
    #[error("unknown audio quality '{0}'")]
    InvalidQuality(String),
    #[error(transparent)]
    Ssrf(#[from] SsrfError),
    #[error("failed to build HTTP client: {0}")]
    ClientBuild(#[source] reqwest::Error),
    #[error("failed to fetch media source: {0}")]
    Request(#[source] reqwest::Error),
    #[error("media source returned HTTP {0}")]
    HttpStatus(u16),
    #[error("too many redirects while fetching media source")]
    TooManyRedirects,
    #[error("redirect is missing a Location header")]
    MissingRedirectLocation,
    #[error("media source exceeds maximum allowed size of {MAX_SOURCE_BYTES} bytes")]
    SourceTooLarge,
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
    #[error("media storage error: {0}")]
    Storage(#[from] StorageError),
    #[error("database error: {0}")]
    Database(String),
    #[error("ffmpeg failed: {0}")]
    Ffmpeg(String),
    #[error("ffmpeg timed out")]
    FfmpegTimeout,
    #[error("ffmpeg is not available: {0}")]
    FfmpegSpawn(String),
    #[error("episode has no downloadable media source")]
    MissingSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioQuality {
    Original,
    Smooth,
    Standard,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioProfile {
    pub sample_rate: u32,
    pub bitrate_kbps: u32,
    pub channels: u8,
}

impl AudioQuality {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "original" => Some(Self::Original),
            "smooth" => Some(Self::Smooth),
            "standard" => Some(Self::Standard),
            "high" => Some(Self::High),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Smooth => "smooth",
            Self::Standard => "standard",
            Self::High => "high",
        }
    }

    #[must_use]
    pub const fn profile(self) -> Option<AudioProfile> {
        match self {
            Self::Original => None,
            Self::Smooth => Some(AudioProfile {
                sample_rate: 32_000,
                bitrate_kbps: 48,
                channels: 1,
            }),
            Self::Standard => Some(AudioProfile {
                sample_rate: 44_100,
                bitrate_kbps: 96,
                channels: 2,
            }),
            Self::High => Some(AudioProfile {
                sample_rate: 44_100,
                bitrate_kbps: 128,
                channels: 2,
            }),
        }
    }
}

pub struct CachedTranscode {
    pub storage: MediaStorage,
    pub key: String,
    pub info: ObjectInfo,
}

enum SourceFile {
    Local(PathBuf),
    Temp(TempFileGuard),
}

/// Materialized source media for processing jobs. Temporary sources are removed on drop.
pub struct ProcessingSource {
    source: SourceFile,
}

impl ProcessingSource {
    #[must_use]
    pub fn path(&self) -> &Path {
        self.source.path()
    }
}

/// Materializes the episode's local, stored, or remote media into a readable local file.
///
/// # Errors
///
/// Returns a `TranscodeError` when the source cannot be resolved or fetched.
pub async fn materialize_for_processing(episode: &Episode, mion: &Mion) -> Result<ProcessingSource, TranscodeError> {
    let storage = storage(mion)?;
    let source = materialize_source(episode, &storage, mion).await?;
    Ok(ProcessingSource { source })
}

impl SourceFile {
    fn path(&self) -> &Path {
        match self {
            Self::Local(path) => path,
            Self::Temp(guard) => guard.path().expect("temporary source path is present until disarmed"),
        }
    }
}

fn media_dir(mion: &Mion) -> PathBuf {
    let base_path = laravel::config().app.base_path.clone();
    resolve_path(&base_path, &mion.media_dir)
}

fn temp_path(mion: &Mion, episode_id: u64, suffix: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |value| value.as_nanos());
    media_dir(mion)
        .join(".tmp")
        .join(format!("transcode-{episode_id}-{suffix}-{stamp}.part"))
}

fn storage(mion: &Mion) -> Result<MediaStorage, TranscodeError> {
    let base_path = laravel::config().app.base_path.clone();
    Ok(MediaStorage::from_config(mion, &base_path)?)
}

async fn active_file_record(episode_id: u64) -> Result<Option<EpisodeFile>, TranscodeError> {
    EpisodeFile::first_where(EpisodeFile::episode_id.eq(episode_id) & EpisodeFile::deleted_at.is_null())
        .await
        .map_err(|err| TranscodeError::Database(err.to_string()))
}

async fn file_source_exists(record: &EpisodeFile, storage: &MediaStorage) -> Result<bool, TranscodeError> {
    if let Some(path) = storage.local_path(&record.local_path)
        && fs::metadata(&path).await.is_ok()
    {
        return Ok(true);
    }
    Ok(storage.head(&record.local_path).await?.is_some())
}

async fn cache_key(episode: &Episode, quality: AudioQuality, storage: &MediaStorage) -> Result<String, TranscodeError> {
    let descriptor = if let Some(record) = active_file_record(episode.id).await?
        && file_source_exists(&record, storage).await?
    {
        format!(
            "file|{}|{}|{}|{}",
            record.id,
            record.local_path,
            record.file_size_bytes,
            record.etag.as_deref().unwrap_or_default()
        )
    } else {
        format!("remote|{}", episode.audio_url)
    };
    let digest = Sha256::digest(descriptor.as_bytes());
    let hash = hex::encode(&digest[..8]);
    Ok(format!("transcode/{}/{}-{hash}.mp3", episode.id, quality.as_str()))
}

async fn materialize_source(
    episode: &Episode,
    storage: &MediaStorage,
    mion: &Mion,
) -> Result<SourceFile, TranscodeError> {
    if let Some(record) = active_file_record(episode.id).await?
        && file_source_exists(&record, storage).await?
    {
        if let Some(path) = storage.local_path(&record.local_path) {
            return Ok(SourceFile::Local(path));
        }
        let Some(info) = storage.head(&record.local_path).await? else {
            return Err(TranscodeError::MissingSource);
        };
        let mut stream = storage
            .stream_range(&record.local_path, 0, info.size.saturating_sub(1))
            .await?
            .ok_or(TranscodeError::MissingSource)?;
        let path = temp_path(mion, episode.id, "source");
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).await?;
        }
        let guard = TempFileGuard::new(path.clone());
        let mut file = File::create(&path).await?;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        return Ok(SourceFile::Temp(guard));
    }

    let path = temp_path(mion, episode.id, "source");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).await?;
    }
    let guard = TempFileGuard::new(path.clone());
    fetch_remote_to_file(&episode.audio_url, &path, mion).await?;
    Ok(SourceFile::Temp(guard))
}

async fn fetch_remote_to_file(raw_url: &str, dest: &Path, mion: &Mion) -> Result<(), TranscodeError> {
    let allow_private = mion.allow_private_urls;
    let client = support_http::client_builder(allow_private)
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(Duration::from_secs(mion.media_proxy_timeout_seconds.max(1)))
        .user_agent(USER_AGENT)
        .build()
        .map_err(TranscodeError::ClientBuild)?;

    let mut current_url = validate_outbound_url(raw_url, allow_private).await?;
    for _ in 0..=MAX_REDIRECTS {
        let response = client
            .get(current_url.clone())
            .send()
            .await
            .map_err(TranscodeError::Request)?;
        let status = response.status();
        if status.is_redirection() {
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or(TranscodeError::MissingRedirectLocation)?;
            let next_url = current_url
                .join(location)
                .map_err(|err| SsrfError::InvalidUrl(err.to_string()))?;
            current_url = validate_outbound_url(next_url.as_str(), allow_private).await?;
            continue;
        }
        if !status.is_success() {
            return Err(TranscodeError::HttpStatus(status.as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_SOURCE_BYTES)
        {
            return Err(TranscodeError::SourceTooLarge);
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).await?;
        }
        let mut file = File::create(dest).await?;
        let mut total: u64 = 0;
        let mut body = response.bytes_stream();
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(TranscodeError::Request)?;
            total = total.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
            if total > MAX_SOURCE_BYTES {
                return Err(TranscodeError::SourceTooLarge);
            }
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        return Ok(());
    }
    Err(TranscodeError::TooManyRedirects)
}

fn ffmpeg_binary(mion: &Mion) -> String {
    let trimmed = mion.ffmpeg_binary.trim();
    if trimmed.is_empty() {
        "ffmpeg".to_string()
    } else {
        trimmed.to_string()
    }
}

fn profile_args(profile: AudioProfile) -> Vec<String> {
    vec![
        "-vn".to_string(),
        "-sn".to_string(),
        "-dn".to_string(),
        "-ac".to_string(),
        profile.channels.to_string(),
        "-ar".to_string(),
        profile.sample_rate.to_string(),
        "-c:a".to_string(),
        "libmp3lame".to_string(),
        "-b:a".to_string(),
        format!("{}k", profile.bitrate_kbps),
        "-f".to_string(),
        "mp3".to_string(),
    ]
}

async fn run_ffmpeg_to_file(
    mion: &Mion,
    profile: AudioProfile,
    input: &Path,
    output: &Path,
) -> Result<(), TranscodeError> {
    let binary = ffmpeg_binary(mion);
    let mut command = Command::new(&binary);
    command
        .arg("-nostdin")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-y")
        .arg("-i")
        .arg(input)
        .args(profile_args(profile))
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output_result = tokio::time::timeout(FFMPEG_TIMEOUT, command.output())
        .await
        .map_err(|_| TranscodeError::FfmpegTimeout)?
        .map_err(|err| TranscodeError::FfmpegSpawn(err.to_string()))?;
    if !output_result.status.success() {
        let stderr = String::from_utf8_lossy(&output_result.stderr);
        let mut lines: Vec<&str> = stderr.lines().rev().take(5).collect();
        lines.reverse();
        return Err(TranscodeError::Ffmpeg(format!(
            "ffmpeg exited with {}: {}",
            output_result.status,
            lines.join("\n")
        )));
    }
    Ok(())
}

/// Transcodes `episode` to `quality` and caches the result in media storage.
///
/// # Errors
///
/// Returns an error when transcoding is disabled, the quality is invalid, the source cannot be
/// fetched, ffmpeg fails, or storing the cached object fails.
pub async fn ensure_cached(
    episode: &Episode,
    quality: AudioQuality,
    mion: &Mion,
) -> Result<CachedTranscode, TranscodeError> {
    let profile = quality
        .profile()
        .ok_or_else(|| TranscodeError::InvalidQuality(quality.as_str().to_string()))?;
    if !mion.audio_transcode_enabled {
        return Err(TranscodeError::Disabled);
    }
    let storage = storage(mion)?;
    let key = cache_key(episode, quality, &storage).await?;
    if let Some(info) = storage.head(&key).await? {
        return Ok(CachedTranscode { storage, key, info });
    }

    let source = materialize_source(episode, &storage, mion).await?;
    let output_path = temp_path(mion, episode.id, quality.as_str());
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent).await?;
    }
    let _output_guard = TempFileGuard::new(output_path.clone());
    run_ffmpeg_to_file(mion, profile, source.path(), &output_path).await?;
    storage.put_file(&key, &output_path).await?;
    let info = storage.head(&key).await?.ok_or(TranscodeError::MissingSource)?;
    Ok(CachedTranscode { storage, key, info })
}

/// Streams a transcode directly from ffmpeg stdout, optionally starting at `pos` seconds.
///
/// # Errors
///
/// Returns an error when transcoding is disabled, the quality is invalid, the source cannot be
/// fetched, or ffmpeg cannot be started.
pub async fn stream_transcoded(
    episode: &Episode,
    quality: AudioQuality,
    pos: Option<f64>,
    mion: &Mion,
) -> Result<ByteStream, TranscodeError> {
    let profile = quality
        .profile()
        .ok_or_else(|| TranscodeError::InvalidQuality(quality.as_str().to_string()))?;
    if !mion.audio_transcode_enabled {
        return Err(TranscodeError::Disabled);
    }
    let storage = storage(mion)?;
    let source = materialize_source(episode, &storage, mion).await?;
    let mut command = Command::new(ffmpeg_binary(mion));
    command
        .arg("-nostdin")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error");
    if let Some(seconds) = pos.filter(|value| value.is_finite() && *value > 0.0) {
        command.arg("-ss").arg(format!("{seconds:.3}"));
    }
    command
        .arg("-i")
        .arg(source.path())
        .args(profile_args(profile))
        .arg("pipe:1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .map_err(|err| TranscodeError::FfmpegSpawn(err.to_string()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| TranscodeError::FfmpegSpawn("missing stdout".to_string()))?;
    let guard = match source {
        SourceFile::Local(_) => None,
        SourceFile::Temp(guard) => Some(guard),
    };
    Ok(transcode_stream(stdout, child, guard))
}

fn transcode_stream(stdout: ChildStdout, child: Child, guard: Option<TempFileGuard>) -> ByteStream {
    let state = (stdout, child, guard);
    Box::pin(stream::unfold(state, |(mut stdout, child, guard)| async move {
        let mut buffer = vec![0u8; 64 * 1024];
        match stdout.read(&mut buffer).await {
            Ok(0) => {
                let _ = child;
                let _ = guard;
                None
            }
            Ok(read) => {
                buffer.truncate(read);
                Some((Ok(Bytes::from(buffer)), (stdout, child, guard)))
            }
            Err(err) => Some((Err(err), (stdout, child, guard))),
        }
    }))
}

/// Validates a quality query parameter, returning `Original` when empty.
///
/// # Errors
///
/// Returns an error when the value is not one of the supported quality tiers.
pub fn parse_quality(raw: Option<&str>) -> Result<AudioQuality, TranscodeError> {
    let value = raw.unwrap_or_default();
    AudioQuality::parse(value).ok_or_else(|| TranscodeError::InvalidQuality(value.to_string()))
}

#[must_use]
pub fn quality_list() -> Vec<&'static str> {
    vec!["original", "smooth", "standard", "high"]
}
