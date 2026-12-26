use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Episode {
    pub id: u64,
    pub podcast_id: u64,
    pub guid: String,
    pub title: String,
    pub description: Option<String>,
    pub description_plain: Option<String>,
    pub audio_url: String,
    #[default]
    pub source_filename: Option<String>,
    pub media_type: Option<String>,
    pub file_size_bytes: Option<i64>,
    pub duration_seconds: Option<i64>,
    pub episode_number: Option<i64>,
    pub season_number: Option<i64>,
    pub image_url: Option<String>,
    pub chapters_url: Option<String>,
    pub chapters_type: Option<String>,
    pub soundbites: Option<String>,
    pub persons: Option<String>,
    #[default]
    pub custom_chapters: Option<String>,
    pub transcript_url: Option<String>,
    pub transcript_type: Option<String>,
    pub transcript_language: Option<String>,
    pub published_at: Option<Timestamp>,
    #[default]
    pub processed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
