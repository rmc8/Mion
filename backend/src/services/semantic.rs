use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use laravel::db;
use laravel::model::create;
use reqwest::Client;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::http::handlers::{server_settings, transcripts};
use crate::models::{Episode, EpisodeTranscript, Podcast, TranscriptChunk, User};
use crate::services::embeddings;
use crate::services::transcript::TranscriptSegment;

pub const DEFAULT_CHUNK_CHARS: usize = 800;
pub const DEFAULT_CHUNK_OVERLAP: usize = 100;
const QDRANT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_QDRANT_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const CHAT_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_CHAT_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const RRF_K: f64 = 60.0;
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";

#[derive(Debug, Clone, PartialEq)]
pub struct ChunkDraft {
    pub start_time: f64,
    pub end_time: Option<f64>,
    pub content: String,
}

/// Splits transcript text (and optional timestamped segments) into embeddable chunks.
#[must_use]
pub fn chunk_transcript(content: &str, segments: &[TranscriptSegment]) -> Vec<ChunkDraft> {
    if segments.is_empty() {
        return split_text_ranges(content, 0.0, None);
    }
    let mut chunks: Vec<ChunkDraft> = Vec::new();
    let mut current_text = String::new();
    let mut current_start: Option<f64> = None;
    let mut current_end: Option<f64> = None;

    let flush = |chunks: &mut Vec<ChunkDraft>, text: &mut String, start: &mut Option<f64>, end: &mut Option<f64>| {
        let trimmed = text.trim();
        if !trimmed.is_empty()
            && let Some(start_time) = start.take()
        {
            chunks.push(ChunkDraft {
                start_time,
                end_time: end.take(),
                content: trimmed.to_string(),
            });
        }
        text.clear();
        *start = None;
        *end = None;
    };

    for segment in segments {
        let segment_text = segment.text.trim();
        if segment_text.is_empty() {
            continue;
        }
        let segment_chars = segment_text.chars().count();
        if segment_chars > DEFAULT_CHUNK_CHARS * 2 {
            flush(&mut chunks, &mut current_text, &mut current_start, &mut current_end);
            let approx_end = segment.end_time.filter(|end| *end > segment.start_time).or_else(|| {
                segments
                    .iter()
                    .find(|other| other.start_time > segment.start_time)
                    .map(|other| other.start_time)
            });
            chunks.extend(split_text_ranges(segment_text, segment.start_time, approx_end));
            continue;
        }
        let projected = current_text.chars().count() + if current_text.is_empty() { 0 } else { 1 } + segment_chars;
        if !current_text.is_empty() && projected > DEFAULT_CHUNK_CHARS {
            flush(&mut chunks, &mut current_text, &mut current_start, &mut current_end);
        }
        if current_start.is_none() {
            current_start = Some(segment.start_time);
        }
        if !current_text.is_empty() {
            current_text.push(' ');
        }
        current_text.push_str(segment_text);
        let seg_end = segment.end_time.filter(|end| *end >= segment.start_time);
        current_end = match (current_end, seg_end) {
            (Some(prev), Some(next)) => Some(prev.max(next)),
            (None, Some(next)) => Some(next),
            (prev, None) => prev,
        };
    }
    flush(&mut chunks, &mut current_text, &mut current_start, &mut current_end);
    chunks
}

