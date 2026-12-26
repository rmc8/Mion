use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde_json::json;

use crate::models::{
    Episode, ListeningEvent, PlaybackPosition, ProgressUpdateReceipt, QueueItem, SESSION_GAP_SECS, User,
};
use crate::support::api_error::ApiError;

const MAX_UPDATES: usize = 500;
const PROGRESS_RECEIPT_TTL_SECS: i64 = 7 * 24 * 3600;
const RECEIPT_CLEANUP_BATCH: u64 = 100;
const MAX_AGE_SECS: i64 = 90 * 24 * 3600;
const MAX_LISTENED_DELTA_SECS: i64 = 12 * 3600;
const COMPLETED_REMAINING_THRESHOLD_SECS: i64 = 15;

/// `GET /api/v1/progress` — current user's playback positions for cross-device sync.
///
/// # Errors
///
/// Returns a database error when playback positions cannot be loaded.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<serde_json::Value>> {
    let now: Timestamp = laravel::now().into();
    let positions = PlaybackPosition::query()
        .filter(PlaybackPosition::user_id.eq(user.id))
        .order_by(PlaybackPosition::episode_id.asc())
        .get()
        .await?;

    let items: Vec<serde_json::Value> = positions
        .into_iter()
        .map(|position| {
            json!({
                "episode_id": position.episode_id,
                "position_seconds": position.position_seconds,
                "duration_seconds": position.duration_seconds,
                "completed": position.completed,
                "observed_at": position.observed_at.as_second(),
            })
        })
        .collect();

    Ok(Json(json!({
        "server_time_ms": now.as_second().saturating_mul(1000),
        "items": items,
    })))
}

#[derive(Debug, Deserialize)]
pub struct ProgressRequest {
    #[serde(default)]
    pub sent_at: Option<i64>,
    #[serde(default)]
    pub client: Option<String>,
    pub updates: Vec<ProgressUpdate>,
}

#[derive(Debug, Deserialize)]
pub struct ProgressUpdate {
    pub episode_id: u64,
    #[serde(default, alias = "id", alias = "client_event_id")]
    pub update_id: Option<String>,
    pub position: f64,
    #[serde(default)]
    pub at: Option<i64>,
    #[serde(default)]
    pub listened: f64,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    pub speed_saved: f64,
    #[serde(default)]
    pub skip_saved: f64,
}

/// `POST /api/v1/progress` — apply batch playback updates idempotently by `update_id`.
///
/// # Errors
///
/// Returns a database error when the updates cannot be read or stored.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let body = request.into_http().into_body();
    let Ok(bytes) = axum::body::to_bytes(body, 2 * 1024 * 1024).await else {
        return Ok(ApiError::bad_request("Request body is too large or unreadable.").into_response());
    };
    let payload: ProgressRequest = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(err) => return Ok(ApiError::bad_request(format!("Invalid JSON payload: {err}")).into_response()),
    };

    if payload.updates.len() > MAX_UPDATES {
        return Ok(ApiError::bad_request(format!("Too many updates (max {MAX_UPDATES}).")).into_response());
    }

    let now: Timestamp = laravel::now().into();
    let client = normalize_client(payload.client.as_deref());
    cleanup_expired_receipts(user.id, now).await?;
    let mut results = Vec::with_capacity(payload.updates.len());

    for item in payload.updates {
        let update_id = item
            .update_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned);
        let mut claimed_receipt: Option<ProgressUpdateReceipt> = None;
        if let Some(update_id) = &update_id {
            if let Some(receipt) = ProgressUpdateReceipt::first_where(
                ProgressUpdateReceipt::user_id.eq(user.id) & ProgressUpdateReceipt::update_id.eq(update_id),
            )
            .await?
            {
                results.push(duplicate_result(user.id, &receipt, &item).await?);
                continue;
            }
            match create!(ProgressUpdateReceipt {
                user_id: user.id,
                update_id: update_id.clone(),
                result_json: None::<String>,
            })
            .await
            {
                Ok(receipt) => claimed_receipt = Some(receipt),
                Err(claim_error) => {
                    if let Some(receipt) = ProgressUpdateReceipt::first_where(
                        ProgressUpdateReceipt::user_id.eq(user.id) & ProgressUpdateReceipt::update_id.eq(update_id),
                    )
                    .await?
                    {
                        results.push(duplicate_result(user.id, &receipt, &item).await?);
                        continue;
                    }
                    return Err(claim_error);
                }
            }
        }

        let result = match process_update(user.id, &client, payload.sent_at, now, &item).await {
            Ok(result) => result,
            Err(err) => {
                if let Some(receipt) = claimed_receipt {
                    let _ = receipt.delete().await;
                }
                return Err(err);
            }
        };
        if let Some(mut receipt) = claimed_receipt {
            update!(receipt {
                result_json: Some(result.to_string())
            })
            .await?;
        }
        results.push(result);
    }

    crate::events::publish_sync(user.id, "progress");
    Ok(Json(json!({ "results": results })).into_response())
}

