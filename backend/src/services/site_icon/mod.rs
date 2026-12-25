//! Best-effort cover-art discovery from a podcast's website when its feed has no image.
//!
//! Mirrors the rpodder site-icon lookup: same-origin or public hosts only, at most one
//! short page fetch, and a `/favicon.ico` probe as the last resort.

mod html;

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::header::{CONTENT_TYPE, LOCATION};
use reqwest::{Client, Response, redirect};
use url::{Host, Url};

use crate::support::http::{FilteredResolver, read_prefix};
use crate::support::ssrf::{is_blocked_ip, validate_outbound_url};

use html::find_icon;

const PAGE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PAGE_BYTES: usize = 512 * 1024;
const MAX_REDIRECTS: usize = 3;
const SITE_ICON_RETRY: Duration = Duration::from_hours(24);
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";

type IconAttempts = Mutex<HashMap<u64, Instant>>;
static SITE_ICON_TRIED: LazyLock<IconAttempts> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Looks up a cover on the podcast's website at most once a day per podcast.
pub async fn cached_for_podcast(
    podcast_id: u64,
    website: Option<&str>,
    feed_url: &str,
    allow_private: bool,
    force: bool,
) -> Option<String> {
    let website = website?.trim();
    if website.is_empty() {
        return None;
    }
    {
        let mut tried = SITE_ICON_TRIED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        tried.retain(|_, at| now.duration_since(*at) < SITE_ICON_RETRY);
        if !force && tried.contains_key(&podcast_id) {
            return None;
        }
        tried.insert(podcast_id, now);
    }
    discover(website, feed_url, allow_private).await
}

/// Normalizes a feed `<link>` into a website URL without leaking a tokenized feed URL.
///
/// When the feed echoes its own URL (same host and path, ignoring scheme, `www.` and a
/// trailing slash), the site root of the feed URL is used instead.
#[must_use]
pub fn website(link: Option<&str>, feed_url: &str) -> Option<String> {
    let link = link?.trim();
    if link.is_empty() {
        return None;
    }
    if same_resource(link, feed_url) {
        return site_root(feed_url).map(|url| url.to_string());
    }
    let parsed = Url::parse(link).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| parsed.to_string())
}

fn resource_key(raw: &str) -> Option<(String, String)> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    Some((host, url.path().trim_end_matches('/').to_string()))
}

fn same_resource(link: &str, feed_url: &str) -> bool {
    match (resource_key(link), resource_key(feed_url)) {
        (Some(a), Some(b)) => a == b,
        _ => link == feed_url,
    }
}

fn site_root(raw: &str) -> Option<Url> {
    let mut url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return None;
    }
    url.set_path("/");
    url.set_query(None);
    url.set_fragment(None);
    let _ = url.set_username("");
    let _ = url.set_password(None);
    Some(url)
}

/// Whether looking up `website` on behalf of `feed_url` is allowed.
#[must_use]
pub fn lookup_allowed(website: &str, feed_url: &str, allow_private: bool) -> bool {
    let Ok(site) = Url::parse(website) else {
        return false;
    };
    if !matches!(site.scheme(), "http" | "https") || site.host().is_none() {
        return false;
    }
    let origin = |url: &Url| {
        url.host_str()
            .map(|host| (host.to_ascii_lowercase(), url.port_or_known_default()))
    };
    if let Ok(feed) = Url::parse(feed_url)
        && origin(&feed).is_some()
        && origin(&feed) == origin(&site)
    {
        return true;
    }
    if allow_private {
        return true;
    }
    match site.host() {
        Some(Host::Ipv4(ip)) => !is_blocked_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => !is_blocked_ip(IpAddr::V6(ip)),
        Some(Host::Domain(domain)) => {
            let domain = domain.trim_end_matches('.').to_ascii_lowercase();
            domain.contains('.')
                && ![".local", ".lan", ".internal", ".home.arpa", ".localhost"]
                    .iter()
                    .any(|suffix| domain.ends_with(suffix))
        }
        None => false,
    }
}

/// Fetches the website and returns the best declared icon URL, or `/favicon.ico` when
/// none is declared and the site serves an image there.
pub async fn discover(website: &str, feed_url: &str, allow_private: bool) -> Option<String> {
    if !lookup_allowed(website, feed_url, allow_private) {
        return None;
    }
    let site = Url::parse(website).ok()?;
    if let Some((page_url, html)) = fetch_page(site, allow_private).await
        && let Some(icon) = find_icon(&html, &page_url)
    {
        return Some(icon);
    }
    let favicon = Url::parse(website).ok()?.join("/favicon.ico").ok()?;
    is_image(favicon.as_str(), allow_private)
        .await
        .then(|| favicon.to_string())
}

