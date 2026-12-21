use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Subscription {
    pub id: u64,
    pub user_id: u64,
    pub podcast_id: u64,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
