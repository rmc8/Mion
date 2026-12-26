use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct GpodderList {
    pub id: u64,
    pub user_id: u64,
    pub title: String,
    pub slug: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct GpodderListItem {
    pub id: u64,
    pub list_id: u64,
    pub podcast_url: String,
    #[default]
    pub title: String,
    pub author: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
