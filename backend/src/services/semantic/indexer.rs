use std::collections::HashMap;

use laravel::db;
use laravel::model::create;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::server_settings;
use crate::models::{Episode, EpisodeTranscript, TranscriptChunk};
use crate::services::embeddings;
use crate::services::transcript::TranscriptSegment;

use super::ask::chat_config;
use super::chunking::chunk_transcript;
use super::store::{IndexedChunk, vector_store_for};
use super::{backend_name, embedding_model_label};

fn parse_segments(raw: Option<&str>) -> Vec<TranscriptSegment> {
    raw.and_then(|value| serde_json::from_str::<Vec<TranscriptSegment>>(value).ok())
        .unwrap_or_default()
}

/// Chunks a stored transcript, generates embeddings, and replaces its indexed chunks.
///
/// # Errors
///
/// Returns an error when embeddings are not configured, the provider fails, or indexing fails.
pub async fn index_episode_transcript(mion: &Mion, row: &EpisodeTranscript) -> Result<usize, String> {
    let settings = server_settings::load_settings(mion).await;
    let config = server_settings::embedding_config(&settings);
    let (provider, model) = embeddings::validate_config(&config)?;
    let segments = parse_segments(row.segments.as_deref());
    let drafts = chunk_transcript(&row.content, &segments);
    let model_label = embedding_model_label(provider.as_str(), &model);
    let podcast_id = Episode::find(row.episode_id)
        .await
        .map_err(|err| err.to_string())?
        .map_or(0, |episode| episode.podcast_id);
    if drafts.is_empty() {
        let episode_id = row.episode_id;
        db::query!("DELETE FROM transcript_chunks WHERE episode_id = {episode_id}")
            .delete()
            .await
            .map_err(|err| err.to_string())?;
        let store = vector_store_for(mion).await?;
        store.delete_episode(episode_id).await?;
        return Ok(0);
    }
    let texts: Vec<String> = drafts.iter().map(|draft| draft.content.clone()).collect();
    let vectors = embeddings::embed_texts(&config, &texts, mion.allow_private_urls).await?;
    if vectors.len() != drafts.len() {
        return Err("Embedding provider returned an unexpected number of vectors.".to_string());
    }
    let episode_id = row.episode_id;
    let store = vector_store_for(mion).await?;
    let chunks = db::transaction(async |_| {
        db::query!("DELETE FROM transcript_chunks WHERE episode_id = {episode_id}")
            .delete()
            .await?;
        let mut inserted = Vec::with_capacity(drafts.len());
        for (index, (draft, vector)) in drafts.iter().zip(vectors.iter()).enumerate() {
            let embedding_json = serde_json::to_string(vector)
                .map_err(|err| laravel::Error::from(std::io::Error::new(std::io::ErrorKind::InvalidData, err)))?;
            let dimension = i64::try_from(vector.len()).unwrap_or(i64::MAX);
            let chunk_index = i64::try_from(index).unwrap_or(i64::MAX);
            let row = create!(TranscriptChunk {
                episode_id,
                chunk_index,
                start_time: draft.start_time,
                end_time: draft.end_time,
                content: &draft.content,
                embedding: Some(embedding_json.as_str()),
                embedding_model: Some(model_label.as_str()),
                dimension: Some(dimension),
            })
            .await?;
            inserted.push(IndexedChunk {
                id: row.id,
                episode_id,
                podcast_id,
                chunk_index,
                start_time: draft.start_time,
                end_time: draft.end_time,
                content: draft.content.clone(),
                embedding: vector.clone(),
                model: model_label.clone(),
            });
        }
        Ok(inserted)
    })
    .await
    .map_err(|err| err.to_string())?;
    store.delete_episode(episode_id).await?;
    store.upsert_chunks(chunks.clone()).await?;
    Ok(chunks.len())
}

#[derive(Debug, Default)]
pub struct ReindexReport {
    pub transcripts: usize,
    pub indexed_chunks: usize,
    pub failed: usize,
    pub errors: Vec<String>,
}

/// Rebuilds chunks and embeddings for every stored transcript.
///
/// # Errors
///
/// Returns an error when embeddings or the vector backend are not configured.
pub async fn reindex_all(mion: &Mion) -> Result<ReindexReport, String> {
    let settings = server_settings::load_settings(mion).await;
    let config = server_settings::embedding_config(&settings);
    embeddings::validate_config(&config)?;
    let store = vector_store_for(mion).await?;
    let transcripts = EpisodeTranscript::query()
        .order_by(EpisodeTranscript::id.asc())
        .get()
        .await
        .map_err(|err| err.to_string())?;
    let active_episode_ids: Vec<u64> = transcripts.iter().map(|row| row.episode_id).collect();
    let mut report = ReindexReport::default();
    for row in transcripts {
        report.transcripts += 1;
        match index_episode_transcript(mion, &row).await {
            Ok(count) => report.indexed_chunks += count,
            Err(err) => {
                report.failed += 1;
                if report.errors.len() < 10 {
                    report.errors.push(format!("episode {}: {err}", row.episode_id));
                }
            }
        }
    }
    if let Err(err) = store.delete_orphans(active_episode_ids).await {
        report.errors.push(format!("orphan cleanup: {err}"));
    }
    Ok(report)
}

/// Returns semantic search index status and model metadata for admin diagnostics.
///
/// # Errors
///
/// Returns a database error if chunk statistics cannot be loaded.
pub async fn status(mion: &Mion) -> laravel::Result<Value> {
    let settings = server_settings::load_settings(mion).await;
    let embedding_config = server_settings::embedding_config(&settings);
    let embedding = embeddings::validate_config(&embedding_config).ok();
    let rag = chat_config(&settings).ok();
    let chunks = TranscriptChunk::query().get().await?;
    let mut indexed_episodes = std::collections::HashSet::new();
    let mut models: HashMap<String, usize> = HashMap::new();
    let mut dimensions: HashMap<i64, usize> = HashMap::new();
    let mut stale = 0usize;
    let expected_model = embedding
        .as_ref()
        .map(|(provider, model)| embedding_model_label(provider.as_str(), model));
    for chunk in &chunks {
        if let Some(model) = chunk.embedding_model.as_deref() {
            *models.entry(model.to_string()).or_insert(0) += 1;
        }
        if let Some(dimension) = chunk.dimension {
            *dimensions.entry(dimension).or_insert(0) += 1;
        }
        if chunk.embedding.is_some() {
            indexed_episodes.insert(chunk.episode_id);
        }
        let model_matches = match (&expected_model, chunk.embedding_model.as_deref()) {
            (Some(expected), Some(actual)) => expected == actual,
            (None, _) => true,
            (Some(_), None) => false,
        };
        if !model_matches || chunk.embedding.is_none() {
            stale += 1;
        }
    }
    let backend = backend_name(mion);
    Ok(json!({
        "vector_backend": backend,
        "embedding_configured": embedding.is_some(),
        "embedding_provider": embedding.as_ref().map(|(provider, _)| provider.as_str()),
        "embedding_model": embedding.as_ref().map(|(_, model)| model.as_str()),
        "expected_model": expected_model,
        "rag_configured": rag.is_some(),
        "rag_model": rag.as_ref().map(|config| config.model.as_str()),
        "chunk_count": chunks.len(),
        "indexed_episodes": indexed_episodes.len(),
        "models": models,
        "dimensions": dimensions,
        "stale_chunks": stale,
        "needs_reindex": stale > 0,
    }))
}