fn split_text_ranges(text: &str, start_time: f64, end_time: Option<f64>) -> Vec<ChunkDraft> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let total_chars = chars.len();
    let total_duration = end_time.map_or(0.0, |end| (end - start_time).max(0.0));
    let overlap = DEFAULT_CHUNK_OVERLAP.min(DEFAULT_CHUNK_CHARS / 2);
    let mut chunks = Vec::new();
    let mut start_idx = 0usize;
    while start_idx < total_chars {
        let end_idx = (start_idx + DEFAULT_CHUNK_CHARS).min(total_chars);
        let mut slice_start = start_idx;
        let mut slice_end = end_idx;
        while slice_start < slice_end && chars[slice_start].is_whitespace() {
            slice_start += 1;
        }
        while slice_end > slice_start && chars[slice_end - 1].is_whitespace() {
            slice_end -= 1;
        }
        if slice_start < slice_end {
            let content: String = chars[slice_start..slice_end].iter().collect();
            let chunk_start = if total_duration > 0.0 {
                start_time + total_duration * (start_idx as f64 / total_chars as f64)
            } else {
                start_time
            };
            let chunk_end = end_time.map(|end| {
                if total_duration > 0.0 {
                    start_time + total_duration * (end_idx as f64 / total_chars as f64)
                } else {
                    end
                }
            });
            chunks.push(ChunkDraft {
                start_time: chunk_start,
                end_time: chunk_end,
                content,
            });
        }
        if end_idx >= total_chars {
            break;
        }
        let next = end_idx.saturating_sub(overlap);
        start_idx = if next > start_idx { next } else { end_idx };
    }
    chunks
}

#[derive(Debug, Clone)]
pub struct IndexedChunk {
    pub id: u64,
    pub episode_id: u64,
    pub podcast_id: u64,
    pub chunk_index: i64,
    pub start_time: f64,
    pub end_time: Option<f64>,
    pub content: String,
    pub embedding: Vec<f32>,
    pub model: String,
}

#[derive(Debug, Clone)]
pub struct VectorHit {
    pub chunk_id: Option<u64>,
    pub episode_id: u64,
    pub start_time: f64,
    pub end_time: Option<f64>,
    pub content: String,
    pub score: f32,
}

type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// Abstract vector storage so additional backends (sqlite-vec, pgvector) can be added later.
pub trait VectorStore: Send + Sync {
    fn name(&self) -> &'static str;
    fn upsert_chunks<'a>(&'a self, chunks: Vec<IndexedChunk>) -> StoreFuture<'a, ()>;
    fn delete_episode<'a>(&'a self, episode_id: u64) -> StoreFuture<'a, ()>;
    fn delete_orphans<'a>(&'a self, active_episode_ids: Vec<u64>) -> StoreFuture<'a, ()>;
    fn search<'a>(
        &'a self,
        query: Vec<f32>,
        model: &'a str,
        limit: usize,
        podcast_ids: Vec<u64>,
    ) -> StoreFuture<'a, Vec<VectorHit>>;
}

pub struct SqliteVectorStore;

impl VectorStore for SqliteVectorStore {
    fn name(&self) -> &'static str {
        "sqlite"
    }

    fn upsert_chunks<'a>(&'a self, _chunks: Vec<IndexedChunk>) -> StoreFuture<'a, ()> {
        // Embeddings are persisted directly in transcript_chunks by the indexer.
        Box::pin(async { Ok(()) })
    }

    fn delete_episode<'a>(&'a self, _episode_id: u64) -> StoreFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }

    fn delete_orphans<'a>(&'a self, _active_episode_ids: Vec<u64>) -> StoreFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }

    fn search<'a>(
        &'a self,
        query: Vec<f32>,
        model: &'a str,
        limit: usize,
        _podcast_ids: Vec<u64>,
    ) -> StoreFuture<'a, Vec<VectorHit>> {
        Box::pin(async move {
            let rows = TranscriptChunk::query()
                .filter(TranscriptChunk::embedding_model.eq(model))
                .get()
                .await
                .map_err(|err| err.to_string())?;
            let query_norm = vector_norm(&query);
            if query_norm <= f32::EPSILON {
                return Ok(Vec::new());
            }
            let mut hits: Vec<VectorHit> = Vec::new();
            for row in rows {
                let Some(raw) = row.embedding.as_deref() else {
                    continue;
                };
                let Ok(embedding) = serde_json::from_str::<Vec<f32>>(raw) else {
                    continue;
                };
                if embedding.len() != query.len() {
                    continue;
                }
                let score = cosine_similarity(&query, &embedding, query_norm);
                if !score.is_finite() {
                    continue;
                }
                hits.push(VectorHit {
                    chunk_id: Some(row.id),
                    episode_id: row.episode_id,
                    start_time: row.start_time,
                    end_time: row.end_time,
                    content: row.content,
                    score,
                });
            }
            hits.sort_by(|left, right| right.score.total_cmp(&left.score));
            hits.truncate(limit);
            Ok(hits)
        })
    }
}

