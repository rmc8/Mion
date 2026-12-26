use laravel::config::Section;
use laravel::http::{StatusCode, header};
use laravel::prelude::*;
use serde_json::json;
use tokio::fs;

use crate::config::mion::Mion;
use crate::models::{Episode, EpisodeFile, Podcast, User};
use crate::services::backup;
use crate::services::embeddings;
use crate::services::transcript;
use crate::support::api_error::ApiError;
use crate::support::ssrf;

use super::{
    SmtpTestRequest, UpdateServerSettingsRequest, embedding_config, load_settings, save_settings, settings_payload,
    transcription_config,
};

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
    if let Some(secret) = input.webhook_secret {
        current.webhook_secret = secret.trim().to_string();
    }
    if let Some(template) = input.webhook_payload_template {
        current.webhook_payload_template = template.trim().chars().take(2000).collect();
    }
    if let Some(events) = input.webhook_events {
        current.webhook_events = events
            .into_iter()
            .filter(|e| matches!(e.as_str(), "new_episode" | "feed_error" | "download_failed"))
            .collect();
    }
    if let Some(urls) = input.apprise_urls {
        let mut cleaned = Vec::new();
        for url in urls.into_iter().take(20) {
            let trimmed = url.trim().to_string();
            if trimmed.is_empty() {
                continue;
            }
            if let Err(err) = ssrf::validate_outbound_url(&trimmed, mion.allow_private_urls).await {
                return Ok(ApiError::bad_request(err.to_string()).into_response());
            }
            cleaned.push(trimmed);
        }
        current.apprise_urls = cleaned;
    }
    if let Some(v) = input.smtp_enabled {
        current.smtp_enabled = v;
    }
    if let Some(v) = input.smtp_host {
        current.smtp_host = v.trim().to_string();
    }
    if let Some(v) = input.smtp_port {
        current.smtp_port = v.clamp(1, 65535);
    }
    if let Some(v) = input.smtp_username {
        current.smtp_username = v.trim().to_string();
    }
    if let Some(v) = input.smtp_password {
        current.smtp_password = v;
    }
    if let Some(v) = input.smtp_from {
        current.smtp_from = v.trim().to_string();
    }
    if let Some(v) = input.app_public_url {
        current.app_public_url = v.trim().trim_end_matches('/').to_string();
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

pub async fn test_smtp(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<SmtpTestRequest>,
) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }
    let settings = load_settings(&mion).await;
    let Some(config) = crate::services::smtp::SmtpConfig::from_settings(&settings) else {
        return Ok(ApiError::bad_request("SMTP is not enabled or configured.").into_response());
    };
    let recipient = input
        .to
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(&user.email);
    match crate::services::smtp::send_email(
        &config,
        recipient,
        "Mion SMTP test",
        "This is a test notification from Mion.",
    )
    .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true, "to": recipient })).into_response()),
        Err(err) => Ok(ApiError::new(StatusCode::BAD_GATEWAY, "SMTP_FAILED", err).into_response()),
    }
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

#[laravel::query]
pub struct ModelsQuery {
    pub kind: Option<String>,
}

