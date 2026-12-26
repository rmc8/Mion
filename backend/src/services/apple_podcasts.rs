use std::time::Duration;

use serde::Deserialize;

use crate::config::mion::Mion;
use crate::support::http::build_client;

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Deserialize)]
struct ItunesLookupResponse {
    #[serde(default)]
    results: Vec<ItunesLookupItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItunesLookupItem {
    feed_url: Option<String>,
}

/// Extracts the numeric podcast id from an Apple Podcasts / iTunes show URL.
#[must_use]
pub fn extract_podcast_id(raw: &str) -> Option<i64> {
    let url = url::Url::parse(raw.trim()).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if host != "podcasts.apple.com" && host != "itunes.apple.com" {
        return None;
    }
    url.path_segments()?.find_map(|segment| {
        let lower = segment.to_ascii_lowercase();
        lower.strip_prefix("id")?.parse::<i64>().ok()
    })
}

async fn lookup_feed_url(base_url: &str, id: i64, allow_private_urls: bool) -> Result<String, String> {
    let lookup_url = format!(
        "{}/lookup?id={id}&entity=podcast",
        base_url.trim().trim_end_matches('/')
    );
    let client = build_client(
        allow_private_urls,
        LOOKUP_TIMEOUT,
        "Mion/0.1 (+https://github.com/rmc8/Mion)",
    )
    .map_err(|err| format!("Failed to create Apple Podcasts lookup client: {err}"))?;
    let response = crate::support::ssrf::validate_outbound_url(&lookup_url, allow_private_urls)
        .await
        .map_err(|_| "Apple Podcasts lookup URL is not allowed.".to_string())?;
    let response = client
        .get(response)
        .send()
        .await
        .map_err(|err| format!("Apple Podcasts lookup failed: {err}"))?;
    if !response.status().is_success() {
        return Err(format!("Apple Podcasts lookup returned HTTP {}", response.status()));
    }
    let bytes = crate::support::http::read_limited_body(response, 1024 * 1024, "Apple Podcasts lookup").await?;
    let parsed: ItunesLookupResponse = serde_json::from_slice(&bytes)
        .map_err(|err| format!("Failed to parse Apple Podcasts lookup response: {err}"))?;
    parsed
        .results
        .into_iter()
        .filter_map(|item| item.feed_url)
        .map(|url| url.trim().to_string())
        .find(|url| !url.is_empty())
        .ok_or_else(|| "No RSS feed was found for this Apple Podcasts show.".to_string())
}

/// Resolves an Apple Podcasts show URL to its `RSS` feed; other URLs fall through to `YouTube`
/// feed resolution.
///
/// # Errors
///
/// Returns a user-facing message when an Apple Podcasts lookup fails or no feed is found.
pub async fn resolve_url(raw_url: &str, allow_private_urls: bool) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if let Some(id) = extract_podcast_id(trimmed) {
        let base_url = laravel::config().section::<Mion>().itunes_api_url.clone();
        return lookup_feed_url(&base_url, id, allow_private_urls).await;
    }
    crate::services::youtube::resolve_feed_url(trimmed, allow_private_urls).await
}

#[cfg(test)]
mod tests {
    use super::extract_podcast_id;

    #[test]
    fn extract_podcast_id_handles_apple_urls() {
        assert_eq!(
            extract_podcast_id("https://podcasts.apple.com/us/podcast/some-show/id1234567890"),
            Some(1_234_567_890)
        );
        assert_eq!(
            extract_podcast_id("https://podcasts.apple.com/jp/podcast/%E7%95%AA%E7%B5%84/id42?i=1000650000"),
            Some(42)
        );
        assert_eq!(extract_podcast_id("https://itunes.apple.com/podcast/id99"), Some(99));
        assert_eq!(extract_podcast_id("https://example.com/feed.xml"), None);
        assert_eq!(extract_podcast_id("https://podcasts.apple.com/us/podcast/show"), None);
    }
}