pub struct QdrantVectorStore {
    base_url: String,
    api_key: Option<String>,
    collection: String,
    allow_private: bool,
}

impl QdrantVectorStore {
    fn endpoint(&self, path: &str) -> String {
        format!("{}{}", self.base_url.trim_end_matches('/'), path)
    }

    fn client(&self) -> Result<Client, String> {
        crate::support::http::build_client(self.allow_private, QDRANT_TIMEOUT, USER_AGENT)
            .map_err(|err| err.to_string())
    }

    fn request(&self, method: reqwest::Method, path: &str) -> Result<reqwest::RequestBuilder, String> {
        let client = self.client()?;
        let mut builder = client.request(method, self.endpoint(path));
        if let Some(key) = self.api_key.as_deref().filter(|key| !key.is_empty()) {
            builder = builder.header("api-key", key);
        }
        Ok(builder)
    }

    async fn ensure_collection(&self, dimension: usize) -> Result<(), String> {
        let path = format!("/collections/{}", self.collection);
        let response = self
            .request(reqwest::Method::GET, &path)?
            .send()
            .await
            .map_err(|err| err.to_string())?;
        if response.status().is_success() {
            let body = crate::support::http::read_limited_body(response, MAX_QDRANT_RESPONSE_BYTES, "Qdrant").await?;
            let value: Value = serde_json::from_slice(&body).map_err(|err| err.to_string())?;
            let vectors = value
                .get("result")
                .and_then(|result| result.get("config"))
                .and_then(|config| config.get("params"))
                .and_then(|params| params.get("vectors"));
            let size = vectors
                .and_then(|vectors| vectors.get("size").and_then(Value::as_u64))
                .or_else(|| {
                    vectors
                        .and_then(Value::as_array)
                        .and_then(|items| items.first())
                        .and_then(|item| item.get("size"))
                        .and_then(Value::as_u64)
                });
            if let Some(size) = size
                && size as usize != dimension
            {
                return Err(format!(
                    "Qdrant collection '{}' dimension mismatch: collection has {size}, embeddings have {dimension}. Reindex with a matching model or recreate the collection.",
                    self.collection
                ));
            }
            return Ok(());
        }
        if response.status().as_u16() != 404 {
            return Err(format!("Qdrant returned HTTP {}", response.status().as_u16()));
        }
        let create = self
            .request(reqwest::Method::PUT, &path)?
            .json(&json!({
                "vectors": { "size": dimension, "distance": "Cosine" }
            }))
            .send()
            .await
            .map_err(|err| err.to_string())?;
        if !create.status().is_success() {
            return Err(format!(
                "Failed to create Qdrant collection: HTTP {}",
                create.status().as_u16()
            ));
        }
        Ok(())
    }
}

