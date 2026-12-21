use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::StreamExt;
use reqwest::Client;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, LOCATION};
use reqwest::multipart::{Form, Part};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::support::ssrf::{SsrfError, validate_outbound_url};

const TRANSCRIPT_FETCH_TIMEOUT: Duration = Duration::from_secs(15);
const TRANSCRIPTION_REQUEST_TIMEOUT: Duration = Duration::from_secs(600);
const LOCAL_TRANSCRIPTION_TIMEOUT: Duration = Duration::from_secs(1800);
const MAX_TRANSCRIPT_BYTES: usize = 5 * 1024 * 1024;
const MAX_TRANSCRIPTION_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const MAX_AUDIO_BYTES: usize = 200 * 1024 * 1024;
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/mion)";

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    OpenAi,
    Groq,
    Google,
    OpenRouter,
    Bifrost,
    OpenCodeGo,
    Ollama,
    Local,
    OpenAiCompatible,
    Deepgram,
    AssemblyAi,
    ElevenLabs,
    Mistral,
    Together,
    Fireworks,
    AzureOpenAi,
}

impl Provider {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        match normalized.as_str() {
            "openai" => Some(Self::OpenAi),
            "groq" => Some(Self::Groq),
            "google" | "gemini" | "google_ai" | "googleai" => Some(Self::Google),
            "openrouter" | "open_router" => Some(Self::OpenRouter),
            "bifrost" => Some(Self::Bifrost),
            "opencodego" | "opencode_go" => Some(Self::OpenCodeGo),
            "ollama" => Some(Self::Ollama),
            "local" | "whisper_cli" | "whisper" => Some(Self::Local),
            "openai_compatible" | "compatible" | "custom" => Some(Self::OpenAiCompatible),
            "deepgram" => Some(Self::Deepgram),
            "assemblyai" | "assembly_ai" => Some(Self::AssemblyAi),
            "elevenlabs" | "eleven_labs" => Some(Self::ElevenLabs),
            "mistral" => Some(Self::Mistral),
            "together" | "together_ai" => Some(Self::Together),
            "fireworks" | "fireworks_ai" => Some(Self::Fireworks),
            "azure_openai" | "azureopenai" | "azure" => Some(Self::AzureOpenAi),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Groq => "groq",
            Self::Google => "google",
            Self::OpenRouter => "openrouter",
            Self::Bifrost => "bifrost",
            Self::OpenCodeGo => "opencodego",
            Self::Ollama => "ollama",
            Self::Local => "local",
            Self::OpenAiCompatible => "openai_compatible",
            Self::Deepgram => "deepgram",
            Self::AssemblyAi => "assemblyai",
            Self::ElevenLabs => "elevenlabs",
            Self::Mistral => "mistral",
            Self::Together => "together",
            Self::Fireworks => "fireworks",
            Self::AzureOpenAi => "azure_openai",
        }
    }

    #[must_use]
    pub fn default_base(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Groq => "https://api.groq.com/openai/v1",
            Self::Google => "https://generativelanguage.googleapis.com",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Deepgram => "https://api.deepgram.com/v1",
            Self::AssemblyAi => "https://api.assemblyai.com/v2",
            Self::ElevenLabs => "https://api.elevenlabs.io/v1",
            Self::Mistral => "https://api.mistral.ai/v1",
            Self::Together => "https://api.together.xyz/v1",
            Self::Fireworks => "https://api.fireworks.ai/inference/v1",
            Self::Ollama => "http://localhost:11434/v1",
            Self::Bifrost | Self::OpenCodeGo | Self::OpenAiCompatible | Self::AzureOpenAi | Self::Local => "",
        }
    }

    #[must_use]
    pub fn default_model(self) -> &'static str {
        match self {
            Self::OpenAi | Self::Bifrost | Self::OpenCodeGo | Self::OpenAiCompatible => "whisper-1",
            Self::Groq => "whisper-large-v3-turbo",
            Self::Google => "gemini-2.5-flash",
            Self::OpenRouter => "openai/whisper-large-v3",
            Self::Ollama => "whisper",
            Self::Local => "",
            Self::Deepgram => "nova-3",
            Self::AssemblyAi => "",
            Self::ElevenLabs => "scribe_v1",
            Self::Mistral => "voxtral-mini-latest",
            Self::Together => "openai/whisper-large-v3",
            Self::Fireworks => "whisper-v3",
            Self::AzureOpenAi => "whisper",
        }
    }

    #[must_use]
    pub fn requires_api_key(self) -> bool {
        !matches!(
            self,
            Self::Bifrost | Self::OpenCodeGo | Self::Ollama | Self::OpenAiCompatible | Self::Local
        )
    }

    #[must_use]
    pub fn requires_base_url(self) -> bool {
        matches!(
            self,
            Self::Bifrost | Self::OpenCodeGo | Self::OpenAiCompatible | Self::AzureOpenAi
        )
    }
}

fn build_client(timeout: Duration, allow_private: bool) -> Result<Client, TranscriptError> {
    crate::support::http::build_client(allow_private, timeout, USER_AGENT)
        .map_err(|err| TranscriptError::Request(err.to_string()))
}

