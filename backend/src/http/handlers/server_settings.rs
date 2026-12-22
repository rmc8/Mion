use std::path::PathBuf;
use std::time::Duration;

use laravel::config::Section;
use laravel::http::{StatusCode, header};
use laravel::prelude::*;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::fs;

use crate::config::mion::Mion;
use crate::models::{Episode, EpisodeFile, Podcast, User};
use crate::services::backup;
use crate::services::embeddings::{self, EmbeddingConfig};
use crate::services::transcript::{self, TranscriptionConfig};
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
    pub download_filename_template: String,
    pub webhook_enabled: bool,
    pub webhook_url: String,
    pub webhook_events: Vec<String>,
    pub transcription_provider: String,
    pub transcription_api_key: String,
    pub transcription_base_url: String,
    pub transcription_model: String,
    pub transcription_language: String,
    pub transcription_local_binary: String,
    pub transcription_local_model: String,
    pub embedding_provider: String,
    pub embedding_api_key: String,
    pub embedding_base_url: String,
    pub embedding_model: String,
    pub rag_provider: String,
    pub rag_api_key: String,
    pub rag_base_url: String,
    pub rag_model: String,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            refresh_interval_minutes: 60,
            auto_cleanup_days: 0,
            keep_latest_per_podcast: 0,
            delete_after_played: false,
            exclude_keywords: String::new(),
            download_filename_template: crate::support::download_naming::DEFAULT_DOWNLOAD_FILENAME_TEMPLATE.to_string(),
            webhook_enabled: false,
            webhook_url: String::new(),
            webhook_events: vec!["new_episode".to_string(), "feed_error".to_string()],
            transcription_provider: String::new(),
            transcription_api_key: String::new(),
            transcription_base_url: String::new(),
            transcription_model: String::new(),
            transcription_language: String::new(),
            transcription_local_binary: String::new(),
            transcription_local_model: String::new(),
            embedding_provider: String::new(),
            embedding_api_key: String::new(),
            embedding_base_url: String::new(),
            embedding_model: String::new(),
            rag_provider: String::new(),
            rag_api_key: String::new(),
            rag_base_url: String::new(),
            rag_model: String::new(),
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
    pub download_filename_template: Option<String>,
    pub webhook_enabled: Option<bool>,
    pub webhook_url: Option<String>,
    pub webhook_events: Option<Vec<String>>,
    pub transcription_provider: Option<String>,
    pub transcription_api_key: Option<String>,
    pub transcription_base_url: Option<String>,
    pub transcription_model: Option<String>,
    pub transcription_language: Option<String>,
    pub transcription_local_binary: Option<String>,
    pub transcription_local_model: Option<String>,
    pub embedding_provider: Option<String>,
    pub embedding_api_key: Option<String>,
    pub embedding_base_url: Option<String>,
    pub embedding_model: Option<String>,
    pub rag_provider: Option<String>,
    pub rag_api_key: Option<String>,
    pub rag_base_url: Option<String>,
    pub rag_model: Option<String>,
}

/// Builds the transcription configuration from persisted server settings.
#[must_use]
pub fn transcription_config(settings: &ServerSettings) -> TranscriptionConfig {
    TranscriptionConfig {
        provider: settings.transcription_provider.clone(),
        api_key: settings.transcription_api_key.clone(),
        base_url: settings.transcription_base_url.clone(),
        model: settings.transcription_model.clone(),
        language: settings.transcription_language.clone(),
        local_binary: settings.transcription_local_binary.clone(),
        local_model: settings.transcription_local_model.clone(),
    }
}

/// Builds the embedding configuration from persisted server settings.
#[must_use]
pub fn embedding_config(settings: &ServerSettings) -> EmbeddingConfig {
    EmbeddingConfig {
        provider: settings.embedding_provider.clone(),
        api_key: settings.embedding_api_key.clone(),
        base_url: settings.embedding_base_url.clone(),
        model: settings.embedding_model.clone(),
    }
}