async fn cleanup_expired_receipts(user_id: u64, now: Timestamp) -> laravel::Result<()> {
    let cutoff = Timestamp::from_second(now.as_second().saturating_sub(PROGRESS_RECEIPT_TTL_SECS)).unwrap_or(now);
    let expired = ProgressUpdateReceipt::query()
        .filter(ProgressUpdateReceipt::user_id.eq(user_id) & ProgressUpdateReceipt::created_at.lt(cutoff))
        .order_by(ProgressUpdateReceipt::created_at.asc())
        .limit(RECEIPT_CLEANUP_BATCH)
        .get()
        .await?;
    for receipt in expired {
        let _ = receipt.delete().await;
    }
    Ok(())
}

fn stored_duplicate_result(receipt: &ProgressUpdateReceipt) -> Option<serde_json::Value> {
    receipt
        .result_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        .filter(serde_json::Value::is_object)
        .map(|mut value| {
            value["duplicate"] = json!(true);
            value["applied"] = json!(false);
            value
        })
}

async fn duplicate_result(
    user_id: u64,
    receipt: &ProgressUpdateReceipt,
    item: &ProgressUpdate,
) -> laravel::Result<serde_json::Value> {
    if let Some(stored) = stored_duplicate_result(receipt) {
        return Ok(stored);
    }
    // Wait briefly for the original in-flight request to finish before falling back to the
    // current stored position; this avoids returning a pre-update snapshot for duplicates.
    for _ in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        let Some(fresh) = ProgressUpdateReceipt::first_where(ProgressUpdateReceipt::id.eq(receipt.id)).await? else {
            break;
        };
        if let Some(stored) = stored_duplicate_result(&fresh) {
            return Ok(stored);
        }
    }
    let position = PlaybackPosition::first_where(
        PlaybackPosition::user_id.eq(user_id) & PlaybackPosition::episode_id.eq(item.episode_id),
    )
    .await?;
    Ok(json!({
        "episode_id": item.episode_id,
        "found": position.is_some(),
        "applied": false,
        "duplicate": true,
        "position": position.as_ref().map_or(0, |row| row.position_seconds),
        "completed": position.as_ref().is_some_and(|row| row.completed),
        "updated_at": position.as_ref().map(|row| row.observed_at.as_second()),
    }))
}

struct ListeningDelta {
    new_position: i64,
    observed_at: Timestamp,
    listened: i64,
    speed_saved: i64,
    skip_saved: i64,
}