impl VectorStore for QdrantVectorStore {
    fn name(&self) -> &'static str {
        "qdrant"
    }

    fn upsert_chunks<'a>(&'a self, chunks: Vec<IndexedChunk>) -> StoreFuture<'a, ()> {
        Box::pin(async move {
            let Some(first) = chunks.first() else {
                return Ok(());
            };
            self.ensure_collection(first.embedding.len()).await?;
            for batch in chunks.chunks(64) {
                let points: Vec<Value> = batch
                    .iter()
                    .map(|chunk| {
                        json!({
                            "id": chunk.id,
                            "vector": chunk.embedding,
                            "payload": {
                                "chunk_id": chunk.id,
                                "episode_id": chunk.episode_id,
                                "podcast_id": chunk.podcast_id,
                                "chunk_index": chunk.chunk_index,
                                "start_time": chunk.start_time,
                                "end_time": chunk.end_time,
                                "content": chunk.content,
                                "embedding_model": chunk.model,
                            }
                        })
                    })
                    .collect();
                let response = self
                    .request(
                        reqwest::Method::PUT,
                        &format!("/collections/{}/points?wait=true", self.collection),
                    )?
                    .json(&json!({ "points": points }))
                    .send()
                    .await
                    .map_err(|err| err.to_string())?;
                if !response.status().is_success() {
                    return Err(format!("Qdrant upsert failed: HTTP {}", response.status().as_u16()));
                }
            }
            Ok(())
        })
    }

    fn delete_episode<'a>(&'a self, episode_id: u64) -> StoreFuture<'a, ()> {
        Box::pin(async move {
            let response = self
                .request(
                    reqwest::Method::POST,
                    &format!("/collections/{}/points/delete?wait=true", self.collection),
                )?
                .json(&json!({
                    "filter": {
                        "must": [{ "key": "episode_id", "match": { "value": episode_id } }]
                    }
                }))
                .send()
                .await
                .map_err(|err| err.to_string())?;
            if response.status().is_success() || response.status().as_u16() == 404 {
                Ok(())
            } else {
                Err(format!("Qdrant delete failed: HTTP {}", response.status().as_u16()))
            }
        })
    }

    fn delete_orphans<'a>(&'a self, active_episode_ids: Vec<u64>) -> StoreFuture<'a, ()> {
        Box::pin(async move {
            let filter = if active_episode_ids.is_empty() {
                json!({
                    "must": [{ "key": "episode_id", "range": { "gte": 0 } }]
                })
            } else {
                json!({
                    "must_not": [{
                        "key": "episode_id",
                        "match": { "any": active_episode_ids }
                    }]
                })
            };
            let response = self
                .request(
                    reqwest::Method::POST,
                    &format!("/collections/{}/points/delete?wait=true", self.collection),
                )?
                .json(&json!({ "filter": filter }))
                .send()
                .await
                .map_err(|err| err.to_string())?;
            if response.status().is_success() || response.status().as_u16() == 404 {
                Ok(())
            } else {
                Err(format!(
                    "Qdrant orphan cleanup failed: HTTP {}",
                    response.status().as_u16()
                ))
            }
        })
    }

    fn search<'a>(
        &'a self,
        query: Vec<f32>,
        model: &'a str,
        limit: usize,
        podcast_ids: Vec<u64>,
    ) -> StoreFuture<'a, Vec<VectorHit>> {
        Box::pin(async move {
            if query.is_empty() {
                return Ok(Vec::new());
            }
            if podcast_ids.is_empty() {
                return Ok(Vec::new());
            }
            self.ensure_collection(query.len()).await?;
            let response = self
                .request(
                    reqwest::Method::POST,
                    &format!("/collections/{}/points/search", self.collection),
                )?
                .json(&json!({
                    "vector": query,
                    "limit": limit,
                    "with_payload": true,
                    "filter": {
                        "must": [
                            { "key": "embedding_model", "match": { "value": model } },
                            { "key": "podcast_id", "match": { "any": podcast_ids } }
                        ]
                    }
                }))
                .send()
                .await
                .map_err(|err| err.to_string())?;
            if !response.status().is_success() {
                return Err(format!("Qdrant search failed: HTTP {}", response.status().as_u16()));
            }
            let body = crate::support::http::read_limited_body(response, MAX_QDRANT_RESPONSE_BYTES, "Qdrant").await?;
            let value: Value = serde_json::from_slice(&body).map_err(|err| err.to_string())?;
            let items = value
                .get("result")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut hits = Vec::new();
            for item in items {
                let payload = item.get("payload").cloned().unwrap_or_else(|| json!({}));
                if payload.get("embedding_model").and_then(Value::as_str) != Some(model) {
                    continue;
                }
                let Some(episode_id) = payload.get("episode_id").and_then(Value::as_u64) else {
                    continue;
                };
                let Some(content) = payload.get("content").and_then(Value::as_str) else {
                    continue;
                };
                let chunk_id = payload
                    .get("chunk_id")
                    .and_then(Value::as_u64)
                    .or_else(|| item.get("id").and_then(Value::as_u64));
                let score = item.get("score").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                hits.push(VectorHit {
                    chunk_id,
                    episode_id,
                    start_time: payload.get("start_time").and_then(Value::as_f64).unwrap_or(0.0),
                    end_time: payload.get("end_time").and_then(Value::as_f64),
                    content: content.to_string(),
                    score,
                });
            }
            Ok(hits)
        })
    }
}

