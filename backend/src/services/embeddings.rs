use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;
use serde_json::json;

use crate::support::http;
use crate::support::ssrf;

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;
const BATCH_SIZE: usize = 16;
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";

#[derive(Debug, Clone)]
pub struct EmbeddingConfig {
    pub provider: String,
    pub api_key: String,
    pub base_url: String,
    pub model: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddingProvider {
    OpenAi,
    OpenRouter,
    Mistral,
    Together,
    Fireworks,
    Voyage,
    Jina,
    OpenAiCompatible,
    OpenCodeGo,
    Bifrost,
    Ollama,
}

impl EmbeddingProvider {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "openai" => Some(Self::OpenAi),
            "openrouter" | "open_router" => Some(Self::OpenRouter),
            "mistral" => Some(Self::Mistral),
            "together" | "together_ai" => Some(Self::Together),
            "fireworks" | "fireworks_ai" => Some(Self::Fireworks),
            "voyage" | "voyageai" | "voyage_ai" => Some(Self::Voyage),
            "jina" | "jinaai" | "jina_ai" => Some(Self::Jina),
            "openai_compatible" | "compatible" | "custom" => Some(Self::OpenAiCompatible),
            "opencodego" | "opencode_go" => Some(Self::OpenCodeGo),
            "bifrost" => Some(Self::Bifrost),
            "ollama" => Some(Self::Ollama),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::OpenRouter => "openrouter",
            Self::Mistral => "mistral",
            Self::Together => "together",
            Self::Fireworks => "fireworks",
            Self::Voyage => "voyage",
            Self::Jina => "jina",
            Self::OpenAiCompatible => "openai_compatible",
            Self::OpenCodeGo => "opencodego",
            Self::Bifrost => "bifrost",
            Self::Ollama => "ollama",
        }
    }

    #[must_use]
    pub fn default_base(self) -> &'static str {
        match self {
            Self::OpenAi | Self::OpenAiCompatible => "https://api.openai.com/v1",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Mistral => "https://api.mistral.ai/v1",
            Self::Together => "https://api.together.xyz/v1",
            Self::Fireworks => "https://api.fireworks.ai/inference/v1",
            Self::Voyage => "https://api.voyageai.com/v1",
            Self::Jina => "https://api.jina.ai/v1",
            Self::OpenCodeGo | Self::Bifrost => "",
            Self::Ollama => "http://127.0.0.1:11434",
        }
    }

    #[must_use]
    pub fn default_model(self) -> &'static str {
        match self {
            Self::OpenAi | Self::OpenAiCompatible | Self::OpenCodeGo | Self::Bifrost => "text-embedding-3-small",
            Self::OpenRouter => "openai/text-embedding-3-small",
            Self::Mistral => "mistral-embed",
            Self::Together => "togethercomputer/m2-bert-80M-8k-retrieval",
            Self::Fireworks => "nomic-ai/nomic-embed-text-v1.5",
            Self::Voyage => "voyage-3-lite",
            Self::Jina => "jina-embeddings-v3",
            Self::Ollama => "nomic-embed-text",
        }
    }

    #[must_use]
    pub fn default_chat_model(self) -> &'static str {
        match self {
            Self::Ollama => "llama3.1",
            Self::OpenRouter => "openai/gpt-4o-mini",
            Self::Mistral => "mistral-small-latest",
            Self::Together => "meta-llama/Llama-3.3-70B-Instruct-Turbo",
            Self::Fireworks => "accounts/fireworks/models/llama-v3p3-70b-instruct",
            _ => "gpt-4o-mini",
        }
    }

    #[must_use]
    pub fn requires_api_key(self) -> bool {
        !matches!(
            self,
            Self::Ollama | Self::OpenAiCompatible | Self::OpenCodeGo | Self::Bifrost
        )
    }
}

/// Validates the embedding configuration and returns the provider plus effective model name.
///
/// # Errors
///
/// Returns a message when the provider is disabled, unknown, or the API key is missing.
pub fn validate_config(config: &EmbeddingConfig) -> Result<(EmbeddingProvider, String), String> {
    let raw = config.provider.trim();
    if raw.is_empty() {
        return Err("Embedding provider is not configured.".to_string());
    }
    let provider = EmbeddingProvider::parse(raw)
        .ok_or_else(|| format!("Unknown embedding provider: {}", raw.to_ascii_lowercase()))?;
    if provider.requires_api_key() && config.api_key.trim().is_empty() {
        return Err("Embedding API key is required for this provider.".to_string());
    }
    let model = {
        let configured = config.model.trim();
        if configured.is_empty() {
            provider.default_model().to_string()
        } else {
            configured.to_string()
        }
    };
    Ok((provider, model))
}

fn endpoint(base: &str, default_base: &str, path: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    let root = if trimmed.is_empty() {
        default_base.trim_end_matches('/')
    } else {
        trimmed
    };
    if root.ends_with(path) {
        root.to_string()
    } else {
        format!("{root}{path}")
    }
}

fn build_client(allow_private: bool) -> Result<Client, String> {
    http::build_client(allow_private, TIMEOUT, USER_AGENT).map_err(|err| err.to_string())
}

