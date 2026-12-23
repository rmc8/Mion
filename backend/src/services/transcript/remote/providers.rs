use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};

use crate::support::ssrf::validate_outbound_url;

use super::super::parse::{finish_transcript, parse_transcript, push_segment};
use super::super::provider::Provider;
use super::super::{
    ParsedTranscript, TRANSCRIPTION_REQUEST_TIMEOUT, TranscriptError, TranscriptionConfig, build_client,
};
use super::{audio_format, endpoint, group_timed_words, language_option, model_or_default, send_for_text};

pub(super) async fn transcribe_openai_compatible(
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

pub(super) async fn transcribe_google(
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

pub(super) async fn transcribe_openrouter(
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

pub(super) async fn transcribe_deepgram(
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

pub(super) async fn transcribe_assemblyai(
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

pub(super) async fn transcribe_elevenlabs(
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