fn smoke_check_config(provider: Provider, config: &TranscriptionConfig) -> Result<(), TranscriptError> {
    if provider.requires_api_key() && config.api_key.trim().is_empty() {
        return Err(TranscriptError::NotConfigured(format!(
            "{} requires an API key.",
            provider.as_str()
        )));
    }
    if provider.requires_base_url() && config.base_url.trim().is_empty() {
        return Err(TranscriptError::NotConfigured(format!(
            "{} requires a base URL.",
            provider.as_str()
        )));
    }
    if provider == Provider::Local && config.local_model.trim().is_empty() {
        return Err(TranscriptError::NotConfigured(
            "Local transcription requires a model path.".to_string(),
        ));
    }
    Ok(())
}

/// Validates that the stored provider settings are sufficient to attempt transcription.
///
/// # Errors
///
/// Returns an error if the provider name is unknown or required credentials are missing.
pub fn validate_config(config: &TranscriptionConfig) -> Result<Provider, TranscriptError> {
    let provider = Provider::parse(&config.provider)
        .ok_or_else(|| TranscriptError::NotConfigured(format!("Unknown provider: {}", config.provider)))?;
    smoke_check_config(provider, config)?;
    Ok(provider)
}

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

/// Transcribes audio bytes by calling a remote STT provider.
///
/// # Errors
///
/// Returns an error when configuration is incomplete, the provider request fails, or the
/// response cannot be parsed.
pub async fn transcribe_remote(
    config: &TranscriptionConfig,
    bytes: &[u8],
    filename: &str,
    mime: &str,
    allow_private: bool,
) -> Result<ParsedTranscript, TranscriptError> {
    let provider = validate_config(config)?;
    if provider == Provider::Local {
        return Err(TranscriptError::InvalidConfig(
            "local transcription does not use the remote transcription API".to_string(),
        ));
    }
    if bytes.len() > MAX_AUDIO_BYTES {
        return Err(TranscriptError::InvalidConfig(format!(
            "audio file exceeds maximum transcription size of {} MB",
            MAX_AUDIO_BYTES / (1024 * 1024)
        )));
    }

    match provider {
        Provider::Google => transcribe_google(config, bytes, mime, allow_private).await,
        Provider::OpenRouter => transcribe_openrouter(config, bytes, filename, mime, allow_private).await,
        Provider::Deepgram => transcribe_deepgram(config, bytes, mime, allow_private).await,
        Provider::AssemblyAi => transcribe_assemblyai(config, bytes, mime, allow_private).await,
        Provider::ElevenLabs => transcribe_elevenlabs(config, bytes, filename, mime, allow_private).await,
        _ => transcribe_openai_compatible(provider, config, bytes, filename, mime, allow_private).await,
    }
}

fn endpoint(base: &str, default_base: &str, path: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    let root = if trimmed.is_empty() {
        default_base.trim_end_matches('/')
    } else {
        trimmed
    };
    if path == "/audio/transcriptions" && root.ends_with("/audio/transcriptions") {
        return root.to_string();
    }
    format!("{root}{path}")
}

fn model_or_default(provider: Provider, config: &TranscriptionConfig) -> &str {
    let configured = config.model.trim();
    if configured.is_empty() {
        provider.default_model()
    } else {
        configured
    }
}

fn language_option(config: &TranscriptionConfig) -> Option<String> {
    let trimmed = config.language.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn extension_from_name(filename: &str) -> Option<String> {
    let path = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let (_, ext) = path.rsplit_once('.')?;
    let ext = ext.trim().to_ascii_lowercase();
    if ext.is_empty() || ext.len() > 8 || !ext.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        None
    } else {
        Some(ext)
    }
}

fn audio_format(mime: &str, filename: &str) -> String {
    let mime = mime.split(';').next().unwrap_or(mime).trim().to_ascii_lowercase();
    match mime.as_str() {
        "audio/mpeg" | "audio/mp3" => return "mp3".to_string(),
        "audio/wav" | "audio/x-wav" | "audio/wave" => return "wav".to_string(),
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => return "m4a".to_string(),
        "audio/ogg" | "application/ogg" => return "ogg".to_string(),
        "audio/webm" => return "webm".to_string(),
        "audio/flac" | "audio/x-flac" => return "flac".to_string(),
        "audio/aac" => return "aac".to_string(),
        _ => {}
    }
    extension_from_name(filename).unwrap_or_else(|| "mp3".to_string())
}

