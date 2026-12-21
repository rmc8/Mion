/// Finds a case-insensitive match and returns `(start_char, matched_char_count)` in the original
/// text's character coordinates. Mapping lowercase characters back to their source character keeps
/// the result safe when lowercasing expands a character (for example `İ`).
#[must_use]
pub fn char_match_window(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    let needle_lower: Vec<char> = needle.to_lowercase().chars().collect();
    if needle_lower.is_empty() {
        return None;
    }
    let mut lowered: Vec<char> = Vec::new();
    let mut origins: Vec<usize> = Vec::new();
    for (orig_index, ch) in haystack.chars().enumerate() {
        for lower in ch.to_lowercase() {
            lowered.push(lower);
            origins.push(orig_index);
        }
    }
    let match_start = lowered
        .windows(needle_lower.len())
        .position(|window| window == needle_lower.as_slice())?;
    let match_end = match_start + needle_lower.len() - 1;
    let orig_start = origins[match_start];
    let orig_end = origins[match_end];
    Some((orig_start, orig_end - orig_start + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_match_window_handles_ascii_case_insensitive_match() {
        assert_eq!(char_match_window("Hello World", "world"), Some((6, 5)));
    }

    #[test]
    fn char_match_window_stays_within_original_char_count_for_expanding_lowercase() {
        let haystack = format!("{}x", "İ".repeat(100));
        let (start, matched) = char_match_window(&haystack, "x").expect("x should be found");
        assert_eq!(matched, 1);
        assert_eq!(start, 100);
        assert!(start < haystack.chars().count());
    }

    #[test]
    fn char_match_window_rejects_empty_needle() {
        assert_eq!(char_match_window("abc", ""), None);
    }
}
