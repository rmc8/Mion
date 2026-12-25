use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::json;
use sha1::{Digest, Sha1};
use url::Url;

use crate::config::mion::Mion;
use crate::support::{http, ssrf};

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    feeds: Vec<Feed>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Feed {
    id: Option<u64>,
    title: Option<String>,
    url: Option<String>,
    original_url: Option<String>,
    author: Option<String>,
    description: Option<String>,
    artwork: Option<String>,
    image: Option<String>,
    language: Option<String>,
    #[serde(default)]
    categories: std::collections::HashMap<String, String>,
    episode_count: Option<i64>,
}

pub fn is_configured(mion: &Mion) -> bool {
    !mion.podcastindex_key.trim().is_empty() && !mion.podcastindex_secret.trim().is_empty()
}

fn auth_headers(mion: &Mion, date: u64) -> (String, String, String) {
    let key = mion.podcastindex_key.trim();
    let date_str = date.to_string();
    let mut hasher = Sha1::new();
    hasher.update(format!("{key}{}{date_str}", mion.podcastindex_secret.trim()).as_bytes());
    let auth = hex::encode(hasher.finalize());
    (key.to_string(), date_str, auth)
}

/// Searches Podcast Index by term.
///
/// # Errors
///
/// Returns an error when Podcast Index is not configured, unreachable, or returns invalid data.
pub async fn search(mion: &Mion, term: &str, limit: u64) -> Result<Vec<serde_json::Value>, String> {
    let mut url = endpoint_url(mion, "/search/byterm")?;
    url.query_pairs_mut()
        .append_pair("q", term)
        .append_pair("max", &limit.clamp(1, 50).to_string());
    fetch_feeds(mion, url).await
}

/// Fetches trending podcasts from Podcast Index, optionally filtered by language or category.
///
/// # Errors
///
/// Returns an error when Podcast Index is not configured, unreachable, or returns invalid data.
pub async fn trending(
    mion: &Mion,
    lang: Option<&str>,
    category: Option<&str>,
    limit: u64,
) -> Result<Vec<serde_json::Value>, String> {
    let mut url = endpoint_url(mion, "/podcasts/trending")?;
    url.query_pairs_mut()
        .append_pair("max", &limit.clamp(1, 50).to_string());
    if let Some(lang) = lang.map(str::trim).filter(|value| !value.is_empty()) {
        url.query_pairs_mut().append_pair("lang", lang);
    }
    if let Some(category) = category.map(str::trim).filter(|value| !value.is_empty()) {
        url.query_pairs_mut().append_pair("cat", category);
    }
    fetch_feeds(mion, url).await
}

fn endpoint_url(mion: &Mion, path: &str) -> Result<Url, String> {
    if !is_configured(mion) {
        return Err("Podcast Index API keys are not configured.".to_string());
    }
    let base = mion.podcastindex_api_url.trim().trim_end_matches('/');
    Url::parse(&format!("{base}{path}")).map_err(|err| err.to_string())
}

async fn fetch_feeds(mion: &Mion, url: Url) -> Result<Vec<serde_json::Value>, String> {
    ssrf::validate_outbound_url(url.as_str(), mion.allow_private_urls)
        .await
        .map_err(|err| err.to_string())?;
    let date = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let (key, date_str, auth) = auth_headers(mion, date);
    let client = http::build_client(mion.allow_private_urls, TIMEOUT, USER_AGENT).map_err(|err| err.to_string())?;
    let response = client
        .get(url)
        .header("X-Auth-Key", key)
        .header("X-Auth-Date", date_str)
        .header("Authorization", auth)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        return Err(format!("Podcast Index returned HTTP {}", response.status().as_u16()));
    }
    let bytes = http::read_limited_body(response, MAX_RESPONSE_BYTES, "Podcast Index").await?;
    let parsed: SearchResponse = serde_json::from_slice(&bytes).map_err(|err| err.to_string())?;
    Ok(parsed.feeds.into_iter().filter_map(feed_to_json).collect())
}

fn feed_to_json(feed: Feed) -> Option<serde_json::Value> {
    let rss_url = feed.url.or(feed.original_url)?;
    let title = feed.title.unwrap_or_else(|| "Untitled".to_string());
    let genre = feed.categories.keys().next().cloned();
    Some(json!({
        "id": feed.id,
        "title": title,
        "author": feed.author,
        "rss_url": rss_url,
        "image_url": feed.artwork.or(feed.image),
        "genre": genre,
        "country": null,
        "language": feed.language,
        "description": feed.description,
        "episode_count": feed.episode_count,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_header_is_sha1_of_key_secret_date() {
        let mion = Mion {
            podcastindex_key: "key".to_string(),
            podcastindex_secret: "secret".to_string(),
            ..Mion::default()
        };
        let (key, date, auth) = auth_headers(&mion, 123);
        assert_eq!(key, "key");
        assert_eq!(date, "123");
        let expected = hex::encode(Sha1::digest(b"keysecret123"));
        assert_eq!(auth, expected);
    }
}
