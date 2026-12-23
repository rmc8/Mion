#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteRange {
    Inclusive { start: u64, end: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeParseError;

/// Parses a single HTTP `Range: bytes=...` header value against `file_len`.
///
/// # Errors
///
/// Returns `RangeParseError` when the range is syntactically invalid or unsatisfiable (`416`).
pub fn parse_byte_range(raw: &str, file_len: u64) -> Result<Option<ByteRange>, RangeParseError> {
    let trimmed = raw.trim();
    let Some(spec) = trimmed.strip_prefix("bytes=") else {
        return Ok(None);
    };

    if spec.contains(',') || file_len == 0 {
        return Err(RangeParseError);
    }

    let Some((start_str, end_str)) = spec.split_once('-') else {
        return Err(RangeParseError);
    };

    let start_str = start_str.trim();
    let end_str = end_str.trim();

    if start_str.is_empty() {
        let suffix: u64 = end_str.parse().map_err(|_| RangeParseError)?;
        if suffix == 0 {
            return Err(RangeParseError);
        }
        let start = file_len.saturating_sub(suffix);
        return Ok(Some(ByteRange::Inclusive {
            start,
            end: file_len - 1,
        }));
    }

    let start: u64 = start_str.parse().map_err(|_| RangeParseError)?;
    if start >= file_len {
        return Err(RangeParseError);
    }

    let end = if end_str.is_empty() {
        file_len - 1
    } else {
        let parsed: u64 = end_str.parse().map_err(|_| RangeParseError)?;
        if parsed < start {
            return Err(RangeParseError);
        }
        parsed.min(file_len - 1)
    };

    Ok(Some(ByteRange::Inclusive { start, end }))
}

/// Checks whether an `If-Range` header matches the strong `ETag` validator.
/// Weak ETags (`W/...`) never satisfy `If-Range` per RFC 9110.
#[must_use]
pub fn if_range_matches(if_range: &str, strong_etag: &str) -> bool {
    let trimmed = if_range.trim();
    if trimmed.starts_with("W/") {
        return false;
    }

    trimmed == strong_etag
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_byte_range_should_handle_inclusive_open_and_suffix_ranges() {
        assert_eq!(
            parse_byte_range("bytes=2-5", 10),
            Ok(Some(ByteRange::Inclusive { start: 2, end: 5 }))
        );
        assert_eq!(
            parse_byte_range("bytes=7-", 10),
            Ok(Some(ByteRange::Inclusive { start: 7, end: 9 }))
        );
        assert_eq!(
            parse_byte_range("bytes=-2", 10),
            Ok(Some(ByteRange::Inclusive { start: 8, end: 9 }))
        );
        assert_eq!(parse_byte_range("bytes=20-", 10), Err(RangeParseError));
        assert_eq!(parse_byte_range("bytes=5-2", 10), Err(RangeParseError));
        assert_eq!(parse_byte_range("bytes=-0", 10), Err(RangeParseError));
    }

    #[test]
    fn if_range_matches_should_reject_weak_and_mismatched_etags() {
        assert!(if_range_matches("\"abc-123\"", "\"abc-123\""));
        assert!(!if_range_matches("W/\"abc-123\"", "\"abc-123\""));
        assert!(!if_range_matches("\"other\"", "\"abc-123\""));
    }
}
