use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::http::handlers::queue;
use crate::models::{Episode, FavoriteEpisode, PlaybackPosition, Podcast, PodcastTag, SmartPlaylist, Tag, User};
use crate::support::api_error::ApiError;
use crate::support::artwork::episode_value;

const DEFAULT_LIMIT: u64 = 50;
const MAX_LIMIT: u64 = 200;
const MAX_QUEUE_ITEMS: usize = 200;

#[derive(Debug, Clone, Default, Serialize, Deserialize, laravel::validation::Validate)]
#[serde(default)]
pub struct SmartPlaylistFilters {
    pub query: Option<String>,
    pub query_is_regex: bool,
    pub podcast_ids: Vec<u64>,
    pub tag_ids: Vec<u64>,
    pub status: Option<String>,
    pub favorite: bool,
    pub min_duration_seconds: Option<i64>,
    pub max_duration_seconds: Option<i64>,
    pub published_after: Option<String>,
    pub published_before: Option<String>,
    pub sort: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateSmartPlaylistRequest {
    #[validate(required, max_length(160))]
    pub name: String,
    pub filters: SmartPlaylistFilters,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSmartPlaylistRequest {
    pub name: Option<String>,
    pub filters: Option<SmartPlaylistFilters>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct EnqueueSmartPlaylistRequest {
    pub mode: Option<String>,
}

#[laravel::query]
pub struct SmartPlaylistEpisodesQuery {
    pub limit: Option<u64>,
    pub offset: Option<u64>,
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

fn compile_query_regex(pattern: &str) -> Result<Regex, String> {
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .size_limit(1 << 20)
        .build()
        .map_err(|err| format!("query is not a valid regular expression: {err}"))
}

fn normalize_filters(mut filters: SmartPlaylistFilters) -> Result<SmartPlaylistFilters, String> {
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

fn parse_filters(raw: &str) -> SmartPlaylistFilters {
    serde_json::from_str(raw).unwrap_or_default()
}

fn playlist_payload(playlist: &SmartPlaylist) -> Value {
    json!({
        "id": playlist.id,
        "name": playlist.name,
        "filters": parse_filters(&playlist.filters),
    })
}

async fn find_owned(user_id: u64, id: u64) -> laravel::Result<Option<SmartPlaylist>> {
    SmartPlaylist::first_where(SmartPlaylist::id.eq(id) & SmartPlaylist::user_id.eq(user_id)).await
}

fn date_start_timestamp(raw: &str) -> Option<i64> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|datetime| datetime.and_utc().timestamp())
}

fn date_end_timestamp(raw: &str) -> Option<i64> {
    date_start_timestamp(raw).map(|start| start.saturating_add(86_400 - 1))
}

pub(crate) async fn evaluate(user_id: u64, filters: &SmartPlaylistFilters) -> laravel::Result<Vec<Episode>> {
    let mut allowed = crate::services::access::accessible_podcast_ids(user_id).await?;
    if allowed.is_empty() {
        return Ok(Vec::new());
    }
    if !filters.podcast_ids.is_empty() {
        allowed.retain(|id| filters.podcast_ids.contains(id));
        if allowed.is_empty() {
            return Ok(Vec::new());
        }
    }
    if !filters.tag_ids.is_empty() {
        let tags = Tag::query()
            .filter(Tag::user_id.eq(user_id) & Tag::id.is_in(filters.tag_ids.clone()))
            .get()
            .await?;
        let tag_ids: Vec<u64> = tags.into_iter().map(|tag| tag.id).collect();
        if tag_ids.is_empty() {
            return Ok(Vec::new());
        }
        let links = PodcastTag::query()
            .filter(PodcastTag::tag_id.is_in(tag_ids))
            .get()
            .await?;
        let tagged: HashSet<u64> = links.into_iter().map(|link| link.podcast_id).collect();
        allowed.retain(|id| tagged.contains(id));
        if allowed.is_empty() {
            return Ok(Vec::new());
        }
    }

    let mut query = Episode::query().filter(Episode::podcast_id.is_in(allowed));
    let query_regex = if filters.query_is_regex {
        filters
            .query
            .as_deref()
            .and_then(|pattern| compile_query_regex(pattern).ok())
    } else {
        None
    };
    if !filters.query_is_regex
        && let Some(term) = filters.query.as_deref()
    {
        query = query.filter(Episode::title.contains(term) | Episode::description_plain.contains(term));
    }
    query = match filters.sort.as_deref().unwrap_or("newest") {
        "oldest" => query.order_by(Episode::published_at.asc()).order_by(Episode::id.asc()),
        "longest" => query
            .order_by(Episode::duration_seconds.desc())
            .order_by(Episode::id.desc()),
        "shortest" => query
            .order_by(Episode::duration_seconds.asc())
            .order_by(Episode::id.asc()),
        "title" => query.order_by(Episode::title.asc()).order_by(Episode::id.asc()),
        _ => query
            .order_by(Episode::published_at.desc())
            .order_by(Episode::id.desc()),
    };
    let episodes = query.get().await?;

    let favorite_ids: HashSet<u64> = if filters.favorite {
        FavoriteEpisode::query()
            .filter(FavoriteEpisode::user_id.eq(user_id))
            .get()
            .await?
            .into_iter()
            .map(|favorite| favorite.episode_id)
            .collect()
    } else {
        HashSet::new()
    };

    let positions: HashMap<u64, PlaybackPosition> = if filters.status.is_some() {
        PlaybackPosition::query()
            .filter(PlaybackPosition::user_id.eq(user_id))
            .get()
            .await?
            .into_iter()
            .map(|position| (position.episode_id, position))
            .collect()
    } else {
        HashMap::new()
    };

    let after = filters.published_after.as_deref().and_then(date_start_timestamp);
    let before = filters.published_before.as_deref().and_then(date_end_timestamp);

    let filtered = episodes
        .into_iter()
        .filter(|episode| {
            if let Some(regex) = query_regex.as_ref() {
                let in_title = regex.is_match(&episode.title);
                let in_description = episode
                    .description_plain
                    .as_deref()
                    .is_some_and(|desc| regex.is_match(desc));
                if !in_title && !in_description {
                    return false;
                }
            }
            if filters.favorite && !favorite_ids.contains(&episode.id) {
                return false;
            }
            if let Some(status) = filters.status.as_deref() {
                let position = positions.get(&episode.id);
                let completed = position.is_some_and(|item| item.completed);
                let in_progress = position.is_some_and(|item| !item.completed && item.position_seconds > 0);
                let keep = match status {
                    "completed" => completed,
                    "in_progress" => in_progress,
                    "unplayed" => !completed,
                    _ => true,
                };
                if !keep {
                    return false;
                }
            }
            if let Some(min) = filters.min_duration_seconds
                && !episode.duration_seconds.is_some_and(|duration| duration >= min)
            {
                return false;
            }
            if let Some(max) = filters.max_duration_seconds
                && !episode.duration_seconds.is_some_and(|duration| duration <= max)
            {
                return false;
            }
            if after.is_some() || before.is_some() {
                let Some(published) = episode.published_at.map(|value| value.as_second()) else {
                    return false;
                };
                if after.is_some_and(|start| published < start) {
                    return false;
                }
                if before.is_some_and(|end| published > end) {
                    return false;
                }
            }
            true
        })
        .collect();
    Ok(filtered)
}

/// `GET /api/v1/smart-playlists` — lists saved smart playlists.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let playlists = SmartPlaylist::query()
        .filter(SmartPlaylist::user_id.eq(user.id))
        .order_by(SmartPlaylist::created_at.desc())
        .get()
        .await?;
    let payload: Vec<Value> = playlists.iter().map(playlist_payload).collect();
    Ok(Json(payload).into_response())
}

/// `GET /api/v1/smart-playlists/{id}` — returns one smart playlist.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(playlist) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Smart playlist not found.").into_response());
    };
    Ok(Json(playlist_payload(&playlist)).into_response())
}