fn vector_norm(vector: &[f32]) -> f32 {
    vector.iter().map(|value| value * value).sum::<f32>().sqrt()
}

fn cosine_similarity(left: &[f32], right: &[f32], left_norm: f32) -> f32 {
    let right_norm = vector_norm(right);
    if right_norm <= f32::EPSILON {
        return 0.0;
    }
    let dot: f32 = left.iter().zip(right.iter()).map(|(a, b)| a * b).sum();
    dot / (left_norm * right_norm)
}

fn backend_name(mion: &Mion) -> String {
    let raw = mion.vector_backend.trim().to_ascii_lowercase();
    if raw.is_empty() { "sqlite".to_string() } else { raw }
}

/// Returns the configured vector backend.
///
/// # Errors
///
/// Returns an error when the backend is disabled or misconfigured.
pub async fn vector_store_for(mion: &Mion) -> Result<Box<dyn VectorStore>, String> {
    match backend_name(mion).as_str() {
        "sqlite" => Ok(Box::new(SqliteVectorStore)),
        "qdrant" => {
            let url = mion.qdrant_url.trim();
            if url.is_empty() {
                return Err("QDRANT_URL is not configured.".to_string());
            }
            crate::support::ssrf::validate_outbound_url(url, mion.allow_private_urls)
                .await
                .map_err(|err| err.to_string())?;
            let collection = {
                let raw = mion.qdrant_collection.trim();
                let candidate = if raw.is_empty() { "mion_transcripts" } else { raw };
                if !candidate
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
                {
                    return Err("QDRANT_COLLECTION contains unsupported characters.".to_string());
                }
                candidate.to_string()
            };
            Ok(Box::new(QdrantVectorStore {
                base_url: url.to_string(),
                api_key: Some(mion.qdrant_api_key.trim().to_string()).filter(|key| !key.is_empty()),
                collection,
                allow_private: mion.allow_private_urls,
            }))
        }
        "none" | "disabled" | "off" => Err("Semantic search is disabled (VECTOR_BACKEND=none).".to_string()),
        other => Err(format!("Unknown VECTOR_BACKEND: {other}")),
    }
}

fn embedding_model_label(provider: &str, model: &str) -> String {
    format!("{provider}:{model}")
}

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

fn approx_snippet(content: &str, needle: &str, max_chars: usize) -> String {
    let trimmed = content.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if let Some((match_start, match_chars)) = crate::support::text::char_match_window(trimmed, needle) {
        let start = match_start.saturating_sub(max_chars / 3);
        let end = (match_start + match_chars + max_chars / 2).min(chars.len()).max(start);
        return chars[start..end].iter().collect();
    }
    trimmed.chars().take(max_chars).collect()
}

fn semantic_result_item(
    hit: &VectorHit,
    episode: &Episode,
    podcast: Option<&Podcast>,
    query: &str,
    source: &str,
) -> Value {
    json!({
        "episode_id": episode.id,
        "podcast_id": episode.podcast_id,
        "podcast_title": podcast.map(|podcast| podcast.title.clone()),
        "episode_title": episode.title,
        "image_url": episode.image_url,
        "published_at": episode.published_at,
        "snippet": approx_snippet(&hit.content, query, 260),
        "start_time": hit.start_time,
        "end_time": hit.end_time,
        "score": hit.score,
        "source": source,
    })
}

