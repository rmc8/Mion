mod ask;
mod chunking;
mod indexer;
mod search;
mod store;

use std::time::Duration;

use crate::config::mion::Mion;

pub use ask::{AskError, ask, chat_for_settings};
pub use chunking::{ChunkDraft, DEFAULT_CHUNK_CHARS, DEFAULT_CHUNK_OVERLAP, chunk_transcript};
pub use indexer::{ReindexReport, index_episode_transcript, reindex_all, status};
pub use search::search_for_user;
pub use store::{IndexedChunk, QdrantVectorStore, SqliteVectorStore, VectorHit, VectorStore, vector_store_for};

pub(super) const QDRANT_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const MAX_QDRANT_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
pub(super) const CHAT_TIMEOUT: Duration = Duration::from_secs(60);
pub(super) const MAX_CHAT_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
pub(super) const RRF_K: f64 = 60.0;
pub(super) const MAX_CANDIDATE_POOL: usize = 1000;
pub(super) const USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";

pub(super) fn backend_name(mion: &Mion) -> String {
    let raw = mion.vector_backend.trim().to_ascii_lowercase();
    if raw.is_empty() { "sqlite".to_string() } else { raw }
}

pub(super) fn embedding_model_label(provider: &str, model: &str) -> String {
    format!("{provider}:{model}")
}
