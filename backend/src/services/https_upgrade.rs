//! Detects when an HTTP feed URL has a working HTTPS counterpart.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use url::Url;

use crate::services::rss::{self, FetchOutcome};

const PROBE_TIMEOUT: Duration = Duration::from_secs(4);
const CACHE_TTL: Duration = Duration::from_hours(24);

type ProbeCache = Mutex<HashMap<String, (Option<String>, Instant)>>;
static PROBE_CACHE: LazyLock<ProbeCache> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Returns the HTTPS variant for an HTTP URL, keeping the path and query intact.
#[must_use]
pub fn https_candidate(raw_url: &str) -> Option<String> {
    let mut url = Url::parse(raw_url.trim()).ok()?;
    if !url.scheme().eq_ignore_ascii_case("http") {
        return None;
    }
    url.set_scheme("https").ok()?;
    Some(url.to_string())
}

/// Probes whether the HTTPS counterpart of an HTTP feed URL serves a valid feed.
///
/// Results are cached for a day so subscription lists do not hammer every host.
pub async fn probe_candidate(http_url: &str, allow_private: bool) -> Option<String> {
    let candidate = https_candidate(http_url)?;
    let cache_key = format!("{}:{allow_private}", http_url.trim());
    {
        let mut cache = PROBE_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        cache.retain(|_, (_, at)| now.duration_since(*at) < CACHE_TTL);
        if let Some((result, _)) = cache.get(&cache_key) {
            return result.clone();
        }
    }

    let result = match tokio::time::timeout(PROBE_TIMEOUT, rss::fetch_feed(&candidate, None, None, allow_private)).await
    {
        Ok(Ok(FetchOutcome::Fetched { .. })) => Some(candidate),
        _ => None,
    };
    PROBE_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(cache_key, (result.clone(), Instant::now()));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_https_candidate_with_path_and_query() {
        assert_eq!(
            https_candidate("http://example.com/feed.xml?token=abc"),
            Some("https://example.com/feed.xml?token=abc".to_string())
        );
        assert_eq!(https_candidate("https://example.com/feed.xml"), None);
        assert_eq!(https_candidate("not a url"), None);
    }
}