async fn transcribe_openai_compatible(
    provider: Provider,
    config: &TranscriptionConfig,
    bytes: &[u8],
    filename: &str,
    mime: &str,
    allow_private: bool,
) -> Result<ParsedTranscript, TranscriptError> {
    let key = config.api_key.trim();
    let model = model_or_default(provider, config);
    let url = if provider == Provider::AzureOpenAi {
        let root = config.base_url.trim().trim_end_matches('/');
        format!("{root}/openai/deployments/{model}/audio/transcriptions?api-version=2024-06-01")
    } else {
        endpoint(&config.base_url, provider.default_base(), "/audio/transcriptions")
    };
    validate_outbound_url(&url, allow_private).await?;
    let client = build_client(TRANSCRIPTION_REQUEST_TIMEOUT, allow_private)?;

    let part = Part::bytes(bytes.to_vec())
        .file_name(filename.to_string())
        .mime_str(mime)
        .map_err(|err| TranscriptError::Request(err.to_string()))?;
    let mut form = Form::new()
        .part("file", part)
        .text("model", model.to_string())
        .text("response_format", "verbose_json");
    if let Some(language) = language_option(config) {
        form = form.text("language", language);
    }

    let mut request = client.post(&url).multipart(form);
    if !key.is_empty() {
        if provider == Provider::AzureOpenAi {
            request = request.header("api-key", key);
        } else {
            request = request.bearer_auth(key);
        }
    }

    let body = send_for_text(request).await?;
    parse_transcript(Some("application/json"), &body)
}

async fn transcribe_google(
    config: &TranscriptionConfig,
    bytes: &[u8],
    mime: &str,
    allow_private: bool,
) -> Result<ParsedTranscript, TranscriptError> {
    let provider = Provider::Google;
    let key = config.api_key.trim();
    let model = model_or_default(provider, config);
    let root = {
        let trimmed = config.base_url.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            provider.default_base()
        } else {
            trimmed
        }
    };
    let prefix = if root.ends_with("/v1beta") {
        root.to_string()
    } else {
        format!("{root}/v1beta")
    };
    let url = format!("{prefix}/models/{model}:generateContent");
    validate_outbound_url(&url, allow_private).await?;

    let prompt = match language_option(config) {
        Some(language) => {
            format!("Transcribe this audio accurately in language '{language}'. Return only the transcript text.")
        }
        None => "Transcribe this audio accurately. Return only the transcript text.".to_string(),
    };
    let payload = json!({
        "contents": [{
            "parts": [
                { "inline_data": { "mime_type": mime, "data": BASE64.encode(bytes) } },
                { "text": prompt }
            ]
        }]
    });
    let client = build_client(TRANSCRIPTION_REQUEST_TIMEOUT, allow_private)?;
    let request = client.post(&url).header("x-goog-api-key", key).json(&payload);
    let body = send_for_text(request).await?;
    let value: Value = serde_json::from_str(&body).map_err(|err| TranscriptError::Parse(err.to_string()))?;
    let text = value["candidates"]
        .as_array()
        .and_then(|candidates| candidates.first())
        .and_then(|candidate| candidate["content"]["parts"].as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    finish_transcript(text, Vec::new(), language_option(config))
}

async fn transcribe_openrouter(
    config: &TranscriptionConfig,
    bytes: &[u8],
    filename: &str,
    mime: &str,
    allow_private: bool,
) -> Result<ParsedTranscript, TranscriptError> {
    let provider = Provider::OpenRouter;
    let key = config.api_key.trim();
    let model = model_or_default(provider, config);
    let url = endpoint(&config.base_url, provider.default_base(), "/audio/transcriptions");
    validate_outbound_url(&url, allow_private).await?;
    let payload = json!({
        "model": model,
        "input_audio": {
            "data": BASE64.encode(bytes),
            "format": audio_format(mime, filename)
        }
    });
    let client = build_client(TRANSCRIPTION_REQUEST_TIMEOUT, allow_private)?;
    let request = client.post(&url).bearer_auth(key).json(&payload);
    let body = send_for_text(request).await?;
    parse_transcript(Some("application/json"), &body)
}

async fn transcribe_deepgram(
    config: &TranscriptionConfig,
    bytes: &[u8],
    mime: &str,
    allow_private: bool,
) -> Result<ParsedTranscript, TranscriptError> {
    let provider = Provider::Deepgram;
    let key = config.api_key.trim();
    let model = model_or_default(provider, config);
    let mut path = format!("/listen?model={model}&smart_format=true");
    if let Some(language) = language_option(config) {
        path.push_str("&language=");
        path.push_str(&language);
    }
    let url = endpoint(&config.base_url, provider.default_base(), &path);
    validate_outbound_url(&url, allow_private).await?;
    let client = build_client(TRANSCRIPTION_REQUEST_TIMEOUT, allow_private)?;
    let request = client
        .post(&url)
        .header(AUTHORIZATION, format!("Token {key}"))
        .header(CONTENT_TYPE, mime)
        .body(bytes.to_vec());
    let body = send_for_text(request).await?;
    let value: Value = serde_json::from_str(&body).map_err(|err| TranscriptError::Parse(err.to_string()))?;
    let alternative = &value["results"]["channels"][0]["alternatives"][0];
    let text = alternative["transcript"].as_str().unwrap_or("").to_string();
    let mut segments = Vec::new();
    if let Some(paragraphs) = alternative["paragraphs"]["paragraphs"].as_array() {
        for paragraph in paragraphs {
            if let Some(sentences) = paragraph["sentences"].as_array() {
                for sentence in sentences {
                    if let (Some(start), Some(end), Some(text)) = (
                        sentence["start"].as_f64(),
                        sentence["end"].as_f64(),
                        sentence["text"].as_str(),
                    ) {
                        push_segment(&mut segments, start, Some(end), text);
                    }
                }
            }
        }
    }
    let language = value["results"]["channels"][0]["detected_language"]
        .as_str()
        .map(ToOwned::to_owned)
        .or_else(|| language_option(config));
    finish_transcript(text, segments, language)
}

