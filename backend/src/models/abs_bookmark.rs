use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct AbsBookmark {
    pub id: u64,
    pub user_id: u64,
    pub episode_id: u64,
    pub time_seconds: i64,
    pub title: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