/// Lists available model IDs from the saved provider API (`GET /api/v1/settings/models?kind=rag|embedding|transcription`).
///
/// # Errors
///
/// Returns an error if the user is not an admin or the request fails.
pub async fn list_models(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Query(query): Query<ModelsQuery>,
) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }
    let settings = load_settings(&mion).await;
    let kind = query.kind.as_deref().unwrap_or("rag").trim().to_ascii_lowercase();
    let (raw_provider, raw_base, raw_key, is_ollama) = match kind.as_str() {
        "embedding" => {
            let p = settings.embedding_provider.trim().to_ascii_lowercase();
            let ollama = p == "ollama";
            (p, settings.embedding_base_url, settings.embedding_api_key, ollama)
        }
        "transcription" => {
            let p = settings.transcription_provider.trim().to_ascii_lowercase();
            let ollama = p == "ollama";
            (
                p,
                settings.transcription_base_url,
                settings.transcription_api_key,
                ollama,
            )
        }
        _ => {
            let p = if settings.rag_provider.trim().is_empty() {
                settings.embedding_provider.trim().to_ascii_lowercase()
            } else {
                settings.rag_provider.trim().to_ascii_lowercase()
            };
            let base = if settings.rag_base_url.trim().is_empty() {
                settings.embedding_base_url
            } else {
                settings.rag_base_url
            };
            let key = if settings.rag_api_key.trim().is_empty() {
                settings.embedding_api_key
            } else {
                settings.rag_api_key
            };
            let ollama = p == "ollama";
            (p, base, key, ollama)
        }
    };
    if raw_provider.is_empty() {
        return Ok(ApiError::bad_request("Provider is not configured.").into_response());
    }
    let default_base = embeddings::EmbeddingProvider::parse(&raw_provider)
        .map(embeddings::EmbeddingProvider::default_base)
        .or_else(|| transcript::Provider::parse(&raw_provider).map(transcript::Provider::default_base))
        .unwrap_or("");
    let root = {
        let trimmed = raw_base.trim().trim_end_matches('/');
        if trimmed.is_empty() { default_base } else { trimmed }
    };
    if root.is_empty() {
        return Ok(ApiError::bad_request("Base URL is required for this provider.").into_response());
    }
    let url = if is_ollama {
        let base = root.strip_suffix("/v1").unwrap_or(root);
        format!("{base}/api/tags")
    } else if root.ends_with("/models") {
        root.to_string()
    } else {
        format!("{root}/models")
    };
    if let Err(err) = ssrf::validate_outbound_url(&url, mion.allow_private_urls).await {
        return Ok(ApiError::bad_request(err.to_string()).into_response());
    }
    let Ok(client) = crate::support::http::build_client(
        mion.allow_private_urls,
        std::time::Duration::from_secs(15),
        "Mion/0.1 (+https://github.com/rmc8/Mion)",
    ) else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            "Failed to build HTTP client.",
        )
        .into_response());
    };
    let mut request = client.get(&url);
    if !raw_key.trim().is_empty() {
        request = request.bearer_auth(raw_key.trim());
    }
    let response = match request.send().await {
        Ok(resp) => resp,
        Err(err) => {
            return Ok(ApiError::new(
                StatusCode::BAD_GATEWAY,
                "MODEL_LIST_FAILED",
                format!("Failed to fetch models: {err}"),
            )
            .into_response());
        }
    };
    let status = response.status();
    let bytes = match crate::support::http::read_limited_body(response, 4 * 1024 * 1024, "Model list").await {
        Ok(bytes) => bytes,
        Err(err) => {
            return Ok(ApiError::new(StatusCode::BAD_GATEWAY, "MODEL_LIST_FAILED", err).into_response());
        }
    };
    if !status.is_success() {
        return Ok(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "MODEL_LIST_FAILED",
            format!("Provider returned HTTP {}", status.as_u16()),
        )
        .into_response());
    }
    let value: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(err) => {
            return Ok(ApiError::new(
                StatusCode::BAD_GATEWAY,
                "MODEL_LIST_FAILED",
                format!("Invalid JSON response: {err}"),
            )
            .into_response());
        }
    };
    let mut models: Vec<String> = if is_ollama {
        value
            .get("models")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("name").and_then(serde_json::Value::as_str))
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    } else {
        value
            .get("data")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("id").and_then(serde_json::Value::as_str))
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    models.sort();
    models.dedup();
    Ok(Json(json!({ "models": models })).into_response())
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

/// `POST /api/v1/system/backup/restore` — admin-only SQLite backup restore.
///
/// The uploaded database is validated (SQLite header, integrity check, required tables), the
/// current database is snapshotted under `<db dir>/backups/pre-restore-*.sqlite`, and the upload
/// replaces the live database file. Connections are reopened on the next query.
///
/// # Errors
///
/// Returns a database error if the current database path or snapshot cannot be resolved.
pub async fn restore_backup(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }
    let Some(db_path) = backup::sqlite_database_path().await else {
        return Ok(ApiError::not_found("SQLite database is not in use.").into_response());
    };
    let body = request.into_http().into_body();
    match backup::restore_from_body(body, &db_path).await {
        Ok(()) => Ok(Json(json!({ "restored": true })).into_response()),
        Err(backup::RestoreError::TooLarge) => Ok(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "BACKUP_TOO_LARGE",
            "Backup upload exceeds the maximum size.",
        )
        .into_response()),
        Err(backup::RestoreError::Invalid(message)) => Ok(ApiError::bad_request(message).into_response()),
        Err(backup::RestoreError::Io(message)) => {
            tracing::warn!(error = %message, "failed to restore database backup");
            Ok(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
                "Failed to restore database backup.",
            )
            .into_response())
        }
    }
}