async fn record_listening_event(
    user_id: u64,
    client: &str,
    episode: &Episode,
    prev_position: i64,
    delta: ListeningDelta,
) -> laravel::Result<()> {
    let latest = ListeningEvent::query()
        .filter(ListeningEvent::user_id.eq(user_id) & ListeningEvent::episode_id.eq(episode.id))
        .order_by(ListeningEvent::listened_at.desc())
        .order_by(ListeningEvent::id.desc())
        .limit(1)
        .get()
        .await?
        .into_iter()
        .next();
    let merge_into = latest.filter(|event| {
        let gap = delta.observed_at.as_second() - event.listened_at.as_second();
        (0..=SESSION_GAP_SECS).contains(&gap)
    });

    if let Some(mut event) = merge_into {
        let next_delta = event.delta_seconds.saturating_add(delta.listened);
        let next_speed = event.speed_saved_seconds.saturating_add(delta.speed_saved);
        let next_skip = event.skip_saved_seconds.saturating_add(delta.skip_saved);
        update!(event {
            client: client.to_string(),
            delta_seconds: next_delta,
            speed_saved_seconds: next_speed,
            skip_saved_seconds: next_skip,
            end_position: delta.new_position,
            listened_at: delta.observed_at,
        })
        .await?;
    } else {
        create!(ListeningEvent {
            user_id,
            episode_id: episode.id,
            podcast_id: episode.podcast_id,
            media_kind: "podcast",
            client,
            delta_seconds: delta.listened,
            speed_saved_seconds: delta.speed_saved,
            skip_saved_seconds: delta.skip_saved,
            start_position: prev_position,
            end_position: delta.new_position,
            listened_at: delta.observed_at,
            client_event_id: None::<String>,
        })
        .await?;
    }
    Ok(())
}

fn missing_progress_result(episode_id: u64) -> serde_json::Value {
    json!({
        "episode_id": episode_id,
        "found": false,
        "applied": false,
        "position": 0,
        "completed": false,
        "updated_at": null,
    })
}

async fn process_update(
    user_id: u64,
    client: &str,
    sent_at_ms: Option<i64>,
    server_now: Timestamp,
    item: &ProgressUpdate,
) -> laravel::Result<serde_json::Value> {
    let Some(episode) = Episode::find(item.episode_id).await? else {
        return Ok(missing_progress_result(item.episode_id));
    };

    let subscribed = crate::services::access::can_access_podcast(user_id, episode.podcast_id).await?;

    if !subscribed {
        return Ok(missing_progress_result(item.episode_id));
    }

    let observed_at = resolve_observed_at(server_now, sent_at_ms, item.at);
    let new_position = non_negative_seconds(item.position);
    let duration_secs = item
        .duration
        .map(non_negative_seconds)
        .filter(|secs| *secs > 0)
        .or(episode.duration_seconds);
    let completed = is_completed(item.finished, new_position, duration_secs);
    let listened_delta = non_negative_seconds(item.listened).min(MAX_LISTENED_DELTA_SECS);
    let speed_saved = clamp_seconds(item.speed_saved);
    let skip_saved = non_negative_seconds(item.skip_saved).min(MAX_LISTENED_DELTA_SECS);

    let (applied, stored_position, stored_completed, stored_observed) = db::transaction(async |_| {
        let existing = PlaybackPosition::first_where(
            PlaybackPosition::user_id.eq(user_id) & PlaybackPosition::episode_id.eq(episode.id),
        )
        .await?;

        let prev_position = existing.as_ref().map_or(0, |row| row.position_seconds);

        let (applied, pos, done, ts) = match existing {
            Some(current) if observed_at < current.observed_at => {
                (false, current.position_seconds, current.completed, current.observed_at)
            }
            Some(mut current) => {
                update!(current {
                    position_seconds: new_position,
                    duration_seconds: duration_secs,
                    completed,
                    observed_at,
                })
                .await?;
                (true, new_position, completed, observed_at)
            }
            None => {
                create!(PlaybackPosition {
                    user_id,
                    episode_id: episode.id,
                    position_seconds: new_position,
                    duration_seconds: duration_secs,
                    completed,
                    observed_at,
                })
                .await?;
                (true, new_position, completed, observed_at)
            }
        };

        if applied && (listened_delta > 0 || speed_saved != 0 || skip_saved > 0) {
            record_listening_event(
                user_id,
                client,
                &episode,
                prev_position,
                ListeningDelta {
                    new_position,
                    observed_at,
                    listened: listened_delta,
                    speed_saved,
                    skip_saved,
                },
            )
            .await?;
        }

        if applied
            && done
            && let Some(queued) =
                QueueItem::first_where(QueueItem::user_id.eq(user_id) & QueueItem::episode_id.eq(episode.id)).await?
        {
            queued.delete().await?;
        }

        Ok((applied, pos, done, ts))
    })
    .await?;

    Ok(json!({
        "episode_id": episode.id,
        "found": true,
        "applied": applied,
        "position": stored_position,
        "completed": stored_completed,
        "updated_at": stored_observed.as_second(),
    }))
}