async fn accessible_episode_maps(
    user_id: u64,
    episode_ids: &[u64],
) -> laravel::Result<(HashMap<u64, Episode>, HashMap<u64, Podcast>)> {
    if episode_ids.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let podcast_ids = crate::services::access::accessible_podcast_ids(user_id).await?;
    if podcast_ids.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let episodes: HashMap<u64, Episode> = Episode::query()
        .filter(Episode::id.is_in(episode_ids.to_vec()) & Episode::podcast_id.is_in(podcast_ids.clone()))
        .get()
        .await?
        .into_iter()
        .map(|episode| (episode.id, episode))
        .collect();
    let needed_podcast_ids: Vec<u64> = {
        let mut ids: Vec<u64> = episodes.values().map(|episode| episode.podcast_id).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    let podcasts: HashMap<u64, Podcast> = if needed_podcast_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(needed_podcast_ids))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect()
    };
    Ok((episodes, podcasts))
}

struct SemanticCandidates {
    items: Vec<Value>,
    semantic_available: bool,
    warning: Option<String>,
}

async fn semantic_candidates(user: &User, mion: &Mion, query: &str, limit: usize) -> SemanticCandidates {
    let settings = server_settings::load_settings(mion).await;
    let config = server_settings::embedding_config(&settings);
    let (provider, model) = match embeddings::validate_config(&config) {
        Ok(value) => value,
        Err(err) => {
            return SemanticCandidates {
                items: Vec::new(),
                semantic_available: false,
                warning: Some(err),
            };
        }
    };
    let store = match vector_store_for(mion).await {
        Ok(store) => store,
        Err(err) => {
            return SemanticCandidates {
                items: Vec::new(),
                semantic_available: false,
                warning: Some(err),
            };
        }
    };
    let podcast_ids = match crate::services::access::accessible_podcast_ids(user.id).await {
        Ok(ids) => ids,
        Err(err) => {
            return SemanticCandidates {
                items: Vec::new(),
                semantic_available: false,
                warning: Some(err.to_string()),
            };
        }
    };
    if podcast_ids.is_empty() {
        return SemanticCandidates {
            items: Vec::new(),
            semantic_available: true,
            warning: None,
        };
    }
    let vector = match embeddings::embed_texts(&config, &[query.to_string()], mion.allow_private_urls).await {
        Ok(mut vectors) => match vectors.pop() {
            Some(vector) => vector,
            None => {
                return SemanticCandidates {
                    items: Vec::new(),
                    semantic_available: false,
                    warning: Some("Embedding provider returned no vector.".to_string()),
                };
            }
        },
        Err(err) => {
            return SemanticCandidates {
                items: Vec::new(),
                semantic_available: false,
                warning: Some(format!("Embedding request failed: {err}")),
            };
        }
    };
    let model_label = embedding_model_label(provider.as_str(), &model);
    let candidate_limit = limit.max(8).saturating_mul(4);
    let hits = match store.search(vector, &model_label, candidate_limit, podcast_ids).await {
        Ok(hits) => hits,
        Err(err) => {
            return SemanticCandidates {
                items: Vec::new(),
                semantic_available: false,
                warning: Some(format!("Vector search failed: {err}")),
            };
        }
    };
    let episode_ids: Vec<u64> = {
        let mut ids: Vec<u64> = hits.iter().map(|hit| hit.episode_id).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    let (episodes, podcasts) = match accessible_episode_maps(user.id, &episode_ids).await {
        Ok(maps) => maps,
        Err(err) => {
            return SemanticCandidates {
                items: Vec::new(),
                semantic_available: false,
                warning: Some(err.to_string()),
            };
        }
    };
    let mut items = Vec::new();
    let mut seen_episodes = std::collections::HashSet::new();
    for hit in &hits {
        let Some(episode) = episodes.get(&hit.episode_id) else {
            continue;
        };
        if !seen_episodes.insert(episode.id) {
            continue;
        }
        items.push(semantic_result_item(
            hit,
            episode,
            podcasts.get(&episode.podcast_id),
            query,
            "semantic",
        ));
    }
    SemanticCandidates {
        items,
        semantic_available: true,
        warning: None,
    }
}

/// Runs keyword, semantic, or hybrid (RRF) transcript search for a user.
///
/// # Errors
///
/// Returns a database error if keyword search fails.
pub async fn search_for_user(
    user: &User,
    mion: &Mion,
    query: &str,
    mode: &str,
    limit: u64,
    offset: u64,
) -> laravel::Result<Value> {
    let normalized_mode = match mode.trim().to_ascii_lowercase().as_str() {
        "keyword" => "keyword",
        "semantic" => "semantic",
        _ => "hybrid",
    };
    let limit_usize = usize::try_from(limit.max(1)).unwrap_or(20);
    let offset_usize = usize::try_from(offset).unwrap_or(0);
    let backend = backend_name(mion);

    if normalized_mode == "keyword" {
        let (items, total) = transcripts::run_search(user.id, query, limit, offset).await?;
        return Ok(json!({
            "results": items,
            "total": total,
            "mode_used": "keyword",
            "semantic_available": false,
            "warning": Value::Null,
            "vector_backend": backend,
        }));
    }

    let keyboard_limit =
        u64::try_from(limit_usize.saturating_mul(2).saturating_add(offset_usize).max(50)).unwrap_or(50);
    let (keyword_items, _) = transcripts::run_search(user.id, query, keyboard_limit, 0).await?;
    let candidates = semantic_candidates(user, mion, query, limit_usize.saturating_add(offset_usize)).await;

    if normalized_mode == "semantic" {
        if !candidates.semantic_available {
            let (items, total) = transcripts::run_search(user.id, query, limit, offset).await?;
            return Ok(json!({
                "results": items,
                "total": total,
                "mode_used": "keyword",
                "semantic_available": false,
                "warning": candidates.warning,
                "vector_backend": backend,
            }));
        }
        let total = u64::try_from(candidates.items.len()).unwrap_or(u64::MAX);
        let items: Vec<Value> = candidates
            .items
            .into_iter()
            .skip(offset_usize)
            .take(limit_usize)
            .collect();
        return Ok(json!({
            "results": items,
            "total": total,
            "mode_used": "semantic",
            "semantic_available": true,
            "warning": candidates.warning,
            "vector_backend": backend,
        }));
    }

    // Hybrid: keyword and semantic candidates fused by Reciprocal Rank Fusion.
    let mut fused: HashMap<String, (Value, f64)> = HashMap::new();
    for (rank, item) in keyword_items.into_iter().enumerate() {
        let Some(episode_id) = item.get("episode_id").and_then(Value::as_u64) else {
            continue;
        };
        let key = format!("ep:{episode_id}");
        let contribution = 1.0 / (RRF_K + (rank + 1) as f64);
        let entry = fused.entry(key).or_insert_with(|| {
            let mut value = item.clone();
            if let Some(obj) = value.as_object_mut() {
                obj.insert("source".to_string(), json!("keyword"));
            }
            (value, 0.0)
        });
        entry.1 += contribution;
    }
    let semantic_available = candidates.semantic_available;
    let semantic_warning = candidates.warning;
    for (rank, item) in candidates.items.into_iter().enumerate() {
        let Some(episode_id) = item.get("episode_id").and_then(Value::as_u64) else {
            continue;
        };
        let key = format!("ep:{episode_id}");
        let contribution = 1.0 / (RRF_K + (rank + 1) as f64);
        match fused.get_mut(&key) {
            Some(entry) => {
                entry.1 += contribution;
                if let Some(obj) = entry.0.as_object_mut() {
                    obj.insert("source".to_string(), json!("hybrid"));
                }
            }
            None => {
                let mut value = item;
                if let Some(obj) = value.as_object_mut() {
                    obj.insert("source".to_string(), json!("hybrid"));
                }
                fused.insert(key, (value, contribution));
            }
        }
    }
    let mut combined: Vec<(Value, f64)> = fused.into_values().collect();
    combined.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let left_title = left.0.get("episode_title").and_then(Value::as_str).unwrap_or("");
                let right_title = right.0.get("episode_title").and_then(Value::as_str).unwrap_or("");
                right_title.cmp(left_title)
            })
    });
    let total = u64::try_from(combined.len()).unwrap_or(u64::MAX);
    let items: Vec<Value> = combined
        .into_iter()
        .skip(offset_usize)
        .take(limit_usize)
        .map(|(mut value, score)| {
            if let Some(obj) = value.as_object_mut() {
                obj.insert("score".to_string(), json!(score));
            }
            value
        })
        .collect();
    Ok(json!({
        "results": items,
        "total": total,
        "mode_used": if semantic_available { "hybrid" } else { "keyword" },
        "semantic_available": semantic_available,
        "warning": semantic_warning,
        "vector_backend": backend,
    }))
}

