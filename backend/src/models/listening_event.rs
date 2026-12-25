use laravel::model::model;
use laravel::time::Timestamp;

/// Progress updates within this gap for the same episode belong to one listening session.
pub const SESSION_GAP_SECS: i64 = 30 * 60;

#[model]
pub struct ListeningEvent {
    pub id: u64,
    pub user_id: u64,
    pub episode_id: u64,
    pub podcast_id: u64,
    #[default]
    pub media_kind: String,
    #[default]
    pub client: String,
    pub delta_seconds: i64,
    #[default]
    pub speed_saved_seconds: i64,
    #[default]
    pub skip_saved_seconds: i64,
    #[default]
    pub start_position: i64,
    #[default]
    pub end_position: i64,
    pub listened_at: Timestamp,
    pub client_event_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
