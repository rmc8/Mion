use super::{TranscriptError, TranscriptionConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    OpenAi,
    Groq,
    Google,
    OpenRouter,
    Bifrost,
    OpenCodeGo,
    Ollama,
    Local,
    OpenAiCompatible,
    Deepgram,
    AssemblyAi,
    ElevenLabs,
    Mistral,
    Together,
    Fireworks,
    AzureOpenAi,
}

impl Provider {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        match normalized.as_str() {
            "openai" => Some(Self::OpenAi),
            "groq" => Some(Self::Groq),
            "google" | "gemini" | "google_ai" | "googleai" => Some(Self::Google),
            "openrouter" | "open_router" => Some(Self::OpenRouter),
            "bifrost" => Some(Self::Bifrost),
            "opencodego" | "opencode_go" => Some(Self::OpenCodeGo),
            "ollama" => Some(Self::Ollama),
            "local" | "whisper_cli" | "whisper" => Some(Self::Local),
            "openai_compatible" | "compatible" | "custom" => Some(Self::OpenAiCompatible),
            "deepgram" => Some(Self::Deepgram),
            "assemblyai" | "assembly_ai" => Some(Self::AssemblyAi),
            "elevenlabs" | "eleven_labs" => Some(Self::ElevenLabs),
            "mistral" => Some(Self::Mistral),
            "together" | "together_ai" => Some(Self::Together),
            "fireworks" | "fireworks_ai" => Some(Self::Fireworks),
            "azure_openai" | "azureopenai" | "azure" => Some(Self::AzureOpenAi),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Groq => "groq",
            Self::Google => "google",
            Self::OpenRouter => "openrouter",
            Self::Bifrost => "bifrost",
            Self::OpenCodeGo => "opencodego",
            Self::Ollama => "ollama",
            Self::Local => "local",
            Self::OpenAiCompatible => "openai_compatible",
            Self::Deepgram => "deepgram",
            Self::AssemblyAi => "assemblyai",
            Self::ElevenLabs => "elevenlabs",
            Self::Mistral => "mistral",
            Self::Together => "together",
            Self::Fireworks => "fireworks",
            Self::AzureOpenAi => "azure_openai",
        }
    }

    #[must_use]
    pub fn default_base(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Groq => "https://api.groq.com/openai/v1",
            Self::Google => "https://generativelanguage.googleapis.com",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Deepgram => "https://api.deepgram.com/v1",
            Self::AssemblyAi => "https://api.assemblyai.com/v2",
            Self::ElevenLabs => "https://api.elevenlabs.io/v1",
            Self::Mistral => "https://api.mistral.ai/v1",
            Self::Together => "https://api.together.xyz/v1",
            Self::Fireworks => "https://api.fireworks.ai/inference/v1",
            Self::Ollama => "http://localhost:11434/v1",
            Self::Bifrost | Self::OpenCodeGo | Self::OpenAiCompatible | Self::AzureOpenAi | Self::Local => "",
        }
    }

    #[must_use]
    pub fn default_model(self) -> &'static str {
        match self {
            Self::OpenAi | Self::Bifrost | Self::OpenCodeGo | Self::OpenAiCompatible => "whisper-1",
            Self::Groq => "whisper-large-v3-turbo",
            Self::Google => "gemini-2.5-flash",
            Self::OpenRouter => "openai/whisper-large-v3",
            Self::Ollama => "whisper",
            Self::Local => "",
            Self::Deepgram => "nova-3",
            Self::AssemblyAi => "",
            Self::ElevenLabs => "scribe_v1",
            Self::Mistral => "voxtral-mini-latest",
            Self::Together => "openai/whisper-large-v3",
            Self::Fireworks => "whisper-v3",
            Self::AzureOpenAi => "whisper",
        }
    }

    #[must_use]
    pub fn requires_api_key(self) -> bool {
        !matches!(
            self,
            Self::Bifrost | Self::OpenCodeGo | Self::Ollama | Self::OpenAiCompatible | Self::Local
        )
    }

    #[must_use]
    pub fn requires_base_url(self) -> bool {
        matches!(
            self,
            Self::Bifrost | Self::OpenCodeGo | Self::OpenAiCompatible | Self::AzureOpenAi
        )
    }
}

fn smoke_check_config(provider: Provider, config: &TranscriptionConfig) -> Result<(), TranscriptError> {
    if provider.requires_api_key() && config.api_key.trim().is_empty() {
        return Err(TranscriptError::NotConfigured(format!(
            "{} requires an API key.",
            provider.as_str()
        )));
    }
    if provider.requires_base_url() && config.base_url.trim().is_empty() {
        return Err(TranscriptError::NotConfigured(format!(
            "{} requires a base URL.",
            provider.as_str()
        )));
    }
    if provider == Provider::Local && config.local_model.trim().is_empty() {
        return Err(TranscriptError::NotConfigured(
            "Local transcription requires a model path.".to_string(),
        ));
    }
    Ok(())
}

/// Validates that the stored provider settings are sufficient to attempt transcription.
///
/// # Errors
///
/// Returns an error if the provider name is unknown or required credentials are missing.
pub fn validate_config(config: &TranscriptionConfig) -> Result<Provider, TranscriptError> {
    let provider = Provider::parse(&config.provider)
        .ok_or_else(|| TranscriptError::NotConfigured(format!("Unknown provider: {}", config.provider)))?;
    smoke_check_config(provider, config)?;
    Ok(provider)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_parse_should_accept_required_providers() {
        assert_eq!(Provider::parse("OpenAI"), Some(Provider::OpenAi));
        assert_eq!(Provider::parse("groq"), Some(Provider::Groq));
        assert_eq!(Provider::parse("google"), Some(Provider::Google));
        assert_eq!(Provider::parse("openrouter"), Some(Provider::OpenRouter));
        assert_eq!(Provider::parse("bifrost"), Some(Provider::Bifrost));
        assert_eq!(Provider::parse("opencodego"), Some(Provider::OpenCodeGo));
        assert_eq!(Provider::parse("openai-compatible"), Some(Provider::OpenAiCompatible));
        assert_eq!(Provider::parse("ollama"), Some(Provider::Ollama));
        assert_eq!(Provider::parse("local"), Some(Provider::Local));
        assert_eq!(Provider::parse("deepgram"), Some(Provider::Deepgram));
        assert_eq!(Provider::parse("assemblyai"), Some(Provider::AssemblyAi));
        assert_eq!(Provider::parse("elevenlabs"), Some(Provider::ElevenLabs));
        assert_eq!(Provider::parse("azure_openai"), Some(Provider::AzureOpenAi));
        assert_eq!(Provider::parse("unknown"), None);
    }
}
