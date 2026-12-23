use std::collections::HashMap;

use axum::http::HeaderValue;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Episode, EpisodeTranscript, Podcast, User};
use crate::services::transcript::{TranscriptSegment, build_snippet, snippet_start_time};
use crate::support::api_error::ApiError;

const DEFAULT_SEARCH_LIMIT: u64 = 20;
const MAX_SEARCH_LIMIT: u64 = 100;

#[laravel::query]
pub struct TranscriptSearchQuery {
    pub q: Option<String>,
    pub limit: Option<u64>,
    pub offset: Option<u64>,
}

fn with_total_header(mut response: Response, total: u64) -> Response {
    if let Ok(value) = HeaderValue::from_str(&total.to_string()) {
        response.headers_mut().insert("x-total-count", value);
    }
    response
}

/// Uses SQLite FTS5 (trigram) or PostgreSQL trigram substring search for queries of three or more characters.
/// Returns `None` when the caller should fall back to `LIKE`.
async fn matching_transcript_ids(needle: &str) -> laravel::Result<Option<Vec<u64>>> {
    if needle.chars().count() < 3 {
        return Ok(None);
    }
    let connection = match laravel::db::default_connection() {
        Ok(connection) => connection,
        Err(_) => return Ok(None),
    };

    let rows = match connection.driver() {
        laravel::db::Driver::Sqlite => {
            let quoted = format!("\"{}\"", needle.replace('"', "\"\""));
            connection
                .query("SELECT rowid AS id FROM episode_transcripts_fts WHERE episode_transcripts_fts MATCH ?")
                .bind(quoted)
                .select()
                .await?
        }
        laravel::db::Driver::Postgres => {
            let escaped = needle.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            connection
                .query(
                    "SELECT id FROM episode_transcripts \
                     WHERE content ILIKE $1 ESCAPE E'\\\\'",
                )
                .bind(format!("%{escaped}%"))
                .select()
                .await?
        }
        laravel::db::Driver::MySql | laravel::db::Driver::MariaDb => return Ok(None),
    };
    let mut ids = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i64 = row.try_get("id")?;
        if let Ok(id) = u64::try_from(id) {
            ids.push(id);
        }
    }
    Ok(Some(ids))
}

/// Searches transcript text across the user's subscribed podcasts.
///
/// # Errors
///
/// Returns a database error if a query fails.
pub async fn run_search(user_id: u64, query: &str, limit: u64, offset: u64) -> laravel::Result<(Vec<Value>, u64)> {
    let needle = query.trim();
    if needle.is_empty() {
        return Ok((Vec::new(), 0));
    }

    let podcast_ids: Vec<u64> = crate::services::access::accessible_podcast_ids(user_id).await?;
    if podcast_ids.is_empty() {
        return Ok((Vec::new(), 0));
    }

    let episodes = Episode::query()
        .filter(Episode::podcast_id.is_in(podcast_ids.clone()))
        .get()
        .await?;
    let episode_map: HashMap<u64, Episode> = episodes.into_iter().map(|ep| (ep.id, ep)).collect();
    if episode_map.is_empty() {
        return Ok((Vec::new(), 0));
    }

    let transcripts = match matching_transcript_ids(needle).await? {
        Some(ids) if ids.is_empty() => Vec::new(),
        Some(ids) => {
            EpisodeTranscript::query()
                .filter(EpisodeTranscript::id.is_in(ids))
                .order_by(EpisodeTranscript::updated_at.desc())
                .get()
                .await?
        }
        None => {
            EpisodeTranscript::query()
                .filter(EpisodeTranscript::content.contains(needle))
                .order_by(EpisodeTranscript::updated_at.desc())
                .get()
                .await?
        }
    };

    let mut matches: Vec<(Episode, EpisodeTranscript)> = transcripts
        .into_iter()
        .filter_map(|row| episode_map.get(&row.episode_id).cloned().map(|ep| (ep, row)))
        .collect();
    matches.sort_by(|(left, _), (right, _)| {
        right
            .published_at
            .map(|value| value.as_second())
            .cmp(&left.published_at.map(|value| value.as_second()))
    });

    let total = u64::try_from(matches.len()).unwrap_or(u64::MAX);
    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(podcast_ids))
        .get()
        .await?
        .into_iter()
        .map(|podcast| (podcast.id, podcast))
        .collect::<HashMap<_, _>>();

    let items = matches
        .into_iter()
        .skip(usize::try_from(offset).unwrap_or(usize::MAX))
        .take(usize::try_from(limit).unwrap_or(usize::MAX))
        .map(|(episode, row)| {
            let segments = row
                .segments
                .as_deref()
                .and_then(|raw| serde_json::from_str::<Vec<TranscriptSegment>>(raw).ok())
                .unwrap_or_default();
            let snippet = build_snippet(&row.content, needle, 60);
            let start_time = snippet_start_time(&segments, needle);
            let podcast = podcasts.get(&episode.podcast_id);
            json!({
                "episode_id": episode.id,
                "podcast_id": episode.podcast_id,
                "podcast_title": podcast.map(|value| value.title.clone()),
                "episode_title": episode.title,
                "image_url": crate::support::artwork::episode_artwork(&episode, podcast),
                "published_at": episode.published_at,
                "snippet": snippet,
                "start_time": start_time,
            })
        })
        .collect();

    Ok((items, total))
}

/// Handles `GET /transcripts/search?q=...`.
///
/// # Errors
///
/// Returns a database error if a query fails.
pub async fn search(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<TranscriptSearchQuery>,
) -> laravel::Result<Response> {
    let Some(query) = filters.q.as_deref().map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(ApiError::bad_request("Query parameter q is required.").into_response());
    };
    let limit = filters.limit.unwrap_or(DEFAULT_SEARCH_LIMIT).clamp(1, MAX_SEARCH_LIMIT);
    let offset = filters.offset.unwrap_or(0);
    let (items, total) = run_search(user.id, query, limit, offset).await?;
    Ok(with_total_header(Json(items).into_response(), total))
}
