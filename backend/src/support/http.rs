use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Client, ClientBuilder, Response};

use crate::support::ssrf::is_blocked_ip;

/// DNS resolver that drops addresses blocked by the SSRF guard unless private URLs are allowed.
pub struct FilteredResolver {
    allow_private: bool,
}

impl FilteredResolver {
    #[must_use]
    pub fn new(allow_private: bool) -> Self {
        Self { allow_private }
    }
}

impl Resolve for FilteredResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        let allow_private = self.allow_private;
        Box::pin(async move {
            let resolved = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let mut addrs: Vec<SocketAddr> = Vec::new();
            for addr in resolved {
                if allow_private || !is_blocked_ip(addr.ip()) {
                    addrs.push(addr);
                }
            }
            if addrs.is_empty() {
                return Err(Box::<dyn std::error::Error + Send + Sync>::from(
                    "host resolved only to private or blocked addresses",
                ));
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// Returns a client builder that disables automatic redirects and filters blocked DNS answers.
pub fn client_builder(allow_private: bool) -> ClientBuilder {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(Arc::new(FilteredResolver::new(allow_private)))
}

/// Builds an outbound HTTP client with the SSRF-safe resolver, no redirects, timeout, and user agent.
///
/// # Errors
///
/// Returns a `reqwest::Error` when the client cannot be constructed.
pub fn build_client(allow_private: bool, timeout: Duration, user_agent: &str) -> Result<Client, reqwest::Error> {
    client_builder(allow_private)
        .timeout(timeout)
        .user_agent(user_agent)
        .build()
}

/// Reads a response body with a hard byte limit, checking `Content-Length` before streaming.
///
/// # Errors
///
/// Returns an error when the body exceeds `max_bytes` or reading fails.
pub async fn read_limited_body(response: Response, max_bytes: usize, label: &str) -> Result<Vec<u8>, String> {
    if let Some(len) = response.content_length()
        && usize::try_from(len).is_ok_and(|size| size > max_bytes)
    {
        return Err(format!("{label} response exceeds maximum size of {max_bytes} bytes"));
    }
    let mut buffer: Vec<u8> = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|err| format!("{label} response read failed: {err}"))?;
        if buffer.len().saturating_add(bytes.len()) > max_bytes {
            return Err(format!("{label} response exceeds maximum size of {max_bytes} bytes"));
        }
        buffer.extend_from_slice(&bytes);
    }
    Ok(buffer)
}

/// Reads at most `max_bytes` from a response body, stopping early instead of buffering the rest.
///
/// # Errors
///
/// Returns an error when reading the body fails.
pub async fn read_prefix(response: Response, max_bytes: usize, label: &str) -> Result<Vec<u8>, String> {
    let mut buffer: Vec<u8> = Vec::new();
    let mut stream = response.bytes_stream();
    while buffer.len() < max_bytes {
        let Some(chunk) = stream.next().await else {
            break;
        };
        let bytes = chunk.map_err(|err| format!("{label} response read failed: {err}"))?;
        let remaining = max_bytes - buffer.len();
        if bytes.len() > remaining {
            buffer.extend_from_slice(&bytes[..remaining]);
            break;
        }
        buffer.extend_from_slice(&bytes);
    }
    Ok(buffer)
}