async fn transcribe_assemblyai(
    config: &TranscriptionConfig,
    bytes: &[u8],
    mime: &str,
    allow_private: bool,
) -> Result<ParsedTranscript, TranscriptError> {
    let provider = Provider::AssemblyAi;
    let key = config.api_key.trim();
    let base = {
        let trimmed = config.base_url.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            provider.default_base()
        } else {
            trimmed
        }
    };
    let upload_endpoint = format!("{base}/upload");
    validate_outbound_url(&upload_endpoint, allow_private).await?;
    let client = build_client(TRANSCRIPTION_REQUEST_TIMEOUT, allow_private)?;
    let upload_body = send_for_text(
        client
            .post(&upload_endpoint)
            .header(AUTHORIZATION, key)
            .header(CONTENT_TYPE, mime)
            .body(bytes.to_vec()),
    )
    .await?;
    let upload_value: Value =
        serde_json::from_str(&upload_body).map_err(|err| TranscriptError::Parse(err.to_string()))?;
    let uploaded_url = upload_value["upload_url"]
        .as_str()
        .ok_or_else(|| TranscriptError::Parse("AssemblyAI upload response is missing upload_url".to_string()))?;

    let mut payload = json!({ "audio_url": uploaded_url });
    match language_option(config) {
        Some(language) => payload["language_code"] = json!(language),
        None => payload["language_detection"] = json!(true),
    }
    let create_url = format!("{base}/transcript");
    let create_body = send_for_text(client.post(&create_url).header(AUTHORIZATION, key).json(&payload)).await?;
    let create_value: Value =
        serde_json::from_str(&create_body).map_err(|err| TranscriptError::Parse(err.to_string()))?;
    let transcript_id = create_value["id"]
        .as_str()
        .ok_or_else(|| TranscriptError::Parse("AssemblyAI response is missing transcript id".to_string()))?;

    let poll_url = format!("{base}/transcript/{transcript_id}");
    validate_outbound_url(&poll_url, allow_private).await?;
    for _ in 0..200 {
        let poll_body = send_for_text(client.get(&poll_url).header(AUTHORIZATION, key)).await?;
        let value: Value = serde_json::from_str(&poll_body).map_err(|err| TranscriptError::Parse(err.to_string()))?;
        match value["status"].as_str() {
            Some("completed") => {
                let text = value["text"].as_str().unwrap_or("").to_string();
                let mut segments = Vec::new();
                if let Some(words) = value["words"].as_array() {
                    let timed: Vec<(String, f64, Option<f64>)> = words
                        .iter()
                        .filter_map(|word| {
                            let text = word["text"].as_str()?.trim();
                            if text.is_empty() {
                                return None;
                            }
                            let start = word["start"].as_f64()? / 1000.0;
                            let end = word["end"].as_f64().map(|value| value / 1000.0);
                            Some((text.to_string(), start, end))
                        })
                        .collect();
                    segments = group_timed_words(&timed);
                }
                let language = value["language_code"]
                    .as_str()
                    .map(ToOwned::to_owned)
                    .or_else(|| language_option(config));
                return finish_transcript(text, segments, language);
            }
            Some("error") => {
                let message = value["error"].as_str().unwrap_or("AssemblyAI transcription failed");
                return Err(TranscriptError::Parse(message.to_string()));
            }
            _ => tokio::time::sleep(Duration::from_secs(3)).await,
        }
    }
    Err(TranscriptError::Request(
        "AssemblyAI transcription timed out".to_string(),
    ))
}

async fn transcribe_elevenlabs(
    config: &TranscriptionConfig,
    bytes: &[u8],
    filename: &str,
    mime: &str,
    allow_private: bool,
) -> Result<ParsedTranscript, TranscriptError> {
    let provider = Provider::ElevenLabs;
    let key = config.api_key.trim();
    let model = model_or_default(provider, config);
    let url = endpoint(&config.base_url, provider.default_base(), "/speech-to-text");
    validate_outbound_url(&url, allow_private).await?;
    let part = Part::bytes(bytes.to_vec())
        .file_name(filename.to_string())
        .mime_str(mime)
        .map_err(|err| TranscriptError::Request(err.to_string()))?;
    let mut form = Form::new().part("file", part).text("model_id", model.to_string());
    if let Some(language) = language_option(config) {
        form = form.text("language_code", language);
    }
    let client = build_client(TRANSCRIPTION_REQUEST_TIMEOUT, allow_private)?;
    let body = send_for_text(client.post(&url).header("xi-api-key", key).multipart(form)).await?;
    let value: Value = serde_json::from_str(&body).map_err(|err| TranscriptError::Parse(err.to_string()))?;
    let text = value["text"].as_str().unwrap_or("").to_string();
    let mut segments = Vec::new();
    if let Some(words) = value["words"].as_array() {
        let timed: Vec<(String, f64, Option<f64>)> = words
            .iter()
            .filter_map(|word| {
                let kind = word["type"].as_str().unwrap_or("word");
                if kind != "word" {
                    return None;
                }
                let text = word["text"].as_str()?.trim();
                if text.is_empty() {
                    return None;
                }
                let start = word["start"].as_f64()?;
                let end = word["end"].as_f64();
                Some((text.to_string(), start, end))
            })
            .collect();
        segments = group_timed_words(&timed);
    }
    let language = value["language_code"]
        .as_str()
        .map(ToOwned::to_owned)
        .or_else(|| language_option(config));
    finish_transcript(text, segments, language)
}

