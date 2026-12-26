use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct StashItem {
    pub id: u64,
    pub user_id: u64,
    pub url: String,
    pub title: String,
    #[default]
    pub status: String,
    pub error: Option<String>,
    pub local_path: Option<String>,
    #[default]
    pub file_size_bytes: i64,
    pub mime_type: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
