use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct EpisodeShare {
    pub id: u64,
    pub user_id: u64,
    pub episode_id: u64,
    pub token: String,
    pub expires_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