fn settings_payload(settings: &ServerSettings) -> Value {
    let mut value = serde_json::to_value(settings).unwrap_or_else(|_| json!({}));
    if let Some(obj) = value.as_object_mut() {
        obj.insert("transcription_api_key".to_string(), json!(""));
        obj.insert(
            "transcription_api_key_set".to_string(),
            json!(!settings.transcription_api_key.trim().is_empty()),
        );
        obj.insert("embedding_api_key".to_string(), json!(""));
        obj.insert(
            "embedding_api_key_set".to_string(),
            json!(!settings.embedding_api_key.trim().is_empty()),
        );
        obj.insert("rag_api_key".to_string(), json!(""));
        obj.insert(
            "rag_api_key_set".to_string(),
            json!(!settings.rag_api_key.trim().is_empty()),
        );
    }
    value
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
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(settings) => settings,
            Err(err) => {
                tracing::error!(error = %err, path = %path.display(), "Failed to parse server settings; using defaults");
                let backup = path.with_extension(format!("json.corrupt-{}", chrono::Utc::now().timestamp()));
                if let Err(rename_err) = fs::rename(&path, &backup).await {
                    tracing::warn!(error = %rename_err, path = %path.display(), "Failed to preserve corrupt settings file");
                }
                ServerSettings::default()
            }
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => ServerSettings::default(),
        Err(err) => {
            tracing::error!(error = %err, path = %path.display(), "Failed to read server settings; using defaults");
            ServerSettings::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotificationProvider {
    Generic,
    Ntfy,
    Gotify,
    Telegram,
}

struct NotificationRequest {
    target: String,
    body: Vec<u8>,
    content_type: &'static str,
}

fn notification_provider(url: &str) -> NotificationProvider {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return NotificationProvider::Generic;
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if parsed.scheme().eq_ignore_ascii_case("ntfy") || host.contains("ntfy") {
        return NotificationProvider::Ntfy;
    }
    if host == "api.telegram.org" || host.ends_with(".api.telegram.org") {
        return NotificationProvider::Telegram;
    }
    let looks_like_gotify_endpoint =
        parsed.path().trim_end_matches('/').ends_with("/message") && parsed.query_pairs().any(|(k, _)| k == "token");
    if host.contains("gotify") || looks_like_gotify_endpoint {
        return NotificationProvider::Gotify;
    }
    NotificationProvider::Generic
}

/// Builds the provider-specific HTTP request for a webhook URL.
///
/// Generic webhooks (including Discord and Slack incoming webhooks) receive the full JSON envelope.
/// ntfy receives plain text, Gotify receives `{title, message, priority}`, and Telegram Bot API
/// URLs (with a `chat_id` query parameter) receive `{chat_id, text}`.
fn build_notification(url: &str, event: &str, message: &str) -> Result<NotificationRequest, String> {
    let target = url.trim();
    let provider = notification_provider(target);
    let content_type = match provider {
        NotificationProvider::Ntfy => "text/plain; charset=utf-8",
        _ => "application/json",
    };
    let body = match provider {
        NotificationProvider::Ntfy => {
            let parsed = url::Url::parse(target).map_err(|e| format!("Invalid webhook URL: {e}"))?;
            let normalized = if parsed.scheme().eq_ignore_ascii_case("ntfy") {
                let rest = target
                    .get(parsed.scheme().len() + 1..)
                    .ok_or_else(|| "Failed to normalize ntfy URL.".to_string())?;
                let candidate = format!("https:{rest}");
                url::Url::parse(&candidate).map_err(|e| format!("Invalid ntfy URL: {e}"))?;
                candidate
            } else {
                target.to_string()
            };
            return Ok(NotificationRequest {
                target: normalized,
                body: message.as_bytes().to_vec(),
                content_type,
            });
        }
        NotificationProvider::Gotify => {
            let payload = json!({
                "title": if event == "test" { "Mion webhook test notification" } else { "Mion" },
                "message": message,
                "priority": if event == "feed_error" { 5 } else { 3 },
            });
            serde_json::to_vec(&payload).map_err(|e| e.to_string())?
        }
        NotificationProvider::Telegram => {
            let parsed = url::Url::parse(target).map_err(|e| format!("Invalid Telegram webhook URL: {e}"))?;
            let chat_id = parsed
                .query_pairs()
                .find(|(k, _)| k == "chat_id")
                .map(|(_, v)| v.into_owned())
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| "Telegram webhook URL must include a chat_id query parameter.".to_string())?;
            let payload = json!({ "chat_id": chat_id, "text": message });
            serde_json::to_vec(&payload).map_err(|e| e.to_string())?
        }
        NotificationProvider::Generic => {
            let payload = json!({
                "event": event,
                "source": "mion",
                "text": message,
                "content": message,
                "message": message,
            });
            serde_json::to_vec(&payload).map_err(|e| e.to_string())?
        }
    };
    Ok(NotificationRequest {
        target: target.to_string(),
        body,
        content_type,
    })
}

fn build_client(allow_private: bool) -> Option<Client> {
    crate::support::http::build_client(
        allow_private,
        Duration::from_secs(10),
        "Mion/0.1 (+https://github.com/rmc8/Mion)",
    )
    .ok()
}

/// Sends a best-effort webhook notification when enabled and subscribed to `event`.
pub async fn notify_webhook(mion: &Mion, settings: &ServerSettings, event: &str, message: &str) {
    if !settings.webhook_enabled || settings.webhook_url.trim().is_empty() {
        return;
    }
    if !settings.webhook_events.iter().any(|e| e == event) {
        return;
    }
    let request = match build_notification(&settings.webhook_url, event, message) {
        Ok(request) => request,
        Err(err) => {
            tracing::warn!(event, error = %err, "Skipped webhook notification");
            return;
        }
    };
    if ssrf::validate_outbound_url(&request.target, mion.allow_private_urls)
        .await
        .is_err()
    {
        return;
    }
    let Some(client) = build_client(mion.allow_private_urls) else {
        return;
    };
    if let Err(err) = client
        .post(&request.target)
        .header(reqwest::header::CONTENT_TYPE, request.content_type)
        .body(request.body)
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) = fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).await {
            tracing::warn!(error = %err, "Failed to restrict server settings file permissions");
        }
    }
    fs::rename(&tmp, &path).await?;
    guard.disarm();
    Ok(())
}

