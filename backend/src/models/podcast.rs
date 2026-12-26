use laravel::model::model;
use laravel::time::Timestamp;

pub const PROCESSING_PASS_THROUGH: &str = "pass_through";
pub const PROCESSING_MARK_AS_AD_CHAPTERS: &str = "mark_as_ad_chapters";
pub const PROCESSING_CUT: &str = "cut";
pub const PROCESSING_MODES: [&str; 3] = [PROCESSING_PASS_THROUGH, PROCESSING_MARK_AS_AD_CHAPTERS, PROCESSING_CUT];

#[model]
pub struct Podcast {
    pub id: u64,
    pub rss_url: String,
    pub title: String,
    #[default]
    pub title_overridden: bool,
    pub author: Option<String>,
    #[default]
    pub author_overridden: bool,
    pub description: Option<String>,
    pub description_plain: Option<String>,
    #[default]
    pub description_overridden: bool,
    pub categories: Option<String>,
    pub website_url: Option<String>,
    pub image_url: Option<String>,
    #[default]
    pub image_url_overridden: bool,
    pub cached_image_path: Option<String>,
    #[default]
    pub is_local: bool,
    pub persons: Option<String>,
    pub funding: Option<String>,
    pub value: Option<String>,
    pub live_items: Option<String>,
    pub language: Option<String>,
    #[default]
    pub explicit: bool,
    #[default]
    pub is_shared: bool,
    #[default]
    pub processing_mode: String,
    #[default]
    pub processed_feed_only: bool,
    #[default]
    pub skip_segments_enabled: bool,
    pub include_title_regex: Option<String>,
    pub include_description_regex: Option<String>,
    pub min_age_days: Option<i64>,
    pub max_age_days: Option<i64>,
    pub youtube_single_video_id: Option<String>,
    pub moved_to_url: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub last_fetched_at: Option<Timestamp>,
    pub next_fetch_at: Option<Timestamp>,
    pub fetch_interval_seconds: Option<i64>,
    #[default]
    pub consecutive_failures: i64,
    pub last_error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
