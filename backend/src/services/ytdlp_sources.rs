use std::time::Duration;

use url::Url;

/// `media_type` marker for episodes backed by yt-dlp-only sources (Twitch, Dailymotion).
pub const MEDIA_TYPE: &str = "video/ytdlp";

const DEFAULT_BINARY: &str = "yt-dlp";
const TWITCH_RESERVED: [&str; 18] = [
    "directory",
    "videos",
    "p",
    "settings",
    "login",
    "signup",
    "search",
    "downloads",
    "jobs",
    "turbo",
    "wallet",
    "drops",
    "subscriptions",
    "inventory",
    "messages",
    "friends",
    "dashboard",
    "legal",
];

const DAILYMOTION_RESERVED: [&str; 8] = [
    "video", "playlist", "search", "channel", "settings", "login", "signup", "user",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Twitch,
    Dailymotion,
}

#[derive(Debug, Clone)]
pub struct SourceEpisode {
    pub id: String,
    pub title: String,
    pub url: String,
    pub duration_seconds: Option<i64>,
    pub published_at: Option<laravel::time::Timestamp>,
}

fn channel_segments(url: &Url) -> Option<Vec<&str>> {
    let segments: Vec<&str> = url.path_segments()?.filter(|segment| !segment.is_empty()).collect();
    if segments.is_empty() || segments.len() > 2 {
        return None;
    }
    if segments.len() == 2 && segments[1] != "videos" {
        return None;
    }
    Some(segments)
}

fn is_channel_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn source_kind_and_channel(raw: &str) -> Option<(SourceKind, String)> {
    let url = Url::parse(raw.trim()).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let segments = channel_segments(&url)?;
    let channel = segments.first()?.to_string();
    if !is_channel_name(&channel) {
        return None;
    }
    match host {
        "twitch.tv" => {
            let lower = channel.to_ascii_lowercase();
            if TWITCH_RESERVED.contains(&lower.as_str()) {
                return None;
            }
            Some((SourceKind::Twitch, channel))
        }
        "dailymotion.com" => {
            let lower = channel.to_ascii_lowercase();
            if DAILYMOTION_RESERVED.contains(&lower.as_str()) {
                return None;
            }
            Some((SourceKind::Dailymotion, channel))
        }
        _ => None,
    }
}

/// Returns the canonical yt-dlp playlist URL when `raw` points at a supported channel page.
#[must_use]
pub fn normalize_source_url(raw: &str) -> Option<String> {
    let (kind, channel) = source_kind_and_channel(raw)?;
    Some(match kind {
        SourceKind::Twitch => format!("https://www.twitch.tv/{channel}/videos"),
        SourceKind::Dailymotion => format!("https://www.dailymotion.com/{channel}/videos"),
    })
}

/// Returns the provider label and channel name for a normalized source URL.
#[must_use]
pub fn describe_source(source_url: &str) -> (String, String) {
    match source_kind_and_channel(source_url) {
        Some((SourceKind::Twitch, channel)) => ("Twitch".to_string(), channel),
        Some((SourceKind::Dailymotion, channel)) => ("Dailymotion".to_string(), channel),
        None => ("Source".to_string(), source_url.to_string()),
    }
}

fn is_source_video_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn fallback_episode_url(source_url: &str, id: &str) -> String {
    match source_kind_and_channel(source_url).map(|(kind, _)| kind) {
        Some(SourceKind::Dailymotion) => format!("https://www.dailymotion.com/video/{id}"),
        _ => format!("https://www.twitch.tv/videos/{id}"),
    }
}

fn parse_published(entry: &serde_json::Value) -> Option<laravel::time::Timestamp> {
    let seconds = entry.get("timestamp").and_then(serde_json::Value::as_i64).or_else(|| {
        entry
            .get("upload_date")
            .and_then(serde_json::Value::as_str)
            .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y%m%d").ok())
            .and_then(|date| date.and_hms_opt(0, 0, 0))
            .map(|datetime| datetime.and_utc().timestamp())
    })?;
    laravel::time::Timestamp::from_second(seconds).ok()
}

