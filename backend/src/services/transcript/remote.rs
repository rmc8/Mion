use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};

use crate::support::ssrf::validate_outbound_url;

use super::parse::{finish_transcript, parse_transcript, push_segment};
use super::provider::{Provider, validate_config};
use super::{
    MAX_AUDIO_BYTES, MAX_TRANSCRIPTION_RESPONSE_BYTES, ParsedTranscript, TRANSCRIPTION_REQUEST_TIMEOUT,
    TranscriptError, TranscriptSegment, TranscriptionConfig, build_client,
};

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

pub(super) fn language_option(config: &TranscriptionConfig) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
