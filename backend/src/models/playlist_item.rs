use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct PlaylistItem {
    pub id: u64,
    pub playlist_id: u64,
    pub episode_id: u64,
    pub position: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
