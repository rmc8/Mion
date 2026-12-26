use std::time::Duration;

use url::Url;

use crate::support::http;
use crate::support::ssrf;

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PAGE_BYTES: usize = 8 * 1024 * 1024;
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";
const FEED_URL: &str = "https://www.youtube.com/feeds/videos.xml";

fn youtube_host(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    matches!(
        host,
        "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtu.be" | "youtube-nocookie.com"
    )
}

fn is_youtube_page_host(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    matches!(host, "youtube.com" | "m.youtube.com" | "music.youtube.com")
}

fn is_feed_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn is_youtube_url(raw: &str) -> bool {
    Url::parse(raw.trim()).is_ok_and(|url| youtube_host(&url))
}

/// Resolves a YouTube URL (channel, handle, video, or playlist) to its Atom feed URL.
/// Non-YouTube URLs are returned unchanged.
pub async fn resolve_feed_url(raw_url: &str, allow_private_urls: bool) -> Result<String, String> {
    let trimmed = raw_url.trim();
    let Ok(url) = Url::parse(trimmed) else {
        return Ok(trimmed.to_string());
    };
    if !youtube_host(&url) {
        return Ok(trimmed.to_string());
    }

    if url.path() == "/feeds/videos.xml" {
        return Ok(url.to_string());
    }

    if let Some(feed) = direct_feed_url(&url) {
        return Ok(feed);
    }

    let channel_id = fetch_channel_id(&url, allow_private_urls).await?;
    Ok(format!("{FEED_URL}?channel_id={channel_id}"))
}

fn direct_feed_url(url: &Url) -> Option<String> {
    if url.path() == "/playlist"
        && let Some((_, list)) = url.query_pairs().find(|(key, _)| key == "list")
        && is_feed_token(&list)
    {
        return Some(format!("{FEED_URL}?playlist_id={list}"));
    }
    if let Some((_, list)) = url.query_pairs().find(|(key, _)| key == "list")
        && is_feed_token(&list)
    {
        return Some(format!("{FEED_URL}?playlist_id={list}"));
    }
    if let Some(rest) = url.path().strip_prefix("/channel/") {
        let channel_id = rest.trim_matches('/').split('/').next().unwrap_or_default();
        if is_channel_id(channel_id) {
            return Some(format!("{FEED_URL}?channel_id={channel_id}"));
        }
    }
    None
}

fn is_channel_id(value: &str) -> bool {
    value.len() >= 20
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

async fn fetch_channel_id(url: &Url, allow_private_urls: bool) -> Result<String, String> {
    if !is_youtube_page_host(url) {
        return Err("Unsupported YouTube URL.".to_string());
    }
    if let Some(channel_id) = channel_id_from_page_url(url) {
        return Ok(channel_id);
    }
    ssrf::validate_outbound_url(url.as_str(), allow_private_urls)
        .await
        .map_err(|err| err.to_string())?;
    let client = http::build_client(allow_private_urls, TIMEOUT, USER_AGENT).map_err(|err| err.to_string())?;
    let response = client.get(url.clone()).send().await.map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        return Err(format!("YouTube returned HTTP {}.", response.status().as_u16()));
    }
    let bytes = http::read_prefix(response, MAX_PAGE_BYTES, "YouTube").await?;
    let html = String::from_utf8_lossy(&bytes);
    extract_channel_id(&html).ok_or_else(|| "Could not resolve the YouTube channel for this URL.".to_string())
}

fn channel_id_from_page_url(url: &Url) -> Option<String> {
    url.path_segments()?
        .find(|segment| is_channel_id(segment) && segment.starts_with("UC"))
        .map(ToOwned::to_owned)
}

fn extract_channel_id(html: &str) -> Option<String> {
    for marker in ["\"channelId\":\"", "\"externalId\":\"", "\"browseId\":\""] {
        if let Some(index) = html.find(marker) {
            let rest = &html[index + marker.len()..];
            let value: String = rest
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
                .collect();
            if is_channel_id(&value) && value.starts_with("UC") {
                return Some(value);
            }
        }
    }
    let marker = "/channel/";
    let mut search = html;
    while let Some(index) = search.find(marker) {
        let rest = &search[index + marker.len()..];
        let value: String = rest
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
            .collect();
        if is_channel_id(&value) && value.starts_with("UC") {
            return Some(value);
        }
        search = rest;
    }
    None
}

/// Extracts a YouTube video ID from a page URL, `yt:` guid, or bare URL.
pub fn video_id_from_youtube_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("yt:video:") {
        let id = rest.trim();
        if is_video_id(id) {
            return Some(id.to_string());
        }
    }
    let url = Url::parse(trimmed).ok()?;
    if !youtube_host(&url) {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let candidate = if host == "youtu.be" {
        url.path().trim_matches('/').split('/').next().map(ToOwned::to_owned)
    } else {
        match url.path() {
            "/watch" => url
                .query_pairs()
                .find(|(key, _)| key == "v")
                .map(|(_, value)| value.into_owned()),
            path if path.starts_with("/shorts/") || path.starts_with("/embed/") || path.starts_with("/live/") => {
                path.trim_start_matches('/').split('/').nth(1).map(ToOwned::to_owned)
            }
            _ => None,
        }
    };
    candidate.filter(|id| is_video_id(id))
}

