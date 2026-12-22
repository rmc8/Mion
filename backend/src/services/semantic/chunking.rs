use crate::services::transcript::TranscriptSegment;

pub const DEFAULT_CHUNK_CHARS: usize = 800;
pub const DEFAULT_CHUNK_OVERLAP: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub struct ChunkDraft {
    pub start_time: f64,
    pub end_time: Option<f64>,
    pub content: String,
}

/// Splits transcript text (and optional timestamped segments) into embeddable chunks.
#[must_use]
pub fn chunk_transcript(content: &str, segments: &[TranscriptSegment]) -> Vec<ChunkDraft> {
    if segments.is_empty() {
        return split_text_ranges(content, 0.0, None);
    }
    let mut chunks: Vec<ChunkDraft> = Vec::new();
    let mut current_text = String::new();
    let mut current_start: Option<f64> = None;
    let mut current_end: Option<f64> = None;

    let flush = |chunks: &mut Vec<ChunkDraft>, text: &mut String, start: &mut Option<f64>, end: &mut Option<f64>| {
        let trimmed = text.trim();
        if !trimmed.is_empty()
            && let Some(start_time) = start.take()
        {
            chunks.push(ChunkDraft {
                start_time,
                end_time: end.take(),
                content: trimmed.to_string(),
            });
        }
        text.clear();
        *start = None;
        *end = None;
    };

    for segment in segments {
        let segment_text = segment.text.trim();
        if segment_text.is_empty() {
            continue;
        }
        let segment_chars = segment_text.chars().count();
        if segment_chars > DEFAULT_CHUNK_CHARS * 2 {
            flush(&mut chunks, &mut current_text, &mut current_start, &mut current_end);
            let approx_end = segment.end_time.filter(|end| *end > segment.start_time).or_else(|| {
                segments
                    .iter()
                    .find(|other| other.start_time > segment.start_time)
                    .map(|other| other.start_time)
            });
            chunks.extend(split_text_ranges(segment_text, segment.start_time, approx_end));
            continue;
        }
        let projected = current_text.chars().count() + if current_text.is_empty() { 0 } else { 1 } + segment_chars;
        if !current_text.is_empty() && projected > DEFAULT_CHUNK_CHARS {
            flush(&mut chunks, &mut current_text, &mut current_start, &mut current_end);
        }
        if current_start.is_none() {
            current_start = Some(segment.start_time);
        }
        if !current_text.is_empty() {
            current_text.push(' ');
        }
        current_text.push_str(segment_text);
        let seg_end = segment.end_time.filter(|end| *end >= segment.start_time);
        current_end = match (current_end, seg_end) {
            (Some(prev), Some(next)) => Some(prev.max(next)),
            (None, Some(next)) => Some(next),
            (prev, None) => prev,
        };
    }
    flush(&mut chunks, &mut current_text, &mut current_start, &mut current_end);
    chunks
}

fn split_text_ranges(text: &str, start_time: f64, end_time: Option<f64>) -> Vec<ChunkDraft> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let total_chars = chars.len();
    let total_duration = end_time.map_or(0.0, |end| (end - start_time).max(0.0));
    let overlap = DEFAULT_CHUNK_OVERLAP.min(DEFAULT_CHUNK_CHARS / 2);
    let mut chunks = Vec::new();
    let mut start_idx = 0usize;
    while start_idx < total_chars {
        let end_idx = (start_idx + DEFAULT_CHUNK_CHARS).min(total_chars);
        let mut slice_start = start_idx;
        let mut slice_end = end_idx;
        while slice_start < slice_end && chars[slice_start].is_whitespace() {
            slice_start += 1;
        }
        while slice_end > slice_start && chars[slice_end - 1].is_whitespace() {
            slice_end -= 1;
        }
        if slice_start < slice_end {
            let content: String = chars[slice_start..slice_end].iter().collect();
            let chunk_start = if total_duration > 0.0 {
                start_time + total_duration * (start_idx as f64 / total_chars as f64)
            } else {
                start_time
            };
            let chunk_end = end_time.map(|end| {
                if total_duration > 0.0 {
                    start_time + total_duration * (end_idx as f64 / total_chars as f64)
                } else {
                    end
                }
            });
            chunks.push(ChunkDraft {
                start_time: chunk_start,
                end_time: chunk_end,
                content,
            });
        }
        if end_idx >= total_chars {
            break;
        }
        let next = end_idx.saturating_sub(overlap);
        start_idx = if next > start_idx { next } else { end_idx };
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(start: f64, end: f64, text: &str) -> TranscriptSegment {
        TranscriptSegment {
            start_time: start,
            end_time: Some(end),
            text: text.to_string(),
        }
    }

    #[test]
    fn chunk_transcript_merges_segments_and_tracks_time_ranges() {
        let segments = vec![
            segment(0.0, 5.0, "Hello world"),
            segment(5.0, 10.0, "Second sentence"),
            segment(10.0, 20.0, "A much longer third segment with more words"),
        ];
        let chunks = chunk_transcript("ignored when segments exist", &segments);
        assert!(!chunks.is_empty());
        assert_eq!(chunks[0].start_time, 0.0);
        assert!(chunks[0].content.contains("Hello world"));
        assert_eq!(chunks.last().unwrap().end_time, Some(20.0));
    }

    #[test]
    fn chunk_transcript_splits_plain_text_with_overlap() {
        let text = "a".repeat(DEFAULT_CHUNK_CHARS + 150);
        let chunks = chunk_transcript(&text, &[]);
        assert!(chunks.len() >= 2);
        assert_eq!(chunks[0].content.chars().count(), DEFAULT_CHUNK_CHARS);
        assert!(chunks[0].content.starts_with("aaa"));
        assert_eq!(chunks[1].start_time, 0.0);
    }

    #[test]
    fn chunk_transcript_splits_oversized_segment_with_timestamps() {
        let long_text = "word ".repeat(DEFAULT_CHUNK_CHARS);
        let segments = vec![segment(10.0, 70.0, long_text.trim())];
        let chunks = chunk_transcript("", &segments);
        assert!(chunks.len() >= 2);
        assert_eq!(chunks[0].start_time, 10.0);
        assert!(chunks.last().unwrap().start_time > 10.0);
    }
}
