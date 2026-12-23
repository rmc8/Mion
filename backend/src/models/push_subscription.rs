use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct PushSubscription {
    pub id: u64,
    pub user_id: u64,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
