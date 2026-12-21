use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct QueueItem {
    pub id: u64,
    pub user_id: u64,
    pub episode_id: u64,
    pub position: i64,
    pub added_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
