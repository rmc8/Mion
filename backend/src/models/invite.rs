use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Invite {
    pub id: u64,
    #[serde(skip)]
    pub code_hash: String,
    #[default]
    pub role: String,
    pub created_by: Option<u64>,
    pub expires_at: Timestamp,
    pub accepted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
