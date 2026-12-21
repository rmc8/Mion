use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct SavedSearch {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    pub term: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
