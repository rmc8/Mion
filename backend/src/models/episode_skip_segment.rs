use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct EpisodeSkipSegment {
    pub id: u64,
    pub episode_id: u64,
    #[default]
    pub start_time: f64,
    #[default]
    pub end_time: f64,
    #[default]
    pub category: String,
    #[default]
    pub title: String,
    #[default]
    pub source: String,
    pub confidence: Option<f64>,
    pub disabled_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct SkipSegmentReport {
    pub id: u64,
    pub segment_id: u64,
    pub user_id: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
