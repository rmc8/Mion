use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct GpodderChapter {
    pub id: u64,
    pub user_id: u64,
    pub podcast_url: String,
    pub episode_url: String,
    pub start_seconds: i64,
    pub end_seconds: i64,
    #[default]
    pub label: String,
    #[default]
    pub advertisement: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