/// Embeds a batch of texts through the configured provider.
///
/// # Errors
///
/// Returns an error when configuration is invalid, the provider is unreachable, or the
/// response shape does not match the request.
pub async fn embed_texts(
    config: &EmbeddingConfig,
    texts: &[String],
    allow_private_urls: bool,
) -> Result<Vec<Vec<f32>>, String> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let (provider, model) = validate_config(config)?;
    let mut all = Vec::with_capacity(texts.len());
    for batch in texts.chunks(BATCH_SIZE) {
        let mut vectors = embed_batch(provider, config, &model, batch, allow_private_urls).await?;
        if vectors.len() != batch.len() {
            return Err(format!(
                "Embedding provider returned {} vectors for {} inputs.",
                vectors.len(),
                batch.len()
            ));
        }
        all.append(&mut vectors);
    }
    let mut dimension: Option<usize> = None;
    for vector in &all {
        if vector.is_empty() {
            return Err("Embedding provider returned an empty vector.".to_string());
        }
        if !vector.iter().all(|value| value.is_finite()) {
            return Err("Embedding provider returned a non-finite value.".to_string());
        }
        match dimension {
            Some(expected) if expected != vector.len() => {
                return Err(format!(
                    "Embedding dimension mismatch: expected {expected}, got {}.",
                    vector.len()
                ));
            }
            Some(_) => {}
            None => dimension = Some(vector.len()),
        }
    }
    Ok(all)
}

#[derive(Debug, Deserialize)]
struct OpenAiEmbeddingItem {
    embedding: Vec<f32>,
}

#[derive(Debug, Deserialize)]
struct OpenAiEmbeddingResponse {
    #[serde(default)]
    data: Vec<OpenAiEmbeddingItem>,
}

#[derive(Debug, Deserialize)]
struct OllamaEmbeddingResponse {
    #[serde(default)]
    embeddings: Vec<Vec<f32>>,
}

async fn embed_batch(
    provider: EmbeddingProvider,
    config: &EmbeddingConfig,
    model: &str,
    texts: &[String],
    allow_private_urls: bool,
) -> Result<Vec<Vec<f32>>, String> {
    let (url, ollama) = match provider {
        EmbeddingProvider::Ollama => (endpoint(&config.base_url, provider.default_base(), "/api/embed"), true),
        _ => (
            endpoint(&config.base_url, provider.default_base(), "/embeddings"),
            false,
        ),
    };
    ssrf::validate_outbound_url(&url, allow_private_urls)
        .await
        .map_err(|err| err.to_string())?;
    let client = build_client(allow_private_urls)?;
    let body = json!({ "model": model, "input": texts });
    let mut request = client.post(&url).json(&body);
    let key = config.api_key.trim();
    if !key.is_empty() {
        request = request.bearer_auth(key);
    }
    let response = request.send().await.map_err(|err| err.to_string())?;
    let status = response.status();
    let bytes = http::read_limited_body(response, MAX_RESPONSE_BYTES, "Embedding provider").await?;
    if !status.is_success() {
        let snippet: String = String::from_utf8_lossy(&bytes[..bytes.len().min(400)]).into_owned();
        return Err(format!(
            "Embedding provider returned HTTP {}: {}",
            status.as_u16(),
            snippet.trim()
        ));
    }
    if ollama {
        let parsed: OllamaEmbeddingResponse =
            serde_json::from_slice(&bytes).map_err(|err| format!("Failed to parse Ollama embeddings: {err}"))?;
        Ok(parsed.embeddings)
    } else {
        let parsed: OpenAiEmbeddingResponse =
            serde_json::from_slice(&bytes).map_err(|err| format!("Failed to parse embeddings response: {err}"))?;
        Ok(parsed.data.into_iter().map(|item| item.embedding).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_parse_and_expose_defaults() {
        assert_eq!(EmbeddingProvider::parse("OpenAI"), Some(EmbeddingProvider::OpenAi));
        assert_eq!(
            EmbeddingProvider::parse("openai-compatible"),
            Some(EmbeddingProvider::OpenAiCompatible)
        );
        assert_eq!(EmbeddingProvider::parse("ollama"), Some(EmbeddingProvider::Ollama));
        assert_eq!(EmbeddingProvider::parse("unknown"), None);
        assert_eq!(EmbeddingProvider::Ollama.default_base(), "http://127.0.0.1:11434");
        assert_eq!(EmbeddingProvider::OpenAi.default_model(), "text-embedding-3-small");
    }

    #[test]
    fn validate_config_requires_provider_and_key_for_openai() {
        let disabled = EmbeddingConfig {
            provider: String::new(),
            api_key: String::new(),
            base_url: String::new(),
            model: String::new(),
        };
        assert!(validate_config(&disabled).is_err());
        let missing_key = EmbeddingConfig {
            provider: "openai".to_string(),
            api_key: String::new(),
            base_url: String::new(),
            model: String::new(),
        };
        assert!(validate_config(&missing_key).is_err());
        let ollama = EmbeddingConfig {
            provider: "ollama".to_string(),
            api_key: String::new(),
            base_url: String::new(),
            model: String::new(),
        };
        assert_eq!(
            validate_config(&ollama).map(|(_, model)| model).as_deref(),
            Ok("nomic-embed-text")
        );
    }

    #[test]
    fn endpoint_appends_path_unless_already_present() {
        assert_eq!(
            endpoint("http://host/v1", "https://api.openai.com/v1", "/embeddings"),
            "http://host/v1/embeddings"
        );
        assert_eq!(
            endpoint("http://host/v1/embeddings", "https://api.openai.com/v1", "/embeddings"),
            "http://host/v1/embeddings"
        );
        assert_eq!(
            endpoint("", "https://api.openai.com/v1", "/embeddings"),
            "https://api.openai.com/v1/embeddings"
        );
    }
}
