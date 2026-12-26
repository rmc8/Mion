use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct PushPreference {
    pub id: u64,
    pub user_id: u64,
    #[default]
    pub subscribed_shows: bool,
    #[default]
    pub followed_hosts: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
