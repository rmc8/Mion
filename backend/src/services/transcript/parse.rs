use serde_json::Value;

use super::{ParsedTranscript, TranscriptError, TranscriptSegment};

pub(super) fn push_segment(segments: &mut Vec<TranscriptSegment>, start: f64, end: Option<f64>, text: &str) {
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

pub(super) fn finish_transcript(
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
}
