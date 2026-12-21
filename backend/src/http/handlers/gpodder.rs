use chrono::{DateTime, Utc};
use laravel::config::Section;
use laravel::hash::{self, Password};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::config::mion::Mion;
use crate::http::handlers::podcasts;
use crate::models::{ApiKey, Episode, PlaybackPosition, Podcast, Subscription, User};
use crate::support::api_error::ApiError;
use crate::support::auth::hash_token;

const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

#[laravel::query]
pub struct EpisodeActionsQuery {
    pub since: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct SubscriptionDeltaPayload {
    #[serde(default)]
    add: Vec<String>,
    #[serde(default)]
    remove: Vec<String>,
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
    let Some(user) = User::first_where(User::email.eq(&email)).await? else {
        return Ok(None);
    };
    if user.is_disabled() {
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

    let password = Password::from(secret.to_string());
    if hash::check(&password, &user.password).await {
        return Ok(Some(user));
    }

    Ok(None)
}

fn unauthorized() -> Response {
    let mut res = ApiError::unauthorized("gPodder authentication required.").into_response();
    if let Ok(val) = axum::http::HeaderValue::from_str("Basic realm=\"Mion\"") {
        res.headers_mut().insert(axum::http::header::WWW_AUTHENTICATE, val);
    }
    res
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
    let Some(_user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    Ok(Json(json!([
        {
            "id": "mion-default",
            "caption": "Mion Sync",
            "type": "mobile",
            "subscriptions": 0,
        }
    ]))
    .into_response())
}

pub async fn post_device(
    Params((_username, _device)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(_user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    Ok(Json(json!({ "status": "ok" })).into_response())
}

pub async fn get_subscriptions(
    Params((_username, _device)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
        .get()
        .await?;
    let podcast_ids: Vec<u64> = subs.iter().map(|s| s.podcast_id).collect();
    let urls: Vec<String> = if podcast_ids.is_empty() {
        Vec::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids))
            .get()
            .await?
            .into_iter()
            .map(|p| p.rss_url)
            .collect()
    };

    Ok(Json(json!({
        "add": urls,
        "remove": [],
        "timestamp": Utc::now().timestamp(),
    }))
    .into_response())
}

pub async fn post_subscriptions(
    mion: Section<Mion>,
    Params((_username, _device)): Params<(String, String)>,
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
    let positions = PlaybackPosition::query()
        .filter(PlaybackPosition::user_id.eq(user.id))
        .get()
        .await?;

    let mut actions = Vec::new();
    for pos in positions {
        if pos.updated_at.as_second() < since {
            continue;
        }
        let Some(episode) = Episode::find(pos.episode_id).await? else {
            continue;
        };
        let Some(podcast) = Podcast::find(episode.podcast_id).await? else {
            continue;
        };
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
        let Some(podcast) = Podcast::first_where(Podcast::rss_url.eq(item.podcast.trim())).await? else {
            continue;
        };
        let Some(episode) =
            Episode::first_where(Episode::podcast_id.eq(podcast.id) & Episode::audio_url.eq(item.episode.trim()))
                .await?
        else {
            continue;
        };

        if !matches!(item.action.as_str(), "play" | "new" | "download") {
            continue;
        }

        let position = item.position.unwrap_or(0).max(0);
        let duration = item.total.filter(|&v| v > 0).or(episode.duration_seconds);
        let completed = item.action == "play" && duration.is_some_and(|d| d > 0 && position >= d.saturating_sub(30));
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
}
