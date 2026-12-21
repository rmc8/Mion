use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct EpisodeFile {
    pub id: u64,
    pub episode_id: u64,
    pub local_path: String,
    pub file_size_bytes: i64,
    pub mime_type: Option<String>,
    pub etag: Option<String>,
    pub downloaded_at: Timestamp,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
