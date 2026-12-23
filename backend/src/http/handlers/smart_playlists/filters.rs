use chrono::NaiveDate;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, laravel::validation::Validate)]
#[serde(default)]
pub struct SmartPlaylistFilters {
    pub query: Option<String>,
    pub query_is_regex: bool,
    pub podcast_ids: Vec<u64>,
    pub tag_ids: Vec<u64>,
    pub status: Option<String>,
    pub favorite: bool,
    pub followed_hosts: bool,
    pub min_duration_seconds: Option<i64>,
    pub max_duration_seconds: Option<i64>,
    pub published_after: Option<String>,
    pub published_before: Option<String>,
    pub sort: Option<String>,
}

fn normalize_date(value: Option<String>, field: &str) -> Result<Option<String>, String> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map(|date| Some(date.format("%Y-%m-%d").to_string()))
        .map_err(|_| format!("{field} must be YYYY-MM-DD."))
}

pub(super) fn compile_query_regex(pattern: &str) -> Result<Regex, String> {
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .size_limit(1 << 20)
        .build()
        .map_err(|err| format!("query is not a valid regular expression: {err}"))
}

pub(super) fn normalize_filters(mut filters: SmartPlaylistFilters) -> Result<SmartPlaylistFilters, String> {
    filters.query = filters
        .query
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());

    if filters.query_is_regex
        && let Some(pattern) = filters.query.as_deref()
    {
        let _ = compile_query_regex(pattern)?;
    }

    filters.podcast_ids.sort_unstable();
    filters.podcast_ids.dedup();
    filters.tag_ids.sort_unstable();
    filters.tag_ids.dedup();

    filters.status = match filters.status.as_deref().map(str::trim) {
        None | Some("") | Some("any") => None,
        Some("unplayed") => Some("unplayed".to_string()),
        Some("in_progress") => Some("in_progress".to_string()),
        Some("completed") => Some("completed".to_string()),
        Some(_) => return Err("status must be unplayed, in_progress, or completed.".to_string()),
    };

    filters.sort = match filters.sort.as_deref().map(str::trim) {
        None | Some("") | Some("newest") => Some("newest".to_string()),
        Some("oldest") => Some("oldest".to_string()),
        Some("longest") => Some("longest".to_string()),
        Some("shortest") => Some("shortest".to_string()),
        Some("title") => Some("title".to_string()),
        Some(_) => return Err("sort must be newest, oldest, longest, shortest, or title.".to_string()),
    };

    filters.min_duration_seconds = filters.min_duration_seconds.map(|value| value.max(0));
    filters.max_duration_seconds = filters.max_duration_seconds.map(|value| value.max(0));
    if let (Some(min), Some(max)) = (filters.min_duration_seconds, filters.max_duration_seconds)
        && min > max
    {
        return Err("min_duration_seconds must not exceed max_duration_seconds.".to_string());
    }

    filters.published_after = normalize_date(filters.published_after, "published_after")?;
    filters.published_before = normalize_date(filters.published_before, "published_before")?;
    if let (Some(after), Some(before)) = (&filters.published_after, &filters.published_before)
        && after > before
    {
        return Err("published_after must not be later than published_before.".to_string());
    }

    Ok(filters)
}

pub(super) fn parse_filters(raw: &str) -> SmartPlaylistFilters {
    serde_json::from_str(raw).unwrap_or_default()
}

pub(super) fn date_start_timestamp(raw: &str) -> Option<i64> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|datetime| datetime.and_utc().timestamp())
}

pub(super) fn date_end_timestamp(raw: &str) -> Option<i64> {
    date_start_timestamp(raw).map(|start| start.saturating_add(86_400 - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_filters_defaults_and_dedupes() {
        let filters = SmartPlaylistFilters {
            query: Some("  tech  ".to_string()),
            podcast_ids: vec![2, 1, 2],
            tag_ids: vec![3, 3],
            ..SmartPlaylistFilters::default()
        };
        let normalized = normalize_filters(filters).expect("valid filters");
        assert_eq!(normalized.query.as_deref(), Some("tech"));
        assert_eq!(normalized.podcast_ids, vec![1, 2]);
        assert_eq!(normalized.tag_ids, vec![3]);
        assert_eq!(normalized.sort.as_deref(), Some("newest"));
        assert_eq!(normalized.status, None);
    }

    #[test]
    fn normalize_filters_rejects_invalid_values() {
        let invalid_status = SmartPlaylistFilters {
            status: Some("bogus".to_string()),
            ..SmartPlaylistFilters::default()
        };
        assert!(normalize_filters(invalid_status).is_err());

        let invalid_date = SmartPlaylistFilters {
            published_after: Some("not-a-date".to_string()),
            ..SmartPlaylistFilters::default()
        };
        assert!(normalize_filters(invalid_date).is_err());

        let invalid_range = SmartPlaylistFilters {
            min_duration_seconds: Some(100),
            max_duration_seconds: Some(10),
            ..SmartPlaylistFilters::default()
        };
        assert!(normalize_filters(invalid_range).is_err());

        let invalid_regex = SmartPlaylistFilters {
            query: Some("[unclosed".to_string()),
            query_is_regex: true,
            ..SmartPlaylistFilters::default()
        };
        assert!(normalize_filters(invalid_regex).is_err());
    }

    #[test]
    fn normalize_filters_accepts_valid_regex() {
        let valid_regex = SmartPlaylistFilters {
            query: Some("^(ep|第)\\s*\\d+".to_string()),
            query_is_regex: true,
            ..SmartPlaylistFilters::default()
        };
        let normalized = normalize_filters(valid_regex).expect("valid regex");
        assert!(normalized.query_is_regex);
    }
}
