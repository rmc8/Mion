use futures_util::StreamExt;
use reqwest::header::{CONTENT_TYPE, LOCATION};

use crate::support::ssrf::{SsrfError, validate_outbound_url};

use super::parse::parse_transcript;
use super::{
    MAX_REDIRECTS, MAX_TRANSCRIPT_BYTES, ParsedTranscript, TRANSCRIPT_FETCH_TIMEOUT, TranscriptError, build_client,
};

/// Fetches and parses a Podcasting 2.0 `podcast:transcript` document.
///
/// # Errors
///
/// Returns an error if the URL is blocked by SSRF protection, the request fails or exceeds
/// `MAX_TRANSCRIPT_BYTES`, or the document cannot be parsed.
pub async fn fetch_transcript(
    raw_url: &str,
    media_type: Option<&str>,
    allow_private: bool,
) -> Result<ParsedTranscript, TranscriptError> {
    let client = build_client(TRANSCRIPT_FETCH_TIMEOUT, allow_private)?;
    let mut current_url = validate_outbound_url(raw_url, allow_private).await?;

    for _ in 0..=MAX_REDIRECTS {
        let response = client
            .get(current_url.clone())
            .send()
            .await
            .map_err(|err| TranscriptError::Request(err.to_string()))?;
        let status = response.status();

        if status.is_redirection() {
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|val| val.to_str().ok())
                .ok_or_else(|| {
                    TranscriptError::Request("transcript redirect is missing a Location header".to_string())
                })?;
            let next_url = current_url
                .join(location)
                .map_err(|err| SsrfError::InvalidUrl(err.to_string()))?;
            current_url = validate_outbound_url(next_url.as_str(), allow_private).await?;
            continue;
        }

        if !status.is_success() {
            return Err(TranscriptError::Http {
                status: status.as_u16(),
                body: String::new(),
            });
        }

        if let Some(len) = response.content_length()
            && usize::try_from(len).is_ok_and(|size| size > MAX_TRANSCRIPT_BYTES)
        {
            return Err(TranscriptError::Parse(format!(
                "transcript exceeds maximum size of {MAX_TRANSCRIPT_BYTES} bytes"
            )));
        }

        let response_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|val| val.to_str().ok())
            .map(ToOwned::to_owned);
        let mut buffer = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|err| TranscriptError::Request(err.to_string()))?;
            if buffer.len().saturating_add(bytes.len()) > MAX_TRANSCRIPT_BYTES {
                return Err(TranscriptError::Parse(format!(
                    "transcript exceeds maximum size of {MAX_TRANSCRIPT_BYTES} bytes"
                )));
            }
            buffer.extend_from_slice(&bytes);
        }

        let body = String::from_utf8_lossy(&buffer);
        let hint = media_type.or(response_type.as_deref());
        return parse_transcript(hint, &body);
    }

    Err(TranscriptError::Request(
        "too many redirects while fetching transcript".to_string(),
    ))
}