fn is_video_id(value: &str) -> bool {
    value.len() == 11
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_direct_channel_and_playlist_urls() {
        assert_eq!(
            direct_feed_url(&Url::parse("https://www.youtube.com/channel/UC1234567890abcdefghij").unwrap()),
            Some(format!("{FEED_URL}?channel_id=UC1234567890abcdefghij"))
        );
        assert_eq!(
            direct_feed_url(&Url::parse("https://www.youtube.com/playlist?list=PLabc123").unwrap()),
            Some(format!("{FEED_URL}?playlist_id=PLabc123"))
        );
        assert_eq!(
            direct_feed_url(&Url::parse("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLabc123").unwrap()),
            Some(format!("{FEED_URL}?playlist_id=PLabc123"))
        );
    }

    #[test]
    fn extracts_video_ids_and_channel_ids() {
        assert_eq!(
            video_id_from_youtube_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            video_id_from_youtube_url("yt:video:dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(video_id_from_youtube_url("https://example.com/feed.xml"), None);
        let html = r#"<script>var x={"externalId":"UCabcdefghijklmnopqrstuv"};</script>"#;
        assert_eq!(extract_channel_id(html).as_deref(), Some("UCabcdefghijklmnopqrstuv"));
        let html = r#"<link rel="canonical" href="https://www.youtube.com/channel/UCzyxwvutsrqponmlkjihgfe">"#;
        assert_eq!(extract_channel_id(html).as_deref(), Some("UCzyxwvutsrqponmlkjihgfe"));
    }

    #[test]
    fn detects_youtube_urls() {
        assert!(is_youtube_url("https://www.youtube.com/@channel"));
        assert!(is_youtube_url("https://youtu.be/dQw4w9WgXcQ"));
        assert!(!is_youtube_url("https://example.com/feed.xml"));
    }
}

/// Returns the YouTube video ID when `raw_url` points at a single video (no playlist).
#[must_use]
pub fn single_video_id(raw_url: &str) -> Option<String> {
    let url = Url::parse(raw_url.trim()).ok()?;
    if !youtube_host(&url) {
        return None;
    }
    if url.query_pairs().any(|(key, _)| key == "list") {
        return None;
    }
    video_id_from_youtube_url(raw_url)
}

#[derive(Debug, Clone)]
pub struct BackfillVideo {
    pub id: String,
    pub title: String,
    pub duration_seconds: Option<i64>,
    pub published_at: Option<laravel::time::Timestamp>,
}

/// Uses `yt-dlp` to list older videos from a YouTube channel or playlist feed.
///
/// # Errors
///
/// Returns an error message when the podcast is not a backfillable YouTube feed, yt-dlp fails
/// or times out, or its JSON output cannot be parsed.
pub async fn backfill_videos(
    rss_url: &str,
    single_video_id: Option<&str>,
    binary: &str,
    cookies_file: &str,
    extra_args: &str,
    limit: u32,
    timeout: std::time::Duration,
) -> Result<Vec<BackfillVideo>, String> {
    if single_video_id.is_some() {
        return Err("Single-video podcasts have no backfill source.".to_string());
    }
    let parsed = Url::parse(rss_url).map_err(|_| "Podcast feed URL is not a YouTube feed.".to_string())?;
    if !youtube_host(&parsed) && parsed.host_str() != Some("www.youtube.com") {
        return Err("Podcast feed URL is not a YouTube feed.".to_string());
    }
    let target = if let Some((_, channel_id)) = parsed.query_pairs().find(|(key, _)| key == "channel_id") {
        if !is_channel_id(&channel_id) {
            return Err("Invalid YouTube channel_id in feed URL.".to_string());
        }
        format!("https://www.youtube.com/channel/{channel_id}/videos")
    } else if let Some((_, playlist_id)) = parsed.query_pairs().find(|(key, _)| key == "playlist_id") {
        if !is_feed_token(&playlist_id) {
            return Err("Invalid YouTube playlist_id in feed URL.".to_string());
        }
        format!("https://www.youtube.com/playlist?list={playlist_id}")
    } else {
        return Err("Podcast feed URL is not a YouTube channel or playlist feed.".to_string());
    };

    let binary = if binary.trim().is_empty() {
        "yt-dlp"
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
        .arg(&target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(timeout, command.output())
        .await
        .map_err(|_| "yt-dlp backfill timed out.".to_string())?
        .map_err(|err| format!("yt-dlp is not available: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut lines: Vec<&str> = stderr.lines().rev().take(5).collect();
        lines.reverse();
        return Err(format!("yt-dlp exited with {}: {}", output.status, lines.join("\n")));
    }
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|err| format!("Invalid yt-dlp JSON: {err}"))?;
    let entries = value
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut videos = Vec::new();
    for entry in entries {
        let Some(id) = entry.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if !is_video_id(id) {
            continue;
        }
        let title = entry
            .get("title")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map_or_else(|| format!("YouTube video {id}"), ToOwned::to_owned);
        let duration_seconds = entry
            .get("duration")
            .and_then(serde_json::Value::as_f64)
            .filter(|duration| duration.is_finite() && *duration >= 0.0)
            .map(|duration| duration.round() as i64);
        let published_at = entry
            .get("timestamp")
            .and_then(serde_json::Value::as_i64)
            .or_else(|| {
                entry
                    .get("upload_date")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y%m%d").ok())
                    .and_then(|date| date.and_hms_opt(0, 0, 0))
                    .map(|datetime| datetime.and_utc().timestamp())
            })
            .and_then(|seconds| laravel::time::Timestamp::from_second(seconds).ok());
        videos.push(BackfillVideo {
            id: id.to_string(),
            title,
            duration_seconds,
            published_at,
        });
    }
    Ok(videos)
}
