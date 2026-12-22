use std::future::Future;
use std::pin::Pin;

use reqwest::Client;
use serde_json::{Value, json};

use crate::config::mion::Mion;
use crate::models::TranscriptChunk;

use super::{MAX_QDRANT_RESPONSE_BYTES, QDRANT_TIMEOUT, USER_AGENT, backend_name};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosine_similarity_handles_orthogonal_and_parallel_vectors() {
        let a = vec![1.0, 0.0];
        let b = vec![1.0, 0.0];
        let c = vec![0.0, 1.0];
        assert!((cosine_similarity(&a, &b, vector_norm(&a)) - 1.0).abs() < 1e-6);
        assert!(cosine_similarity(&a, &c, vector_norm(&a)).abs() < 1e-6);
    }
}
