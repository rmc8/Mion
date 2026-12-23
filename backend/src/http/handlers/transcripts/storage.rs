use laravel::model::{create, update};
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::models::{Episode, EpisodeTranscript};
use crate::services::transcript::{ParsedTranscript, TranscriptSegment};

/// Finds an episode only when the user can access its podcast.
///
/// # Errors
///
/// Returns a database error if the lookup fails.
pub async fn accessible_episode(user_id: u64, episode_id: u64) -> laravel::Result<Option<Episode>> {
    crate::services::access::accessible_episode(user_id, episode_id).await
}

/// Serializes a stored transcript row for API and MCP responses.
#[must_use]
pub fn transcript_payload(episode_id: u64, row: &EpisodeTranscript) -> Value {
    let segments = row
        .segments
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Vec<TranscriptSegment>>(raw).ok())
        .unwrap_or_default();
    json!({
        "episode_id": episode_id,
        "source": row.source,
        "provider": row.provider,
        "language": row.language,
        "content": row.content,
        "segments": segments,
        "updated_at": row.updated_at,
    })
}

/// Inserts or replaces the single transcript row for an episode.
///
/// # Errors
///
/// Returns a database error if the save fails.
pub async fn save_transcript(
    episode_id: u64,
    source: &str,
    provider: Option<&str>,
    parsed: &ParsedTranscript,
) -> laravel::Result<EpisodeTranscript> {
    let segments = serde_json::to_string(&parsed.segments).ok();
    let language = parsed.language.as_deref();
    if let Some(mut existing) = EpisodeTranscript::first_where(EpisodeTranscript::episode_id.eq(episode_id)).await? {
        update!(existing {
            source,
            provider,
            language,
            content: &parsed.content,
            segments: segments.as_deref(),
        })
        .await?;
        Ok(existing)
    } else {
        create!(EpisodeTranscript {
            episode_id,
            source,
            provider,
            language,
            content: &parsed.content,
            segments: segments.as_deref(),
        })
        .await
    }
}

pub(super) async fn index_saved_transcript(mion: &Mion, row: &EpisodeTranscript) {
    if let Err(err) = crate::services::semantic::index_episode_transcript(mion, row).await {
        tracing::debug!(episode_id = row.episode_id, error = %err, "Skipped semantic indexing");
    }
}
