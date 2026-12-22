mod fetch;
mod local;
mod parse;
mod provider;
mod remote;
mod snippet;

use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::support::ssrf::SsrfError;

pub use fetch::fetch_transcript;
pub use local::transcribe_local;
pub use parse::parse_transcript;
pub use provider::{Provider, validate_config};
pub use remote::transcribe_remote;
pub use snippet::{build_snippet, snippet_start_time};

pub(super) const TRANSCRIPT_FETCH_TIMEOUT: Duration = Duration::from_secs(15);
pub(super) const TRANSCRIPTION_REQUEST_TIMEOUT: Duration = Duration::from_secs(600);
pub(super) const LOCAL_TRANSCRIPTION_TIMEOUT: Duration = Duration::from_secs(1800);
pub(super) const MAX_TRANSCRIPT_BYTES: usize = 5 * 1024 * 1024;
pub(super) const MAX_TRANSCRIPTION_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
pub(super) const MAX_REDIRECTS: usize = 5;
pub(super) const MAX_AUDIO_BYTES: usize = 200 * 1024 * 1024;
pub(super) const USER_AGENT: &str = "Mion/0.1 (+https://github.com/mion)";

#[derive(Debug, Error)]
pub enum TranscriptError {
    #[error(transparent)]
    Ssrf(#[from] SsrfError),
    #[error("transcription provider is not configured: {0}")]
    NotConfigured(String),
    #[error("invalid transcription configuration: {0}")]
    InvalidConfig(String),
    #[error("transcription request failed: {0}")]
    Request(String),
    #[error("transcription provider returned HTTP {status}: {body}")]
    Http { status: u16, body: String },
    #[error("failed to parse transcript: {0}")]
    Parse(String),
    #[error("local transcription failed: {0}")]
    Local(String),
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start_time: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_time: Option<f64>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct ParsedTranscript {
    pub content: String,
    pub segments: Vec<TranscriptSegment>,
    pub language: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TranscriptionConfig {
    pub provider: String,
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    pub language: String,
    pub local_binary: String,
    pub local_model: String,
}

pub(super) fn build_client(timeout: Duration, allow_private: bool) -> Result<Client, TranscriptError> {
    crate::support::http::build_client(allow_private, timeout, USER_AGENT)
        .map_err(|err| TranscriptError::Request(err.to_string()))
}