pub async fn show(Authenticated(user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }
    let settings = load_settings(&mion).await;
    Ok(Json(settings_payload(&settings)).into_response())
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
    if let Some(template) = input.download_filename_template {
        current.download_filename_template = template.trim().chars().take(160).collect();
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
    if let Some(provider) = input.transcription_provider {
        let trimmed = provider.trim().to_ascii_lowercase();
        if !trimmed.is_empty() && transcript::Provider::parse(&trimmed).is_none() {
            return Ok(ApiError::bad_request(format!("Unknown transcription provider: {trimmed}")).into_response());
        }
        current.transcription_provider = trimmed;
    }
    if let Some(api_key) = input.transcription_api_key {
        current.transcription_api_key = api_key.trim().to_string();
    }
    if let Some(base_url) = input.transcription_base_url {
        let trimmed = base_url.trim().to_string();
        if !trimmed.is_empty()
            && let Err(err) = ssrf::validate_outbound_url(&trimmed, mion.allow_private_urls).await
        {
            return Ok(ApiError::bad_request(err.to_string()).into_response());
        }
        current.transcription_base_url = trimmed;
    }
    if let Some(model) = input.transcription_model {
        current.transcription_model = model.trim().to_string();
    }
    if let Some(language) = input.transcription_language {
        current.transcription_language = language.trim().to_string();
    }
    if let Some(binary) = input.transcription_local_binary {
        current.transcription_local_binary = binary.trim().to_string();
    }
    if let Some(local_model) = input.transcription_local_model {
        current.transcription_local_model = local_model.trim().to_string();
    }
    if let Some(provider) = input.embedding_provider {
        let trimmed = provider.trim().to_ascii_lowercase();
        if !trimmed.is_empty() && embeddings::EmbeddingProvider::parse(&trimmed).is_none() {
            return Ok(ApiError::bad_request(format!("Unknown embedding provider: {trimmed}")).into_response());
        }
        current.embedding_provider = trimmed;
    }
    if let Some(api_key) = input.embedding_api_key {
        current.embedding_api_key = api_key.trim().to_string();
    }
    if let Some(base_url) = input.embedding_base_url {
        let trimmed = base_url.trim().to_string();
        if !trimmed.is_empty()
            && let Err(err) = ssrf::validate_outbound_url(&trimmed, mion.allow_private_urls).await
        {
            return Ok(ApiError::bad_request(err.to_string()).into_response());
        }
        current.embedding_base_url = trimmed;
    }
    if let Some(model) = input.embedding_model {
        current.embedding_model = model.trim().to_string();
    }
    if let Some(provider) = input.rag_provider {
        let trimmed = provider.trim().to_ascii_lowercase();
        if !trimmed.is_empty() && embeddings::EmbeddingProvider::parse(&trimmed).is_none() {
            return Ok(ApiError::bad_request(format!("Unknown RAG provider: {trimmed}")).into_response());
        }
        current.rag_provider = trimmed;
    }
    if let Some(api_key) = input.rag_api_key {
        current.rag_api_key = api_key.trim().to_string();
    }
    if let Some(base_url) = input.rag_base_url {
        let trimmed = base_url.trim().to_string();
        if !trimmed.is_empty()
            && let Err(err) = ssrf::validate_outbound_url(&trimmed, mion.allow_private_urls).await
        {
            return Ok(ApiError::bad_request(err.to_string()).into_response());
        }
        current.rag_base_url = trimmed;
    }
    if let Some(model) = input.rag_model {
        current.rag_model = model.trim().to_string();
    }

    if let Err(err) = save_settings(&mion, &current).await {
        return Ok(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", err.to_string()).into_response());
    }

    Ok(Json(settings_payload(&current)).into_response())
}

pub async fn test_transcription(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let settings = load_settings(&mion).await;
    let config = transcription_config(&settings);
    let provider = match transcript::validate_config(&config) {
        Ok(provider) => provider,
        Err(err) => return Ok(ApiError::bad_request(err.to_string()).into_response()),
    };
    if provider == transcript::Provider::Local && !std::path::Path::new(&config.local_model).is_file() {
        return Ok(ApiError::bad_request("Local transcription model file was not found.").into_response());
    }

    Ok(Json(json!({ "ok": true, "provider": provider.as_str() })).into_response())
}

pub async fn test_embedding(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }
    let settings = load_settings(&mion).await;
    let config = embedding_config(&settings);
    let (provider, model) = match embeddings::validate_config(&config) {
        Ok(value) => value,
        Err(err) => return Ok(ApiError::bad_request(err).into_response()),
    };
    match embeddings::embed_texts(&config, &["Mion embedding test".to_string()], mion.allow_private_urls).await {
        Ok(vectors) => {
            let dimension = vectors.first().map_or(0, Vec::len);
            Ok(Json(json!({
                "ok": true,
                "provider": provider.as_str(),
                "model": model,
                "dimension": dimension,
            }))
            .into_response())
        }
        Err(err) => Ok(ApiError::new(StatusCode::BAD_GATEWAY, "EMBEDDING_FAILED", err).into_response()),
    }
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
    let request = match build_notification(target, "test", "Mion webhook test notification") {
        Ok(request) => request,
        Err(err) => return Ok(ApiError::bad_request(err).into_response()),
    };
    if let Err(err) = ssrf::validate_outbound_url(&request.target, mion.allow_private_urls).await {
        return Ok(ApiError::bad_request(err.to_string()).into_response());
    }

    let Some(client) = build_client(mion.allow_private_urls) else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            "Failed to build HTTP client.",
        )
        .into_response());
    };

    let res = client
        .post(&request.target)
        .header(reqwest::header::CONTENT_TYPE, request.content_type)
        .body(request.body)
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