async fn send_following_redirects(client: &Client, mut current: Url, allow_private: bool) -> Option<(Url, Response)> {
    for _ in 0..=MAX_REDIRECTS {
        let response = client.get(current.clone()).send().await.ok()?;
        if response.status().is_redirection() {
            let location = response.headers().get(LOCATION)?.to_str().ok()?;
            let next = current.join(location).ok()?;
            current = validate_outbound_url(next.as_str(), allow_private).await.ok()?;
            continue;
        }
        return Some((current, response));
    }
    None
}

async fn fetch_page(start: Url, allow_private: bool) -> Option<(Url, String)> {
    let client = build_client(allow_private).ok()?;
    let (page_url, response) = send_following_redirects(&client, start, allow_private).await?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = read_limited(response, MAX_PAGE_BYTES).await?;
    Some((page_url, String::from_utf8_lossy(&bytes).into_owned()))
}

async fn is_image(raw_url: &str, allow_private: bool) -> bool {
    let Ok(url) = validate_outbound_url(raw_url, allow_private).await else {
        return false;
    };
    let Ok(client) = build_client(allow_private) else {
        return false;
    };
    let Some((_, response)) = send_following_redirects(&client, url, allow_private).await else {
        return false;
    };
    if !response.status().is_success() {
        return false;
    }
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(';').next().unwrap_or(value).trim().to_ascii_lowercase());
    if content_type.as_deref().is_some_and(|value| value.starts_with("image/")) {
        return true;
    }
    let Ok(prefix) = read_prefix(response, 64, "favicon").await else {
        return false;
    };
    looks_like_image(&prefix)
}

fn build_client(allow_private: bool) -> Result<Client, reqwest::Error> {
    Client::builder()
        .timeout(PAGE_TIMEOUT)
        .redirect(redirect::Policy::none())
        .user_agent(USER_AGENT)
        .dns_resolver(std::sync::Arc::new(FilteredResolver::new(allow_private)))
        .build()
}

async fn read_limited(response: Response, max_bytes: usize) -> Option<Vec<u8>> {
    let mut buffer = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.ok()?;
        if buffer.len().saturating_add(bytes.len()) > max_bytes {
            return None;
        }
        buffer.extend_from_slice(&bytes);
    }
    Some(buffer)
}

fn looks_like_image(prefix: &[u8]) -> bool {
    prefix.starts_with(&[0xFF, 0xD8, 0xFF])
        || prefix.starts_with(b"\x89PNG\r\n\x1a\n")
        || prefix.starts_with(b"GIF87a")
        || prefix.starts_with(b"GIF89a")
        || (prefix.len() >= 12 && &prefix[..4] == b"RIFF" && &prefix[8..12] == b"WEBP")
        || prefix.starts_with(&[0, 0, 1, 0])
        || prefix.starts_with(b"BM")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn website_replaces_a_link_that_echoes_the_feed() {
        let feed = "https://www.capital.it/api/pub/v1/rss/google-assistant/833";
        assert_eq!(website(Some(feed), feed).as_deref(), Some("https://www.capital.it/"));
        assert_eq!(
            website(Some("https://show.example/"), feed).as_deref(),
            Some("https://show.example/")
        );
        assert_eq!(website(None, "https://feeds.megaphone.fm/ABC"), None);
        assert_eq!(website(Some("  "), feed), None);
        assert_eq!(
            website(
                Some("https://private.example/feed.xml?token=secret"),
                "https://private.example/feed.xml?token=secret"
            )
            .as_deref(),
            Some("https://private.example/")
        );
    }

    #[test]
    fn lookups_stay_off_internal_hosts() {
        let feed = "https://www.capital.it/rss/833";
        assert!(lookup_allowed("https://www.capital.it/", feed, false));
        assert!(lookup_allowed("https://show.example.org/", feed, false));
        assert!(lookup_allowed(
            "http://127.0.0.1:8080/",
            "http://127.0.0.1:8080/feed.xml",
            false
        ));
        assert!(!lookup_allowed("http://127.0.0.1/", feed, false));
        assert!(!lookup_allowed("http://192.168.1.1/", feed, false));
        assert!(!lookup_allowed("http://localhost:3005/", feed, false));
        assert!(!lookup_allowed("file:///etc/passwd", feed, false));
    }

    #[test]
    fn detects_image_magic_bytes() {
        assert!(looks_like_image(b"\x89PNG\r\n\x1a\n...."));
        assert!(looks_like_image(&[0xFF, 0xD8, 0xFF, 0x00]));
        assert!(looks_like_image(b"GIF89a"));
        assert!(!looks_like_image(b"<html>"));
    }
}
