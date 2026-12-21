use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct TranscriptChunk {
    pub id: u64,
    pub episode_id: u64,
    pub chunk_index: i64,
    #[default]
    pub start_time: f64,
    pub end_time: Option<f64>,
    pub content: String,
    pub embedding: Option<String>,
    pub embedding_model: Option<String>,
    pub dimension: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
