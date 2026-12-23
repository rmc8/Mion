use reqwest::RequestBuilder;

use super::parse::push_segment;
use super::provider::{Provider, validate_config};
use super::{
    MAX_AUDIO_BYTES, MAX_TRANSCRIPTION_RESPONSE_BYTES, ParsedTranscript, TranscriptError, TranscriptSegment,
    TranscriptionConfig,
};

mod providers;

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
        Provider::Google => providers::transcribe_google(config, bytes, mime, allow_private).await,
        Provider::OpenRouter => providers::transcribe_openrouter(config, bytes, filename, mime, allow_private).await,
        Provider::Deepgram => providers::transcribe_deepgram(config, bytes, mime, allow_private).await,
        Provider::AssemblyAi => providers::transcribe_assemblyai(config, bytes, mime, allow_private).await,
        Provider::ElevenLabs => providers::transcribe_elevenlabs(config, bytes, filename, mime, allow_private).await,
        _ => providers::transcribe_openai_compatible(provider, config, bytes, filename, mime, allow_private).await,
    }
}

pub(super) fn endpoint(base: &str, default_base: &str, path: &str) -> String {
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

pub(super) fn model_or_default(provider: Provider, config: &TranscriptionConfig) -> &str {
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

pub(super) fn audio_format(mime: &str, filename: &str) -> String {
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

fn flush_word_group(segments: &mut Vec<TranscriptSegment>, group: &mut Option<(f64, Option<f64>, Vec<String>)>) {
    if let Some((start, end, texts)) = group.take() {
        push_segment(segments, start, end, &texts.join(" "));
    }
}

pub(super) fn group_timed_words(words: &[(String, f64, Option<f64>)]) -> Vec<TranscriptSegment> {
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

pub(super) async fn send_for_text(request: RequestBuilder) -> Result<String, TranscriptError> {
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
