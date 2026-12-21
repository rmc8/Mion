use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct PlaybackPosition {
    pub id: u64,
    pub user_id: u64,
    pub episode_id: u64,
    #[default]
    pub position_seconds: i64,
    pub duration_seconds: Option<i64>,
    #[default]
    pub completed: bool,
    pub observed_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
