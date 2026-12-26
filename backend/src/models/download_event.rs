use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct DownloadEvent {
    pub id: u64,
    pub episode_id: u64,
    pub podcast_id: u64,
    pub user_id: Option<u64>,
    #[default]
    pub client: String,
    pub feed_key: Option<String>,
    #[default]
    pub status: String,
    #[default]
    pub bytes: i64,
    pub error_message: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
