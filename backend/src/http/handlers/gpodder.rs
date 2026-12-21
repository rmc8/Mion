use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use laravel::config::Section;
use laravel::hash::{self, Password, PasswordHash};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::podcasts;
use crate::models::{ApiKey, Episode, GpodderDevice, PlaybackPosition, Podcast, Subscription, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{DUMMY_BCRYPT_HASH, hash_token};

const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

#[laravel::query]
pub struct EpisodeActionsQuery {
    pub since: Option<i64>,
    pub podcast: Option<String>,
    pub episode: Option<String>,
}

#[laravel::query]
pub struct SubscriptionsQuery {
    pub since: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct SubscriptionDeltaPayload {
    #[serde(default)]
    add: Vec<String>,
    #[serde(default)]
    remove: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
struct DevicePayload {
    #[serde(default)]
    caption: Option<String>,
    #[serde(default, rename = "type")]
    device_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GpodderEpisodeAction {
    podcast: String,
    episode: String,
    action: String,
    #[serde(default)]
    position: Option<i64>,
    #[serde(default)]
    total: Option<i64>,
    #[serde(default)]
    timestamp: Option<String>,
}

/// Clients such as AntennaPod append `.json` to path parameters (e.g. `/devices/user.json`).
fn strip_json_suffix(raw: &str) -> &str {
    raw.strip_suffix(".json").unwrap_or(raw)
}

fn normalize_device(raw: &str) -> String {
    strip_json_suffix(raw.trim()).to_string()
}

fn device_json(device: &GpodderDevice, subscriptions: usize) -> Value {
    json!({
        "id": device.device_id,
        "caption": device.caption,
        "type": device.device_type,
        "subscriptions": subscriptions,
    })
}

fn parse_body<T: serde::de::DeserializeOwned + Default>(bytes: &[u8]) -> Result<T, Response> {
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(T::default());
    }
    serde_json::from_slice::<T>(bytes).map_err(|err| {
        tracing::debug!(error = %err, "invalid gPodder request JSON");
        ApiError::bad_request("Invalid request JSON.").into_response()
    })
}

async fn authenticate_gpodder(request: &Request) -> laravel::Result<Option<User>> {
    // 1. Bearer / X-API-Key token
    let api_key_header = request
        .bearer_token()
        .filter(|t| !t.is_empty())
        .or_else(|| request.header("x-api-key").filter(|k| !k.is_empty()));
    if let Some(raw_key) = api_key_header {
        let key_hash = hash_token(raw_key);
        if let Some(api_key) = ApiKey::first_where(ApiKey::key_hash.eq(key_hash) & ApiKey::revoked_at.is_null()).await?
            && let Some(user) = User::find(api_key.user_id).await?
            && !user.is_disabled()
        {
            return Ok(Some(user));
        }
    }

    // 2. HTTP Basic Auth (email : password OR active API key)
    let Some(auth_header) = request.header("authorization") else {
        return Ok(None);
    };
    let Some(encoded) = auth_header
        .strip_prefix("Basic ")
        .or_else(|| auth_header.strip_prefix("basic "))
    else {
        return Ok(None);
    };

    let Some(decoded) = decode_base64(encoded.trim()) else {
        return Ok(None);
    };
    let Ok(creds) = String::from_utf8(decoded) else {
        return Ok(None);
    };
    let Some((raw_user, secret)) = creds.split_once(':') else {
        return Ok(None);
    };

    let email = raw_user.trim().to_ascii_lowercase();
    let limit = Limit::per(10, 5.minutes());
    let limit_key = format!("gpodder-auth:{email}|{}", request.ip());
    rate_limit::check(&limit_key, limit).await??;
    let password = Password::from(secret.to_string());
    let Some(user) = User::first_where(User::email.eq(&email)).await? else {
        let dummy = PasswordHash::from(DUMMY_BCRYPT_HASH.to_string());
        let _ = hash::check(&password, &dummy).await;
        rate_limit::hit(&limit_key, limit).await?;
        return Ok(None);
    };
    if user.is_disabled() {
        let dummy = PasswordHash::from(DUMMY_BCRYPT_HASH.to_string());
        let _ = hash::check(&password, &dummy).await;
        rate_limit::hit(&limit_key, limit).await?;
        return Ok(None);
    }

    let key_hash = hash_token(secret);
    let key_ok =
        ApiKey::first_where(ApiKey::user_id.eq(user.id) & ApiKey::key_hash.eq(key_hash) & ApiKey::revoked_at.is_null())
            .await?
            .is_some();

    if key_ok {
        return Ok(Some(user));
    }

    if hash::check(&password, &user.password).await {
        rate_limit::clear(&limit_key).await?;
        return Ok(Some(user));
    }
    rate_limit::hit(&limit_key, limit).await?;

    Ok(None)
}

fn unauthorized() -> Response {
    let mut res = ApiError::unauthorized("gPodder authentication required.").into_response();
    if let Ok(val) = axum::http::HeaderValue::from_str("Basic realm=\"Mion\"") {
        res.headers_mut().insert(axum::http::header::WWW_AUTHENTICATE, val);
    }
    res
}

async fn ensure_device(user_id: u64, raw_device: &str) -> laravel::Result<GpodderDevice> {
    let device_id = normalize_device(raw_device);
    if let Some(device) =
        GpodderDevice::first_where(GpodderDevice::user_id.eq(user_id) & GpodderDevice::device_id.eq(&device_id)).await?
    {
        return Ok(device);
    }
    create!(GpodderDevice {
        user_id,
        device_id: device_id.clone(),
        caption: device_id,
        device_type: "mobile".to_string(),
    })
    .await
}

async fn active_subscription_count(user_id: u64) -> laravel::Result<usize> {
    Ok(Subscription::query()
        .filter(Subscription::user_id.eq(user_id) & Subscription::deleted_at.is_null())
        .get()
        .await?
        .len())
}

pub async fn login(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(_user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    Ok(Json(json!({ "status": "ok" })).into_response())
}

pub async fn logout(Params(_username): Params<String>) -> Response {
    Json(json!({ "status": "ok" })).into_response()
}

pub async fn get_devices(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let devices = GpodderDevice::query()
        .filter(GpodderDevice::user_id.eq(user.id))
        .order_by(GpodderDevice::id.asc())
        .get()
        .await?;
    let subscriptions = active_subscription_count(user.id).await?;
    let list: Vec<Value> = devices
        .iter()
        .map(|device| device_json(device, subscriptions))
        .collect();

    Ok(Json(json!(list)).into_response())
}

pub async fn post_device(
    Params((_username, device)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let device_id = normalize_device(&device);
    if device_id.is_empty() {
        return Ok(ApiError::bad_request("Device id is required.").into_response());
    }

    let Ok(bytes) = axum::body::to_bytes(request.into_http().into_body(), MAX_BODY_BYTES).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<DevicePayload>(&bytes) {
        Ok(payload) => payload,
        Err(res) => return Ok(res),
    };

    let saved = if let Some(mut existing) =
        GpodderDevice::first_where(GpodderDevice::user_id.eq(user.id) & GpodderDevice::device_id.eq(&device_id)).await?
    {
        let caption = payload.caption.unwrap_or_else(|| existing.caption.clone());
        let device_type = payload.device_type.unwrap_or_else(|| existing.device_type.clone());
        update!(existing { caption, device_type }).await?;
        existing
    } else {
        let caption = payload.caption.unwrap_or_else(|| device_id.clone());
        let device_type = payload.device_type.unwrap_or_else(|| "mobile".to_string());
        create!(GpodderDevice {
            user_id: user.id,
            device_id: device_id.clone(),
            caption,
            device_type,
        })
        .await?
    };

    let subscriptions = active_subscription_count(user.id).await?;
    Ok(Json(device_json(&saved, subscriptions)).into_response())
}

pub async fn patch_device(
    Params((_username, device)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let device_id = normalize_device(&device);
    let Ok(bytes) = axum::body::to_bytes(request.into_http().into_body(), MAX_BODY_BYTES).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<DevicePayload>(&bytes) {
        Ok(payload) => payload,
        Err(res) => return Ok(res),
    };

    let Some(mut existing) =
        GpodderDevice::first_where(GpodderDevice::user_id.eq(user.id) & GpodderDevice::device_id.eq(&device_id))
            .await?
    else {
        return Ok(ApiError::not_found("Device not found.").into_response());
    };

    let caption = payload.caption.unwrap_or_else(|| existing.caption.clone());
    let device_type = payload.device_type.unwrap_or_else(|| existing.device_type.clone());
    update!(existing { caption, device_type }).await?;

    let subscriptions = active_subscription_count(user.id).await?;
    Ok(Json(device_json(&existing, subscriptions)).into_response())
}

pub async fn get_subscriptions(
    Params((_username, _device)): Params<(String, String)>,
    Query(query): Query<SubscriptionsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let since = query.since.unwrap_or(0);
    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user.id))
        .get()
        .await?;

    let mut add_ids = Vec::new();
    let mut remove_ids = Vec::new();
    for sub in &subs {
        match sub.deleted_at {
            None => {
                if since <= 0 || sub.updated_at.as_second() >= since {
                    add_ids.push(sub.podcast_id);
                }
            }
            Some(deleted_at) => {
                if since > 0 && deleted_at.as_second() >= since {
                    remove_ids.push(sub.podcast_id);
                }
            }
        }
    }

    let mut all_ids = add_ids.clone();
    all_ids.extend(remove_ids.iter().copied());
    all_ids.sort_unstable();
    all_ids.dedup();

    let podcasts: HashMap<u64, String> = if all_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(all_ids))
            .get()
            .await?
            .into_iter()
            .map(|p| (p.id, p.rss_url))
            .collect()
    };

    let add: Vec<String> = add_ids.iter().filter_map(|id| podcasts.get(id).cloned()).collect();
    let remove: Vec<String> = remove_ids.iter().filter_map(|id| podcasts.get(id).cloned()).collect();

    Ok(Json(json!({
        "add": add,
        "remove": remove,
        "timestamp": Utc::now().timestamp(),
    }))
    .into_response())
}

pub async fn post_subscriptions(
    mion: Section<Mion>,
    Params((_username, device)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let Ok(bytes) = axum::body::to_bytes(request.into_http().into_body(), MAX_BODY_BYTES).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let Ok(payload) = serde_json::from_slice::<SubscriptionDeltaPayload>(&bytes) else {
        return Ok(ApiError::bad_request("Invalid subscription delta JSON.").into_response());
    };

    if !normalize_device(&device).is_empty() {
        let _ = ensure_device(user.id, &device).await;
    }

    for raw_url in payload.add {
        let url = raw_url.trim();
        if !url.is_empty() {
            let _ = podcasts::subscribe_url_for_user(user.id, url, mion.allow_private_urls).await;
        }
    }

    for raw_url in payload.remove {
        let url = raw_url.trim();
        if url.is_empty() {
            continue;
        }
        if let Some(podcast) = Podcast::first_where(Podcast::rss_url.eq(url)).await?
            && let Some(mut sub) = Subscription::first_where(
                Subscription::user_id.eq(user.id)
                    & Subscription::podcast_id.eq(podcast.id)
                    & Subscription::deleted_at.is_null(),
            )
            .await?
        {
            let _ = update!(sub {
                deleted_at: laravel::now()
            })
            .await;
        }
    }

    Ok(Json(json!({
        "timestamp": Utc::now().timestamp(),
        "update_urls": [],
    }))
    .into_response())
}

pub async fn get_episode_actions(
    Params(_username): Params<String>,
    Query(query): Query<EpisodeActionsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let since = query.since.unwrap_or(0);
    let positions: Vec<PlaybackPosition> = PlaybackPosition::query()
        .filter(PlaybackPosition::user_id.eq(user.id))
        .order_by(PlaybackPosition::updated_at.asc())
        .get()
        .await?
        .into_iter()
        .filter(|pos| since <= 0 || pos.updated_at.as_second() >= since)
        .collect();

    if positions.is_empty() {
        return Ok(Json(json!({
            "actions": [],
            "timestamp": Utc::now().timestamp(),
        }))
        .into_response());
    }

    let episode_ids: Vec<u64> = positions
        .iter()
        .map(|pos| pos.episode_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let episodes: HashMap<u64, Episode> = Episode::query()
        .filter(Episode::id.is_in(episode_ids))
        .get()
        .await?
        .into_iter()
        .map(|episode| (episode.id, episode))
        .collect();
    let podcast_ids: Vec<u64> = episodes
        .values()
        .map(|episode| episode.podcast_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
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

    let podcast_filter = query.podcast.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let episode_filter = query.episode.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let mut actions = Vec::new();
    for pos in &positions {
        let Some(episode) = episodes.get(&pos.episode_id) else {
            continue;
        };
        let Some(podcast) = podcasts.get(&episode.podcast_id) else {
            continue;
        };
        if podcast_filter.is_some_and(|filter| podcast.rss_url != filter) {
            continue;
        }
        if episode_filter.is_some_and(|filter| episode.audio_url != filter) {
            continue;
        }
        let timestamp = DateTime::from_timestamp(pos.observed_at.as_second(), 0)
            .map(|dt| dt.format("%Y-%m-%dT%H:%M:%S").to_string());

        actions.push(json!({
            "podcast": podcast.rss_url,
            "episode": episode.audio_url,
            "action": "play",
            "started": 0,
            "position": pos.position_seconds,
            "total": pos.duration_seconds.or(episode.duration_seconds).unwrap_or(0),
            "timestamp": timestamp,
        }));
    }

    Ok(Json(json!({
        "actions": actions,
        "timestamp": Utc::now().timestamp(),
    }))
    .into_response())
}

pub async fn post_episode_actions(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let Ok(bytes) = axum::body::to_bytes(request.into_http().into_body(), MAX_BODY_BYTES).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let Ok(actions) = serde_json::from_slice::<Vec<GpodderEpisodeAction>>(&bytes) else {
        return Ok(ApiError::bad_request("Invalid episode actions JSON.").into_response());
    };

    for item in actions {
        let action = item.action.trim();
        let is_new = action == "new";
        if !matches!(action, "play" | "new") {
            // "download" and "delete" do not affect server playback progress.
            continue;
        }

        let Some(podcast) = Podcast::first_where(Podcast::rss_url.eq(item.podcast.trim())).await? else {
            continue;
        };
        let Some(episode) =
            Episode::first_where(Episode::podcast_id.eq(podcast.id) & Episode::audio_url.eq(item.episode.trim()))
                .await?
        else {
            continue;
        };

        let position = if is_new { 0 } else { item.position.unwrap_or(0).max(0) };
        let duration = item.total.filter(|&v| v > 0).or(episode.duration_seconds);
        let completed = !is_new && duration.is_some_and(|d| d > 0 && position >= d.saturating_sub(30));
        let observed_at = item
            .timestamp
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .and_then(|dt| laravel::time::Timestamp::from_second(dt.timestamp()).ok())
            .unwrap_or_else(|| laravel::now().into());

        if let Some(mut existing) = PlaybackPosition::first_where(
            PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.eq(episode.id),
        )
        .await?
        {
            if observed_at >= existing.observed_at {
                let _ = update!(existing {
                    position_seconds: position,
                    duration_seconds: duration,
                    completed,
                    observed_at,
                })
                .await;
            }
        } else {
            let _ = create!(PlaybackPosition {
                user_id: user.id,
                episode_id: episode.id,
                position_seconds: position,
                duration_seconds: duration,
                completed,
                observed_at,
            })
            .await;
        }
    }

    Ok(Json(json!({
        "timestamp": Utc::now().timestamp(),
        "update_urls": [],
    }))
    .into_response())
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }

    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_base64_decodes_basic_auth_pair() {
        assert_eq!(decode_base64("dXNlcjpwYXNz").as_deref(), Some(&b"user:pass"[..]));
        assert_eq!(decode_base64("YTpi").as_deref(), Some(&b"a:b"[..]));
        assert!(decode_base64("invalid!").is_none());
    }

    #[test]
    fn strip_json_suffix_handles_gpodder_path_params() {
        assert_eq!(strip_json_suffix("phone.json"), "phone");
        assert_eq!(strip_json_suffix("phone"), "phone");
        assert_eq!(normalize_device(" my-device.json "), "my-device");
    }
}