fn push_segment(segments: &mut Vec<TranscriptSegment>, start: f64, end: Option<f64>, text: &str) {
    let trimmed = text.trim();
    if trimmed.is_empty() || !start.is_finite() || start < 0.0 {
        return;
    }
    let end = end.filter(|value| value.is_finite() && *value >= start);
    segments.push(TranscriptSegment {
        start_time: start,
        end_time: end,
        text: trimmed.to_string(),
    });
}

fn finish_transcript(
    text: String,
    segments: Vec<TranscriptSegment>,
    language: Option<String>,
) -> Result<ParsedTranscript, TranscriptError> {
    let mut segments = segments;
    let content = if segments.is_empty() {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return Err(TranscriptError::Parse("transcript text is empty".to_string()));
        }
        segments.push(TranscriptSegment {
            start_time: 0.0,
            end_time: None,
            text: trimmed.clone(),
        });
        trimmed
    } else {
        segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(ParsedTranscript {
        content,
        segments,
        language,
    })
}

fn flush_word_group(segments: &mut Vec<TranscriptSegment>, group: &mut Option<(f64, Option<f64>, Vec<String>)>) {
    if let Some((start, end, texts)) = group.take() {
        push_segment(segments, start, end, &texts.join(" "));
    }
}

fn group_timed_words(words: &[(String, f64, Option<f64>)]) -> Vec<TranscriptSegment> {
    const GROUP_SECONDS: f64 = 8.0;
    let mut segments = Vec::new();
    let mut group: Option<(f64, Option<f64>, Vec<String>)> = None;

    for (word, start, end) in words {
        if !start.is_finite() || *start < 0.0 {
            continue;
        }
        let end = end.filter(|value| value.is_finite());
        let should_flush = group
            .as_ref()
            .is_some_and(|(group_start, _, _)| start - group_start >= GROUP_SECONDS);
        if should_flush {
            flush_word_group(&mut segments, &mut group);
        }
        match group.as_mut() {
            Some((_, group_end, texts)) => {
                texts.push(word.clone());
                if let Some(value) = end {
                    *group_end = Some(group_end.map_or(value, |prev| prev.max(value)));
                }
            }
            None => group = Some((*start, end, vec![word.clone()])),
        }
    }
    flush_word_group(&mut segments, &mut group);
    segments
}

async fn send_for_text(request: reqwest::RequestBuilder) -> Result<String, TranscriptError> {
    let response = request
        .send()
        .await
        .map_err(|err| TranscriptError::Request(err.to_string()))?;
    let status = response.status();
    let bytes =
        crate::support::http::read_limited_body(response, MAX_TRANSCRIPTION_RESPONSE_BYTES, "Transcription provider")
            .await
            .map_err(TranscriptError::Request)?;
    let body = String::from_utf8_lossy(&bytes).into_owned();
    if !status.is_success() {
        let excerpt: String = body.chars().take(500).collect();
        return Err(TranscriptError::Http {
            status: status.as_u16(),
            body: excerpt,
        });
    }
    Ok(body)
}

fn local_language(config: &TranscriptionConfig) -> &str {
    let trimmed = config.language.trim();
    if trimmed.is_empty() { "auto" } else { trimmed }
}

/// Runs a local `whisper-cli` binary against an audio file and parses the generated SRT.
///
/// # Errors
///
/// Returns an error if the model path is missing, the process cannot start, exits non-zero,
/// times out, or its output cannot be read or parsed.
pub async fn transcribe_local(
    config: &TranscriptionConfig,
    audio_path: &Path,
) -> Result<ParsedTranscript, TranscriptError> {
    validate_config(config)?;
    let binary = {
        let trimmed = config.local_binary.trim();
        if trimmed.is_empty() { "whisper-cli" } else { trimmed }
    };
    let model = config.local_model.trim();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |value| value.as_nanos());
    let out_dir = std::env::temp_dir().join(format!("mion-whisper-{}-{stamp}", std::process::id()));
    tokio::fs::create_dir_all(&out_dir).await?;

    let result = run_local_whisper(config, binary, model, audio_path, &out_dir).await;
    let _ = tokio::fs::remove_dir_all(&out_dir).await;
    result
}

