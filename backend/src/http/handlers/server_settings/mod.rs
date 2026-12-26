mod handlers;
mod webhook;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::fs;

use crate::config::mion::Mion;
use crate::services::embeddings::EmbeddingConfig;
use crate::services::transcript::TranscriptionConfig;
use crate::support::secret_box;
use crate::support::storage::{TempFileGuard, resolve_path};

pub use handlers::{
    ModelsQuery, backup, list_models, restore_backup, show, system_info, test_embedding, test_smtp, test_transcription,
    update,
};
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
    pub webhook_secret: String,
    pub webhook_payload_template: String,
    pub webhook_events: Vec<String>,
    pub apprise_urls: Vec<String>,
    pub smtp_enabled: bool,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_username: String,
    pub smtp_password: String,
    pub smtp_from: String,
    pub app_public_url: String,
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
            webhook_secret: String::new(),
            webhook_payload_template: String::new(),
            webhook_events: vec![
                "new_episode".to_string(),
                "feed_error".to_string(),
                "download_failed".to_string(),
            ],
            apprise_urls: Vec::new(),
            smtp_enabled: false,
            smtp_host: String::new(),
            smtp_port: 587,
            smtp_username: String::new(),
            smtp_password: String::new(),
            smtp_from: String::new(),
            app_public_url: String::new(),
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
    pub webhook_secret: Option<String>,
    pub webhook_payload_template: Option<String>,
    pub webhook_events: Option<Vec<String>>,
    pub apprise_urls: Option<Vec<String>>,
    pub smtp_enabled: Option<bool>,
    pub smtp_host: Option<String>,
    pub smtp_port: Option<u16>,
    pub smtp_username: Option<String>,
    pub smtp_password: Option<String>,
    pub smtp_from: Option<String>,
    pub app_public_url: Option<String>,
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

#[laravel::input]
#[validate(authenticated)]
pub struct SmtpTestRequest {
    pub to: Option<String>,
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
        obj.insert("webhook_secret".to_string(), json!(""));
        obj.insert(
            "webhook_secret_set".to_string(),
            json!(!settings.webhook_secret.trim().is_empty()),
        );
        obj.insert("smtp_password".to_string(), json!(""));
        obj.insert(
            "smtp_password_set".to_string(),
            json!(!settings.smtp_password.trim().is_empty()),
        );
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

fn decrypt_field(name: &str, value: &mut String) {
    if value.is_empty() || !secret_box::is_encrypted(value) {
        return;
    }
    match secret_box::decrypt_if_configured(value) {
        Some(plain) => *value = plain,
        None => {
            tracing::warn!(
                field = name,
                "Failed to decrypt server setting secret; check APP_KEY configuration"
            );
            value.clear();
        }
    }
}

fn encrypt_secrets(settings: &mut ServerSettings) {
    settings.webhook_secret = secret_box::encrypt_if_configured(&settings.webhook_secret);
    settings.smtp_password = secret_box::encrypt_if_configured(&settings.smtp_password);
    settings.transcription_api_key = secret_box::encrypt_if_configured(&settings.transcription_api_key);
    settings.embedding_api_key = secret_box::encrypt_if_configured(&settings.embedding_api_key);
    settings.rag_api_key = secret_box::encrypt_if_configured(&settings.rag_api_key);
    settings.vapid_private_key = secret_box::encrypt_if_configured(&settings.vapid_private_key);
}

fn decrypt_secrets(settings: &mut ServerSettings) {
    decrypt_field("webhook_secret", &mut settings.webhook_secret);
    decrypt_field("smtp_password", &mut settings.smtp_password);
    decrypt_field("transcription_api_key", &mut settings.transcription_api_key);
    decrypt_field("embedding_api_key", &mut settings.embedding_api_key);
    decrypt_field("rag_api_key", &mut settings.rag_api_key);
    decrypt_field("vapid_private_key", &mut settings.vapid_private_key);
}

pub async fn load_settings(mion: &Mion) -> ServerSettings {
    let path = settings_path(mion);
    match fs::read(&path).await {
        Ok(bytes) => match serde_json::from_slice::<ServerSettings>(&bytes) {
            Ok(mut settings) => {
                decrypt_secrets(&mut settings);
                settings
            }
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
    let mut persisted = settings.clone();
    encrypt_secrets(&mut persisted);
    let encoded =
        serde_json::to_vec_pretty(&persisted).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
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
