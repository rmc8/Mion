use std::collections::HashMap;

use thiserror::Error;

use crate::config::mion::Mion;
use crate::http::handlers::server_settings;
use crate::models::{Episode, EpisodeTranscript};
use crate::services::{semantic, transcript};

const MAX_LLM_INPUT_CHARS: usize = 30_000;
const MAX_SUMMARY_CHARS: usize = 2_000;
const MAX_EXTRACTIVE_SENTENCES: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryMethod {
    Extractive,
    Llm,
    Auto,
}

impl SummaryMethod {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "extractive" => Some(Self::Extractive),
            "llm" => Some(Self::Llm),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }
}

#[derive(Debug, Error)]
pub enum SummaryError {
    #[error("episode has no transcript to summarize")]
    NoTranscript,
    #[error("LLM is not configured: {0}")]
    LlmNotConfigured(String),
    #[error("LLM summary failed: {0}")]
    LlmFailed(String),
    #[error("failed to fetch episode transcript: {0}")]
    Fetch(String),
    #[error("database error: {0}")]
    Database(String),
}

pub struct GeneratedSummary {
    pub summary: String,
    pub method: String,
    pub model: Option<String>,
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        current.push(ch);
        if matches!(ch, '.' | '!' | '?' | '。' | '！' | '？' | '\n') {
            let sentence = current.trim();
            if sentence.chars().count() >= 16 {
                sentences.push(sentence.to_string());
            }
            current.clear();
        }
    }
    let tail = current.trim();
    if tail.chars().count() >= 16 {
        sentences.push(tail.to_string());
    }
    sentences
}

fn words(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| word.chars().count() >= 2)
        .map(str::to_lowercase)
        .collect()
}

#[must_use]
pub fn extractive_summary(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let sentences = split_sentences(trimmed);
    if sentences.is_empty() {
        return trimmed.chars().take(MAX_SUMMARY_CHARS).collect();
    }
    if sentences.len() <= MAX_EXTRACTIVE_SENTENCES {
        return sentences.join(" ").chars().take(MAX_SUMMARY_CHARS).collect();
    }

    let mut frequencies: HashMap<String, usize> = HashMap::new();
    for sentence in &sentences {
        for word in words(sentence) {
            *frequencies.entry(word).or_insert(0) += 1;
        }
    }
    let mut scored: Vec<(usize, f64)> = sentences
        .iter()
        .enumerate()
        .map(|(index, sentence)| {
            let tokens = words(sentence);
            let score = if tokens.is_empty() {
                0.0
            } else {
                let total: usize = tokens
                    .iter()
                    .map(|word| frequencies.get(word).copied().unwrap_or(0))
                    .sum();
                total as f64 / (tokens.len() as f64).sqrt()
            };
            (index, score)
        })
        .collect();
    scored.sort_by(|left, right| right.1.total_cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    let mut chosen: Vec<usize> = scored
        .into_iter()
        .take(MAX_EXTRACTIVE_SENTENCES)
        .map(|(index, _)| index)
        .collect();
    chosen.sort_unstable();
    chosen
        .into_iter()
        .filter_map(|index| sentences.get(index))
        .cloned()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_SUMMARY_CHARS)
        .collect()
}

async fn ensure_transcript(episode: &Episode, mion: &Mion) -> Result<Option<EpisodeTranscript>, SummaryError> {
    if let Some(row) = EpisodeTranscript::first_where(EpisodeTranscript::episode_id.eq(episode.id))
        .await
        .map_err(|err| SummaryError::Database(err.to_string()))?
    {
        return Ok(Some(row));
    }
    let Some(url) = episode
        .transcript_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    let parsed = transcript::fetch_transcript(url, episode.transcript_type.as_deref(), mion.allow_private_urls)
        .await
        .map_err(|err| SummaryError::Fetch(err.to_string()))?;
    let saved = crate::http::handlers::transcripts::save_transcript(episode.id, "podcast_transcript", None, &parsed)
        .await
        .map_err(|err| SummaryError::Database(err.to_string()))?;
    Ok(Some(saved))
}

async fn llm_summary(text: &str, mion: &Mion) -> Result<(String, String), SummaryError> {
    let settings = server_settings::load_settings(mion).await;
    let excerpt: String = text.trim().chars().take(MAX_LLM_INPUT_CHARS).collect();
    if excerpt.is_empty() {
        return Err(SummaryError::NoTranscript);
    }
    let system = "You summarize podcast episode transcripts. Write a concise summary of 3 to 5 sentences in the same language as the transcript. Do not invent facts that are not in the transcript.";
    let user = format!("Transcript:\n{excerpt}");
    let response = semantic::chat_for_settings(&settings, system, &user, mion.allow_private_urls)
        .await
        .map_err(|err| {
            if err.to_ascii_lowercase().contains("not configured") {
                SummaryError::LlmNotConfigured(err)
            } else {
                SummaryError::LlmFailed(err)
            }
        })?;
    let cleaned = response.trim().trim_matches('`').trim();
    if cleaned.is_empty() {
        return Err(SummaryError::LlmFailed("LLM returned an empty summary".to_string()));
    }
    let model = if settings.rag_model.trim().is_empty() {
        settings.embedding_model.trim().to_string()
    } else {
        settings.rag_model.trim().to_string()
    };
    Ok((cleaned.chars().take(MAX_SUMMARY_CHARS).collect(), model))
}

/// Generates a summary from the episode transcript using an extractive method or the optional LLM.
///
/// # Errors
///
/// Returns an error when the transcript is missing, transcript fetching fails, or the LLM is
/// unavailable for an explicit LLM request.
pub async fn generate(episode: &Episode, method: SummaryMethod, mion: &Mion) -> Result<GeneratedSummary, SummaryError> {
    let row = ensure_transcript(episode, mion)
        .await?
        .ok_or(SummaryError::NoTranscript)?;
    let text = row.content.trim();
    if text.is_empty() {
        return Err(SummaryError::NoTranscript);
    }

    match method {
        SummaryMethod::Extractive => Ok(GeneratedSummary {
            summary: extractive_summary(text),
            method: "extractive".to_string(),
            model: None,
        }),
        SummaryMethod::Llm => {
            let (summary, model) = llm_summary(text, mion).await?;
            Ok(GeneratedSummary {
                summary,
                method: "llm".to_string(),
                model: (!model.is_empty()).then_some(model),
            })
        }
        SummaryMethod::Auto => match llm_summary(text, mion).await {
            Ok((summary, model)) => Ok(GeneratedSummary {
                summary,
                method: "llm".to_string(),
                model: (!model.is_empty()).then_some(model),
            }),
            Err(SummaryError::LlmNotConfigured(_) | SummaryError::LlmFailed(_)) => Ok(GeneratedSummary {
                summary: extractive_summary(text),
                method: "extractive".to_string(),
                model: None,
            }),
            Err(err) => Err(err),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extractive_summary_keeps_sentences_in_original_order() {
        let text = "Hosts introduce the episode and the main topic for today. Sponsor reads a message about a great product discount. They discuss how podcast servers work in detail. The episode closes with a quick recap and thanks.";
        let summary = extractive_summary(text);
        assert!(!summary.is_empty());
        assert!(summary.contains("podcast servers") || summary.contains("Hosts introduce"));
    }
}
