use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::server_settings;
use crate::models::User;
use crate::services::embeddings;

use super::search::search_for_user;
use super::{CHAT_TIMEOUT, MAX_CHAT_RESPONSE_BYTES, USER_AGENT};

#[derive(Debug)]
pub enum AskError {
    BadRequest(String),
    NotConfigured(String),
    Upstream(String),
}

pub(super) struct ChatConfig {
    pub(super) provider: embeddings::EmbeddingProvider,
    pub(super) api_key: String,
    pub(super) base_url: String,
    pub(super) model: String,
}

pub(super) fn chat_config(settings: &server_settings::ServerSettings) -> Result<ChatConfig, AskError> {
    let provider_raw = if settings.rag_provider.trim().is_empty() {
        settings.embedding_provider.trim()
    } else {
        settings.rag_provider.trim()
    };
    if provider_raw.is_empty() {
        return Err(AskError::NotConfigured(
            "RAG provider is not configured. Set an embedding provider or RAG provider in server settings.".to_string(),
        ));
    }
    let provider = embeddings::EmbeddingProvider::parse(provider_raw)
        .ok_or_else(|| AskError::NotConfigured(format!("Unknown RAG provider: {provider_raw}")))?;
    let api_key = {
        let rag = settings.rag_api_key.trim();
        if rag.is_empty() {
            settings.embedding_api_key.trim().to_string()
        } else {
            rag.to_string()
        }
    };
    if provider.requires_api_key() && api_key.is_empty() {
        return Err(AskError::NotConfigured(
            "RAG API key or embedding API key is required for this provider.".to_string(),
        ));
    }
    let base_url = {
        let rag = settings.rag_base_url.trim();
        if rag.is_empty() {
            settings.embedding_base_url.trim().to_string()
        } else {
            rag.to_string()
        }
    };
    let model = {
        let configured = settings.rag_model.trim();
        if configured.is_empty() {
            provider.default_chat_model().to_string()
        } else {
            configured.to_string()
        }
    };
    Ok(ChatConfig {
        provider,
        api_key,
        base_url,
        model,
    })
}

async fn chat_completion(
    config: &ChatConfig,
    system: &str,
    user: &str,
    allow_private_urls: bool,
) -> Result<String, String> {
    let client = crate::support::http::build_client(allow_private_urls, CHAT_TIMEOUT, USER_AGENT)
        .map_err(|err| err.to_string())?;
    let (url, ollama) = match config.provider {
        embeddings::EmbeddingProvider::Ollama => {
            let root = {
                let trimmed = config.base_url.trim().trim_end_matches('/');
                if trimmed.is_empty() {
                    "http://127.0.0.1:11434"
                } else {
                    trimmed
                }
            };
            let endpoint = if root.ends_with("/api/chat") {
                root.to_string()
            } else {
                format!("{root}/api/chat")
            };
            (endpoint, true)
        }
        _ => {
            let root = {
                let trimmed = config.base_url.trim().trim_end_matches('/');
                if trimmed.is_empty() {
                    config.provider.default_base()
                } else {
                    trimmed
                }
            };
            let endpoint = if root.ends_with("/chat/completions") {
                root.to_string()
            } else {
                format!("{root}/chat/completions")
            };
            (endpoint, false)
        }
    };
    crate::support::ssrf::validate_outbound_url(&url, allow_private_urls)
        .await
        .map_err(|err| err.to_string())?;
    let body = if ollama {
        json!({
            "model": config.model,
            "stream": false,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user }
            ]
        })
    } else {
        json!({
            "model": config.model,
            "temperature": 0.2,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user }
            ]
        })
    };
    let mut request = client.post(&url).json(&body);
    if !config.api_key.is_empty() {
        request = request.bearer_auth(&config.api_key);
    }
    let response = request.send().await.map_err(|err| err.to_string())?;
    let status = response.status();
    let bytes = crate::support::http::read_limited_body(response, MAX_CHAT_RESPONSE_BYTES, "Chat provider")
        .await
        .map_err(|err| err.to_string())?;
    if !status.is_success() {
        let snippet = String::from_utf8_lossy(&bytes[..bytes.len().min(400)]).into_owned();
        return Err(format!(
            "Chat provider returned HTTP {}: {}",
            status.as_u16(),
            snippet.trim()
        ));
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|err| format!("Invalid chat response: {err}"))?;
    let content = if ollama {
        value
            .get("message")
            .and_then(|message| message.get("content"))
            .and_then(Value::as_str)
    } else {
        value
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
            .and_then(|choice| choice.get("message"))
            .and_then(|message| message.get("content"))
            .and_then(Value::as_str)
    };
    content
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| "Chat provider returned no message content.".to_string())
}

