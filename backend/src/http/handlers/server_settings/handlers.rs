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
    UpdateServerSettingsRequest, embedding_config, load_settings, save_settings, settings_payload,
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
