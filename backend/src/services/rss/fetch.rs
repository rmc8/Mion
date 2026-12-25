use futures_util::StreamExt;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, LOCATION};
use reqwest::{Client, StatusCode, redirect};

use crate::support::ssrf::{SsrfError, validate_outbound_url};

use super::{FEED_TIMEOUT, FeedError, FetchOutcome, MAX_FEED_BYTES, MAX_REDIRECTS, USER_AGENT, parse_feed_bytes};

/// Fetches and parses a podcast RSS/Atom feed with SSRF protection, redirect validation,
/// body size limits, and conditional GET headers.
///
/// # Errors
///
/// Returns a `FeedError` if URL validation fails, the request fails or exceeds limits,
/// or the XML cannot be parsed.
pub async fn fetch_feed(
    raw_url: &str,
    etag: Option<&str>,
    last_modified: Option<&str>,
    allow_private: bool,
) -> Result<FetchOutcome, FeedError> {
    let client = Client::builder()
        .timeout(FEED_TIMEOUT)
        .redirect(redirect::Policy::none())
        .user_agent(USER_AGENT)
        .build()
        .map_err(FeedError::ClientBuild)?;

    let mut current_url = validate_outbound_url(raw_url, allow_private).await?;
    let mut moved_to_url: Option<String> = None;

    for _ in 0..=MAX_REDIRECTS {
        let mut request = client.get(current_url.clone());
        if let Some(value) = etag {
            request = request.header(IF_NONE_MATCH, value);
        }
        if let Some(value) = last_modified {
            request = request.header(IF_MODIFIED_SINCE, value);
        }

        let response = request.send().await.map_err(FeedError::Request)?;
        let status = response.status();

        if status == StatusCode::NOT_MODIFIED {
            return Ok(FetchOutcome::NotModified);
        }

        if status.is_redirection() {
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|val| val.to_str().ok())
                .ok_or(FeedError::MissingRedirectLocation)?;
            let next_url = current_url
                .join(location)
                .map_err(|err| SsrfError::InvalidUrl(err.to_string()))?;
            let validated = validate_outbound_url(next_url.as_str(), allow_private).await?;

            if matches!(status, StatusCode::MOVED_PERMANENTLY | StatusCode::PERMANENT_REDIRECT) {
                moved_to_url = Some(validated.to_string());
            }

            current_url = validated;
            continue;
        }

        if !status.is_success() {
            return Err(FeedError::HttpStatus(status.as_u16()));
        }

        let new_etag = response
            .headers()
            .get(ETAG)
            .and_then(|val| val.to_str().ok())
            .map(ToOwned::to_owned);
        let new_last_modified = response
            .headers()
            .get(LAST_MODIFIED)
            .and_then(|val| val.to_str().ok())
            .map(ToOwned::to_owned);

        let body = read_limited_body(response).await?;
        let mut feed = parse_feed_bytes(&body)?;
        let final_url = current_url.to_string();
        feed.website_url = crate::services::site_icon::website(feed.website_url.as_deref(), &final_url);

        return Ok(FetchOutcome::Fetched {
            feed: Box::new(feed),
            final_url: current_url.to_string(),
            moved_to_url,
            etag: new_etag,
            last_modified: new_last_modified,
        });
    }

    Err(FeedError::TooManyRedirects)
}

async fn read_limited_body(response: reqwest::Response) -> Result<Vec<u8>, FeedError> {
    if let Some(len) = response.content_length()
        && usize::try_from(len).is_ok_and(|size| size > MAX_FEED_BYTES)
    {
        return Err(FeedError::ResponseTooLarge);
    }

    let mut buffer = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(FeedError::Request)?;
        if buffer.len().saturating_add(bytes.len()) > MAX_FEED_BYTES {
            return Err(FeedError::ResponseTooLarge);
        }
        buffer.extend_from_slice(&bytes);
    }

    Ok(buffer)
}
