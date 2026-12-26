use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct EpisodeSummary {
    pub id: u64,
    pub episode_id: u64,
    #[default]
    pub method: String,
    pub model: Option<String>,
    pub summary: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
