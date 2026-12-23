use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct EpisodeBookmark {
    pub id: u64,
    pub user_id: u64,
    pub episode_id: u64,
    pub position_seconds: i64,
    pub note: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
