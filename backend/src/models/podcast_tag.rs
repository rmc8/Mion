use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct PodcastTag {
    pub id: u64,
    pub tag_id: u64,
    pub podcast_id: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
