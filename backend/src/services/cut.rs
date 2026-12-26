use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::fs;
use tokio::process::Command;

use crate::config::mion::Mion;
use crate::models::{Episode, EpisodeFile, EpisodeSkipSegment};
use crate::services::transcode::{self, TranscodeError};
use crate::support::media_storage::{MediaStorage, ObjectInfo, StorageError};
use crate::support::storage::{TempFileGuard, resolve_path};

const CUT_TIMEOUT: Duration = Duration::from_secs(900);

#[derive(Debug, Error)]
pub enum CutError {
    #[error("audio cut redistribution is disabled (set AUDIO_CUT_ENABLED=true)")]
    Disabled,
    #[error("episode has no active skip segments")]
    NoSegments,
    #[error("episode duration is required for cut redistribution")]
    DurationRequired,
    #[error("no audio remains after removing skip segments")]
    EmptyResult,
    #[error("failed to prepare episode source: {0}")]
    Source(#[from] TranscodeError),
    #[error("media storage error: {0}")]
    Storage(#[from] StorageError),
    #[error("ffmpeg failed: {0}")]
    Ffmpeg(String),
    #[error("ffmpeg timed out")]
    FfmpegTimeout,
    #[error("ffmpeg is not available: {0}")]
    FfmpegSpawn(String),
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Database(String),
}

pub struct GeneratedCut {
    pub storage: MediaStorage,
    pub key: String,
    pub info: ObjectInfo,
}

async fn active_segments(episode_id: u64) -> Result<Vec<EpisodeSkipSegment>, CutError> {
    EpisodeSkipSegment::query()
        .filter(EpisodeSkipSegment::episode_id.eq(episode_id) & EpisodeSkipSegment::disabled_at.is_null())
        .order_by(EpisodeSkipSegment::start_time.asc())
        .get()
        .await
        .map_err(|err| CutError::Database(err.to_string()))
}

async fn cut_key(
    episode: &Episode,
    segments: &[EpisodeSkipSegment],
    storage: &MediaStorage,
) -> Result<String, CutError> {
    let source = EpisodeFile::first_where(EpisodeFile::episode_id.eq(episode.id) & EpisodeFile::deleted_at.is_null())
        .await
        .map_err(|err| CutError::Database(err.to_string()))?;
    let source_id = source.map_or_else(
        || format!("remote|{}", episode.audio_url),
        |file| format!("file|{}|{}|{}", file.id, file.local_path, file.file_size_bytes),
    );
    let _ = storage;
    let ranges: String = segments
        .iter()
        .map(|segment| format!("{:.2}-{:.2}", segment.start_time, segment.end_time))
        .collect::<Vec<_>>()
        .join(",");
    let digest = Sha256::digest(format!("{}|{}|{}", episode.id, source_id, ranges).as_bytes());
    Ok(format!("cuts/{}/{}.mp3", episode.id, hex::encode(&digest[..8])))
}

fn keep_ranges(segments: &[EpisodeSkipSegment], duration: f64) -> Vec<(f64, f64)> {
    let mut ranges = Vec::new();
    let mut cursor = 0.0f64;
    for segment in segments {
        let start = segment.start_time.clamp(0.0, duration);
        let end = segment.end_time.clamp(0.0, duration);
        if end <= start {
            continue;
        }
        if start > cursor + 0.05 {
            ranges.push((cursor, start));
        }
        cursor = cursor.max(end);
    }
    if cursor < duration - 0.05 {
        ranges.push((cursor, duration));
    }
    ranges
}

/// Returns the cached cut audio for an episode when one exists.
///
/// # Errors
///
/// Returns a storage or database error when lookup fails.
pub async fn cached_cut(episode: &Episode, mion: &Mion) -> Result<Option<GeneratedCut>, CutError> {
    let storage = {
        let base_path = laravel::config().app.base_path.clone();
        MediaStorage::from_config(mion, &base_path)?
    };
    let segments = active_segments(episode.id).await?;
    if segments.is_empty() {
        return Ok(None);
    }
    let key = cut_key(episode, &segments, &storage).await?;
    let Some(info) = storage.head(&key).await? else {
        return Ok(None);
    };
    Ok(Some(GeneratedCut { storage, key, info }))
}

/// Generates (or returns cached) ad-free audio by concatenating the ranges between skip segments.
///
/// # Errors
///
/// Returns a `CutError` when cut redistribution is disabled, no segments exist, the source or
/// ffmpeg fails, or storage cannot be written.
pub async fn generate_cut(episode: &Episode, mion: &Mion) -> Result<GeneratedCut, CutError> {
    if !mion.audio_cut_enabled {
        return Err(CutError::Disabled);
    }
    let duration = episode
        .duration_seconds
        .filter(|seconds| *seconds > 0)
        .map(|seconds| seconds as f64)
        .ok_or(CutError::DurationRequired)?;
    let segments = active_segments(episode.id).await?;
    if segments.is_empty() {
        return Err(CutError::NoSegments);
    }
    let base_path = laravel::config().app.base_path.clone();
    let storage = MediaStorage::from_config(mion, &base_path)?;
    let key = cut_key(episode, &segments, &storage).await?;
    if let Some(info) = storage.head(&key).await? {
        return Ok(GeneratedCut { storage, key, info });
    }
    let ranges = keep_ranges(&segments, duration);
    if ranges.is_empty() {
        return Err(CutError::EmptyResult);
    }

    let source = transcode::materialize_for_processing(episode, mion).await?;
    let media_dir = resolve_path(&base_path, &mion.media_dir);
    let tmp_dir = media_dir.join(".tmp");
    fs::create_dir_all(&tmp_dir).await?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |value| value.as_nanos());
    let output_path = tmp_dir.join(format!("cut-{}-{stamp}.mp3", episode.id));
    let _guard = TempFileGuard::new(output_path.clone());

    let mut filters = Vec::new();
    let mut labels = Vec::new();
    for (index, (start, end)) in ranges.iter().enumerate() {
        filters.push(format!(
            "[0:a]atrim=start={start:.3}:end={end:.3},asetpts=PTS-STARTPTS[k{index}]"
        ));
        labels.push(format!("[k{index}]"));
    }
    let filter = format!(
        "{};{}concat=n={}:v=0:a=1[out]",
        filters.join(";"),
        labels.join(""),
        ranges.len()
    );
    let binary = {
        let trimmed = mion.ffmpeg_binary.trim();
        if trimmed.is_empty() { "ffmpeg" } else { trimmed }
    };
    let mut command = Command::new(binary);
    command
        .arg("-nostdin")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-y")
        .arg("-i")
        .arg(source.path())
        .arg("-filter_complex")
        .arg(&filter)
        .arg("-map")
        .arg("[out]")
        .arg("-vn")
        .arg("-c:a")
        .arg("libmp3lame")
        .arg("-b:a")
        .arg("128k")
        .arg("-f")
        .arg("mp3")
        .arg(&output_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let result = tokio::time::timeout(CUT_TIMEOUT, command.output()).await;
    let output = match result {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => return Err(CutError::FfmpegSpawn(err.to_string())),
        Err(_) => return Err(CutError::FfmpegTimeout),
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut lines: Vec<&str> = stderr.lines().rev().take(5).collect();
        lines.reverse();
        return Err(CutError::Ffmpeg(format!(
            "ffmpeg exited with {}: {}",
            output.status,
            lines.join("\n")
        )));
    }
    storage.put_file(&key, &output_path).await?;
    let info = storage.head(&key).await?.ok_or(CutError::EmptyResult)?;
    Ok(GeneratedCut { storage, key, info })
}
