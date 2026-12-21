use std::path::PathBuf;
use std::time::Duration;

use laravel::config::Section;
use laravel::http::{StatusCode, header};
use laravel::prelude::*;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::fs;

use crate::config::mion::Mion;
use crate::models::{Episode, EpisodeFile, Podcast, User};
use crate::support::api_error::ApiError;
use crate::support::ssrf;
use crate::support::storage::{TempFileGuard, resolve_path};

const SETTINGS_FILE: &str = "server_settings.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerSettings {
    pub refresh_interval_minutes: u32,
    pub auto_cleanup_days: u32,
    pub keep_latest_per_podcast: u32,
    pub delete_after_played: bool,
    pub exclude_keywords: String,
    pub webhook_enabled: bool,
    pub webhook_url: String,
    pub webhook_events: Vec<String>,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            refresh_interval_minutes: 60,
            auto_cleanup_days: 0,
            keep_latest_per_podcast: 0,
            delete_after_played: false,
            exclude_keywords: String::new(),
            webhook_enabled: false,
            webhook_url: String::new(),
            webhook_events: vec!["new_episode".to_string(), "feed_error".to_string()],
        }
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateServerSettingsRequest {
    pub refresh_interval_minutes: Option<u32>,
    pub auto_cleanup_days: Option<u32>,
    pub keep_latest_per_podcast: Option<u32>,
    pub delete_after_played: Option<bool>,
    pub exclude_keywords: Option<String>,
    pub webhook_enabled: Option<bool>,
    pub webhook_url: Option<String>,
    pub webhook_events: Option<Vec<String>>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct WebhookTestRequest {
    pub url: Option<String>,
}

fn settings_path(mion: &Mion) -> PathBuf {
    let base = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    resolve_path(&base, &mion.data_dir).join(SETTINGS_FILE)
}

pub async fn load_settings(mion: &Mion) -> ServerSettings {
    let path = settings_path(mion);
    match fs::read(&path).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => ServerSettings::default(),
    }
}

/// Sends a best-effort webhook notification when enabled and subscribed to `event`.
pub async fn notify_webhook(mion: &Mion, settings: &ServerSettings, event: &str, message: &str) {
    if !settings.webhook_enabled || settings.webhook_url.trim().is_empty() {
        return;
    }
    if !settings.webhook_events.iter().any(|e| e == event) {
        return;
    }
    let target = settings.webhook_url.trim();
    if ssrf::validate_outbound_url(target, mion.allow_private_urls)
        .await
        .is_err()
    {
        return;
    }
    let Ok(client) = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return;
    };
    let payload = json!({
        "event": event,
        "source": "mion",
        "text": message,
        "content": message,
        "message": message,
    });
    let Ok(body) = serde_json::to_vec(&payload) else {
        return;
    };
    if let Err(err) = client
        .post(target)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await
    {
        tracing::warn!(event, error = %err, "Failed to deliver webhook notification");
    }
}

async fn save_settings(mion: &Mion, settings: &ServerSettings) -> std::io::Result<()> {
    let path = settings_path(mion);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).await?;
    }
    let tmp = path.with_extension("json.part");
    let mut guard = TempFileGuard::new(tmp.clone());
    let encoded =
        serde_json::to_vec_pretty(settings).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(&tmp, encoded).await?;
    fs::rename(&tmp, &path).await?;
    guard.disarm();
    Ok(())
}