async fn run_local_whisper(
    config: &TranscriptionConfig,
    binary: &str,
    model: &str,
    audio_path: &Path,
    out_dir: &Path,
) -> Result<ParsedTranscript, TranscriptError> {
    let prefix = out_dir.join("transcript");
    let mut command = tokio::process::Command::new(binary);
    command
        .arg("-m")
        .arg(model)
        .arg("-f")
        .arg(audio_path)
        .arg("-osrt")
        .arg("-of")
        .arg(&prefix)
        .arg("-l")
        .arg(local_language(config))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output = tokio::time::timeout(LOCAL_TRANSCRIPTION_TIMEOUT, command.output())
        .await
        .map_err(|_| TranscriptError::Local("local transcription timed out".to_string()))?
        .map_err(|err| TranscriptError::Local(err.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let lines: Vec<&str> = stderr.lines().rev().take(5).collect();
        let excerpt = lines.into_iter().rev().collect::<Vec<_>>().join("\n");
        return Err(TranscriptError::Local(format!(
            "whisper-cli exited with {}: {excerpt}",
            output.status
        )));
    }

    let srt_path = prefix.with_extension("srt");
    let body = tokio::fs::read_to_string(&srt_path).await.map_err(|err| {
        TranscriptError::Local(format!(
            "failed to read whisper-cli output {}: {err}",
            srt_path.display()
        ))
    })?;
    let mut parsed = parse_transcript(Some("application/x-subrip"), &body)?;
    if parsed.language.is_none() {
        parsed.language = language_option(config);
    }
    Ok(parsed)
}

/// Parses Podcasting 2.0 JSON, WebVTT, SRT, or plain-text transcripts.
///
/// # Errors
///
/// Returns `TranscriptError::Parse` when the document is empty or malformed.
pub fn parse_transcript(hint: Option<&str>, body: &str) -> Result<ParsedTranscript, TranscriptError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(TranscriptError::Parse("transcript is empty".to_string()));
    }
    let hint_lower = hint.unwrap_or("").to_ascii_lowercase();
    let looks_json = trimmed.starts_with('{') || trimmed.starts_with('[');
    if hint_lower.contains("json") || looks_json {
        return parse_json_transcript(trimmed);
    }
    if trimmed.starts_with("WEBVTT")
        || hint_lower.contains("vtt")
        || hint_lower.contains("srt")
        || hint_lower.contains("subrip")
    {
        return cue_transcript(trimmed, None);
    }
    if trimmed.contains("-->") {
        return cue_transcript(trimmed, None);
    }
    Ok(ParsedTranscript {
        content: trimmed.to_string(),
        segments: vec![TranscriptSegment {
            start_time: 0.0,
            end_time: None,
            text: trimmed.to_string(),
        }],
        language: None,
    })
}

