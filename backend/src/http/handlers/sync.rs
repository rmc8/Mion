use std::convert::Infallible;

use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream};
use laravel::prelude::*;
use serde_json::json;
use tokio::sync::broadcast;

use crate::events::{SyncEvent, replay_sync_events, subscribe_sync};
use crate::models::User;

#[laravel::query]
pub struct SyncEventsQuery {
    pub last_event_id: Option<u64>,
}

fn parse_last_event_id(request: &Request, query: &SyncEventsQuery) -> Option<u64> {
    request
        .header("last-event-id")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .or(query.last_event_id)
}

fn sync_event(event: &SyncEvent) -> Event {
    let mut payload = json!({ "id": event.id, "kind": event.kind });
    if let Some(origin) = &event.origin {
        payload["origin"] = json!(origin);
    }
    let payload = serde_json::to_string(&payload).unwrap_or_default();
    Event::default().id(event.id.to_string()).event("sync").data(payload)
}

fn reset_event() -> Event {
    Event::default()
        .event("sync")
        .data(serde_json::to_string(&json!({ "kind": "reset" })).unwrap_or_default())
}

/// `GET /api/v1/sync/events` — Server-Sent Events for cross-device invalidation.
///
/// Clients can pass `Last-Event-ID` (or `?last_event_id=`) to replay missed events from the
/// per-user ring buffer before receiving live events. When missed events were evicted, or the live
/// subscription lagged, the stream emits a `kind: "reset"` event so the client runs a full sync.
pub async fn events(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<SyncEventsQuery>,
    request: Request,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    // Subscribe before reading the replay buffer so nothing published in between is lost.
    let receiver = subscribe_sync();
    let user_id = user.id;
    let last_seen = parse_last_event_id(&request, &query);
    let (replayed, gap) = last_seen.map_or_else(
        || (Vec::new(), false),
        |after| {
            let replay = replay_sync_events(user_id, after);
            (replay.events, replay.gap)
        },
    );
    let mut last_sent = last_seen.unwrap_or(0);
    for event in &replayed {
        last_sent = last_sent.max(event.id);
    }
    let mut pending: Vec<Event> = Vec::new();
    if gap {
        pending.push(reset_event());
    }
    pending.extend(replayed.iter().map(sync_event));

    let state = (receiver, pending.into_iter(), last_sent);
    let stream = stream::unfold(state, move |(mut receiver, mut pending, mut last_sent)| async move {
        loop {
            if let Some(event) = pending.next() {
                return Some((Ok(event), (receiver, pending, last_sent)));
            }
            match receiver.recv().await {
                Ok(event) if event.user_id == user_id => {
                    if event.id <= last_sent {
                        continue;
                    }
                    last_sent = event.id;
                    return Some((Ok(sync_event(&event)), (receiver, pending, last_sent)));
                }
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    return Some((Ok(reset_event()), (receiver, pending, last_sent)));
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