pub async fn show(Authenticated(user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }
    let settings = load_settings(&mion).await;
    Ok(Json(settings).into_response())
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<UpdateServerSettingsRequest>,
) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let mut current = load_settings(&mion).await;
    if let Some(v) = input.refresh_interval_minutes {
        current.refresh_interval_minutes = v.clamp(15, 1440);
    }
    if let Some(v) = input.auto_cleanup_days {
        current.auto_cleanup_days = v.min(3650);
    }
    if let Some(v) = input.keep_latest_per_podcast {
        current.keep_latest_per_podcast = v.min(500);
    }
    if let Some(v) = input.delete_after_played {
        current.delete_after_played = v;
    }
    if let Some(v) = input.exclude_keywords {
        current.exclude_keywords = v.trim().to_string();
    }
    if let Some(v) = input.webhook_enabled {
        current.webhook_enabled = v;
    }
    if let Some(v) = input.webhook_url {
        let trimmed = v.trim().to_string();
        if !trimmed.is_empty()
            && let Err(err) = ssrf::validate_outbound_url(&trimmed, mion.allow_private_urls).await
        {
            return Ok(ApiError::bad_request(err.to_string()).into_response());
        }
        current.webhook_url = trimmed;
    }
    if let Some(events) = input.webhook_events {
        current.webhook_events = events
            .into_iter()
            .filter(|e| matches!(e.as_str(), "new_episode" | "feed_error"))
            .collect();
    }

    if let Err(err) = save_settings(&mion, &current).await {
        return Ok(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", err.to_string()).into_response());
    }

    Ok(Json(current).into_response())
}

pub async fn test_webhook(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<WebhookTestRequest>,
) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let settings = load_settings(&mion).await;
    let target = input
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(settings.webhook_url.as_str());

    if target.is_empty() {
        return Ok(ApiError::bad_request("Webhook URL is required.").into_response());
    }
    if let Err(err) = ssrf::validate_outbound_url(target, mion.allow_private_urls).await {
        return Ok(ApiError::bad_request(err.to_string()).into_response());
    }

    let Ok(client) = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            "Failed to build HTTP client.",
        )
        .into_response());
    };

    let payload = json!({
        "event": "test",
        "source": "mion",
        "text": "Mion webhook test notification",
        "content": "Mion webhook test notification",
        "message": "Mion webhook test notification",
    });

    let body = serde_json::to_vec(&payload).unwrap_or_default();
    let res = client
        .post(target)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await;

    match res {
        Ok(resp) if resp.status().is_success() => Ok(Json(json!({ "ok": true })).into_response()),
        Ok(resp) => Ok(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "WEBHOOK_FAILED",
            format!("Webhook returned HTTP {}", resp.status().as_u16()),
        )
        .into_response()),
        Err(err) => Ok(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "WEBHOOK_FAILED",
            format!("Webhook request failed: {err}"),
        )
        .into_response()),
    }
}

pub async fn system_info(Authenticated(user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let base = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let data_dir = resolve_path(&base, &mion.data_dir);
    let db_path = data_dir.join("mion.sqlite");
    let db_bytes = fs::metadata(&db_path).await.map_or(0, |m| m.len());

    let podcasts = Podcast::query().get().await?;
    let failed_feeds = podcasts.iter().filter(|p| p.consecutive_failures > 0).count();
    let episode_count = Episode::query().get().await?.len();
    let user_count = User::query().get().await?.len();
    let files = EpisodeFile::query()
        .filter(EpisodeFile::deleted_at.is_null())
        .get()
        .await?;
    let media_bytes: i64 = files.iter().map(|f| f.file_size_bytes).sum();

    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "db_bytes": db_bytes,
        "db_available": db_path.exists(),
        "media_bytes": media_bytes,
        "downloaded_files": files.len(),
        "podcast_count": podcasts.len(),
        "failed_feeds": failed_feeds,
        "episode_count": episode_count,
        "user_count": user_count,
    }))
    .into_response())
}

pub async fn backup(Authenticated(user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let base = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let db_path = resolve_path(&base, &mion.data_dir).join("mion.sqlite");
    if !db_path.exists() {
        return Ok(ApiError::not_found("SQLite database file not found.").into_response());
    }

    let Ok(bytes) = fs::read(&db_path).await else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            "Failed to read database file.",
        )
        .into_response());
    };

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"mion-backup.sqlite\"".to_string(),
            ),
        ],
        bytes,
    )
        .into_response())
}
