use super::TranscriptSegment;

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
    fn build_snippet_stays_in_bounds_with_expanding_lowercase() {
        let content = format!("{}needle", "İ".repeat(100));
        let snippet = build_snippet(&content, "needle", 4);
        assert!(snippet.contains("needle"));
    }
}