pub async fn system_info(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let db_path = backup::sqlite_database_path().await;
    let db_bytes = match db_path.as_deref() {
        Some(path) => fs::metadata(path).await.map_or(0, |m| m.len()),
        None => 0,
    };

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
        "db_available": db_path.is_some(),
        "media_bytes": media_bytes,
        "downloaded_files": files.len(),
        "podcast_count": podcasts.len(),
        "failed_feeds": failed_feeds,
        "episode_count": episode_count,
        "user_count": user_count,
    }))
    .into_response())
}

pub async fn backup(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let bytes = match backup::snapshot_bytes().await {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(ApiError::not_found("SQLite database is not in use.").into_response()),
        Err(err) => {
            tracing::warn!(error = %err, "failed to create database backup snapshot");
            return Ok(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
                "Failed to create database backup.",
            )
            .into_response());
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn parse_body(req: &NotificationRequest) -> Value {
        serde_json::from_slice(&req.body).expect("json body")
    }

    #[test]
    fn generic_webhook_uses_json_envelope() {
        let req = build_notification("https://hooks.example.com/webhook", "new_episode", "New episode").unwrap();
        assert_eq!(req.content_type, "application/json");
        let body = parse_body(&req);
        assert_eq!(body["event"], "new_episode");
        assert_eq!(body["text"], "New episode");
        assert_eq!(body["message"], "New episode");
        assert_eq!(body["source"], "mion");
    }

    #[test]
    fn ntfy_webhook_posts_plain_text() {
        let req = build_notification("https://ntfy.sh/mion-alerts", "new_episode", "New episode").unwrap();
        assert_eq!(req.content_type, "text/plain; charset=utf-8");
        assert_eq!(String::from_utf8(req.body).unwrap(), "New episode");
        assert_eq!(req.target, "https://ntfy.sh/mion-alerts");
    }

    #[test]
    fn ntfy_scheme_is_normalized_to_https() {
        let req = build_notification("ntfy://ntfy.sh/mion-alerts", "test", "hello").unwrap();
        assert_eq!(req.target, "https://ntfy.sh/mion-alerts");
    }

    #[test]
    fn gotify_webhook_uses_title_message_payload() {
        let req = build_notification(
            "https://gotify.example.com/message?token=secret",
            "feed_error",
            "Feed failed",
        )
        .unwrap();
        assert_eq!(req.content_type, "application/json");
        let body = parse_body(&req);
        assert_eq!(body["message"], "Feed failed");
        assert_eq!(body["priority"], 5);
        assert_eq!(body["title"], "Mion");
    }

    #[test]
    fn gotify_is_detected_by_message_path_and_token() {
        let req = build_notification(
            "https://push.example.com/message?token=secret",
            "new_episode",
            "Episode",
        )
        .unwrap();
        let body = parse_body(&req);
        assert_eq!(body["message"], "Episode");
        assert_eq!(body["priority"], 3);
    }

    #[test]
    fn telegram_webhook_requires_and_uses_chat_id() {
        let req = build_notification(
            "https://api.telegram.org/bot123:abc/sendMessage?chat_id=42",
            "new_episode",
            "New episode",
        )
        .unwrap();
        let body = parse_body(&req);
        assert_eq!(body["chat_id"], "42");
        assert_eq!(body["text"], "New episode");

        assert!(build_notification("https://api.telegram.org/bot123:abc/sendMessage", "new_episode", "x").is_err());
    }
}
