use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct GpodderEpisodeAction {
    pub id: u64,
    pub user_id: u64,
    pub podcast_url: String,
    pub episode_url: String,
    pub action: String,
    pub position: Option<i64>,
    pub total: Option<i64>,
    pub started: Option<i64>,
    pub acted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
