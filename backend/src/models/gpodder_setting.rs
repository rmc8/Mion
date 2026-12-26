use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct GpodderSetting {
    pub id: u64,
    pub user_id: u64,
    pub scope: String,
    #[default]
    pub scope_key: String,
    pub settings_json: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