fn parse_json_transcript(body: &str) -> Result<ParsedTranscript, TranscriptError> {
    let value: Value = serde_json::from_str(body).map_err(|err| TranscriptError::Parse(err.to_string()))?;
    let (text_value, segment_values, language) = match &value {
        Value::Array(items) => (None, Some(items.as_slice()), None),
        Value::Object(obj) => (
            obj.get("text").and_then(Value::as_str).map(ToOwned::to_owned),
            obj.get("segments").and_then(Value::as_array).map(Vec::as_slice),
            obj.get("language")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .or_else(|| obj.get("language_code").and_then(Value::as_str).map(ToOwned::to_owned)),
        ),
        _ => {
            return Err(TranscriptError::Parse(
                "transcript JSON must be an object or array".to_string(),
            ));
        }
    };

    let mut segments = Vec::new();
    if let Some(items) = segment_values {
        for item in items {
            let text = item.get("text").and_then(Value::as_str).unwrap_or("").trim();
            if text.is_empty() {
                continue;
            }
            let start = item
                .get("startTime")
                .or_else(|| item.get("start_time"))
                .or_else(|| item.get("start"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let end = item
                .get("endTime")
                .or_else(|| item.get("end_time"))
                .or_else(|| item.get("end"))
                .and_then(Value::as_f64);
            push_segment(&mut segments, start, end, text);
        }
    }

    let text_fallback = text_value.unwrap_or_default().trim().to_string();
    let content = if segments.is_empty() {
        text_fallback
    } else {
        segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    if content.trim().is_empty() {
        return Err(TranscriptError::Parse("transcript text is empty".to_string()));
    }
    if segments.is_empty() {
        segments.push(TranscriptSegment {
            start_time: 0.0,
            end_time: None,
            text: content.clone(),
        });
    }
    Ok(ParsedTranscript {
        content,
        segments,
        language,
    })
}

fn cue_transcript(body: &str, language: Option<String>) -> Result<ParsedTranscript, TranscriptError> {
    let mut segments = Vec::new();
    let mut current: Option<(f64, Option<f64>, Vec<String>)> = None;

    for raw in body.lines() {
        let line = raw.trim_end_matches('\r').trim();
        if let Some((left, rest)) = line.split_once("-->") {
            flush_cue(&mut segments, &mut current);
            let Some(start) = parse_timestamp(left) else {
                continue;
            };
            let end = rest.split_whitespace().next().and_then(parse_timestamp);
            current = Some((start, end, Vec::new()));
        } else if line.is_empty() {
            flush_cue(&mut segments, &mut current);
        } else if let Some((_, _, lines)) = current.as_mut() {
            let cleaned = strip_cue_tags(line);
            if !cleaned.is_empty() {
                lines.push(cleaned);
            }
        }
    }
    flush_cue(&mut segments, &mut current);

    if segments.is_empty() {
        let trimmed = body.trim();
        if trimmed.is_empty() {
            return Err(TranscriptError::Parse("transcript is empty".to_string()));
        }
        return Ok(ParsedTranscript {
            content: trimmed.to_string(),
            segments: vec![TranscriptSegment {
                start_time: 0.0,
                end_time: None,
                text: trimmed.to_string(),
            }],
            language,
        });
    }

    let content = segments
        .iter()
        .map(|segment| segment.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(ParsedTranscript {
        content,
        segments,
        language,
    })
}

fn flush_cue(segments: &mut Vec<TranscriptSegment>, current: &mut Option<(f64, Option<f64>, Vec<String>)>) {
    if let Some((start, end, lines)) = current.take() {
        let text = lines.join(" ");
        push_segment(segments, start, end, &text);
    }
}

fn strip_cue_tags(line: &str) -> String {
    let mut result = String::with_capacity(line.len());
    let mut in_tag = false;
    for ch in line.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => result.push(ch),
            _ => {}
        }
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_timestamp(raw: &str) -> Option<f64> {
    let token = raw.split_whitespace().next()?;
    let normalized = token.replace(',', ".");
    let parts: Vec<&str> = normalized.split(':').collect();
    let value = match parts.as_slice() {
        [seconds] => seconds.parse::<f64>().ok()?,
        [minutes, seconds] => minutes.parse::<f64>().ok()? * 60.0 + seconds.parse::<f64>().ok()?,
        [hours, minutes, seconds] => {
            hours.parse::<f64>().ok()? * 3600.0 + minutes.parse::<f64>().ok()? * 60.0 + seconds.parse::<f64>().ok()?
        }
        _ => return None,
    };
    (value.is_finite() && value >= 0.0).then_some(value)
}

/// Builds a short context snippet around the first case-insensitive occurrence of `needle`.
#[must_use]
pub fn build_snippet(content: &str, needle: &str, context_chars: usize) -> String {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    let (start_char, match_chars) = crate::support::text::char_match_window(trimmed, needle)
        .map_or((0, 0), |(start, matched)| {
            (start.saturating_sub(context_chars), matched)
        });
    let end_char = (start_char + match_chars + context_chars * 2).min(chars.len());
    let snippet: String = chars[start_char..end_char].iter().collect();
    let prefix = if start_char > 0 { "…" } else { "" };
    let suffix = if end_char < chars.len() { "…" } else { "" };
    format!("{prefix}{snippet}{suffix}")
}

/// Returns the start time of the first segment containing `needle`, falling back to the first segment.
#[must_use]
pub fn snippet_start_time(segments: &[TranscriptSegment], needle: &str) -> f64 {
    let needle_lower = needle.trim().to_lowercase();
    if !needle_lower.is_empty()
        && let Some(segment) = segments
            .iter()
            .find(|segment| segment.text.to_lowercase().contains(&needle_lower))
    {
        return segment.start_time;
    }
    segments.first().map_or(0.0, |segment| segment.start_time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_vtt_should_extract_segments_and_strip_tags() {
        let vtt = "WEBVTT\n\n00:00:01.000 --> 00:00:04.500\nHello <c>world</c>\n\n00:01:02.250 --> 00:01:05.000\nSecond line\n";
        let parsed = parse_transcript(Some("text/vtt"), vtt).unwrap();
        assert_eq!(parsed.segments.len(), 2);
        assert!((parsed.segments[0].start_time - 1.0).abs() < 1e-6);
        assert_eq!(parsed.segments[0].end_time, Some(4.5));
        assert_eq!(parsed.segments[0].text, "Hello world");
        assert!((parsed.segments[1].start_time - 62.25).abs() < 1e-6);
        assert_eq!(parsed.content, "Hello world\nSecond line");
    }

    #[test]
    fn parse_srt_should_handle_comma_fractions() {
        let srt = "1\n00:00:02,500 --> 00:00:05,000\nFirst cue\n\n2\n00:00:06,000 --> 00:00:09,250\nSecond cue\n";
        let parsed = parse_transcript(Some("application/x-subrip"), srt).unwrap();
        assert_eq!(parsed.segments.len(), 2);
        assert!((parsed.segments[0].start_time - 2.5).abs() < 1e-6);
        assert_eq!(parsed.segments[0].end_time, Some(5.0));
        assert_eq!(parsed.content, "First cue\nSecond cue");
    }

    #[test]
    fn parse_podcasting_json_should_read_camel_case_times() {
        let body = r#"{"version":"1.0.0","segments":[{"startTime":1.5,"endTime":3.0,"text":"Hello"},{"startTime":4.0,"endTime":6.0,"text":"World"}]}"#;
        let parsed = parse_transcript(Some("application/json"), body).unwrap();
        assert_eq!(parsed.segments.len(), 2);
        assert!((parsed.segments[1].start_time - 4.0).abs() < 1e-6);
        assert_eq!(parsed.content, "Hello\nWorld");
    }

    #[test]
    fn parse_openai_verbose_json_should_read_start_end() {
        let body = r#"{"task":"transcribe","language":"japanese","text":"こんにちは世界","segments":[{"id":0,"start":0.0,"end":2.5,"text":"こんにちは"},{"id":1,"start":2.5,"end":5.0,"text":"世界"}]}"#;
        let parsed = parse_transcript(Some("application/json"), body).unwrap();
        assert_eq!(parsed.segments.len(), 2);
        assert_eq!(parsed.language.as_deref(), Some("japanese"));
        assert_eq!(parsed.content, "こんにちは\n世界");
    }

    #[test]
    fn parse_plain_text_should_become_single_segment() {
        let parsed = parse_transcript(None, "  just text  ").unwrap();
        assert_eq!(parsed.segments.len(), 1);
        assert_eq!(parsed.segments[0].start_time, 0.0);
        assert_eq!(parsed.content, "just text");
    }

    #[test]
    fn parse_empty_transcript_should_fail() {
        assert!(parse_transcript(None, "   ").is_err());
    }

    #[test]
    fn provider_parse_should_accept_required_providers() {
        assert_eq!(Provider::parse("OpenAI"), Some(Provider::OpenAi));
        assert_eq!(Provider::parse("groq"), Some(Provider::Groq));
        assert_eq!(Provider::parse("google"), Some(Provider::Google));
        assert_eq!(Provider::parse("openrouter"), Some(Provider::OpenRouter));
        assert_eq!(Provider::parse("bifrost"), Some(Provider::Bifrost));
        assert_eq!(Provider::parse("opencodego"), Some(Provider::OpenCodeGo));
        assert_eq!(Provider::parse("openai-compatible"), Some(Provider::OpenAiCompatible));
        assert_eq!(Provider::parse("ollama"), Some(Provider::Ollama));
        assert_eq!(Provider::parse("local"), Some(Provider::Local));
        assert_eq!(Provider::parse("deepgram"), Some(Provider::Deepgram));
        assert_eq!(Provider::parse("assemblyai"), Some(Provider::AssemblyAi));
        assert_eq!(Provider::parse("elevenlabs"), Some(Provider::ElevenLabs));
        assert_eq!(Provider::parse("azure_openai"), Some(Provider::AzureOpenAi));
        assert_eq!(Provider::parse("unknown"), None);
    }

    #[test]
    fn endpoint_should_use_defaults_and_avoid_duplicate_path() {
        assert_eq!(
            endpoint("", "https://api.openai.com/v1", "/audio/transcriptions"),
            "https://api.openai.com/v1/audio/transcriptions"
        );
        assert_eq!(
            endpoint("https://host/v1/audio/transcriptions", "", "/audio/transcriptions"),
            "https://host/v1/audio/transcriptions"
        );
        assert_eq!(
            endpoint("https://host/v1/", "", "/audio/transcriptions"),
            "https://host/v1/audio/transcriptions"
        );
    }

    #[test]
    fn audio_format_should_map_mime_and_extension() {
        assert_eq!(audio_format("audio/mpeg", "audio.mp3"), "mp3");
        assert_eq!(audio_format("audio/x-m4a", "episode.m4a"), "m4a");
        assert_eq!(audio_format("audio/mp4", "episode.bin"), "m4a");
        assert_eq!(audio_format("application/octet-stream", "clip.wav"), "wav");
        assert_eq!(audio_format("application/octet-stream", "noext"), "mp3");
    }

    #[test]
    fn build_snippet_should_center_on_match_and_add_ellipsis() {
        let snippet = build_snippet("0123456789abcdefghij needle klmnopqrstuvwxyz", "needle", 4);
        assert_eq!(snippet, "…hij needle klm…");
    }

    #[test]
    fn snippet_start_time_should_pick_matching_segment() {
        let segments = vec![
            TranscriptSegment {
                start_time: 1.0,
                end_time: None,
                text: "alpha".to_string(),
            },
            TranscriptSegment {
                start_time: 9.0,
                end_time: None,
                text: "beta NEEDLE".to_string(),
            },
        ];
        assert!((snippet_start_time(&segments, "needle") - 9.0).abs() < 1e-6);
        assert!((snippet_start_time(&segments, "missing") - 1.0).abs() < 1e-6);
    }

    #[test]
    fn group_timed_words_should_split_into_bounded_groups() {
        let words = vec![
            ("a".to_string(), 0.0, Some(1.0)),
            ("b".to_string(), 5.0, Some(6.0)),
            ("c".to_string(), 9.0, Some(10.0)),
        ];
        let segments = group_timed_words(&words);
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].text, "a b");
        assert_eq!(segments[0].end_time, Some(6.0));
        assert_eq!(segments[1].text, "c");
    }

    #[test]
    fn build_snippet_stays_in_bounds_with_expanding_lowercase() {
        let content = format!("{}needle", "İ".repeat(100));
        let snippet = build_snippet(&content, "needle", 4);
        assert!(snippet.contains("needle"));
    }
}
