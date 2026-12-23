mod handlers;
mod webhook;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::fs;

use crate::config::mion::Mion;
use crate::services::embeddings::EmbeddingConfig;
use crate::services::transcript::TranscriptionConfig;
use crate::support::storage::{TempFileGuard, resolve_path};

pub use handlers::{ModelsQuery, backup, list_models, show, system_info, test_embedding, test_transcription, update};
pub use webhook::{notify_webhook, test_webhook};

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
    pub vapid_private_key: String,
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
            vapid_private_key: String::new(),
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

#[laravel::input]
#[validate(authenticated)]
pub struct WebhookTestRequest {
    pub url: Option<String>,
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

pub(super) fn settings_payload(settings: &ServerSettings) -> Value {
    let mut value = serde_json::to_value(settings).unwrap_or_else(|_| json!({}));
    if let Some(obj) = value.as_object_mut() {
        obj.remove("vapid_private_key");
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

pub(crate) async fn save_settings(mion: &Mion, settings: &ServerSettings) -> std::io::Result<()> {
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
