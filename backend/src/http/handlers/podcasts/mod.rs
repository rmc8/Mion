mod backfill;
mod handlers;
mod https_upgrade;
mod processing;
mod sync;

pub use backfill::{BackfillQuery, youtube_backfill};
pub use handlers::{
    index, refresh, reset_metadata, show, store, unsubscribe, update_metadata, update_settings, update_sharing,
};
pub use https_upgrade::{https_upgrades, upgrade_url};
pub use processing::{UpdateProcessingRequest, update_processing};
pub(crate) use sync::{
    RefreshResult, auto_queue_new_episodes, decode_json_list, ensure_podcast_setting, ensure_subscription,
    podcast_speeds_for_user, refresh_podcast_record, subscribe_url_for_user,
};

#[derive(Debug, Default)]
#[laravel::query]
pub struct RefreshQuery {
    pub force: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreatePodcastRequest {
    #[validate(required, max_length(2048))]
    pub rss_url: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSharingRequest {
    pub shared: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePodcastMetadataRequest {
    pub title: Option<String>,
    pub author: Option<String>,
    pub description_plain: Option<String>,
    pub image_url: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePodcastSettingsRequest {
    pub auto_download: Option<bool>,
    pub auto_queue_mode: Option<String>,
    pub auto_cleanup_days: Option<i64>,
    pub keep_latest: Option<i64>,
    pub min_duration_seconds: Option<i64>,
    pub max_duration_seconds: Option<i64>,
    pub exclude_keywords: Option<String>,
    pub playback_speed: Option<f64>,
    pub skip_intro_seconds: Option<i64>,
    pub skip_outro_seconds: Option<i64>,
    pub resume_rewind_seconds: Option<i64>,
}
