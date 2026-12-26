use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct PushNotification {
    pub id: u64,
    pub user_id: u64,
    pub episode_id: Option<u64>,
    pub podcast_id: Option<u64>,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub url: String,
    pub delivered: i64,
    pub failed: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
