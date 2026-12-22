use std::path::Path;
use std::process::Stdio;
use std::time::{SystemTime, UNIX_EPOCH};

use super::parse::parse_transcript;
use super::provider::validate_config;
use super::remote::language_option;
use super::{LOCAL_TRANSCRIPTION_TIMEOUT, ParsedTranscript, TranscriptError, TranscriptionConfig};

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