#[derive(Debug)]
pub enum AskError {
    BadRequest(String),
    NotConfigured(String),
    Upstream(String),
}

struct ChatConfig {
    provider: embeddings::EmbeddingProvider,
    api_key: String,
    base_url: String,
    model: String,
}

fn chat_config(settings: &server_settings::ServerSettings) -> Result<ChatConfig, AskError> {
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
            match provider {
                embeddings::EmbeddingProvider::Ollama => "llama3.1".to_string(),
                _ => "gpt-4o-mini".to_string(),
            }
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
        embeddings::EmbeddingProvider::OpenAi | embeddings::EmbeddingProvider::OpenAiCompatible => {
            let root = {
                let trimmed = config.base_url.trim().trim_end_matches('/');
                if trimmed.is_empty() {
                    "https://api.openai.com/v1"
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

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(start: f64, end: f64, text: &str) -> TranscriptSegment {
        TranscriptSegment {
            start_time: start,
            end_time: Some(end),
            text: text.to_string(),
        }
    }

    #[test]
    fn chunk_transcript_merges_segments_and_tracks_time_ranges() {
        let segments = vec![
            segment(0.0, 5.0, "Hello world"),
            segment(5.0, 10.0, "Second sentence"),
            segment(10.0, 20.0, "A much longer third segment with more words"),
        ];
        let chunks = chunk_transcript("ignored when segments exist", &segments);
        assert!(!chunks.is_empty());
        assert_eq!(chunks[0].start_time, 0.0);
        assert!(chunks[0].content.contains("Hello world"));
        assert_eq!(chunks.last().unwrap().end_time, Some(20.0));
    }

    #[test]
    fn chunk_transcript_splits_plain_text_with_overlap() {
        let text = "a".repeat(DEFAULT_CHUNK_CHARS + 150);
        let chunks = chunk_transcript(&text, &[]);
        assert!(chunks.len() >= 2);
        assert_eq!(chunks[0].content.chars().count(), DEFAULT_CHUNK_CHARS);
        assert!(chunks[0].content.starts_with("aaa"));
        assert_eq!(chunks[1].start_time, 0.0);
    }

    #[test]
    fn chunk_transcript_splits_oversized_segment_with_timestamps() {
        let long_text = "word ".repeat(DEFAULT_CHUNK_CHARS);
        let segments = vec![segment(10.0, 70.0, long_text.trim())];
        let chunks = chunk_transcript("", &segments);
        assert!(chunks.len() >= 2);
        assert_eq!(chunks[0].start_time, 10.0);
        assert!(chunks.last().unwrap().start_time > 10.0);
    }

    #[test]
    fn cosine_similarity_handles_orthogonal_and_parallel_vectors() {
        let a = vec![1.0, 0.0];
        let b = vec![1.0, 0.0];
        let c = vec![0.0, 1.0];
        assert!((cosine_similarity(&a, &b, vector_norm(&a)) - 1.0).abs() < 1e-6);
        assert!(cosine_similarity(&a, &c, vector_norm(&a)).abs() < 1e-6);
    }

    #[test]
    fn formats_timestamps() {
        assert_eq!(format_timestamp(5.4), "0:05");
        assert_eq!(format_timestamp(125.0), "2:05");
        assert_eq!(format_timestamp(3725.0), "1:02:05");
    }

    #[test]
    fn approx_snippet_handles_expanding_lowercase_without_panicking() {
        let content = format!("{}x", "İ".repeat(100));
        let snippet = approx_snippet(&content, "x", 260);
        assert!(snippet.contains('x'));
    }
}