/// Anchors the client's update timestamp to the server clock using only `(sent_at - at)`.
/// Both inputs are client milliseconds because only the difference matters. Values below the
/// Unix-seconds/milliseconds boundary are normalized from seconds so older mobile clients that
/// sent `at` in seconds still sync correctly.
#[must_use]
pub fn resolve_observed_at(server_now: Timestamp, sent_at_ms: Option<i64>, at_ms: Option<i64>) -> Timestamp {
    let (Some(sent), Some(at)) = (
        sent_at_ms.map(normalize_timestamp_ms),
        at_ms.map(normalize_timestamp_ms),
    ) else {
        return server_now;
    };

    let age_secs = (sent.saturating_sub(at)) / 1000;
    if age_secs <= 0 {
        return server_now;
    }

    let clamped = age_secs.min(MAX_AGE_SECS);
    server_now - clamped.seconds()
}

fn normalize_timestamp_ms(value: i64) -> i64 {
    const SECONDS_TIMESTAMP_LIMIT: i64 = 100_000_000_000;
    if value > 0 && value < SECONDS_TIMESTAMP_LIMIT {
        value.saturating_mul(1000)
    } else {
        value
    }
}

/// Returns `true` when an episode counts as finished.
#[must_use]
pub fn is_completed(finished_flag: bool, position_seconds: i64, duration_seconds: Option<i64>) -> bool {
    if finished_flag {
        return true;
    }

    let Some(duration) = duration_seconds.filter(|secs| *secs > 0) else {
        return false;
    };

    let remaining = duration.saturating_sub(position_seconds);
    remaining <= COMPLETED_REMAINING_THRESHOLD_SECS || (position_seconds.saturating_mul(100) / duration) >= 98
}

pub(crate) fn normalize_client(raw: Option<&str>) -> String {
    match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("mobile" | "ios" | "android") => "mobile".to_string(),
        Some("gpodder") => "gpodder".to_string(),
        Some("desktop") => "desktop".to_string(),
        _ => "web".to_string(),
    }
}

fn non_negative_seconds(value: f64) -> i64 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }

    #[expect(clippy::cast_possible_truncation)]
    let rounded = value.round() as i64;
    rounded.max(0)
}

fn clamp_seconds(value: f64) -> i64 {
    if !value.is_finite() {
        return 0;
    }

    #[expect(clippy::cast_possible_truncation)]
    let rounded = value.round() as i64;
    rounded.clamp(-MAX_LISTENED_DELTA_SECS, MAX_LISTENED_DELTA_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_observed_at_should_use_delta_to_avoid_clock_skew() {
        let now = Timestamp::from_second(1_700_000_000).expect("valid timestamp");
        // Client clock is 1 hour ahead of server, but update was recorded 120s before send.
        let sent_at_ms = (1_700_003_600) * 1000;
        let at_ms = sent_at_ms - 120_000;

        let resolved = resolve_observed_at(now, Some(sent_at_ms), Some(at_ms));
        assert_eq!(resolved.as_second(), 1_700_000_000 - 120);
    }

    #[test]
    fn resolve_observed_at_should_accept_seconds_timestamp() {
        let now = Timestamp::from_second(1_700_000_000).expect("valid timestamp");
        let sent_at_ms = 1_700_003_600_000_i64;
        let at_seconds = 1_700_003_600_i64 - 120;

        let resolved = resolve_observed_at(now, Some(sent_at_ms), Some(at_seconds));
        assert_eq!(resolved.as_second(), 1_700_000_000 - 120);
    }

    #[test]
    fn is_completed_should_apply_flag_and_thresholds() {
        assert!(is_completed(true, 10, Some(600)));
        assert!(is_completed(false, 590, Some(600)));
        assert!(is_completed(false, 980, Some(1000)));
        assert!(!is_completed(false, 500, Some(1000)));
    }
}
