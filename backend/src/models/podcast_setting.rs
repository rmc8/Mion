use laravel::model::model;
use laravel::time::Timestamp;

pub const AUTO_QUEUE_NONE: &str = "none";
pub const AUTO_QUEUE_PLAY_NEXT: &str = "play_next";
pub const AUTO_QUEUE_APPEND: &str = "append";

#[model]
pub struct PodcastSetting {
    pub id: u64,
    pub user_id: u64,
    pub podcast_id: u64,
    #[default]
    pub auto_download: bool,
    #[default]
    pub auto_queue_mode: String,
    pub auto_cleanup_days: Option<i64>,
    pub keep_latest: Option<i64>,
    pub min_duration_seconds: Option<i64>,
    pub max_duration_seconds: Option<i64>,
    pub exclude_keywords: Option<String>,
    #[default]
    pub playback_speed: f64,
    #[default]
    pub skip_intro_seconds: i64,
    #[default]
    pub skip_outro_seconds: i64,
    #[default]
    pub resume_rewind_seconds: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