/// Runs `yt-dlp --flat-playlist --dump-single-json` and returns the raw entry objects.
///
/// # Errors
///
/// Returns an error message when yt-dlp fails or its JSON output cannot be parsed.
pub async fn flat_playlist_entries(
    target: &str,
    binary: &str,
    cookies_file: &str,
    extra_args: &str,
    limit: u32,
    timeout: Duration,
) -> Result<Vec<serde_json::Value>, String> {
    let binary = if binary.trim().is_empty() {
        DEFAULT_BINARY
    } else {
        binary.trim()
    };
    let mut command = tokio::process::Command::new(binary);
    command
        .arg("--flat-playlist")
        .arg("--dump-single-json")
        .arg("--playlist-end")
        .arg(limit.clamp(1, 500).to_string())
        .arg("--no-warnings");
    if !cookies_file.trim().is_empty() {
        command.arg("--cookies").arg(cookies_file.trim());
    }
    command.args(crate::services::downloader::split_extra_args(extra_args));
    command
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(timeout, command.output())
        .await
        .map_err(|_| "yt-dlp timed out.".to_string())?
        .map_err(|err| format!("yt-dlp is not available: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut lines: Vec<&str> = stderr.lines().rev().take(5).collect();
        lines.reverse();
        return Err(format!("yt-dlp exited with {}: {}", output.status, lines.join("\n")));
    }
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|err| format!("Invalid yt-dlp JSON: {err}"))?;
    Ok(value
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default())
}

/// Lists playable videos for a Twitch or Dailymotion channel through yt-dlp.
///
/// # Errors
///
/// Returns an error message when the source URL is unsupported or yt-dlp fails.
pub async fn fetch_source_episodes(
    source_url: &str,
    binary: &str,
    cookies_file: &str,
    extra_args: &str,
    limit: u32,
    timeout: Duration,
) -> Result<Vec<SourceEpisode>, String> {
    let (provider, _) = describe_source(source_url);
    let entries = flat_playlist_entries(source_url, binary, cookies_file, extra_args, limit, timeout).await?;
    let mut episodes = Vec::new();
    for entry in entries {
        let Some(id) = entry.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if !is_source_video_id(id) {
            continue;
        }
        // Skip currently live broadcasts; they are archived later.
        if entry.get("is_live").and_then(serde_json::Value::as_bool) == Some(true)
            || entry.get("live_status").and_then(serde_json::Value::as_str) == Some("is_live")
        {
            continue;
        }
        let url = entry
            .get("webpage_url")
            .and_then(serde_json::Value::as_str)
            .or_else(|| entry.get("url").and_then(serde_json::Value::as_str))
            .filter(|value| value.starts_with("http://") || value.starts_with("https://"))
            .map_or_else(|| fallback_episode_url(source_url, id), ToOwned::to_owned);
        let title = entry
            .get("title")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map_or_else(|| format!("{provider} video {id}"), ToOwned::to_owned);
        let duration_seconds = entry
            .get("duration")
            .and_then(serde_json::Value::as_f64)
            .filter(|duration| duration.is_finite() && *duration >= 0.0)
            .map(|duration| {
                #[expect(clippy::cast_possible_truncation)]
                let rounded = duration.round() as i64;
                rounded
            });
        episodes.push(SourceEpisode {
            id: id.to_string(),
            title,
            url,
            duration_seconds,
            published_at: parse_published(&entry),
        });
    }
    Ok(episodes)
}

#[cfg(test)]
mod tests {
    use super::{SourceKind, describe_source, normalize_source_url, source_kind_and_channel};

    #[test]
    fn normalizes_twitch_and_dailymotion_channel_urls() {
        assert_eq!(
            normalize_source_url("https://www.twitch.tv/some_channel").as_deref(),
            Some("https://www.twitch.tv/some_channel/videos")
        );
        assert_eq!(
            normalize_source_url("https://twitch.tv/some_channel/videos").as_deref(),
            Some("https://www.twitch.tv/some_channel/videos")
        );
        assert_eq!(
            normalize_source_url("https://www.dailymotion.com/some-channel").as_deref(),
            Some("https://www.dailymotion.com/some-channel/videos")
        );
        assert_eq!(normalize_source_url("https://www.twitch.tv/directory"), None);
        assert_eq!(normalize_source_url("https://www.twitch.tv/videos/123456"), None);
        assert_eq!(normalize_source_url("https://www.dailymotion.com/video/x123"), None);
        assert_eq!(normalize_source_url("https://example.com/feed.xml"), None);
        assert_eq!(
            source_kind_and_channel("https://www.twitch.tv/some_channel"),
            Some((SourceKind::Twitch, "some_channel".to_string()))
        );
        assert_eq!(
            describe_source("https://www.twitch.tv/some_channel/videos"),
            ("Twitch".to_string(), "some_channel".to_string())
        );
    }
}
