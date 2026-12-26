use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct GpodderDevice {
    pub id: u64,
    pub user_id: u64,
    pub device_id: String,
    #[default]
    pub caption: String,
    #[default]
    pub device_type: String,
    pub last_sync_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
