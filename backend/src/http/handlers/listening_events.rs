use laravel::model::create;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde_json::json;

use crate::http::handlers::progress::{normalize_client, resolve_observed_at};
use crate::models::{Episode, ListeningEvent, User};
use crate::support::api_error::ApiError;

const MAX_EVENTS: usize = 500;
const MAX_DELTA_SECS: i64 = 12 * 3600;
const DEFAULT_LIMIT: u64 = 200;

#[laravel::query]
pub struct ListeningEventsQuery {
    pub after_id: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct ListeningEventsRequest {
    #[serde(default)]
    pub sent_at: Option<i64>,
    #[serde(default)]
    pub client: Option<String>,
    pub events: Vec<IncomingListeningEvent>,
}

#[derive(Debug, Deserialize)]
pub struct IncomingListeningEvent {
    #[serde(default)]
    pub client_event_id: Option<String>,
    pub episode_id: u64,
    pub delta_seconds: i64,
    #[serde(default)]
    pub at: Option<i64>,
    #[serde(default)]
    pub speed_saved_seconds: Option<i64>,
    #[serde(default)]
    pub skip_saved_seconds: Option<i64>,
    #[serde(default)]
    pub start_position: Option<i64>,
    #[serde(default)]
    pub end_position: Option<i64>,
}

/// `GET /api/v1/listening-events?after_id=&limit=` — paged listening log for cross-device sync.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<ListeningEventsQuery>,
) -> laravel::Result<Json<serde_json::Value>> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_EVENTS as u64);
    let after_id = query.after_id.unwrap_or(0);
    let mut events = ListeningEvent::query()
        .filter(ListeningEvent::user_id.eq(user.id) & ListeningEvent::id.gt(after_id))
        .order_by(ListeningEvent::id.asc())
        .limit(limit.saturating_add(1))
        .get()
        .await?;

    let has_more = events.len() as u64 > limit;
    if has_more {
        events.truncate(usize::try_from(limit).unwrap_or(MAX_EVENTS));
    }
    let next_after_id = events.last().map_or(after_id, |event| event.id);
    let now: Timestamp = laravel::now().into();

    let items: Vec<serde_json::Value> = events
        .into_iter()
        .map(|event| {
            json!({
                "id": event.id,
                "episode_id": event.episode_id,
                "podcast_id": event.podcast_id,
                "client": event.client,
                "client_event_id": event.client_event_id,
                "delta_seconds": event.delta_seconds,
                "speed_saved_seconds": event.speed_saved_seconds,
                "skip_saved_seconds": event.skip_saved_seconds,
                "start_position": event.start_position,
                "end_position": event.end_position,
                "listened_at": event.listened_at.as_second(),
            })
        })
        .collect();

    Ok(Json(json!({
        "server_time_ms": now.as_second().saturating_mul(1000),
        "items": items,
        "has_more": has_more,
        "next_after_id": next_after_id,
    })))
}

/// `POST /api/v1/listening-events` — idempotent batch import of listening log entries.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let body = request.into_http().into_body();
    let Ok(bytes) = axum::body::to_bytes(body, 2 * 1024 * 1024).await else {
        return Ok(ApiError::bad_request("Request body is too large or unreadable.").into_response());
    };
    let payload: ListeningEventsRequest = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(err) => return Ok(ApiError::bad_request(format!("Invalid JSON payload: {err}")).into_response()),
    };

    if payload.events.len() > MAX_EVENTS {
        return Ok(ApiError::bad_request(format!("Too many events (max {MAX_EVENTS}).")).into_response());
    }

    let now: Timestamp = laravel::now().into();
    let client = normalize_client(payload.client.as_deref());
    let mut inserted = 0_usize;
    let mut results = Vec::with_capacity(payload.events.len());

    for item in payload.events {
        let Some(episode) = Episode::find(item.episode_id).await? else {
            results.push(json!({ "episode_id": item.episode_id, "inserted": false, "reason": "not_found" }));
            continue;
        };
        if !crate::services::access::can_access_podcast(user.id, episode.podcast_id).await? {
            results.push(json!({ "episode_id": item.episode_id, "inserted": false, "reason": "not_found" }));
            continue;
        }

        let delta = item.delta_seconds.clamp(0, MAX_DELTA_SECS);
        let speed = item.speed_saved_seconds.unwrap_or(0).clamp(0, MAX_DELTA_SECS);
        let skip = item.skip_saved_seconds.unwrap_or(0).clamp(0, MAX_DELTA_SECS);
        if delta == 0 && speed == 0 && skip == 0 {
            results.push(json!({ "episode_id": episode.id, "inserted": false, "reason": "empty" }));
            continue;
        }

        let client_event_id = item
            .client_event_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        if let Some(existing_id) = client_event_id.as_deref() {
            let duplicate = ListeningEvent::first_where(
                ListeningEvent::user_id.eq(user.id) & ListeningEvent::client_event_id.eq(existing_id),
            )
            .await?;
            if duplicate.is_some() {
                results.push(json!({
                    "episode_id": episode.id,
                    "inserted": false,
                    "duplicate": true,
                }));
                continue;
            }
        }

        let observed_at = resolve_observed_at(now, payload.sent_at, item.at);
        let created = create!(ListeningEvent {
            user_id: user.id,
            episode_id: episode.id,
            podcast_id: episode.podcast_id,
            media_kind: "podcast",
            client: client.as_str(),
            delta_seconds: delta,
            speed_saved_seconds: speed,
            skip_saved_seconds: skip,
            start_position: item.start_position.unwrap_or(0).max(0),
            end_position: item.end_position.unwrap_or(0).max(0),
            listened_at: observed_at,
            client_event_id: client_event_id.as_deref(),
        })
        .await?;
        inserted += 1;
        results.push(json!({ "episode_id": episode.id, "inserted": true, "id": created.id }));
    }

    if inserted > 0 {
        crate::events::publish_sync(user.id, "progress");
    }
    Ok(Json(json!({ "inserted": inserted, "results": results })).into_response())
}
