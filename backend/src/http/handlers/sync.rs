use std::convert::Infallible;

use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream};
use laravel::prelude::*;
use serde_json::json;
use tokio::sync::broadcast;

use crate::events::subscribe_sync;
use crate::models::User;

/// `GET /api/v1/sync/events` — Server-Sent Events for cross-device invalidation.
pub async fn events(Authenticated(user): Authenticated<User>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let receiver = subscribe_sync();
    let stream = stream::unfold(receiver, move |mut receiver| {
        let user_id = user.id;
        async move {
            loop {
                match receiver.recv().await {
                    Ok(event) if event.user_id == user_id => {
                        let payload = serde_json::to_string(&json!({ "kind": event.kind })).unwrap_or_default();
                        return Some((Ok(Event::default().event("sync").data(payload)), receiver));
                    }
                    Ok(_) => continue,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            }
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
