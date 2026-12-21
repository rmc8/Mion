use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use url::Url;

use crate::config::mion::Mion;
use crate::models::Episode;
use crate::support::{http, ssrf};

const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";

#[derive(Debug)]
pub enum SponsorBlockError {
    UnsupportedUrl(String),
    Request(String),
    Http(u16),
    Parse(String),
}

impl std::fmt::Display for SponsorBlockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedUrl(msg) | Self::Request(msg) | Self::Parse(msg) => f.write_str(msg),
            Self::Http(status) => write!(f, "SponsorBlock returned HTTP {status}"),
        }
    }
}

#[derive(Debug, Deserialize)]
struct SegmentItem {
    #[serde(rename = "UUID")]
    uuid: Option<String>,
    category: String,
    segment: [f64; 2],
    #[serde(rename = "actionType", default)]
    action_type: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

/// Extracts a YouTube video ID from a `yt:` guid or a YouTube URL.
pub fn youtube_id_from_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("yt:").or_else(|| trimmed.strip_prefix("youtube:")) {
        let id = rest.trim().strip_prefix("video:").unwrap_or(rest.trim());
        if is_video_id(id) {
            return Some(id.to_string());
        }
    }
    let url = Url::parse(trimmed).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let candidate = if host == "youtu.be" {
        url.path().trim_matches('/').split('/').next().map(ToOwned::to_owned)
    } else if host == "youtube.com" || host == "m.youtube.com" || host == "music.youtube.com" {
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
    } else {
        None
    };
    candidate.filter(|id| is_video_id(id))
}

fn is_video_id(value: &str) -> bool {
    value.len() == 11
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Finds a YouTube video ID from the episode guid, URLs, or description text.
pub fn video_id_for_episode(episode: &Episode) -> Option<String> {
    if let Some(id) = youtube_id_from_url(&episode.guid) {
        return Some(id);
    }
    if let Some(id) = youtube_id_from_url(&episode.audio_url) {
        return Some(id);
    }
    for text in [episode.description_plain.as_deref(), episode.description.as_deref()]
        .into_iter()
        .flatten()
    {
        for marker in ["youtube.com/watch?v=", "youtu.be/", "youtube.com/shorts/"] {
            if let Some(index) = text.find(marker) {
                let rest = &text[index..];
                let candidate = if rest.starts_with("http") {
                    rest.to_string()
                } else {
                    format!("https://{rest}")
                };
                if let Some(id) = youtube_id_from_url(&candidate) {
                    return Some(id);
                }
            }
        }
        // Fall back to scanning URLs in the text.
        for token in text.split_whitespace() {
            if token.contains("youtu") {
                let candidate = token.trim_matches(|ch: char| "()[]<>\"'".contains(ch));
                if let Some(id) = youtube_id_from_url(candidate) {
                    return Some(id);
                }
            }
        }
    }
    None
}

/// Fetches skip segments from the SponsorBlock API for `video_id`.
///
/// # Errors
///
/// Returns a `SponsorBlockError` when the API is unreachable or returns malformed data.
pub async fn fetch_segments(mion: &Mion, video_id: &str) -> Result<Vec<serde_json::Value>, SponsorBlockError> {
    let api_url = mion.sponsorblock_api_url.trim().trim_end_matches('/');
    if api_url.is_empty() {
        return Err(SponsorBlockError::UnsupportedUrl(
            "SponsorBlock API URL is not configured.".to_string(),
        ));
    }
    let url = Url::parse(&format!("{api_url}/api/skipSegments"))
        .map_err(|err| SponsorBlockError::UnsupportedUrl(err.to_string()))?;
    ssrf::validate_outbound_url(url.as_str(), mion.allow_private_urls)
        .await
        .map_err(|err| SponsorBlockError::UnsupportedUrl(err.to_string()))?;

    let categories: Vec<&str> = mion
        .sponsorblock_categories
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect();
    let mut request_url = url.clone();
    {
        let mut pairs = request_url.query_pairs_mut();
        pairs.append_pair("videoID", video_id);
        if categories.is_empty() {
            pairs.append_pair("category", "sponsor");
        } else {
            for category in categories {
                pairs.append_pair("category", category);
            }
        }
    }

    let client = http::build_client(mion.allow_private_urls, TIMEOUT, USER_AGENT)
        .map_err(|err| SponsorBlockError::Request(err.to_string()))?;
    let response = client
        .get(request_url)
        .send()
        .await
        .map_err(|err| SponsorBlockError::Request(err.to_string()))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    if !response.status().is_success() {
        return Err(SponsorBlockError::Http(response.status().as_u16()));
    }
    let bytes = http::read_limited_body(response, MAX_RESPONSE_BYTES, "SponsorBlock")
        .await
        .map_err(SponsorBlockError::Parse)?;
    let items: Vec<SegmentItem> =
        serde_json::from_slice(&bytes).map_err(|err| SponsorBlockError::Parse(err.to_string()))?;

    let segments = items
        .into_iter()
        .filter(|item| item.action_type.as_deref().unwrap_or("skip") == "skip")
        .filter(|item| item.segment[0].is_finite() && item.segment[1].is_finite() && item.segment[1] > item.segment[0])
        .map(|item| {
            json!({
                "start_time": item.segment[0],
                "end_time": item.segment[1],
                "category": item.category,
                "title": item.description.unwrap_or_default(),
                "source": "sponsorblock",
                "uuid": item.uuid,
            })
        })
        .collect();
    Ok(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ids_from_youtube_urls_and_guids() {
        assert_eq!(youtube_id_from_url("yt:dQw4w9WgXcQ").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(
            youtube_id_from_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            youtube_id_from_url("https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(youtube_id_from_url("https://example.com/episode.mp3"), None);
    }
}