/// `POST /api/v1/smart-playlists` — creates a smart playlist.
///
/// # Errors
///
/// Returns a database error if inserts fail.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CreateSmartPlaylistRequest>,
) -> laravel::Result<Response> {
    let name = input.name.trim();
    if name.is_empty() {
        return Ok(ApiError::bad_request("Smart playlist name must not be empty.").into_response());
    }
    let filters = match normalize_filters(input.filters) {
        Ok(filters) => filters,
        Err(message) => return Ok(ApiError::bad_request(message).into_response()),
    };
    let encoded = serde_json::to_string(&filters).unwrap_or_else(|_| "{}".to_string());
    let playlist = create!(SmartPlaylist {
        user_id: user.id,
        name,
        filters: encoded,
    })
    .await?;
    Ok((StatusCode::CREATED, Json(playlist_payload(&playlist))).into_response())
}

/// `PATCH /api/v1/smart-playlists/{id}` — updates a smart playlist.
///
/// # Errors
///
/// Returns a database error if lookups or updates fail.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<UpdateSmartPlaylistRequest>,
) -> laravel::Result<Response> {
    let Some(mut playlist) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Smart playlist not found.").into_response());
    };
    let name = match input.name {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(ApiError::bad_request("Smart playlist name must not be empty.").into_response());
            }
            trimmed.to_string()
        }
        None => playlist.name.clone(),
    };
    let filters = match input.filters {
        Some(next) => match normalize_filters(next) {
            Ok(filters) => match serde_json::to_string(&filters) {
                Ok(encoded) => encoded,
                Err(_) => playlist.filters.clone(),
            },
            Err(message) => return Ok(ApiError::bad_request(message).into_response()),
        },
        None => playlist.filters.clone(),
    };
    laravel::model::update!(playlist { name, filters }).await?;
    Ok(Json(playlist_payload(&playlist)).into_response())
}

