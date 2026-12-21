use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct EpisodeTranscript {
    pub id: u64,
    pub episode_id: u64,
    pub source: String,
    pub provider: Option<String>,
    pub language: Option<String>,
    pub content: String,
    pub segments: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