/// Runs a one-off chat completion with the configured RAG provider.
///
/// # Errors
///
/// Returns an error message when the provider is not configured or the request fails.
pub async fn chat_for_settings(
    settings: &server_settings::ServerSettings,
    system: &str,
    user_prompt: &str,
    allow_private_urls: bool,
) -> Result<String, String> {
    let config = chat_config(settings).map_err(|err| match err {
        AskError::BadRequest(message) | AskError::NotConfigured(message) | AskError::Upstream(message) => message,
    })?;
    chat_completion(&config, system, user_prompt, allow_private_urls).await
}

fn format_timestamp(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

/// Answers a question with timestamped citations from the user's accessible transcripts.
///
/// # Errors
///
/// Returns `AskError` when the question or configuration is invalid or the chat provider fails.
pub async fn ask(user: &User, mion: &Mion, question: &str, limit: u64) -> Result<Value, AskError> {
    let question = question.trim();
    if question.is_empty() {
        return Err(AskError::BadRequest("Question must not be empty.".to_string()));
    }
    if question.chars().count() > 2000 {
        return Err(AskError::BadRequest(
            "Question is too long (max 2000 characters).".to_string(),
        ));
    }
    let settings = server_settings::load_settings(mion).await;
    let chat = chat_config(&settings)?;
    let retrieval_limit = limit.clamp(1, 12);
    let search = search_for_user(user, mion, question, "hybrid", retrieval_limit, 0)
        .await
        .map_err(|err| AskError::Upstream(err.to_string()))?;
    let results = search
        .get("results")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if results.is_empty() {
        return Ok(json!({
            "answer": "",
            "citations": [],
            "model": chat.model,
            "notice": "no_context",
            "semantic_available": search.get("semantic_available"),
            "warning": search.get("warning"),
        }));
    }
    let mut contexts = Vec::new();
    let mut prompt_parts = Vec::new();
    for (index, item) in results.iter().enumerate() {
        let number = index + 1;
        let episode_id = item.get("episode_id").and_then(Value::as_u64).unwrap_or(0);
        let episode_title = item.get("episode_title").and_then(Value::as_str).unwrap_or("Episode");
        let podcast_title = item.get("podcast_title").and_then(Value::as_str).unwrap_or("Podcast");
        let start_time = item.get("start_time").and_then(Value::as_f64).unwrap_or(0.0);
        let snippet = item.get("snippet").and_then(Value::as_str).unwrap_or("");
        prompt_parts.push(format!(
            "[{number}] {podcast_title} — {episode_title} ({})\n{snippet}",
            format_timestamp(start_time)
        ));
        contexts.push(json!({
            "index": number,
            "episode_id": episode_id,
            "podcast_title": podcast_title,
            "episode_title": episode_title,
            "image_url": item.get("image_url"),
            "published_at": item.get("published_at"),
            "start_time": start_time,
            "snippet": snippet,
            "source": item.get("source"),
        }));
    }
    let system = "You answer questions about a user's podcast library using only the provided transcript excerpts. Cite every claim with bracketed source numbers like [1] that match the excerpts. If the excerpts do not contain the answer, say that you could not find it in the library. Keep the answer concise and reply in the same language as the question.";
    let user_prompt = format!(
        "Transcript excerpts:\n{}\n\nQuestion: {question}",
        prompt_parts.join("\n\n")
    );
    let answer = chat_completion(&chat, system, &user_prompt, mion.allow_private_urls)
        .await
        .map_err(AskError::Upstream)?;
    Ok(json!({
        "answer": answer,
        "citations": contexts,
        "model": chat.model,
        "semantic_available": search.get("semantic_available"),
        "warning": search.get("warning"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_timestamps() {
        assert_eq!(format_timestamp(5.4), "0:05");
        assert_eq!(format_timestamp(125.0), "2:05");
        assert_eq!(format_timestamp(3725.0), "1:02:05");
    }
}