/// `DELETE /api/v1/smart-playlists/{id}` — deletes a smart playlist.
///
/// # Errors
///
/// Returns a database error if lookups or deletes fail.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(playlist) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Smart playlist not found.").into_response());
    };
    playlist.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `GET /api/v1/smart-playlists/{id}/episodes` — evaluates and returns matching episodes.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn episodes(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Query(query): Query<SmartPlaylistEpisodesQuery>,
) -> laravel::Result<Response> {
    let Some(playlist) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Smart playlist not found.").into_response());
    };
    let filters = parse_filters(&playlist.filters);
    let all = evaluate(user.id, &filters).await?;
    let total = u64::try_from(all.len()).unwrap_or(u64::MAX);
    let limit = usize::try_from(query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)).unwrap_or(50);
    let offset = usize::try_from(query.offset.unwrap_or(0)).unwrap_or(0);
    let page: Vec<Episode> = all.into_iter().skip(offset).take(limit).collect();

    let podcast_ids: Vec<u64> = page.iter().map(|episode| episode.podcast_id).collect();
    let podcast_speeds = crate::http::handlers::podcasts::podcast_speeds_for_user(user.id, &podcast_ids).await?;
    let podcasts: HashMap<u64, Podcast> = if podcast_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect()
    };
    let episode_ids: Vec<u64> = page.iter().map(|episode| episode.id).collect();
    let favorite_ids: HashSet<u64> = if episode_ids.is_empty() {
        HashSet::new()
    } else {
        FavoriteEpisode::query()
            .filter(FavoriteEpisode::user_id.eq(user.id) & FavoriteEpisode::episode_id.is_in(episode_ids.clone()))
            .get()
            .await?
            .into_iter()
            .map(|favorite| favorite.episode_id)
            .collect()
    };
    let positions: HashMap<u64, PlaybackPosition> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        PlaybackPosition::query()
            .filter(PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.is_in(episode_ids))
            .get()
            .await?
            .into_iter()
            .map(|position| (position.episode_id, position))
            .collect()
    };

    let items: Vec<Value> = page
        .iter()
        .map(|episode| {
            let mut value = episode_value(
                episode,
                podcasts.get(&episode.podcast_id),
                podcast_speeds.get(&episode.podcast_id).copied().unwrap_or(1.0),
            );
            if let Some(object) = value.as_object_mut() {
                object.insert("is_favorited".to_string(), json!(favorite_ids.contains(&episode.id)));
                let position = positions.get(&episode.id);
                object.insert(
                    "completed".to_string(),
                    json!(position.is_some_and(|item| item.completed)),
                );
                object.insert(
                    "position_seconds".to_string(),
                    json!(position.map_or(0, |item| item.position_seconds)),
                );
            }
            value
        })
        .collect();

    Ok(Json(json!({ "items": items, "total": total })).into_response())
}

/// `POST /api/v1/smart-playlists/{id}/queue` — enqueues matching episodes.
///
/// # Errors
///
/// Returns a database error if lookups or queue operations fail.
pub async fn enqueue(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<EnqueueSmartPlaylistRequest>,
) -> laravel::Result<Response> {
    let Some(playlist) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Smart playlist not found.").into_response());
    };
    let mode = input.mode.as_deref().unwrap_or("append");
    if !matches!(mode, "play_next" | "append") {
        return Ok(ApiError::bad_request("mode must be 'play_next' or 'append'.").into_response());
    }
    let filters = parse_filters(&playlist.filters);
    let mut episodes = evaluate(user.id, &filters).await?;
    episodes.truncate(MAX_QUEUE_ITEMS);
    if mode == "play_next" {
        episodes.reverse();
    }
    for episode in &episodes {
        queue::add_episode_to_queue(user.id, episode.id, mode).await?;
    }
    Ok(Json(json!({ "enqueued": episodes.len() })).into_response())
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
